//! The editor's duration question, answered by the pinned Polars probe.

use crate::catalog::{DurationError, DurationUse, any_moment, check_duration as check_native};
use crate::document::polars_types::try_to_polars_dtype;
use crate::document::{Dtype, TimeUnit};

/// The receiver of a duration, with its unit and zone when known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MomentDtype {
    /// A date without a time of day.
    Date,
    /// A datetime in the given unit and optional time zone.
    Datetime(TimeUnit, Option<String>),
    /// Use a nanosecond datetime where the receiver is unknown.
    Unknown,
}

/// Check whether the duration can be used in the given operation on this receiver.
///
/// # Errors
///
/// When the receiver's time zone cannot be used, the duration cannot fit, or
/// Polars refuses to use it in the operation.
pub fn check_duration(
    text: &str,
    using: DurationUse,
    on: &MomentDtype,
) -> Result<(), DurationError> {
    let native = match on {
        MomentDtype::Date => try_to_polars_dtype(&Dtype::Date),
        MomentDtype::Datetime(unit, zone) => {
            try_to_polars_dtype(&Dtype::Datetime(*unit, zone.clone()))
        }
        MomentDtype::Unknown => Ok(any_moment()),
    }
    .map_err(|error| DurationError::new(error.to_string()))?;
    check_native(text, using, &native)
}

#[cfg(test)]
mod tests {
    use polars::prelude::{DataType, TimeUnit as NativeUnit, TimeZone};

    use super::*;

    #[test]
    fn duration_question_keeps_the_native_receiver_and_diagnostics() {
        let new_york = TimeZone::opt_try_new(Some("America/New_York"))
            .expect("a database zone")
            .expect("a zone");
        let selector = TimeZone::opt_try_new(Some("*"))
            .expect("a selector spelling")
            .expect("a zone");
        let receivers = [
            (
                MomentDtype::Unknown,
                DataType::Datetime(NativeUnit::Nanoseconds, None),
            ),
            (MomentDtype::Date, DataType::Date),
            (
                MomentDtype::Datetime(TimeUnit::Microseconds, None),
                DataType::Datetime(NativeUnit::Microseconds, None),
            ),
            (
                MomentDtype::Datetime(TimeUnit::Milliseconds, Some("UTC".to_owned())),
                DataType::Datetime(NativeUnit::Milliseconds, Some(TimeZone::UTC)),
            ),
            (
                MomentDtype::Datetime(TimeUnit::Nanoseconds, Some("America/New_York".to_owned())),
                DataType::Datetime(NativeUnit::Nanoseconds, Some(new_york)),
            ),
            (
                MomentDtype::Datetime(TimeUnit::Microseconds, Some("*".to_owned())),
                DataType::Datetime(NativeUnit::Microseconds, Some(selector)),
            ),
        ];
        for (on, native) in receivers {
            for using in [DurationUse::Offset, DurationUse::Cut, DurationUse::Round] {
                for text in [
                    "1d",
                    "2d12h",
                    "1ns",
                    "0d",
                    "-1d",
                    "1fortnight",
                    "9223372036854775808ns",
                ] {
                    assert_eq!(
                        check_duration(text, using, &on),
                        check_native(text, using, &native),
                        "{on:?} {using:?} {text:?}",
                    );
                }
            }
        }
    }
}
