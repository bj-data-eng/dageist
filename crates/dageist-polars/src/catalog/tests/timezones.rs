//! What the catalogue says of the parameters that hold a time zone, and what Polars says of the
//! string written into one.

use crate::catalog::check_time_zone;

#[test]
fn a_time_zone_is_a_name_of_the_database_or_an_offset_and_is_refused_in_the_words_polars_gives() {
    for (time_zone, zone) in [
        ("UTC", "UTC"),
        ("Europe/Berlin", "Europe/Berlin"),
        ("America/New_York", "America/New_York"),
        ("Etc/GMT+5", "Etc/GMT+5"),
        // Polars reads a fixed offset as the zone of the database that has it.
        ("+01:00", "Etc/GMT-1"),
    ] {
        let read = check_time_zone(time_zone)
            .expect(time_zone)
            .expect("a zone");
        assert_eq!(read.to_string(), zone, "{time_zone}");
    }
    // The empty string is no zone, which Polars parses so.
    assert_eq!(check_time_zone(""), Ok(None));
    // What Polars says up to its first blank line, and not the hint and the advice that follow.
    for time_zone in ["Not/AZone", "europe/berlin", "Z", "America/New_York "] {
        let error = check_time_zone(time_zone).expect_err(time_zone);
        assert_eq!(
            error.reason(),
            format!(
                "unable to parse time zone: '{time_zone}'. Please check the Time Zone Database for a list of available time zones."
            ),
            "{time_zone}"
        );
        assert_eq!(error.to_string(), error.reason(), "{time_zone}");
    }
}

#[test]
fn every_pinned_database_spelling_is_preserved() {
    use dageist_engine_contract::{TimeZonePolicy, resolve_time_zone};
    use polars::prelude::TimeZone;

    for zone in chrono_tz::TZ_VARIANTS {
        let name = zone.name();
        let native = TimeZone::opt_try_new(Some(name))
            .expect(name)
            .expect("a database zone");
        let resolved = resolve_time_zone(name, TimeZonePolicy::Validate)
            .expect(name)
            .expect("a database zone");
        assert_eq!(resolved.as_str(), native.to_string());
        assert_eq!(resolved.as_str(), name);
        assert!(!resolved.is_unchecked(), "{name}");
    }
}

#[test]
fn timezone_error_equality_uses_the_catalogue_reason() {
    use dageist_engine_contract::{TimeZonePolicy, resolve_time_zone};

    let first =
        resolve_time_zone("unknown\n\nfirst", TimeZonePolicy::Validate).expect_err("unknown zone");
    let second =
        resolve_time_zone("unknown\n\nsecond", TimeZonePolicy::Validate).expect_err("unknown zone");
    assert_eq!(first, second);
    assert_ne!(first.diagnostic(), second.diagnostic());
}
