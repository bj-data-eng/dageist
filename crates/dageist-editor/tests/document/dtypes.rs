//! Dtypes as a document spells them: Python Polars' own text for each.

use dageist_engine_contract::{DocumentDtype, DtypeError};
use dageist_polars::polars_types::{from_polars_dtype, try_to_polars_dtype};
use polars::prelude::*;

#[path = "../../../dageist-polars/tests/support/mod.rs"]
mod process;

/// Each spelling with the dtype it names. The spellings are the text Python
/// Polars prints for the dtype, such as `Datetime(time_unit='us', time_zone=None)`.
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
        let read: DocumentDtype = spelling
            .parse()
            .unwrap_or_else(|error| panic!("{spelling}: {error}"));
        let neutral = from_polars_dtype(&dtype);
        assert_eq!(read.as_dtype(), &neutral, "{spelling}");
        assert_eq!(read.to_string(), spelling);
        assert!(!read.has_unchecked_time_zone(), "{spelling}");
        let made = DocumentDtype::new(neutral).expect("a dtype of the document");
        assert_eq!(made, read, "{spelling}");
        assert_eq!(
            try_to_polars_dtype(&made.into_dtype()).expect("a native dtype"),
            dtype,
        );
    }
}

#[test]
fn a_spelling_that_is_not_exactly_one_of_those_is_refused() {
    for spelling in [
        "",
        "int64",
        "Int65",
        "Utf8",
        " Int64",
        "Int64 ",
        "Datetime",
        "Datetime(time_unit='us')",
        "Datetime(time_unit='us',time_zone=None)",
        "Datetime(time_unit='s', time_zone=None)",
        "Datetime(time_unit=\"us\", time_zone=None)",
        "Datetime(time_unit='us', time_zone=UTC)",
        "Datetime(time_unit='us', time_zone='')",
        "Duration",
        "Duration(time_unit='s')",
        "List",
        "List()",
        "List(Nope)",
        "List(Int64",
        "Struct",
    ] {
        assert!(
            spelling.parse::<DocumentDtype>().is_err(),
            "{spelling:?} was read"
        );
    }
}

#[test]
fn an_unknown_time_zone_is_refused_with_polars_reason() {
    let error = "Datetime(time_unit='us', time_zone='Nowhere/City')"
        .parse::<DocumentDtype>()
        .expect_err("not a zone");
    let DtypeError::TimeZone { zone, source } = error else {
        panic!("not a time zone error: {error:?}");
    };
    assert_eq!(zone, "Nowhere/City");
    let polars = TimeZone::opt_try_new(Some("Nowhere/City")).expect_err("Polars refuses it");
    assert_eq!(source.to_string(), polars.to_string());
}

#[test]
fn authored_dtypes_retain_unchecked_timezones_with_bypass() {
    use dageist_engine_contract::{Dtype, TimeUnit as Unit};

    process::in_fresh_process(
        "dtypes::authored_dtypes_retain_unchecked_timezones_with_bypass",
        || vec![("POLARS_IGNORE_TIMEZONE_PARSE_ERROR", "1".to_owned())],
        || {
            let written = "Datetime(time_unit='us', time_zone='Nowhere/City')";
            for depth in [0, 1, 32] {
                let spelling = nested_lists(depth, written);
                let expected = (0..depth).fold(
                    Dtype::Datetime(Unit::Microseconds, Some("Nowhere/City".to_owned())),
                    |inner, _| Dtype::List(Box::new(inner)),
                );
                let read: DocumentDtype = spelling.parse().expect("bypass accepts the zone");
                assert!(read.has_unchecked_time_zone(), "{spelling}");
                assert_eq!(read.as_dtype(), &expected);
                assert_eq!(read.to_string(), spelling);

                let made = DocumentDtype::new(expected).expect("bypass accepts the dtype");
                assert!(made.has_unchecked_time_zone(), "{spelling}");
                assert_eq!(made, read);
            }

            for zone in ["None", "'Europe/Paris'", "'*'"] {
                let spelling =
                    nested_lists(2, &format!("Datetime(time_unit='us', time_zone={zone})"));
                let read: DocumentDtype = spelling.parse().expect("recognized timezone");
                assert!(!read.has_unchecked_time_zone(), "{spelling}");
            }
            let noncanonical = "Datetime(time_unit='us', time_zone='utc')";
            assert!(matches!(
                noncanonical.parse::<DocumentDtype>(),
                Err(DtypeError::ZoneNotCanonical { canonical, .. }) if canonical == "UTC"
            ));
        },
    );
}

#[test]
fn a_dtype_the_document_cannot_hold_is_refused() {
    for dtype in [
        DataType::Binary,
        DataType::List(Box::new(DataType::Binary)),
        DataType::Struct(vec![Field::new("a".into(), DataType::Int64)]),
    ] {
        let neutral = from_polars_dtype(&dtype);
        assert!(
            matches!(DocumentDtype::new(neutral.clone()), Err(DtypeError::Unsupported(refused)) if refused == neutral),
            "{dtype} was accepted"
        );
    }
}

fn nested_lists(depth: usize, inner: &str) -> String {
    format!("{}{inner}{}", "List(".repeat(depth), ")".repeat(depth))
}

#[test]
fn lists_nest_up_to_thirty_two_deep_and_no_deeper() {
    let allowed = nested_lists(32, "Int64");
    let dtype: DocumentDtype = allowed.parse().expect("thirty-two lists");
    assert_eq!(dtype.to_string(), allowed);

    let beyond = nested_lists(33, "Int64");
    assert!(matches!(
        beyond.parse::<DocumentDtype>(),
        Err(DtypeError::Unknown(_))
    ));
}

#[test]
fn a_hostile_dtype_text_is_refused_without_exhausting_the_stack() {
    let hostile = nested_lists(200_000, "Int64");
    assert!(matches!(
        hostile.parse::<DocumentDtype>(),
        Err(DtypeError::Unknown(_))
    ));
}

#[test]
fn a_polars_dtype_of_lists_nests_up_to_the_same_limit() {
    let wrap =
        |depth: usize| (0..depth).fold(DataType::Int64, |inner, _| DataType::List(Box::new(inner)));
    let allowed = DocumentDtype::new(from_polars_dtype(&wrap(32))).expect("thirty-two lists");
    assert_eq!(
        allowed
            .to_string()
            .parse::<DocumentDtype>()
            .expect("reads back"),
        allowed
    );
    assert!(matches!(
        DocumentDtype::new(from_polars_dtype(&wrap(33))),
        Err(DtypeError::Unsupported(_))
    ));
}

#[test]
fn the_dtypes_a_list_offers_are_those_with_no_parameters_and_read_back_as_themselves() {
    let listed: Vec<String> = DocumentDtype::listed()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        listed,
        [
            "Boolean", "Date", "Time", "Null", "String", "Float16", "Float32", "Float64", "Int8",
            "Int16", "Int32", "Int64", "Int128", "UInt8", "UInt16", "UInt32", "UInt64", "UInt128",
        ]
    );
    // Each is one of the spellings the document reads.
    let spelled: Vec<&str> = spellings().iter().map(|(text, _)| *text).collect();
    for name in &listed {
        assert!(spelled.contains(&name.as_str()), "{name}");
        assert_eq!(
            name.parse::<DocumentDtype>().expect("it reads").to_string(),
            *name
        );
    }
}
