//! Pattern validation and capture names from the pinned Polars builder.
//!
//! A pattern is a regular expression in the syntax of Rust's `regex` crate, and Polars compiles it
//! with its own settings. The probe uses `str.extract_groups`, which compiles a pattern when it is
//! built and needs its groups to name the fields of the struct it gives. Most text methods refuse
//! the same invalid patterns when they run. `contains` can skip compilation for a chain of literals.

use std::fmt;

use polars::prelude::{
    DataFrame, DataType, Field, IntoLazy, PlSmallStr, PolarsError, Schema, col, lit,
};

/// Why a text is no pattern, in the words Polars gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternError {
    reason: String,
}

impl PatternError {
    /// What Polars says of the text: where the regular expression goes wrong and how.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }

    fn of(error: &PolarsError) -> Self {
        Self {
            reason: error.to_string(),
        }
    }
}

impl fmt::Display for PatternError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.reason)
    }
}

impl std::error::Error for PatternError {}

/// Whether `text` is a regular expression Polars can compile.
///
/// # Errors
///
/// Polars' own reason, where the text is none.
pub fn check_pattern(text: &str) -> Result<(), PatternError> {
    lit("")
        .str()
        .extract_groups(text)
        .map(drop)
        .map_err(|error| PatternError::of(&error))
}

/// The capture names in the order Polars gives them, with numbers for unnamed groups.
///
/// # Errors
///
/// Polars' own reason, where the text is no pattern, or where it cannot work out the schema.
pub fn pattern_groups(text: &str) -> Result<Vec<String>, PatternError> {
    crate::startup::ensure();
    let name = PlSmallStr::from_static("t");
    let schema = Schema::from_iter([Field::new(name.clone(), DataType::String)]);
    let mut frame = DataFrame::empty_with_schema(&schema)
        .lazy()
        .select([col(name)
            .str()
            .extract_groups(text)
            .map_err(|error| PatternError::of(&error))?]);
    let schema = frame
        .collect_schema()
        .map_err(|error| PatternError::of(&error))?;
    let dtype = schema.iter_values().next().ok_or_else(|| PatternError {
        reason: "Polars gave no column for the pattern".to_owned(),
    })?;
    let DataType::Struct(fields) = dtype else {
        return Err(PatternError {
            reason: "Polars gave no struct for the pattern".to_owned(),
        });
    };
    Ok(fields
        .iter()
        .filter(|field| field.dtype() == &DataType::String)
        .map(|field| field.name().as_str().to_owned())
        .collect())
}
