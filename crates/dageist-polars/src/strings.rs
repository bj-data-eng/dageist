//! A value as the string Polars writes for it.
//!
//! The step editor's previews and the blocks of a table both write a cell
//! this way, so that a cell reads the same wherever it is shown.

use polars::prelude::AnyValue;

/// A value as the string Polars writes for it, or `None` where it is null,
/// which no string stands for.
pub(crate) fn str_value(value: &AnyValue<'_>) -> Option<String> {
    (!value.is_null()).then(|| value.str_value().into_owned())
}
