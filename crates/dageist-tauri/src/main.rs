//! Tauri 2 desktop host for dageist.
//!
//! This adapter owns the window, the webview and the IPC commands that expose
//! the dageist core to the TypeScript view in `ui/`. Application behavior
//! belongs to the core; commands translate its values into serializable views.
//!
//! The one binary runs a job chosen on its command line: the application, or the
//! `bridge` subcommand that serves the same commands to a browser without a window.
//! Either job runs Polars, so `main` sets Polars up before it starts the job and holds
//! the engine's [`PolarsSession`] until the job ends, which flushes Polars' spill-file
//! cleaner as the Python Polars release does when its process exits.

#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

dageist_polars::declare_polars_allocator!();

mod block;
mod bridge;
mod catalogue;
mod cli;
#[cfg(test)]
mod corpus;
mod dialog;
mod document;
mod figures;
mod folders;
mod graph;
mod identity;
mod node;
mod offers;
mod report;
mod sample_table;
mod sample_workspace;
#[cfg(test)]
mod snapshot;
#[cfg(test)]
mod test_support;
mod windows;

use std::process::ExitCode;
use std::time::SystemTime;

use dageist_polars::PolarsSession;

/// Opens the application window and runs until it is closed, and returns the code the
/// application asked to exit with.
///
/// The application is run so that it returns, and does not call `std::process::exit` as
/// `Builder::run` does: the caller's [`PolarsSession`] is dropped only when this returns.
fn open_application(context: tauri::Context, workspace: graph::Workspace) -> i32 {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(sample_table::SampleGate::default())
        .manage(sample_table::OpenTable::default())
        .manage(workspace)
        .on_window_event(windows::close_with_main)
        .invoke_handler(tauri::generate_handler![
            identity::core_identity,
            catalogue::operation_catalogue,
            graph::graph,
            graph::edit_graph,
            graph::place_node,
            graph::open_workspace,
            dialog::choose_file,
            dialog::choose_folder,
            node::node_inputs,
            node::node_document,
            node::edit_document,
            node::rows_after_step,
            offers::offers_at,
            offers::candidate_fits,
            offers::read_typed,
            offers::option_offers,
            offers::step_starts,
            sample_table::open_sample_window,
            sample_table::open_sample_result,
            sample_table::table_block,
            windows::open_view_window,
        ])
        .build(context)
        .unwrap_or_else(|error| panic!("dageist failed to run: {error}"))
        .run_return(|application, event| {
            // The workspace on disk is packed whole as the application exits.
            if let tauri::RunEvent::Exit = event
                && let Err(error) = tauri::Manager::state::<graph::Workspace>(application).close()
            {
                eprintln!("dageist: the workspace was not packed: {error:?}");
            }
        })
}

fn main() -> ExitCode {
    let invocation = match cli::parse(std::env::args_os().skip(1)) {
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
    // Held until the job ends, whichever way `main` returns or a panic unwinds out of it.
    let _polars = PolarsSession::start();
    // The application opens on the sample workspace in its data folder, which the window and
    // the bridge share, as they share its cache.
    let Some(data) = folders::application_data(&context.config().identifier) else {
        eprintln!("dageist: the platform's folder for applications' data is not known");
        return ExitCode::FAILURE;
    };
    let workspace = match graph::Workspace::sample(
        &data,
        document::first_revision(SystemTime::now()),
        std::sync::Arc::new(dageist_polars::InProcessEngine::new()),
    ) {
        Ok(workspace) => workspace,
        Err(error) => {
            eprintln!("dageist: the sample workspace cannot be opened: {error:?}");
            return ExitCode::FAILURE;
        }
    };
    match invocation {
        cli::Invocation::Application => match open_application(context, workspace) {
            0 => ExitCode::SUCCESS,
            code => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        },
        cli::Invocation::Bridge { port } => {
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
