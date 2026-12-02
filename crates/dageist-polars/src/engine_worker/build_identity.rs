//! The worker's compiled build and inherited execution settings.

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;

use dageist_engine_contract::TimeZonePolicy;
use dageist_engine_contract::wire::{BuildIdentity, CompatibilityDigest};

#[path = "build_fingerprint.rs"]
mod build_fingerprint;

use build_fingerprint::Fingerprint;

const COMPILED: &[u8; 32] = include_bytes!(concat!(env!("OUT_DIR"), "/polars-build-fingerprint"));

/// The identity of this build under the policy the worker read at its start.
pub(super) fn identity(
    compatibility: CompatibilityDigest,
    policy: TimeZonePolicy,
) -> BuildIdentity {
    compose(
        COMPILED,
        compatibility,
        cfg!(debug_assertions),
        policy,
        env::vars_os(),
    )
}

fn compose(
    compiled: &[u8; 32],
    compatibility: CompatibilityDigest,
    debug_assertions: bool,
    policy: TimeZonePolicy,
    environment: impl IntoIterator<Item = (OsString, OsString)>,
) -> BuildIdentity {
    let mut fingerprint = Fingerprint::new(b"dageist.polars.worker.v1");
    fingerprint.field(b"compiled", compiled);
    fingerprint.field(b"compatibility", compatibility.as_bytes());
    fingerprint.field(b"debug-assertions", &[u8::from(debug_assertions)]);
    fingerprint.field(
        b"time-zone-policy",
        match policy {
            TimeZonePolicy::Validate => b"validate",
            TimeZonePolicy::Bypass => b"bypass",
        },
    );

    // macOS environment names are case-sensitive and values are native byte
    // strings. Keep the exact encoded bytes, including non-UTF-8 values. The
    // compiled digest already distinguishes the target platform's encoding.
    let settings: BTreeMap<_, _> = environment
        .into_iter()
        .filter(|(name, _)| identifies_execution(name.as_encoded_bytes()))
        .collect();
    for (name, value) in settings {
        fingerprint.field(name.as_encoded_bytes(), value.as_encoded_bytes());
    }
    BuildIdentity::from_bytes(fingerprint.finish())
}

fn identifies_execution(name: &[u8]) -> bool {
    // Keep pinned Polars controls conservatively. The standard launcher
    // strips the five diagnostic controls and owns the private directories.
    name.starts_with(b"POLARS_")
        && !matches!(
            name,
            b"POLARS_VERBOSE"
                | b"POLARS_VERBOSE_SENSITIVE"
                | b"POLARS_LOG_CONCURRENCY"
                | b"POLARS_LOG_METRICS"
                | b"POLARS_OOC_LOG_METRICS"
                | b"POLARS_TEMP_DIR"
                | b"POLARS_OOC_SPILL_DIR"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(entries: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        entries
            .iter()
            .map(|&(name, value)| (OsString::from(name), OsString::from(value)))
            .collect()
    }

    fn sample(entries: &[(&str, &str)]) -> BuildIdentity {
        compose(
            &[17; 32],
            CompatibilityDigest::from_bytes([51; 32]),
            true,
            TimeZonePolicy::Validate,
            settings(entries),
        )
    }

    #[test]
    fn environment_order_and_private_directories_do_not_select_answers() {
        let a = [
            ("POLARS_STRICT_MODE", "1"),
            ("POLARS_UNKNOWN_EXTENSION_TYPE_BEHAVIOR", "load_as_storage"),
        ];
        let b = [
            ("POLARS_UNKNOWN_EXTENSION_TYPE_BEHAVIOR", "load_as_storage"),
            ("POLARS_OOC_SPILL_DIR", "/private/cache/spill"),
            ("POLARS_LOG_METRICS", "1"),
            ("POLARS_VERBOSE", "1"),
            ("POLARS_VERBOSE_SENSITIVE", "1"),
            ("POLARS_LOG_CONCURRENCY", "1"),
            ("POLARS_OOC_LOG_METRICS", "1"),
            ("POLARS_TEMP_DIR", "/private/another/cache"),
            ("POLARS_STRICT_MODE", "1"),
            ("PATH", "/some/launcher/path"),
        ];
        assert_eq!(sample(&a), sample(&b));
    }

    #[test]
    fn native_controls_are_captured_with_exact_boundaries() {
        for key in [
            "POLARS_STRICT_MODE",
            "POLARS_MAX_THREADS",
            "POLARS_UNKNOWN_EXTENSION_TYPE_BEHAVIOR",
            "POLARS_IGNORE_TIMEZONE_PARSE_ERROR",
        ] {
            assert_ne!(sample(&[]), sample(&[(key, "")]));
            assert_ne!(sample(&[(key, "")]), sample(&[(key, "1")]));
        }
        assert_ne!(
            sample(&[("POLARS_MODE", "_strict")]),
            sample(&[("POLARS_MODE_", "strict")]),
        );
    }

    #[cfg(unix)]
    #[test]
    fn semantic_non_utf8_values_survive_without_lossy_conversion() {
        use std::os::unix::ffi::OsStringExt;

        let use_byte = |byte| {
            compose(
                &[17; 32],
                CompatibilityDigest::from_bytes([51; 32]),
                true,
                TimeZonePolicy::Validate,
                [(
                    OsString::from("POLARS_STRICT_MODE"),
                    OsString::from_vec(vec![byte]),
                )],
            )
        };
        assert_ne!(use_byte(0xfe), use_byte(0xff));
    }

    #[test]
    fn compiled_compatibility_assertion_and_policy_inputs_change_independently() {
        let baseline = sample(&[]);
        let make = |compiled, digest, assertions, policy| {
            compose(
                &[compiled; 32],
                CompatibilityDigest::from_bytes([digest; 32]),
                assertions,
                policy,
                [],
            )
        };
        assert_eq!(baseline, make(17, 51, true, TimeZonePolicy::Validate));
        for changed in [
            make(18, 51, true, TimeZonePolicy::Validate),
            make(17, 52, true, TimeZonePolicy::Validate),
            make(17, 51, false, TimeZonePolicy::Validate),
            make(17, 51, true, TimeZonePolicy::Bypass),
        ] {
            assert_ne!(baseline, changed);
        }
    }
}
