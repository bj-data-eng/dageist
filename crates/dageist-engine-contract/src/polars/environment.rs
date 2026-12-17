//! The environment variables of a Polars engine worker, and the launch environment they make.

use std::path::Path;

use crate::{EngineSettings, EnvironmentChange, MemoryAmount, TimeZonePolicy};

/// The variables that make Polars write its own diagnostics.
///
/// A worker refuses to start while any is set, so that no worker is built on a setting its
/// answers could depend on, a worker's build identity leaves them out, and the launch removes them
/// from what the worker inherits. This is the one list of them.
pub const DIAGNOSTIC_VARIABLES: [&str; 5] = [
    "POLARS_VERBOSE",
    "POLARS_VERBOSE_SENSITIVE",
    "POLARS_LOG_CONCURRENCY",
    "POLARS_LOG_METRICS",
    "POLARS_OOC_LOG_METRICS",
];

/// The variable that names Polars' temporary directory.
pub const TEMP_DIR_VARIABLE: &str = "POLARS_TEMP_DIR";

/// The variable that names the directory Polars' out-of-core engine spills to.
pub const SPILL_DIR_VARIABLE: &str = "POLARS_OOC_SPILL_DIR";

/// The variable that turns Polars' time zone validation off, when it is set to `1`.
pub const TIME_ZONE_BYPASS_VARIABLE: &str = "POLARS_IGNORE_TIMEZONE_PARSE_ERROR";

/// The variable that makes Polars reckon the memory of the machine as a number of megabytes in
/// place of the memory the machine has, which a share of the machine's memory is then a share of.
pub const TOTAL_MEMORY_OVERRIDE_VARIABLE: &str = "POLARS_OVERRIDE_TOTAL_MEMORY_MB";

/// The variable that sets how many threads Polars runs its work on.
pub const THREADS_VARIABLE: &str = "POLARS_MAX_THREADS";

/// The variable that sets, in megabytes of a million bytes, the memory past which Polars' allocator
/// ends the process. The memory it counts is what the process has allocated.
pub const MEMORY_STOP_MEGABYTES_VARIABLE: &str = "POLARS_OOMKILL_THRESHOLD_MB";

/// The variable that sets the same memory as a share of the machine's, between 0 and 1. Where both
/// it and [`MEMORY_STOP_MEGABYTES_VARIABLE`] are set the stricter holds.
pub const MEMORY_STOP_SHARE_VARIABLE: &str = "POLARS_OOMKILL_THRESHOLD_FRACTION";

/// The variable that sets, in megabytes of a million bytes, the memory the streaming engine spills
/// to disk to stay within.
pub const SPILL_BUDGET_MEGABYTES_VARIABLE: &str = "POLARS_OOC_MEMORY_BUDGET_MB";

/// The variable that sets the same memory as a share of the machine's, between 0 and 1. Where both
/// it and [`SPILL_BUDGET_MEGABYTES_VARIABLE`] are set the stricter holds.
pub const SPILL_BUDGET_SHARE_VARIABLE: &str = "POLARS_OOC_MEMORY_BUDGET_FRACTION";

/// The line Polars' allocator writes to the diagnostics of a process it ends for passing its
/// memory threshold, up to the words that name the variables the threshold is set by.
const MEMORY_STOP_LINE: &[u8] = b"polars: memory usage exceeded POLARS_OOMKILL_THRESHOLD";

/// Whether `diagnostics`, what a Polars worker wrote to its diagnostics before it ended, say that
/// it ended because it passed the memory threshold it was launched with.
///
/// The allocator writes its line whole, from its first word, and ends the process. The line must
/// start a line of the diagnostics: the same words quoted inside another message, such as a
/// panic's, do not say that the worker ended for memory.
#[must_use]
pub fn ended_for_memory(diagnostics: &[u8]) -> bool {
    diagnostics
        .windows(MEMORY_STOP_LINE.len())
        .enumerate()
        .any(|(start, window)| {
            window == MEMORY_STOP_LINE && (start == 0 || diagnostics[start - 1] == b'\n')
        })
}

/// The environment a host launches a Polars worker in: the private directory it may spill to,
/// no diagnostics, the time zone policy the host holds the worker to and the resources it gives
/// the worker.
///
/// The worker checks its policy against the host's when it is welcomed, so a launch whose
/// environment disagrees with the policy it names is refused rather than served.
///
/// Every variable the settings can set is set or removed, so a setting that is not chosen is
/// Polars' default and not what the host inherited. Polars reads a value it cannot parse as its
/// default, so the settings, which are valid by construction, are written the way it reads them.
/// The override of the machine's memory is removed too: a share is a share of the memory the
/// machine has, and not of a number the host's own environment names.
#[must_use]
pub fn worker_environment(
    spill_root: &Path,
    policy: TimeZonePolicy,
    settings: &EngineSettings,
) -> Vec<EnvironmentChange> {
    let mut changes = vec![
        EnvironmentChange::set(TEMP_DIR_VARIABLE, spill_root.as_os_str()),
        EnvironmentChange::set(SPILL_DIR_VARIABLE, spill_root.as_os_str()),
    ];
    changes.extend(DIAGNOSTIC_VARIABLES.map(EnvironmentChange::remove));
    changes.push(match policy {
        TimeZonePolicy::Validate => EnvironmentChange::remove(TIME_ZONE_BYPASS_VARIABLE),
        TimeZonePolicy::Bypass => EnvironmentChange::set(TIME_ZONE_BYPASS_VARIABLE, "1"),
    });
    changes.push(EnvironmentChange::remove(TOTAL_MEMORY_OVERRIDE_VARIABLE));
    changes.push(match settings.threads() {
        Some(threads) => EnvironmentChange::set(THREADS_VARIABLE, threads.get().to_string()),
        None => EnvironmentChange::remove(THREADS_VARIABLE),
    });
    changes.extend(amount_changes(
        settings.memory_stop(),
        MEMORY_STOP_MEGABYTES_VARIABLE,
        MEMORY_STOP_SHARE_VARIABLE,
    ));
    changes.extend(amount_changes(
        settings.spill_budget(),
        SPILL_BUDGET_MEGABYTES_VARIABLE,
        SPILL_BUDGET_SHARE_VARIABLE,
    ));
    changes
}

/// The changes that give `amount` through whichever of the two variables spells it, and hide the
/// other from the worker.
fn amount_changes(
    amount: Option<MemoryAmount>,
    megabytes: &'static str,
    share: &'static str,
) -> [EnvironmentChange; 2] {
    match amount {
        None => [
            EnvironmentChange::remove(megabytes),
            EnvironmentChange::remove(share),
        ],
        Some(MemoryAmount::Fixed(fixed)) => [
            EnvironmentChange::set(megabytes, fixed.get().to_string()),
            EnvironmentChange::remove(share),
        ],
        Some(MemoryAmount::Share(percent)) => [
            EnvironmentChange::remove(megabytes),
            EnvironmentChange::set(share, share_of(percent.get())),
        ],
    }
}

/// `percent` percent as the fraction Polars reads: the shortest decimal that is the same number,
/// so 75 is `0.75`, 5 is `0.05` and 100 is `1`.
fn share_of(percent: u8) -> String {
    (f64::from(percent) / 100.0).to_string()
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::Path;

    use super::*;
    use crate::{MachinePercent, Megabytes, ThreadCount};

    fn set(name: &str, value: &str) -> EnvironmentChange {
        EnvironmentChange::Set {
            name: OsString::from(name),
            value: OsString::from(value),
        }
    }

    fn remove(name: &str) -> EnvironmentChange {
        EnvironmentChange::Remove {
            name: OsString::from(name),
        }
    }

    /// What every launch does whatever the settings: the spill directories and no diagnostics.
    fn before_the_policy() -> Vec<EnvironmentChange> {
        vec![
            set("POLARS_TEMP_DIR", "/private/spill"),
            set("POLARS_OOC_SPILL_DIR", "/private/spill"),
            remove("POLARS_VERBOSE"),
            remove("POLARS_VERBOSE_SENSITIVE"),
            remove("POLARS_LOG_CONCURRENCY"),
            remove("POLARS_LOG_METRICS"),
            remove("POLARS_OOC_LOG_METRICS"),
        ]
    }

    /// The changes of settings that choose nothing: each variable is hidden from the worker.
    fn default_settings_changes() -> Vec<EnvironmentChange> {
        vec![
            remove("POLARS_OVERRIDE_TOTAL_MEMORY_MB"),
            remove("POLARS_MAX_THREADS"),
            remove("POLARS_OOMKILL_THRESHOLD_MB"),
            remove("POLARS_OOMKILL_THRESHOLD_FRACTION"),
            remove("POLARS_OOC_MEMORY_BUDGET_MB"),
            remove("POLARS_OOC_MEMORY_BUDGET_FRACTION"),
        ]
    }

    fn launch(policy: TimeZonePolicy, settings: &EngineSettings) -> Vec<EnvironmentChange> {
        worker_environment(Path::new("/private/spill"), policy, settings)
    }

    #[test]
    fn validation_launches_with_the_spill_directories_and_no_diagnostics_or_bypass() {
        let mut expected = before_the_policy();
        expected.push(remove("POLARS_IGNORE_TIMEZONE_PARSE_ERROR"));
        expected.extend(default_settings_changes());
        assert_eq!(
            launch(TimeZonePolicy::Validate, &EngineSettings::default()),
            expected
        );
    }

    #[test]
    fn the_bypass_policy_launches_with_the_bypass_set_to_one() {
        let mut expected = before_the_policy();
        expected.push(set("POLARS_IGNORE_TIMEZONE_PARSE_ERROR", "1"));
        expected.extend(default_settings_changes());
        assert_eq!(
            launch(TimeZonePolicy::Bypass, &EngineSettings::default()),
            expected
        );
    }

    #[test]
    fn fixed_amounts_are_given_in_megabytes_and_shares_as_the_fraction_polars_reads() {
        let settings = EngineSettings::new()
            .with_threads(ThreadCount::new(6).unwrap())
            .with_memory_stop(Megabytes::new(2_500).unwrap())
            .with_spill_budget(MachinePercent::new(40).unwrap());
        let mut expected = before_the_policy();
        expected.push(remove("POLARS_IGNORE_TIMEZONE_PARSE_ERROR"));
        expected.extend([
            remove("POLARS_OVERRIDE_TOTAL_MEMORY_MB"),
            set("POLARS_MAX_THREADS", "6"),
            set("POLARS_OOMKILL_THRESHOLD_MB", "2500"),
            remove("POLARS_OOMKILL_THRESHOLD_FRACTION"),
            remove("POLARS_OOC_MEMORY_BUDGET_MB"),
            set("POLARS_OOC_MEMORY_BUDGET_FRACTION", "0.4"),
        ]);
        assert_eq!(launch(TimeZonePolicy::Validate, &settings), expected);
    }

    #[test]
    fn a_worker_that_wrote_polars_memory_message_ended_for_memory() {
        let message = b"polars: memory usage exceeded POLARS_OOMKILL_THRESHOLD_MB or \
            POLARS_OOMKILL_THRESHOLD_FRACTION, aborting\n";
        assert!(ended_for_memory(message));
        let mut after_others = b"dageist-polars-engine: a diagnostic\n".to_vec();
        after_others.extend_from_slice(message);
        assert!(ended_for_memory(&after_others));
        assert!(!ended_for_memory(b""));
        assert!(!ended_for_memory(
            b"dageist-polars-engine: panic: out of range\n"
        ));
        assert!(!ended_for_memory(b"memory usage exceeded"));
        assert!(!ended_for_memory(
            b"panic: polars: memory usage exceeded POLARS_OOMKILL_THRESHOLD_MB\n"
        ));
        assert!(!ended_for_memory(
            b"a diagnostic that quotes \"polars: memory usage exceeded POLARS_OOMKILL_THRESHOLD\"\n"
        ));
    }

    #[test]
    fn a_share_is_written_as_the_decimal_polars_reads_as_that_share() {
        for (percent, written) in [
            (1, "0.01"),
            (5, "0.05"),
            (10, "0.1"),
            (33, "0.33"),
            (75, "0.75"),
            (99, "0.99"),
            (100, "1"),
        ] {
            assert_eq!(share_of(percent), written);
        }
        for percent in 1..=100_u8 {
            let read: f64 = share_of(percent).parse().expect("a number Polars reads");
            assert!(
                (read - f64::from(percent) / 100.0).abs() < 1e-12,
                "{percent} percent read as {read}"
            );
        }
    }

    #[test]
    fn a_stop_and_a_spill_budget_each_hide_the_spelling_they_do_not_use() {
        let settings = EngineSettings::new()
            .with_memory_stop(MachinePercent::new(75).unwrap())
            .with_spill_budget(Megabytes::new(800).unwrap());
        let changes = launch(TimeZonePolicy::Validate, &settings);
        let tail = &changes[changes.len() - 5..];
        assert_eq!(
            tail,
            [
                remove("POLARS_MAX_THREADS"),
                remove("POLARS_OOMKILL_THRESHOLD_MB"),
                set("POLARS_OOMKILL_THRESHOLD_FRACTION", "0.75"),
                set("POLARS_OOC_MEMORY_BUDGET_MB", "800"),
                remove("POLARS_OOC_MEMORY_BUDGET_FRACTION"),
            ]
        );
    }
}
