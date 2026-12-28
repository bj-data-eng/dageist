//! The dtypes that a document has a word for, each with the fields that a file of a reader holds
//! of it, for the grids that cross the dtypes of the `schema` and `schema_overrides` of a reader
//! entry.
//!
//! Each [`DtypeSample`] holds the word that a document writes, the dtype that Python's `pl` has for
//! it, built apart from the adapter's conversion, a field that holds a value of the dtype and a
//! field that holds another value. A grid writes the fields in the format of its reader, and
//! gives the word to the reader. A CSV writes the text of a field, and a missing value as an empty
//! field. A JSON writes a string in quotes, a missing value as `null` and another field as it is.

use polars::prelude::{DataType, TimeUnit, TimeZone};

/// What a file holds in a field of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// Text that a JSON writes as it is: a number, a Boolean or a list.
    Bare(&'static str),
    /// Text that a JSON writes as a string.
    Text(&'static str),
    /// No value: an empty field of a CSV, and `null` of a JSON.
    Missing,
}

/// A dtype that a document writes, with the fields that hold it and another value.
#[derive(Debug, Clone)]
pub struct DtypeSample {
    /// The word of the dtype, as a document writes it.
    pub word: &'static str,
    /// The dtype that Python has for the word.
    pub dtype: DataType,
    /// A field that holds a value of the dtype.
    pub value: Field,
    /// A field that holds a value of another kind.
    pub other: Field,
}

fn sample(word: &'static str, dtype: DataType, value: Field, other: Field) -> DtypeSample {
    DtypeSample {
        word,
        dtype,
        value,
        other,
    }
}

/// The time zone that Python parses `name` to.
fn zone(name: &str) -> Option<TimeZone> {
    TimeZone::opt_try_new(Some(name)).expect("a zone of the database")
}

/// Every dtype that a document has a word for, with the units and time zones of `Datetime` and
/// `Duration` and lists to two levels.
#[must_use]
pub fn dtype_samples() -> Vec<DtypeSample> {
    use DataType as D;
    use Field::{Bare, Missing, Text};

    let integer = |word, dtype| sample(word, dtype, Bare("7"), Bare("1.5"));
    let unsigned = |word, dtype| sample(word, dtype, Bare("7"), Bare("-1"));
    let float = |word, dtype| sample(word, dtype, Bare("1.5"), Text("x"));
    let mut samples = vec![
        sample("Boolean", D::Boolean, Bare("true"), Bare("1")),
        sample("Date", D::Date, Text("2024-03-05"), Text("x")),
        sample("Time", D::Time, Text("10:11:12"), Text("x")),
        sample("Null", D::Null, Missing, Bare("1")),
        sample("String", D::String, Text("a"), Bare("1")),
        sample("Binary", D::Binary, Text("a"), Bare("1")),
        sample(
            "Categorical",
            D::from_categories(polars::prelude::Categories::global()),
            Text("a"),
            Bare("1"),
        ),
        float("Float16", D::Float16),
        float("Float32", D::Float32),
        float("Float64", D::Float64),
        integer("Int8", D::Int8),
        integer("Int16", D::Int16),
        integer("Int32", D::Int32),
        integer("Int64", D::Int64),
        integer("Int128", D::Int128),
        unsigned("UInt8", D::UInt8),
        unsigned("UInt16", D::UInt16),
        unsigned("UInt32", D::UInt32),
        unsigned("UInt64", D::UInt64),
        unsigned("UInt128", D::UInt128),
    ];
    // A value with no offset, and one with an offset.
    let datetime = |word, unit, time_zone| {
        sample(
            word,
            D::Datetime(unit, time_zone),
            Text("2024-03-05 10:11:12"),
            Text("2024-03-05T10:11:12+02:00"),
        )
    };
    samples.extend([
        datetime(
            "Datetime(time_unit='ms', time_zone=None)",
            TimeUnit::Milliseconds,
            None,
        ),
        datetime(
            "Datetime(time_unit='us', time_zone=None)",
            TimeUnit::Microseconds,
            None,
        ),
        datetime(
            "Datetime(time_unit='ns', time_zone=None)",
            TimeUnit::Nanoseconds,
            None,
        ),
        datetime(
            "Datetime(time_unit='us', time_zone='UTC')",
            TimeUnit::Microseconds,
            zone("UTC"),
        ),
        datetime(
            "Datetime(time_unit='us', time_zone='Europe/Berlin')",
            TimeUnit::Microseconds,
            zone("Europe/Berlin"),
        ),
    ]);
    let duration = |word, unit| sample(word, D::Duration(unit), Text("1d"), Bare("1"));
    samples.extend([
        duration("Duration(time_unit='ms')", TimeUnit::Milliseconds),
        duration("Duration(time_unit='us')", TimeUnit::Microseconds),
        duration("Duration(time_unit='ns')", TimeUnit::Nanoseconds),
    ]);
    let list = |inner| D::List(Box::new(inner));
    samples.extend([
        sample("List(Int64)", list(D::Int64), Bare("[1,2]"), Bare("1")),
        sample("List(String)", list(D::String), Bare("[\"a\"]"), Bare("1")),
        sample(
            "List(List(Int64))",
            list(list(D::Int64)),
            Bare("[[1]]"),
            Bare("1"),
        ),
    ]);
    samples
}

/// The dtype of the sample whose word is `word`.
///
/// # Panics
///
/// Where no sample has the word.
#[must_use]
pub fn polars_dtype(word: &str) -> DataType {
    dtype_samples()
        .into_iter()
        .find(|sample| sample.word == word)
        .unwrap_or_else(|| panic!("no sample of the dtype {word}"))
        .dtype
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::{DocumentDtype, TimeZonePolicy};

    use super::dtype_samples;

    #[test]
    fn every_dtype_a_document_lists_has_a_sample() {
        let words: Vec<String> = dtype_samples()
            .iter()
            .map(|sample| sample.word.to_owned())
            .collect();
        for listed in DocumentDtype::listed() {
            assert!(words.contains(&listed.to_string()), "no sample of {listed}");
        }
        for word in &words {
            DocumentDtype::parse(word, TimeZonePolicy::Validate).expect("a word of a document");
        }
    }
}
