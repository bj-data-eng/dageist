//! The spelling and validation of time zones in documents and catalogue arguments.
//!
//! [`resolve_time_zone`] resolves a string with the `chrono-tz` version that Polars locks. It runs
//! in the process that asks, without a request to the engine. An empty string gives a missing
//! time zone, and `+00:00`, `00:00` and `utc` give `UTC`. The selector `*` stays a separate
//! spelling. A database name keeps its accepted spelling, aliases included. A call keeps the
//! spelling of its time zone argument until the walk resolves it.
//!
//! If the database lacks a name, the lookup tries a whole-hour offset. The offset has an optional
//! sign, an hour from 00 through 14, an optional colon and the minutes 00. The sign reverses in the
//! `Etc/GMT` name, and the database must hold that name.
//!
//! A name that fails every lookup gives the diagnostic of the pinned Polars release. The suggested
//! name is the nearest database name by Unicode scalar edit distance. A [`TimeZoneError`] keeps the
//! full diagnostic for the dtype reader and the short reason for the catalogue. A document dtype
//! requires the canonical spelling of a time zone and writes a missing time zone as `None`.
//!
//! Validation is the default. Under [`TimeZonePolicy::Bypass`], a name that fails the lookup stays
//! as an unchecked name, and [`ResolvedTimeZone::is_unchecked`] tells it from a database name.
//!
//! [`time_zone_policy`] says which part of a process chooses the policy. The editor takes the
//! policy from the engine it asks, so the editor and the worker resolve names in the same way. The
//! readers of documents and dtypes take it from their caller. These readers are `Document::read`,
//! `dageist_text::read`, `DocumentDtype::parse` and `Session::from_saved`. The host fills the
//! policy from the same engine, so a document is read under the policy that the worker will run.

use std::fmt;

use chrono_tz::{TZ_VARIANTS, Tz};

/// Whether to accept a name outside the time zone database and fixed offsets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeZonePolicy {
    /// Use the database and the supported fixed offsets.
    #[default]
    Validate,
    /// Keep an unrecognized name as unchecked, as with Polars' parse-error bypass.
    Bypass,
}

impl TimeZonePolicy {
    /// The policy a setting of `POLARS_IGNORE_TIMEZONE_PARSE_ERROR` asks for, `None` where it is
    /// unset. Polars enables its bypass only for the exact value `1`.
    fn from_bypass_setting(setting: Option<&str>) -> Self {
        if setting == Some("1") {
            Self::Bypass
        } else {
            Self::Validate
        }
    }
}

/// The policy this process's environment asks for.
///
/// This reads the environment, so only the start of a process that chooses the policy calls it:
/// the host reads it once and gives it to its engine worker, which answers the editor's questions
/// under it, and the worker reads it once to hold the host to it. Everything else takes the policy
/// from its caller, so that no part of one process resolves time zones under a policy another
/// does not.
#[must_use]
pub fn time_zone_policy() -> TimeZonePolicy {
    TimeZonePolicy::from_bypass_setting(
        std::env::var(crate::polars::TIME_ZONE_BYPASS_VARIABLE)
            .ok()
            .as_deref(),
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Zone {
    Database(String),
    Selector,
    Unchecked(String),
}

/// The spelling of a resolved time zone, with its validation status.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ResolvedTimeZone(Zone);

impl ResolvedTimeZone {
    /// The database name, selector spelling, or original unchecked string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match &self.0 {
            Zone::Database(name) | Zone::Unchecked(name) => name,
            Zone::Selector => "*",
        }
    }

    /// The database name, selector spelling, or original unchecked string, by value.
    #[must_use]
    pub fn into_name(self) -> String {
        match self.0 {
            Zone::Database(name) | Zone::Unchecked(name) => name,
            Zone::Selector => "*".to_owned(),
        }
    }

    /// Whether this name was accepted by the parse-error bypass.
    #[must_use]
    pub const fn is_unchecked(&self) -> bool {
        matches!(self.0, Zone::Unchecked(_))
    }
}

impl fmt::Display for ResolvedTimeZone {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Why a string is no time zone, in the words of the pinned Polars release.
#[derive(Debug, Clone, Eq)]
pub struct TimeZoneError {
    diagnostic: String,
}

impl TimeZoneError {
    /// Preserves the full diagnostic supplied by the execution backend.
    pub fn from_diagnostic(diagnostic: impl Into<String>) -> Self {
        Self {
            diagnostic: diagnostic.into(),
        }
    }

    /// The catalogue's short reason, up to the first blank line.
    #[must_use]
    pub fn reason(&self) -> &str {
        self.diagnostic
            .split_once("\n\n")
            .map_or(self.diagnostic.as_str(), |(reason, _)| reason)
    }

    /// The dtype reader's full diagnostic, including the hint and bypass instructions.
    #[must_use]
    pub fn diagnostic(&self) -> &str {
        &self.diagnostic
    }
}

impl PartialEq for TimeZoneError {
    fn eq(&self, other: &Self) -> bool {
        self.reason() == other.reason()
    }
}

impl fmt::Display for TimeZoneError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.reason())
    }
}

impl std::error::Error for TimeZoneError {}

/// Resolve a time zone with the pinned database and an explicit parse policy.
/// An empty string resolves to no time zone.
///
/// # Errors
///
/// Under validation, an unrecognized database name or fixed offset gives the
/// same diagnostic as the pinned Polars release.
pub fn resolve_time_zone(
    string: &str,
    policy: TimeZonePolicy,
) -> Result<Option<ResolvedTimeZone>, TimeZoneError> {
    let name = match string {
        "" => return Ok(None),
        "*" => return Ok(Some(ResolvedTimeZone(Zone::Selector))),
        "+00:00" | "00:00" | "utc" => "UTC",
        name => name,
    };
    let zone = if name.parse::<Tz>().is_ok() {
        Zone::Database(name.to_owned())
    } else if let Some(offset) = fixed_offset(name) {
        Zone::Database(offset)
    } else if policy == TimeZonePolicy::Bypass {
        Zone::Unchecked(name.to_owned())
    } else {
        return Err(TimeZoneError {
            diagnostic: format!(
                "unable to parse time zone: '{name}'. Please check the Time Zone Database for a list of available time zones.\n\nHint: did you mean '{}' instead?\n\nIf you would like to forcibly disable timezone validation, set POLARS_IGNORE_TIMEZONE_PARSE_ERROR=1.",
                closest_name(name)
            ),
        });
    };
    Ok(Some(ResolvedTimeZone(zone)))
}

fn fixed_offset(name: &str) -> Option<String> {
    // The database names use the POSIX convention, which reverses the input sign.
    let (sign, unsigned) = if let Some(hour) = name.strip_prefix('-') {
        ('+', hour)
    } else {
        ('-', name.strip_prefix('+').unwrap_or(name))
    };
    let (hour, minute) = unsigned.split_at_checked(2)?;
    if !hour.bytes().all(|byte| byte.is_ascii_digit()) || !matches!(minute, "00" | ":00") {
        return None;
    }
    let hour = hour.parse::<u8>().ok().filter(|hour| *hour <= 14)?;
    let name = format!("Etc/GMT{sign}{hour}");
    name.parse::<Tz>().ok().map(|_| name)
}

/// Find the nearest name by Unicode scalar edit distance. A tie keeps the
/// first name in the pinned database's iteration order.
fn closest_name(name: &str) -> &'static str {
    let letters: Vec<char> = name.chars().collect();
    let mut row = vec![0; letters.len() + 1];
    TZ_VARIANTS
        .iter()
        .map(|zone| zone.name())
        .min_by_key(|candidate| edit_distance(&letters, candidate, &mut row))
        .expect("the time zone database has names")
}

fn edit_distance(input: &[char], candidate: &str, row: &mut [usize]) -> usize {
    for (at, distance) in row.iter_mut().enumerate() {
        *distance = at;
    }
    for (at, letter) in candidate.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = at + 1;
        for (column, &given) in input.iter().enumerate() {
            let above = row[column + 1];
            row[column + 1] = (diagonal + usize::from(given != letter))
                .min(row[column] + 1)
                .min(above + 1);
            diagonal = above;
        }
    }
    row[input.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_the_database_spelling_aliases_offsets_and_selector() {
        assert_eq!(
            resolve_time_zone("", TimeZonePolicy::Validate).unwrap(),
            None
        );
        for (input, expected) in [
            ("utc", "UTC"),
            ("+00:00", "UTC"),
            ("00:00", "UTC"),
            ("US/Eastern", "US/Eastern"),
            ("+03:00", "Etc/GMT-3"),
            ("-03:00", "Etc/GMT+3"),
            ("*", "*"),
        ] {
            let zone = resolve_time_zone(input, TimeZonePolicy::Validate)
                .unwrap()
                .unwrap();
            assert!(!zone.is_unchecked());
            assert_eq!(zone.into_name(), expected);
        }
    }

    #[test]
    fn only_the_exact_value_one_asks_for_the_bypass() {
        assert_eq!(
            TimeZonePolicy::from_bypass_setting(Some("1")),
            TimeZonePolicy::Bypass
        );
        for setting in [
            None,
            Some(""),
            Some("0"),
            Some("true"),
            Some("01"),
            Some(" 1"),
        ] {
            assert_eq!(
                TimeZonePolicy::from_bypass_setting(setting),
                TimeZonePolicy::Validate,
                "{setting:?}"
            );
        }
        assert_eq!(TimeZonePolicy::default(), TimeZonePolicy::Validate);
    }

    #[test]
    fn an_unrecognized_name_retains_the_full_pinned_diagnostic() {
        let name = "Europe/Londn";
        let error = resolve_time_zone(name, TimeZonePolicy::Validate).unwrap_err();
        let reason = "unable to parse time zone: 'Europe/Londn'. Please check the Time Zone Database for a list of available time zones.";
        assert_eq!(error.reason(), reason);
        assert_eq!(
            error.diagnostic(),
            format!(
                "{reason}\n\nHint: did you mean 'Europe/London' instead?\n\nIf you would like to forcibly disable timezone validation, set POLARS_IGNORE_TIMEZONE_PARSE_ERROR=1."
            )
        );
        let unchecked = resolve_time_zone(name, TimeZonePolicy::Bypass)
            .unwrap()
            .unwrap();
        assert!(unchecked.is_unchecked());
        assert_eq!(unchecked.as_str(), name);
    }
}
