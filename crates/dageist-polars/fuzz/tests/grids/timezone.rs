//! The grids of this file ask about the strings that name a time zone. The time-zone parser of the
//! pinned Polars release is the oracle for their spelling, for refusals and for the bypass
//! `POLARS_IGNORE_TIMEZONE_PARSE_ERROR`.

use dageist_engine_contract::polars::LocalPolarsQuestions;
use dageist_engine_contract::{TimeZonePolicy, resolve_time_zone, time_zone_policy};
use dageist_fuzz::grid::{Grid, Judged, Kind, Outcome, Scale};
use dageist_polars::InProcessEngine;
use dageist_polars_fuzz::parity;
use dageist_polars_fuzz::timezones::{self, Spelling};
use polars::prelude::{PlSmallStr, TimeZone};

use super::support;

const BYPASS: &str = "POLARS_IGNORE_TIMEZONE_PARSE_ERROR";

#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Naive,
    Name { written: String, unchecked: bool },
    Refused { reason: String, diagnostic: String },
}

fn polars_answer(text: &str) -> Answer {
    match TimeZone::opt_try_new(Some(PlSmallStr::from(text))) {
        Ok(None) => Answer::Naive,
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
        Ok(None) => Answer::Naive,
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
                Answer::Naive | Answer::Name { .. } => VerdictKind::Allows,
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

/// A cell is a choice of each axis, and two cells can write one string: a spelling that changes
/// nothing, such as lowercase on a lowercase string, or one that two names reach. The tally counts
/// cells, so the strings the grids judge are fewer: 7998 of the names' 8596, 12510 of the offsets'
/// 12600 and 218 of the decorated offsets' 336.
fn names_grid(grid: &'static str, policy: TimeZonePolicy) {
    let time_zone_strings = timezones::time_zone_strings();
    let spellings = timezones::spellings();
    let size = time_zone_strings.len() * spellings.len();
    Grid::<NameCell>::new(grid)
        .axis(time_zone_strings, |point, text| point.text.clone_from(text))
        .axis(spellings, |point, spelling| point.spelling = *spelling)
        .judge(|point| {
            judge(&point.spelling.write(&point.text), policy).second_judge(parity::unwired())
        })
        .assert_agree(&[], size);
}

#[derive(Default)]
struct NameCell {
    text: String,
    spelling: Spelling,
}

#[derive(Default)]
struct FixedOffset {
    sign: &'static str,
    hour: String,
    separator: &'static str,
    minute: String,
    spelling: Spelling,
}

fn offset_grid(grid: &'static str, policy: TimeZonePolicy) {
    let (signs, hours, separators, minutes) = (
        timezones::signs(),
        timezones::hours().thin(Scale::of_run(), 2),
        timezones::separators(),
        timezones::minutes(),
    );
    let size = signs.len() * hours.len() * separators.len() * minutes.len();
    Grid::<FixedOffset>::new(grid)
        .axis(signs, |point, value| point.sign = value)
        .axis(hours, |point, value| point.hour.clone_from(value))
        .axis(separators, |point, value| point.separator = value)
        .axis(minutes, |point, value| point.minute.clone_from(value))
        .judge(|point| {
            let text = timezones::offset(point.sign, &point.hour, point.separator, &point.minute);
            judge(&text, policy).second_judge(parity::unwired())
        })
        .assert_agree(&[], size);
}

/// A fixed offset with stray characters about it, which the edges of each part stand for: the
/// spellings read the whole string, not its digits.
fn decorated_offset_grid(grid: &'static str, policy: TimeZonePolicy) {
    const HOURS: [&str; 4] = ["00", "01", "14", "15"];
    let signs = timezones::signs().keep_unless(|_, sign| {
        (!matches!(*sign, "" | "+" | "-")).then(|| {
            "the spellings read the whole string, so no sign, `+` and `-` stand for the rest"
                .to_owned()
        })
    });
    let hours = timezones::hours().keep_unless(|_, hour| {
        (!HOURS.contains(&hour.as_str())).then(|| {
            "the edges of the accepted hours stand for the rest, whose digits no spelling reads"
                .to_owned()
        })
    });
    let separators = timezones::separators().keep_unless(|_, separator| {
        (!matches!(*separator, "" | ":")).then(|| {
            "the spellings read the whole string, so the two separators the pattern takes stand for the rest"
                .to_owned()
        })
    });
    let minutes = timezones::minutes().keep_unless(|_, minute| {
        (minute != "00").then(|| {
            "the one minute the pattern takes stands for the rest, whose refusal no spelling changes"
                .to_owned()
        })
    });
    let spellings = timezones::spellings();
    let size = signs.len() * hours.len() * separators.len() * minutes.len() * spellings.len();
    Grid::<FixedOffset>::new(grid)
        .axis(signs, |point, value| point.sign = value)
        .axis(hours, |point, value| point.hour.clone_from(value))
        .axis(separators, |point, value| point.separator = value)
        .axis(minutes, |point, value| point.minute.clone_from(value))
        .axis(spellings, |point, value| point.spelling = *value)
        .judge(|point| {
            let text = timezones::offset(point.sign, &point.hour, point.separator, &point.minute);
            judge(&point.spelling.write(&text), policy).second_judge(parity::unwired())
        })
        .assert_agree(&[], size);
}

/// The engine the walk asks reports the policy the process's Polars runs under, which the grids
/// below judge the resolver against: what the editor resolves and what Polars resolves are one.
fn assert_engine_policy(expected: TimeZonePolicy) {
    assert_eq!(InProcessEngine::new().time_zone_policy(), expected);
}

#[test]
fn timezone_default_validation_matches_polars() {
    support::in_fresh_process(
        "timezone::timezone_default_validation_matches_polars",
        Vec::new,
        || {
            assert_eq!(time_zone_policy(), TimeZonePolicy::Validate);
            assert_engine_policy(TimeZonePolicy::Validate);
            names_grid("timezone-names-validated", TimeZonePolicy::Validate);
            offset_grid("timezone-offsets-validated", TimeZonePolicy::Validate);
            decorated_offset_grid(
                "timezone-offsets-decorated-validated",
                TimeZonePolicy::Validate,
            );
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
            assert_engine_policy(TimeZonePolicy::Bypass);
            names_grid("timezone-names-bypass", TimeZonePolicy::Bypass);
            offset_grid("timezone-offsets-bypass", TimeZonePolicy::Bypass);
            decorated_offset_grid("timezone-offsets-decorated-bypass", TimeZonePolicy::Bypass);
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
            assert_engine_policy(TimeZonePolicy::Validate);
            assert_eq!(
                polars_answer("Not/AZone"),
                resolved_answer("Not/AZone", TimeZonePolicy::Validate)
            );
        },
    );
}
