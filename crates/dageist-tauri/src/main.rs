//! Tauri 2 desktop host for dageist.
//!
//! This adapter owns the window, the webview and the IPC commands that expose the dageist core to
//! the TypeScript view in `ui/`. Application behavior belongs to the core. Commands translate its
//! values into serializable views.
//!
//! The host gains a command when the view needs to reach a behavior of the core. [`commands`] lists
//! the commands. A plain function answers each command and is independent of Tauri, so the bridge
//! serves the same views. The view holds no authoritative state, and a new request to the host
//! rebuilds what the view shows.
//!
//! The one binary runs a job that its command line chooses. The jobs are the application and the
//! `bridge` subcommand, which serves the same commands to a browser without a window. Both jobs
//! open the sample workspace through the same supervised engine worker. With `--from <folder>`, the
//! bridge serves a new copy of the workspace files in that folder instead. The window, the bundle
//! and the content security policy of the application are in `tauri.conf.json`. The permissions of
//! its windows are in `capabilities/`, and [`windows`] opens the windows besides the main one.
//!
//! On Windows, a build with the `embedded-polars` feature keeps the console subsystem, because the
//! engine worker that it starts as `dageist engine polars` talks over redirected pipes. A build
//! without the feature uses the windows subsystem when debug assertions are off.

#![forbid(unsafe_code)]
#![cfg_attr(
    all(not(debug_assertions), not(feature = "embedded-polars")),
    windows_subsystem = "windows"
)]

#[cfg(any(test, feature = "embedded-polars"))]
dageist_polars::declare_polars_allocator!();

mod block;
mod bridge;
mod budget;
mod catalogue;
mod cli;
mod commands;
#[cfg(test)]
mod corpus;
mod dialog;
mod document;
mod dtype;
mod failure;
mod figures;
mod folders;
#[cfg(test)]
mod gallery;
mod graph;
mod identity;
mod memory;
mod native_ipc;
mod node;
mod offers;
mod report;
mod sample_table;
mod sample_workspace;
#[cfg(test)]
mod snapshot;
mod startup;
#[cfg(test)]
mod test_support;
mod windows;

use std::process::ExitCode;
use std::time::SystemTime;

use dageist_engine_contract::time_zone_policy;

/// Opens the application window and runs until it is closed, and returns the code the
/// application asked to exit with.
///
/// Returning from the application lets the window's managed workspace and engine shut down.
fn open_application(context: tauri::Context, workspace: graph::workspace::Workspace) -> i32 {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(sample_table::SampleGate::default())
        .manage(workspace.open_table())
        .manage(workspace)
        .on_window_event(windows::close_with_main)
        .invoke_handler(commands::handler())
        .build(context)
        .unwrap_or_else(|error| panic!("dageist failed to run: {error}"))
        .run_return(|application, event| {
            // The workspace on disk is packed whole as the application exits.
            if let tauri::RunEvent::Exit = event
                && let Err(error) =
                    tauri::Manager::state::<graph::workspace::Workspace>(application).close()
            {
                eprintln!("dageist: the workspace was not packed: {error:?}");
            }
        })
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if startup::is_worker_invocation(&arguments) {
        return startup::run_worker_mode();
    }
    let invocation = match cli::parse(arguments) {
        Ok(invocation) => invocation,
        Err(error) => {
            eprintln!("dageist: {error}\n{}", cli::USAGE);
            return ExitCode::from(2);
        }
    };
    // The context is built here and used by either job: the application runs on it, and the
    // bridge reads the application's identifier from it to find the application's cache, and
    // both find the application's data folder, where the sample workspace is kept, from it.
    let context = tauri::generate_context!();
    // The application opens on the sample workspace in its data folder, which the window and
    // the bridge share, as they share its cache. The bridge can be given another folder to serve.
    let Some(data) = folders::application_data(&context.config().identifier) else {
        eprintln!("dageist: the platform's folder for applications' data is not known");
        return ExitCode::FAILURE;
    };
    let Some(cache) = folders::application_cache(&context.config().identifier) else {
        eprintln!("dageist: the platform's folder for applications' caches is not known");
        return ExitCode::FAILURE;
    };
    // The host chooses the time zone policy once, here, for both jobs: the engine worker is
    // launched under it and held to it, and the editor's questions are answered under it.
    let policy = time_zone_policy();
    // It chooses the engine's resources in the same place and for the same reason: the worker is
    // launched with them, so the window and the bridge give it the same memory to stop at.
    let settings = startup::engine_settings();
    let launch = match startup::stock_launch(&cache, policy, &settings) {
        Ok(launch) => launch,
        Err(error) => {
            eprintln!("dageist: {error}");
            return ExitCode::FAILURE;
        }
    };
    // The shell serves even when the engine's first Welcome fails. The supervisor
    // verifies that Welcome before it lets any engine operation reach the child.
    let executable = launch.executable.clone();
    let worker = match startup::supervise_worker(launch) {
        Ok(worker) => worker,
        Err(error) => {
            eprintln!(
                "dageist: the engine worker at {} cannot be started: {error}",
                executable.display()
            );
            return ExitCode::FAILURE;
        }
    };
    let first_revision = document::first_revision(SystemTime::now());
    let opened = if let cli::Invocation::Bridge {
        from: Some(folder), ..
    } = &invocation
    {
        // The copy is one of the system's temporary files: it is for one run of the bridge.
        let copy = std::env::temp_dir().join(format!(
            "dageist-copy-{}-{first_revision}",
            std::process::id()
        ));
        eprintln!(
            "dageist: serving a copy of {} in {}",
            folder.display(),
            copy.display()
        );
        graph::workspace::Workspace::copied_with_worker(folder, &copy, first_revision, worker)
    } else {
        graph::workspace::Workspace::sample_with_worker(&data, first_revision, worker)
    };
    let workspace = match opened {
        Ok(workspace) => workspace,
        Err(error) => {
            eprintln!("dageist: the workspace cannot be opened: {error:?}");
            return ExitCode::FAILURE;
        }
    };
    match invocation {
        cli::Invocation::Application => match open_application(context, workspace) {
            0 => ExitCode::SUCCESS,
            code => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        },
        cli::Invocation::Bridge { port, .. } => {
            match bridge::run(port, &context.config().identifier, workspace) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("dageist: the bridge stopped: {error}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}
