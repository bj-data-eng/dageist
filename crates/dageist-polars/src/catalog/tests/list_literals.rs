//! `polars.lit` of a list literal, built through the catalogue: the dtype Polars gives it and the
//! values it holds. The expected values are what Python Polars 2.2.0 gives of `pl.lit` of the same
//! list, written here by hand.

use std::error::Error;

use dageist_engine_contract::BuildError;
use polars::prelude::{
    Categories, DataType, FrozenCategories, IntoLazy, PolarsError, TimeUnit, TimeZone, df,
};

use crate::catalog::{Argument, Arguments};

use super::build::{function, many, run, schema, string};

fn listed(items: Vec<Argument>, dtype: Option<DataType>) -> Arguments {
    let arguments = Arguments::new().with("value", many(items));
    match dtype {
        Some(dtype) => arguments.with("dtype", Argument::Dtype(dtype)),
        None => arguments,
    }
}

/// The dtype of the scalar the list is and the values it holds as strings, selected from a
/// table of one row.
fn selected(arguments: &Arguments) -> (DataType, String) {
    let built = function("polars.lit", arguments).expect("the list builds");
    let frame = df!("x" => [0_i64]).expect("a table").lazy();
    let planned = schema(frame.clone().select([built.clone().alias("out")]));
    let out = run(frame.select([built.alias("out")]));
    let value = out.column("out").expect("a column").get(0).expect("a row");
    (
        planned.get("out").expect("one column").clone(),
        format!("{value}"),
    )
}

fn integer_literal(value: i64) -> Argument {
    Argument::Integer(value)
}

fn null_boolean() -> Argument {
    Argument::Boolean(None)
}

#[test]
fn a_list_of_integers_is_a_list_of_integers_of_64_bits() {
    let (dtype, value) = selected(&listed(
        vec![integer_literal(1), integer_literal(2), integer_literal(3)],
        None,
    ));
    assert_eq!(dtype, DataType::List(Box::new(DataType::Int64)));
    assert_eq!(value, "[1, 2, 3]");
}

#[test]
fn a_list_of_floats_is_a_list_of_floats_of_64_bits() {
    let (dtype, value) = selected(&listed(
        vec![Argument::Float(1.5), Argument::Float(2.0)],
        None,
    ));
    assert_eq!(dtype, DataType::List(Box::new(DataType::Float64)));
    assert_eq!(value, "[1.5, 2.0]");
}

#[test]
fn the_first_element_that_is_no_null_types_the_list_and_a_null_is_kept() {
    let (dtype, value) = selected(&listed(vec![null_boolean(), integer_literal(1)], None));
    assert_eq!(dtype, DataType::List(Box::new(DataType::Int64)));
    assert_eq!(value, "[null, 1]");
    let (dtype, value) = selected(&listed(vec![string("a"), string("b")], None));
    assert_eq!(dtype, DataType::List(Box::new(DataType::String)));
    assert_eq!(value, "[\"a\", \"b\"]");
    let (dtype, value) = selected(&listed(
        vec![Argument::Boolean(Some(true)), null_boolean()],
        None,
    ));
    assert_eq!(dtype, DataType::List(Box::new(DataType::Boolean)));
    assert_eq!(value, "[true, null]");
}

#[test]
fn an_empty_list_is_a_list_of_the_dtype_null() {
    let (dtype, value) = selected(&listed(vec![], None));
    assert_eq!(dtype, DataType::List(Box::new(DataType::Null)));
    assert_eq!(value, "[]");
}

#[test]
fn a_dtype_of_a_list_types_the_elements_as_it_says() {
    let (dtype, value) = selected(&listed(
        vec![integer_literal(1), integer_literal(2)],
        Some(DataType::List(Box::new(DataType::Int8))),
    ));
    assert_eq!(dtype, DataType::List(Box::new(DataType::Int8)));
    assert_eq!(value, "[1, 2]");
    // A string is parsed as the date it names.
    let (dtype, value) = selected(&listed(
        vec![string("2020-01-06")],
        Some(DataType::List(Box::new(DataType::Date))),
    ));
    assert_eq!(dtype, DataType::List(Box::new(DataType::Date)));
    assert_eq!(value, "[2020-01-06]");
    let (dtype, _) = selected(&listed(
        vec![string("2020-01-06T01:02:03")],
        Some(DataType::List(Box::new(DataType::Datetime(
            TimeUnit::Milliseconds,
            None,
        )))),
    ));
    assert_eq!(
        dtype,
        DataType::List(Box::new(DataType::Datetime(TimeUnit::Milliseconds, None)))
    );
}

// `pl.lit(["1", None], dtype=pl.List(pl.Categorical))`, and the same with
// `pl.List(pl.Enum(["1", "3"]))`, give the strings of the list as categories. An `Enum` holds no
// string that is none of its categories, which Python refuses.
#[test]
fn a_list_of_a_categorical_or_an_enum_holds_the_strings_as_categories() {
    let categories = FrozenCategories::new(["1", "3"]).expect("two categories");
    for element in [
        DataType::from_categories(Categories::global()),
        DataType::from_frozen_categories(categories.clone()),
    ] {
        let list = DataType::List(Box::new(element));
        let (dtype, value) = selected(&listed(
            vec![string("1"), null_boolean(), string("3")],
            Some(list.clone()),
        ));
        assert_eq!(dtype, list);
        assert_eq!(value, "[\"1\", null, \"3\"]");
    }
    let other = listed(
        vec![string("zz")],
        Some(DataType::List(Box::new(DataType::from_frozen_categories(
            categories,
        )))),
    );
    assert!(function("polars.lit", &other).is_err());
}

#[test]
fn a_dtype_that_is_not_of_a_list_is_refused_and_so_is_a_value_it_cannot_hold() {
    let scalar = listed(vec![integer_literal(1)], Some(DataType::Int64));
    assert!(function("polars.lit", &scalar).is_err());
    let too_big = listed(
        vec![integer_literal(300)],
        Some(DataType::List(Box::new(DataType::Int8))),
    );
    assert!(function("polars.lit", &too_big).is_err());
    let mixed = listed(
        vec![Argument::Boolean(Some(true)), Argument::Float(1.0)],
        None,
    );
    let refused = function("polars.lit", &mixed).expect_err("a float after a flag");
    assert_eq!(
        refused.to_string(),
        "unexpected value while building Series of type Boolean; found value of type Float64: 1.0\n\nThis error occurred with the following context stack:\n\t[1] while constructing Series 'literal'\n"
    );
}

#[test]
fn a_list_literal_stays_a_scalar_beside_the_rows() {
    let frame = df!("x" => [10_i64, 20, 30]).expect("a table").lazy();
    let built = function(
        "polars.lit",
        &listed(vec![integer_literal(1), integer_literal(2)], None),
    )
    .expect("builds");
    let out = run(frame.select([built.alias("out")]));
    assert_eq!(out.height(), 1, "a list is a scalar, not one value per row");
}

/// The elements of the scalar the list is, as the series Polars holds, selected from a table of one
/// row.
fn elements(items: Vec<Argument>, element: DataType) -> polars::prelude::Series {
    let built = function(
        "polars.lit",
        &listed(items, Some(DataType::List(Box::new(element.clone())))),
    )
    .expect("the list builds");
    let frame = df!("x" => [0_i64]).expect("a table").lazy();
    let out = run(frame.select([built.alias("out")]));
    let value = out.column("out").expect("a column").get(0).expect("a row");
    let polars::prelude::AnyValue::List(series) = value else {
        panic!("a list is a scalar of a list dtype, not {value:?}");
    };
    assert_eq!(series.dtype(), &element);
    series
}

fn refused(items: Vec<Argument>, element: DataType) -> bool {
    function(
        "polars.lit",
        &listed(items, Some(DataType::List(Box::new(element)))),
    )
    .is_err()
}

fn boolean(value: bool) -> Argument {
    Argument::Boolean(Some(value))
}

#[test]
fn a_boolean_is_read_as_the_integer_it_counts_where_the_dtype_is_an_integer() {
    let series = elements(
        vec![boolean(true), integer_literal(2), boolean(false)],
        DataType::Int8,
    );
    assert_eq!(
        series.i8().expect("8-bit").iter().collect::<Vec<_>>(),
        [Some(1), Some(2), Some(0)]
    );
}

#[test]
fn an_integer_a_dtype_cannot_hold_is_refused_and_one_it_holds_at_its_edge_is_not() {
    let int8 = |value| refused(vec![integer_literal(value)], DataType::Int8);
    assert!(!int8(127) && !int8(-128));
    assert!(int8(128) && int8(-129));
    let uint8 = |value| refused(vec![integer_literal(value)], DataType::UInt8);
    assert!(!uint8(0) && !uint8(255));
    assert!(uint8(-1) && uint8(256));
    // A float is no integer, whatever it is.
    assert!(refused(vec![Argument::Float(1.0)], DataType::Int64));
    assert!(refused(vec![Argument::Float(1.5)], DataType::Int8));
}

#[test]
fn an_integer_or_a_boolean_is_read_as_a_float_that_rounds_to_its_dtype() {
    let wide = elements(
        vec![
            integer_literal(16_777_217),
            Argument::Float(0.5),
            boolean(true),
        ],
        DataType::Float32,
    );
    assert_eq!(
        wide.f32().expect("32-bit").iter().collect::<Vec<_>>(),
        [Some(16_777_216.0), Some(0.5), Some(1.0)]
    );
    // Past what 32 bits hold the float is infinite, as Python makes it.
    let over = elements(vec![Argument::Float(1e39)], DataType::Float32);
    assert_eq!(over.f32().expect("32-bit").get(0), Some(f32::INFINITY));
    assert!(refused(vec![string("1")], DataType::Float64));
}

#[test]
fn a_date_a_datetime_and_a_time_are_integers_or_the_strings_they_are_parsed_from_and_never_both() {
    let days = elements(vec![integer_literal(1), boolean(true)], DataType::Date);
    assert_eq!(format!("{}", days.get(0).expect("a day")), "1970-01-02");
    assert_eq!(format!("{}", days.get(1).expect("a day")), "1970-01-02");
    let datetime = elements(
        vec![integer_literal(1)],
        DataType::Datetime(TimeUnit::Microseconds, None),
    );
    assert_eq!(
        format!("{}", datetime.get(0).expect("a `Datetime`")),
        "1970-01-01 00:00:00.000001"
    );
    let offset = elements(
        vec![
            string("2020-01-06T01:02:03+02:00"),
            string("2020-01-06T01:02:03Z"),
        ],
        DataType::Datetime(TimeUnit::Microseconds, None),
    );
    assert_eq!(
        format!("{}", offset.get(0).expect("a `Datetime`")),
        "2020-01-05 23:02:03"
    );
    assert_eq!(
        format!("{}", offset.get(1).expect("a `Datetime`")),
        "2020-01-06 01:02:03"
    );
    // A `Datetime` of a zone, of a time unit other than nanoseconds: a string is parsed in the
    // zone, and a string with an offset names the `Datetime` it does, written in the zone (Python
    // Polars 2.2.0).
    for (said, written) in [
        ("2020-01-06 00:02:03 CET", "2020-01-06T01:02:03+02:00"),
        ("2020-01-06 01:02:03 CET", "2020-01-06T01:02:03"),
        ("2020-01-06 02:02:03 CET", "2020-01-06T01:02:03Z"),
    ] {
        let berlin = elements(
            vec![string(written)],
            DataType::Datetime(
                TimeUnit::Milliseconds,
                TimeZone::opt_try_new(Some("Europe/Berlin")).expect("a zone"),
            ),
        );
        assert_eq!(format!("{}", berlin.get(0).expect("a `Datetime`")), said);
    }
    let named = elements(vec![string("2020-01-06")], DataType::Date);
    assert_eq!(format!("{}", named.get(0).expect("a day")), "2020-01-06");
    assert!(refused(
        vec![integer_literal(1), string("2020-01-06")],
        DataType::Date
    ));
    assert!(refused(vec![string("not a day")], DataType::Date));
    assert!(refused(vec![Argument::Float(0.5)], DataType::Date));
}

/// Python Polars 2.2.0 casts the strings of a list of `Datetime` values strictly: a string that
/// the dtype does not parse, and one that follows another pattern than the first, raise
/// "conversion from `str` to ... failed", and a null stays a null. The outcomes below are what it
/// gave of `pl.lit` of each list given the dtype: a date beside "01/02/2020" or a date and time
/// raise, an offset beside a naive string raises for a naive `Datetime` and a zoned one in either
/// order, "01:02:03" beside "01:02" raises, and "2020-01-06" beside "2020-01-06T01:02:03" is
/// parsed by a naive or a zoned `Datetime`.
#[test]
fn a_string_that_follows_another_pattern_than_the_first_is_refused_not_made_a_null() {
    let berlin = DataType::Datetime(
        TimeUnit::Microseconds,
        TimeZone::opt_try_new(Some("Europe/Berlin")).expect("a zone"),
    );
    let naive = DataType::Datetime(TimeUnit::Microseconds, None);
    let refusals: [(&[&str], &DataType); 16] = [
        (&["2020-01-06", "01/02/2020"], &DataType::Date),
        (&["01/02/2020", "2020-01-06"], &DataType::Date),
        (&["2020-01-06", "2020-01-06T01:02:03"], &DataType::Date),
        (&["2020-01-06T01:02:03", "2020-01-06"], &DataType::Date),
        (&["01:02:03", "01:02"], &DataType::Time),
        (&["01:02", "01:02:03"], &DataType::Time),
        (
            &["2020-01-06T01:02:03+02:00", "2020-01-06T01:02:03"],
            &naive,
        ),
        (
            &["2020-01-06T01:02:03", "2020-01-06T01:02:03+02:00"],
            &naive,
        ),
        (&["2020-01-06", "01/02/2020"], &naive),
        (&["01/02/2020", "2020-01-06"], &naive),
        (
            &["2020-01-06T01:02:03+02:00", "2020-01-06T01:02:03"],
            &berlin,
        ),
        (
            &["2020-01-06T01:02:03", "2020-01-06T01:02:03+02:00"],
            &berlin,
        ),
        (&["2020-01-06", "01/02/2020"], &berlin),
        (&["01/02/2020", "2020-01-06"], &berlin),
        (&["2020-01-06", "x"], &naive),
        (&["2020-01-06", "x"], &berlin),
    ];
    for (strings, element) in refusals {
        let items = strings.iter().map(|written| string(written)).collect();
        assert!(refused(items, element.clone()), "{strings:?} as {element}");
    }
    // What Python reads is read: a date then a `Datetime`, a `Datetime` of a form with a space,
    // `Time` values of one pattern, an offset beside an offset, and a null beside a string.
    let both = elements(
        vec![string("2020-01-06"), string("2020-01-06T01:02:03")],
        naive.clone(),
    );
    assert_eq!(
        format!("{}", both.get(0).expect("a `Datetime`")),
        "2020-01-06 00:00:00"
    );
    assert_eq!(
        format!("{}", both.get(1).expect("a `Datetime`")),
        "2020-01-06 01:02:03"
    );
    let spaced = elements(
        vec![string("2020-01-06 01:02:03"), string("2020-01-06T01:02:03")],
        berlin.clone(),
    );
    assert_eq!(spaced.null_count(), 0);
    let times = elements(vec![string("01:02:03"), string("1:2:3")], DataType::Time);
    assert_eq!(times.null_count(), 0);
    let kept = elements(vec![string("2020-01-06"), null_boolean()], DataType::Date);
    assert_eq!(kept.null_count(), 1);
    assert_eq!(format!("{}", kept.get(0).expect("a day")), "2020-01-06");
}

#[test]
fn a_duration_is_integers_of_its_time_unit_and_no_string_is_parsed_as_one() {
    let micro = elements(
        vec![integer_literal(1)],
        DataType::Duration(TimeUnit::Microseconds),
    );
    assert_eq!(format!("{}", micro.get(0).expect("a length")), "1µs");
    let nano = elements(
        vec![integer_literal(1)],
        DataType::Duration(TimeUnit::Nanoseconds),
    );
    assert_eq!(format!("{}", nano.get(0).expect("a length")), "1ns");
    assert!(refused(
        vec![string("1d")],
        DataType::Duration(TimeUnit::Microseconds)
    ));
}

#[test]
fn a_string_in_a_list_literal_of_durations_is_refused_by_what_the_literal_takes() {
    for (unit, said) in [
        (
            TimeUnit::Milliseconds,
            "a list literal with the inner dtype `Duration(time_unit='ms')` takes integers, not strings",
        ),
        (
            TimeUnit::Microseconds,
            "a list literal with the inner dtype `Duration(time_unit='us')` takes integers, not strings",
        ),
        (
            TimeUnit::Nanoseconds,
            "a list literal with the inner dtype `Duration(time_unit='ns')` takes integers, not strings",
        ),
    ] {
        let given = listed(
            vec![string("x"), null_boolean()],
            Some(DataType::List(Box::new(DataType::Duration(unit)))),
        );
        let refused = function("polars.lit", &given).expect_err("a string as a `Duration`");
        assert_eq!(refused.to_string(), said);
    }
}

#[test]
fn booleans_and_strings_are_held_only_by_their_own_dtype() {
    let booleans = elements(vec![boolean(true), null_boolean()], DataType::Boolean);
    assert_eq!(
        booleans.get(1).expect("a null"),
        polars::prelude::AnyValue::Null
    );
    assert!(refused(vec![integer_literal(1)], DataType::Boolean));
    assert!(refused(vec![integer_literal(1)], DataType::String));
    assert!(refused(vec![boolean(true)], DataType::String));
    let strings = elements(vec![string("a")], DataType::String);
    assert_eq!(strings.str().expect("a string").get(0), Some("a"));
}

#[test]
fn an_integer_or_a_boolean_after_a_float_is_read_as_a_float() {
    let (dtype, value) = selected(&listed(
        vec![Argument::Float(1.5), integer_literal(2), boolean(true)],
        None,
    ));
    assert_eq!(dtype, DataType::List(Box::new(DataType::Float64)));
    assert_eq!(value, "[1.5, 2.0, 1.0]");
    // An integer then a float is no list Python types.
    assert!(
        function(
            "polars.lit",
            &listed(vec![integer_literal(1), Argument::Float(1.5)], None)
        )
        .is_err()
    );
}

#[test]
fn a_boolean_that_is_off_is_zero_beside_floats() {
    let (dtype, value) = selected(&listed(
        vec![Argument::Float(1.5), boolean(false), integer_literal(2)],
        None,
    ));
    assert_eq!(dtype, DataType::List(Box::new(DataType::Float64)));
    assert_eq!(value, "[1.5, 0.0, 2.0]");
}

#[test]
fn an_element_python_cannot_read_is_named_by_the_type_found() {
    for (items, said) in [
        (
            vec![integer_literal(1), string("a")],
            "found value of type String",
        ),
        (
            vec![Argument::Float(1.5), string("a")],
            "found value of type String",
        ),
        (
            vec![string("a"), Argument::Float(1.5)],
            "found value of type Float64",
        ),
        (
            vec![string("a"), boolean(true)],
            "found value of type Boolean",
        ),
        (
            vec![integer_literal(1), Argument::Float(1.5)],
            "found value of type Float64",
        ),
    ] {
        let refused = function("polars.lit", &listed(items, None)).expect_err("a mixed list");
        assert!(refused.to_string().contains(said), "{said}: {refused}");
    }
}

#[test]
fn a_null_beside_elements_of_more_than_one_dtype_is_refused_as_polars_refuses_it() {
    // Python names the dtype it gives the list, the first of `String`, `Float64` and `Int64` that
    // one of the elements has, and the first element of another dtype. Polars raises it as a
    // mismatch of the schema; the message is Polars' own for the list, without the context
    // Polars attaches to an error it raises while it builds a `Series`.
    for (items, said) in [
        (
            vec![
                Argument::Boolean(Some(true)),
                integer_literal(1),
                null_boolean(),
            ],
            "unexpected value while building Series of type Int64; found value of type Boolean: true",
        ),
        (
            vec![null_boolean(), integer_literal(1), Argument::Float(1.5)],
            "unexpected value while building Series of type Float64; found value of type Int64: 1",
        ),
        (
            vec![integer_literal(1), null_boolean(), string("a")],
            "unexpected value while building Series of type String; found value of type Int64: 1",
        ),
        (
            vec![string("a"), null_boolean(), Argument::Float(1.5)],
            "unexpected value while building Series of type String; found value of type Float64: 1.5",
        ),
        (
            vec![string("a"), null_boolean(), Argument::Boolean(Some(true))],
            "unexpected value while building Series of type String; found value of type Boolean: true",
        ),
        (
            vec![
                Argument::Float(1.5),
                null_boolean(),
                Argument::Boolean(Some(true)),
            ],
            "unexpected value while building Series of type Float64; found value of type Boolean: true",
        ),
        (
            vec![
                integer_literal(1),
                Argument::Float(1.5),
                null_boolean(),
                string("a"),
            ],
            "unexpected value while building Series of type String; found value of type Int64: 1",
        ),
    ] {
        let refused =
            function("polars.lit", &listed(items, None)).expect_err("a null beside two dtypes");
        let BuildError::Rejected(rejected) = &refused else {
            panic!("not Polars' error: {refused:?}");
        };
        assert_eq!(rejected.to_string(), said);
        let source = rejected
            .source()
            .and_then(|source| source.downcast_ref::<PolarsError>())
            .expect("the error of Polars");
        assert!(
            matches!(source, PolarsError::SchemaMismatch(_)),
            "{said}: {source:?}"
        );
    }
    // Without the null the same elements are read as one dtype where Python reads them so.
    let (dtype, _) = selected(&listed(vec![integer_literal(1), boolean(true)], None));
    assert_eq!(dtype, DataType::List(Box::new(DataType::Int64)));
}
