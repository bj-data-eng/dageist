//! Pattern validation and capture names from the pinned Polars builder.
//!
//! A pattern is a regular expression in the syntax of Rust's `regex` crate, and Polars compiles it
//! with its own settings. The probe uses `str.extract_groups`, which compiles a pattern when it is
//! built and needs its groups to name the fields of the struct it gives. Most `str` methods refuse
//! the same invalid patterns at execution. `contains` matches a chain of literals joined by
//! `(?s).*`, such as `(?s)foo.*bar`, with substring searches and builds no regular expression
//! for it.

use dageist_engine_contract::polars::PatternError;
use polars::prelude::{
    DataFrame, DataType, Field, IntoLazy, PlSmallStr, Schema, Selector, col, lit,
};

/// Whether `pattern` is a regular expression Polars can compile.
///
/// # Errors
///
/// Polars' own reason, where the string is not one.
pub fn check_pattern(pattern: &str) -> Result<(), PatternError> {
    lit("")
        .str()
        .extract_groups(pattern)
        .map(drop)
        .map_err(|error| PatternError::new(error.to_string()))
}

/// The names among `names` that `pattern` matches, in their order, as the selection of the
/// pattern takes the columns of a table of those names.
///
/// # Errors
///
/// Polars' own reason, where the string is no pattern.
pub fn matching_names(pattern: &str, names: &[String]) -> Result<Vec<String>, PatternError> {
    crate::startup::ensure();
    let schema = Schema::from_iter(
        names
            .iter()
            .map(|name| Field::new(name.as_str().into(), DataType::Null)),
    );
    let matched = Selector::Matches(pattern.into())
        .into_columns(&schema, &Default::default())
        .map_err(|error| PatternError::new(error.to_string()))?;
    Ok(matched
        .iter()
        .map(|name| name.as_str().to_owned())
        .collect())
}

/// The capture names in the order Polars gives them, with numbers for unnamed groups.
///
/// # Errors
///
/// Polars' own reason, where the string is no pattern, or where it cannot work out the schema.
pub fn pattern_groups(pattern: &str) -> Result<Vec<String>, PatternError> {
    crate::startup::ensure();
    let name = PlSmallStr::from_static("t");
    let schema = Schema::from_iter([Field::new(name.clone(), DataType::String)]);
    let mut frame = DataFrame::empty_with_schema(&schema)
        .lazy()
        .select([col(name)
            .str()
            .extract_groups(pattern)
            .map_err(|error| PatternError::new(error.to_string()))?]);
    let schema = frame
        .collect_schema()
        .map_err(|error| PatternError::new(error.to_string()))?;
    let dtype = schema
        .iter_values()
        .next()
        .ok_or_else(|| PatternError::new("Polars gave no column for the pattern".to_owned()))?;
    let DataType::Struct(fields) = dtype else {
        return Err(PatternError::new(
            "Polars gave no struct for the pattern".to_owned(),
        ));
    };
    Ok(fields
        .iter()
        .filter(|field| field.dtype() == &DataType::String)
        .map(|field| field.name().as_str().to_owned())
        .collect())
}
