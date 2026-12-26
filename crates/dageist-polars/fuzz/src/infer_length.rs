//! The `infer_schema_length` of `scan_csv`, read before Polars is asked of a case that holds it.
//!
//! Polars' CSV reader reserves memory for that many rows before it reads one, and a large integer
//! ends the process (`polars-io`, `csv/read/streaming.rs`). Its reader of JSON lines reads them one
//! at a time and needs no guard. Polars reads the length only where it infers
//! dtypes: where `infer_schema` is `True` or not given, and no `schema` is given. The guard holds
//! back a case where Polars would read a length past [`MOST_INFERRED`], and a case whose length it
//! cannot read, so that Polars is never asked of either.

use dageist_engine_contract::{Call, Value};

/// The largest `infer_schema_length` that Polars is asked of where it reads it.
pub const MOST_INFERRED: i64 = 1_000_000;

/// Why a case that the guard holds back is not asked.
pub const HELD_BACK: &str = "Polars is not asked of an `infer_schema_length` past 1,000,000 that \
    it reads, since it reserves memory for that many rows before it reads one";

/// Whether Polars, asked of the reader `call`, would read an `infer_schema_length` past
/// [`MOST_INFERRED`], or one that cannot be read.
#[must_use]
pub fn reads_too_long_a_length(call: &Call) -> bool {
    let infers = !matches!(
        call.argument("infer_schema"),
        Some(Value::Boolean(Some(false) | None))
    );
    if !infers || call.argument("schema").is_some() {
        return false;
    }
    match call.argument("infer_schema_length") {
        // Not given, the length is 100, and `None` reads each line of the file, which is bounded
        // by the file.
        None | Some(Value::None) => false,
        Some(Value::Integer(length)) => *length > MOST_INFERRED,
        Some(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::{Call, NamedArgument, Value};

    use super::{MOST_INFERRED, reads_too_long_a_length};

    fn call(arguments: Vec<(&str, Value)>) -> Call {
        Call::from_parts(
            "polars.scan_csv",
            arguments
                .into_iter()
                .map(|(name, value)| NamedArgument::new(name, value))
                .collect(),
        )
    }

    #[test]
    fn a_length_past_the_bound_that_polars_reads_is_held_back() {
        let length = |length| ("infer_schema_length", Value::Integer(length));
        for held in [
            vec![length(MOST_INFERRED + 1)],
            vec![length(i64::MAX)],
            vec![
                ("infer_schema", Value::Boolean(Some(true))),
                length(MOST_INFERRED + 1),
            ],
            // A length that the guard cannot read.
            vec![("infer_schema_length", Value::Float(1.0))],
        ] {
            assert!(reads_too_long_a_length(&call(held.clone())), "{held:?}");
        }
        let schema = || {
            (
                "schema",
                Value::Pairs(vec![(
                    Value::Columns(vec!["n".to_owned()]),
                    Value::String("Int64".to_owned()),
                )]),
            )
        };
        for asked in [
            vec![],
            vec![length(MOST_INFERRED)],
            vec![length(0)],
            vec![length(-1)],
            vec![("infer_schema_length", Value::None)],
            vec![
                ("infer_schema", Value::Boolean(Some(false))),
                length(i64::MAX),
            ],
            vec![("infer_schema", Value::Boolean(None)), length(i64::MAX)],
            vec![schema(), length(i64::MAX)],
        ] {
            assert!(!reads_too_long_a_length(&call(asked.clone())), "{asked:?}");
        }
    }
}
