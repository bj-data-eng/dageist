//! The settings a host chooses for its engine worker reach the Polars the worker runs: its threads,
//! the memory it stops at and the memory it spills within.
//!
//! Polars reads its settings from the environment when it first runs, and keeps them for the
//! process, so each test starts a process of its own with the environment a launch makes and asks
//! Polars' own configuration what it read. The expected values are written from the settings and
//! Polars' own units: its pool is the size it was told, and its memory settings are in megabytes of
//! a million bytes or a share of the memory it reckons the machine has.

dageist_polars::declare_polars_allocator!();

use std::ffi::OsString;
use std::path::Path;

use dageist_engine_contract::polars::worker_environment;
use dageist_engine_contract::{
    EngineSettings, EnvironmentChange, MachinePercent, Megabytes, ThreadCount, TimeZonePolicy,
};
use dageist_polars::PolarsSession;
use dageist_test_support::process::in_fresh_process;

/// The environment a process has after a launch makes `changes` to the one it inherited, as the
/// pairs the process is started with.
fn launched(
    inherited: &[(&str, &str)],
    changes: &[EnvironmentChange],
) -> Vec<(&'static str, String)> {
    let mut environment: Vec<(String, String)> = inherited
        .iter()
        .map(|&(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    for change in changes {
        match change {
            EnvironmentChange::Set { name, value } => {
                let name = name.to_string_lossy().into_owned();
                environment.retain(|(held, _)| *held != name);
                environment.push((name, value.to_string_lossy().into_owned()));
            }
            EnvironmentChange::Remove { name } => {
                let name = OsString::from(name);
                environment.retain(|(held, _)| OsString::from(held) != name);
            }
        }
    }
    environment
        .into_iter()
        .map(|(name, value)| (&*Box::leak(name.into_boxed_str()), value))
        .collect()
}

fn launch_environment(
    inherited: &[(&str, &str)],
    settings: &EngineSettings,
) -> Vec<(&'static str, String)> {
    let changes = worker_environment(
        Path::new("/private/spill"),
        TimeZonePolicy::Validate,
        settings,
    );
    launched(inherited, &changes)
}

/// The threads Polars runs on, the memory it stops at and the memory it spills within, in bytes,
/// as Polars' own configuration reports them once Polars is set up.
fn what_polars_read() -> (usize, u64, u64) {
    let _session = PolarsSession::start();
    (
        polars_core::runtime::THREAD_POOL.current_num_threads(),
        polars_config::get_oomkill_threshold_bytes(),
        polars_config::config().ooc_memory_budget_bytes(),
    )
}

/// `share` of the memory Polars reckons the machine has, as it works it out.
fn of_the_machine(share: f64) -> u64 {
    (polars_config::total_memory() as f64 * share) as u64
}

#[test]
fn fixed_amounts_and_a_thread_count_reach_polars_as_chosen() {
    in_fresh_process(
        "fixed_amounts_and_a_thread_count_reach_polars_as_chosen",
        || {
            let settings = EngineSettings::new()
                .with_threads(ThreadCount::new(3).unwrap())
                .with_memory_stop(Megabytes::new(1_234).unwrap())
                .with_spill_budget(Megabytes::new(456).unwrap());
            launch_environment(&[], &settings)
        },
        || {
            let (threads, stop, budget) = what_polars_read();
            assert_eq!(threads, 3);
            assert_eq!(stop, 1_234_000_000);
            // The budget is the stricter of the megabytes and Polars' default share of the machine.
            assert_eq!(budget, 456_000_000.min(of_the_machine(0.8)));
        },
    );
}

#[test]
fn shares_of_the_machine_reach_polars_as_that_share_of_the_memory_it_reckons() {
    in_fresh_process(
        "shares_of_the_machine_reach_polars_as_that_share_of_the_memory_it_reckons",
        || {
            let settings = EngineSettings::new()
                .with_memory_stop(MachinePercent::new(75).unwrap())
                .with_spill_budget(MachinePercent::new(40).unwrap());
            launch_environment(&[], &settings)
        },
        || {
            let (_, stop, budget) = what_polars_read();
            assert_eq!(stop, of_the_machine(0.75));
            assert_eq!(budget, of_the_machine(0.4));
        },
    );
}

#[test]
fn settings_not_chosen_are_polars_defaults_whatever_the_host_inherited() {
    in_fresh_process(
        "settings_not_chosen_are_polars_defaults_whatever_the_host_inherited",
        || {
            launch_environment(
                &[
                    ("POLARS_MAX_THREADS", "7"),
                    ("POLARS_OOMKILL_THRESHOLD_MB", "9"),
                    ("POLARS_OOMKILL_THRESHOLD_FRACTION", "0.01"),
                    ("POLARS_OOC_MEMORY_BUDGET_MB", "9"),
                    ("POLARS_OOC_MEMORY_BUDGET_FRACTION", "0.01"),
                ],
                &EngineSettings::default(),
            )
        },
        || {
            let (threads, stop, budget) = what_polars_read();
            let cores = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
            assert_eq!(threads, cores);
            // Polars does not stop a process that has not been told to.
            assert_eq!(stop, u64::MAX);
            assert_eq!(budget, of_the_machine(0.8));
        },
    );
}

#[test]
fn an_override_of_the_machines_memory_the_host_inherited_does_not_reach_polars() {
    /// Far under the memory of any machine that runs the application, so that a worker that read
    /// it would reckon the machine as that.
    const OVERRIDE_MB: u64 = 100;
    in_fresh_process(
        "an_override_of_the_machines_memory_the_host_inherited_does_not_reach_polars",
        || {
            let settings = EngineSettings::new()
                .with_memory_stop(MachinePercent::new(75).unwrap())
                .with_spill_budget(MachinePercent::new(40).unwrap());
            launch_environment(&[("POLARS_OVERRIDE_TOTAL_MEMORY_MB", "100")], &settings)
        },
        || {
            let (_, stop, budget) = what_polars_read();
            let machine = polars_config::total_memory();
            assert_ne!(
                machine,
                OVERRIDE_MB * 1_000_000,
                "the override reached Polars"
            );
            assert_eq!(stop, of_the_machine(0.75));
            assert_eq!(budget, of_the_machine(0.4));
        },
    );
}
