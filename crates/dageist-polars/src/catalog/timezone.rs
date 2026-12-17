//! Reading a time zone at the Polars builder boundary.

use dageist_engine_contract::TimeZoneError;
use polars::prelude::{PlSmallStr, TimeZone};

/// The native time zone read at the Polars builder boundary. An empty string gives no zone.
///
/// # Errors
///
/// The pinned Polars diagnostic when the string is not a time zone.
pub fn check_time_zone(time_zone: &str) -> Result<Option<TimeZone>, TimeZoneError> {
    TimeZone::opt_try_new(Some(PlSmallStr::from(time_zone)))
        .map_err(|error| TimeZoneError::from_diagnostic(error.to_string()))
}
