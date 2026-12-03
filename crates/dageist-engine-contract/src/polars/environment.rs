//! The environment variables of a Polars engine worker, and the launch environment they make.

use std::path::Path;

use crate::{EnvironmentChange, TimeZonePolicy};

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
/// no diagnostics, and the time zone policy the host holds the worker to.
///
/// The worker checks its policy against the host's when it is welcomed, so a launch whose
/// environment disagrees with the policy it names is refused rather than served.
#[must_use]
pub fn worker_environment(spill_root: &Path, policy: TimeZonePolicy) -> Vec<EnvironmentChange> {
    let mut changes = vec![
        EnvironmentChange::set(TEMP_DIR_VARIABLE, spill_root.as_os_str()),
        EnvironmentChange::set(SPILL_DIR_VARIABLE, spill_root.as_os_str()),
    ];
    changes.extend(DIAGNOSTIC_VARIABLES.map(EnvironmentChange::remove));
    changes.push(match policy {
        TimeZonePolicy::Validate => EnvironmentChange::remove(TIME_ZONE_BYPASS_VARIABLE),
        TimeZonePolicy::Bypass => EnvironmentChange::set(TIME_ZONE_BYPASS_VARIABLE, "1"),
    });
    changes
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::Path;

    use super::*;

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

    #[test]
    fn validation_launches_with_the_spill_directories_and_no_diagnostics_or_bypass() {
        assert_eq!(
            worker_environment(Path::new("/private/spill"), TimeZonePolicy::Validate),
            [
                set("POLARS_TEMP_DIR", "/private/spill"),
                set("POLARS_OOC_SPILL_DIR", "/private/spill"),
                remove("POLARS_VERBOSE"),
                remove("POLARS_VERBOSE_SENSITIVE"),
                remove("POLARS_LOG_CONCURRENCY"),
                remove("POLARS_LOG_METRICS"),
                remove("POLARS_OOC_LOG_METRICS"),
                remove("POLARS_IGNORE_TIMEZONE_PARSE_ERROR"),
            ]
        );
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
    fn the_bypass_policy_launches_with_the_bypass_set_to_one() {
        assert_eq!(
            worker_environment(Path::new("/private/spill"), TimeZonePolicy::Bypass),
            [
                set("POLARS_TEMP_DIR", "/private/spill"),
                set("POLARS_OOC_SPILL_DIR", "/private/spill"),
                remove("POLARS_VERBOSE"),
                remove("POLARS_VERBOSE_SENSITIVE"),
                remove("POLARS_LOG_CONCURRENCY"),
                remove("POLARS_LOG_METRICS"),
                remove("POLARS_OOC_LOG_METRICS"),
                set("POLARS_IGNORE_TIMEZONE_PARSE_ERROR", "1"),
            ]
        );
    }
}
