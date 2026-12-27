//! Native dtype and timezone controls for authored dtype validation.

use dageist_engine_contract::{DocumentDtype, DtypeError, TimeZonePolicy};
use dageist_polars::polars_types::{from_polars_dtype, try_to_polars_dtype};
use polars::prelude::*;

/// Each spelling with the dtype it names. The spellings are the string Python Polars prints for the
/// dtype, such as `Datetime(time_unit='us', time_zone=None)`.
fn spellings() -> Vec<(&'static str, DataType)> {
    let paris = TimeZone::opt_try_new(Some("Europe/Paris"))
        .expect("a time zone")
        .expect("a zone");
    vec![
        ("Int8", DataType::Int8),
        ("Int16", DataType::Int16),
        ("Int32", DataType::Int32),
        ("Int64", DataType::Int64),
        ("Int128", DataType::Int128),
        ("UInt8", DataType::UInt8),
        ("UInt16", DataType::UInt16),
        ("UInt32", DataType::UInt32),
        ("UInt64", DataType::UInt64),
        ("UInt128", DataType::UInt128),
        ("Float16", DataType::Float16),
        ("Float32", DataType::Float32),
        ("Float64", DataType::Float64),
        ("String", DataType::String),
        ("Binary", DataType::Binary),
        ("Boolean", DataType::Boolean),
        ("Date", DataType::Date),
        ("Time", DataType::Time),
        ("Null", DataType::Null),
        (
            "Datetime(time_unit='us', time_zone=None)",
            DataType::Datetime(TimeUnit::Microseconds, None),
        ),
        (
            "Datetime(time_unit='ms', time_zone=None)",
            DataType::Datetime(TimeUnit::Milliseconds, None),
        ),
        (
            "Datetime(time_unit='ns', time_zone='UTC')",
            DataType::Datetime(TimeUnit::Nanoseconds, Some(TimeZone::UTC)),
        ),
        (
            "Datetime(time_unit='us', time_zone='Europe/Paris')",
            DataType::Datetime(TimeUnit::Microseconds, Some(paris)),
        ),
        (
            "Duration(time_unit='us')",
            DataType::Duration(TimeUnit::Microseconds),
        ),
        (
            "Duration(time_unit='ns')",
            DataType::Duration(TimeUnit::Nanoseconds),
        ),
        ("List(Int64)", DataType::List(Box::new(DataType::Int64))),
        ("List(Binary)", DataType::List(Box::new(DataType::Binary))),
        (
            "List(List(String))",
            DataType::List(Box::new(DataType::List(Box::new(DataType::String)))),
        ),
        (
            "List(Datetime(time_unit='ms', time_zone=None))",
            DataType::List(Box::new(DataType::Datetime(TimeUnit::Milliseconds, None))),
        ),
    ]
}

#[test]
fn every_spelling_reads_as_its_dtype_and_writes_back_as_itself() {
    for (spelling, dtype) in spellings() {
        let read = DocumentDtype::parse(spelling, TimeZonePolicy::Validate)
            .unwrap_or_else(|error| panic!("{spelling}: {error}"));
        let neutral = from_polars_dtype(&dtype);
        assert_eq!(read.as_dtype(), &neutral, "{spelling}");
        assert_eq!(read.to_string(), spelling);
        assert!(!read.has_unchecked_time_zone(), "{spelling}");
        let made =
            DocumentDtype::new(neutral, TimeZonePolicy::Validate).expect("a dtype of the document");
        assert_eq!(made, read, "{spelling}");
        assert_eq!(
            try_to_polars_dtype(&made.into_dtype()).expect("a native dtype"),
            dtype,
        );
    }
}

#[test]
fn an_unknown_time_zone_is_refused_with_polars_reason() {
    let error = DocumentDtype::parse(
        "Datetime(time_unit='us', time_zone='Nowhere/City')",
        TimeZonePolicy::Validate,
    )
    .expect_err("not a zone");
    let DtypeError::TimeZone { zone, source } = error else {
        panic!("not a time zone error: {error:?}");
    };
    assert_eq!(zone, "Nowhere/City");
    let polars = TimeZone::opt_try_new(Some("Nowhere/City")).expect_err("Polars refuses it");
    assert_eq!(source.to_string(), polars.to_string());
}

#[test]
fn a_polars_dtype_of_lists_nests_up_to_the_same_limit() {
    let wrap =
        |depth: usize| (0..depth).fold(DataType::Int64, |inner, _| DataType::List(Box::new(inner)));
    let allowed = DocumentDtype::new(from_polars_dtype(&wrap(32)), TimeZonePolicy::Validate)
        .expect("thirty-two lists");
    assert_eq!(
        DocumentDtype::parse(&allowed.to_string(), TimeZonePolicy::Validate).expect("reads back"),
        allowed
    );
    assert!(matches!(
        DocumentDtype::new(from_polars_dtype(&wrap(33)), TimeZonePolicy::Validate),
        Err(DtypeError::Unsupported(_))
    ));
}

#[test]
fn a_dtype_the_document_cannot_hold_is_refused() {
    for dtype in [
        DataType::Decimal(10, 2),
        DataType::List(Box::new(DataType::Decimal(10, 2))),
        DataType::Struct(vec![Field::new("a".into(), DataType::Int64)]),
    ] {
        let neutral = from_polars_dtype(&dtype);
        assert!(
            matches!(DocumentDtype::new(neutral.clone(), TimeZonePolicy::Validate), Err(DtypeError::Unsupported(refused)) if refused == neutral),
            "{dtype} was accepted"
        );
    }
}
