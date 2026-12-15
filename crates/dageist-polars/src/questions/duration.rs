//! The editor's duration question, answered by the pinned Polars probe.

use dageist_engine_contract::polars::{DurationError, DurationUse, MomentDtype};

use crate::catalog::{any_moment, check_duration as check_native, counted_key};
use crate::polars_types::try_to_polars_dtype;
use dageist_engine_contract::Dtype;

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
    // A key that is not known accepts a window of any length that an integer or a `Datetime` key
    // does.
    if using.follows_a_key() && *on == MomentDtype::Unknown {
        return check_native(text, using, &counted_key())
            .or_else(|_| check_native(text, using, &any_moment()));
    }
    let native = match on {
        MomentDtype::Date => try_to_polars_dtype(&Dtype::Date),
        MomentDtype::Datetime(unit, zone) => {
            try_to_polars_dtype(&Dtype::Datetime(*unit, zone.clone()))
        }
        MomentDtype::Counted => Ok(counted_key()),
        MomentDtype::Unknown => Ok(any_moment()),
    }
    .map_err(|error| DurationError::new(error.to_string()))?;
    check_native(text, using, &native)
}

#[cfg(test)]
mod tests {
    use polars::prelude::{DataType, TimeUnit as NativeUnit, TimeZone};

    use super::*;
    use dageist_engine_contract::TimeUnit;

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
