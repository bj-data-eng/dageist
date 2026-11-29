//! The pinned Polars timezone parser is the oracle for spelling, refusals and bypass.

use dageist_engine_contract::{TimeZonePolicy, resolve_time_zone, time_zone_policy};
use dageist_fuzz::grid::{Choices, Grid, Judged, Kind, Outcome};
use polars::prelude::{PlSmallStr, TimeZone};

#[path = "../../../tests/support/mod.rs"]
mod support;

const BYPASS: &str = "POLARS_IGNORE_TIMEZONE_PARSE_ERROR";

#[derive(Debug, PartialEq, Eq)]
enum Answer {
    NoZone,
    Name { written: String, unchecked: bool },
    Refused { reason: String, diagnostic: String },
}

fn polars_answer(text: &str) -> Answer {
    match TimeZone::opt_try_new(Some(PlSmallStr::from(text))) {
        Ok(None) => Answer::NoZone,
        Ok(Some(zone)) => {
            let written = zone.to_string();
            // Polars keeps the original spelling on bypass. Validate the
            // result to distinguish it from a database name. The selector
            // takes its own path before the database lookup.
            let unchecked = written != "*" && TimeZone::validate_time_zone(&written).is_err();
            Answer::Name { written, unchecked }
        }
        Err(error) => {
            let diagnostic = error.to_string();
            let reason = diagnostic
                .split_once("\n\n")
                .map_or(diagnostic.as_str(), |(first, _)| first)
                .to_owned();
            Answer::Refused { reason, diagnostic }
        }
    }
}

fn resolved_answer(text: &str, policy: TimeZonePolicy) -> Answer {
    match resolve_time_zone(text, policy) {
        Ok(None) => Answer::NoZone,
        Ok(Some(zone)) => Answer::Name {
            written: zone.as_str().to_owned(),
            unchecked: zone.is_unchecked(),
        },
        Err(error) => Answer::Refused {
            reason: error.reason().to_owned(),
            diagnostic: error.diagnostic().to_owned(),
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum VerdictKind {
    Allows,
    Refuses,
    Differs,
}

impl Kind for VerdictKind {
    const ALL: &'static [Self] = &[Self::Allows, Self::Refuses, Self::Differs];

    fn words(self) -> &'static str {
        match self {
            Self::Allows => "both allow",
            Self::Refuses => "both refuse",
            Self::Differs => "answers differ",
        }
    }

    fn is_agreed(self) -> bool {
        self != Self::Differs
    }

    fn is_judged(self) -> bool {
        true
    }
}

#[derive(Clone)]
struct Verdict {
    kind: VerdictKind,
    difference: String,
}

impl Outcome for Verdict {
    type Kind = VerdictKind;

    fn kind(&self) -> Self::Kind {
        self.kind
    }

    fn said(&self) -> String {
        self.difference.clone()
    }
}

fn judge(text: &str, policy: TimeZonePolicy) -> Judged<Verdict> {
    let polars = polars_answer(text);
    let resolved = resolved_answer(text, policy);
    let verdict = if polars == resolved {
        Verdict {
            kind: match polars {
                Answer::Refused { .. } => VerdictKind::Refuses,
                Answer::NoZone | Answer::Name { .. } => VerdictKind::Allows,
            },
            difference: String::new(),
        }
    } else {
        Verdict {
            kind: VerdictKind::Differs,
            difference: format!("{text:?}: Polars {polars:?}, resolver {resolved:?}"),
        }
    };
    Judged::new(verdict)
}

fn names_grid(grid: &'static str, policy: TimeZonePolicy) {
    let names = [
        "",
        "*",
        "UTC",
        "utc",
        "Utc",
        "GMT",
        "GMT0",
        "Z",
        "CET",
        "Europe/Berlin",
        "europe/berlin",
        "Europe/Belin",
        "America/New_York",
        "America/New_York ",
        "America\nNew_York",
        "US/Eastern",
        "Asia/Calcutta",
        "Asia/Kolkata",
        "Etc/GMT+0",
        "Etc/GMT-0",
        "Etc/GMT+5",
        "Etc/GMT-14",
        "Etc/GMT+14",
        "Etc/GMT+",
        "Not/AZone",
        "foo",
        " UTC",
        " \t",
        "\n\n",
        "'UTC'",
        "東京",
        "Éurope/Berlin",
        "Europe/Be\u{301}rlin",
        "UTC\0",
        "+01:00\n",
        "\t+01:00",
        "+01: 00",
        "+01",
    ];
    Grid::<&str>::new(grid)
        .axis(
            Choices::of("text", names.map(|text| (format!("{text:?}"), text))),
            |point, text| *point = *text,
        )
        .judge(|text| judge(text, policy))
        .assert_agree(&[], names.len());
}

#[derive(Default)]
struct FixedOffset {
    sign: &'static str,
    hour: &'static str,
    separator: &'static str,
    minute: &'static str,
}

fn offset_grid(grid: &'static str, policy: TimeZonePolicy) {
    let signs = ["", "+", "-", "−", "++"];
    let hours = [
        "00", "01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12", "13", "14",
        "15", "99", "4", "000", "١٤",
    ];
    let separators = ["", ":", "::"];
    let minutes = ["00", "01", "30"];
    Grid::<FixedOffset>::new(grid)
        .axis(
            Choices::of("sign", signs.map(|part| (format!("{part:?}"), part))),
            |point, value| {
                point.sign = value;
            },
        )
        .axis(
            Choices::of("hour", hours.map(|part| (part, part))),
            |point, value| {
                point.hour = value;
            },
        )
        .axis(
            Choices::of(
                "separator",
                separators.map(|part| (format!("{part:?}"), part)),
            ),
            |point, value| point.separator = value,
        )
        .axis(
            Choices::of("minute", minutes.map(|part| (part, part))),
            |point, value| {
                point.minute = value;
            },
        )
        .judge(|point| {
            let text = format!(
                "{}{}{}{}",
                point.sign, point.hour, point.separator, point.minute
            );
            judge(&text, policy)
        })
        .assert_agree(
            &[],
            signs.len() * hours.len() * separators.len() * minutes.len(),
        );
}

#[test]
fn timezone_default_validation_matches_polars() {
    support::in_fresh_process(
        "timezone::timezone_default_validation_matches_polars",
        Vec::new,
        || {
            assert_eq!(time_zone_policy(), TimeZonePolicy::Validate);
            names_grid("timezone-names-validated", TimeZonePolicy::Validate);
            offset_grid("timezone-offsets-validated", TimeZonePolicy::Validate);
            let unchecked = resolve_time_zone("Not/AZone", TimeZonePolicy::Bypass)
                .expect("explicit bypass accepts the name")
                .expect("a zone");
            assert!(unchecked.is_unchecked());
        },
    );
}

#[test]
fn timezone_bypass_matches_polars() {
    support::in_fresh_process(
        "timezone::timezone_bypass_matches_polars",
        || vec![(BYPASS, "1".to_owned())],
        || {
            assert_eq!(time_zone_policy(), TimeZonePolicy::Bypass);
            names_grid("timezone-names-bypass", TimeZonePolicy::Bypass);
            offset_grid("timezone-offsets-bypass", TimeZonePolicy::Bypass);
            assert!(resolve_time_zone("Not/AZone", TimeZonePolicy::Validate).is_err());
        },
    );
}

#[test]
fn timezone_bypass_environment_requires_the_exact_enable_value() {
    support::in_fresh_process(
        "timezone::timezone_bypass_environment_requires_the_exact_enable_value",
        || vec![(BYPASS, "true".to_owned())],
        || {
            assert_eq!(time_zone_policy(), TimeZonePolicy::Validate);
            assert_eq!(
                polars_answer("Not/AZone"),
                resolved_answer("Not/AZone", TimeZonePolicy::Validate)
            );
        },
    );
}
