//! What a typed text reads as, against independent authorities: the grammar of
//! a JSON number (RFC 8259), the formats Polars lists for reading a date and the
//! units it lists for a duration, and Polars run on the same text.

use super::local::read_typed;

use crate::allowed::{Literal, Read, Typed, Unread};
use dageist_catalog::ValueType;
use dageist_catalog::allowed::Representative;

/// The readings of `text` typed into `typed`, each by its literal and the name of its dtype, or
/// by why it is not read.
fn readings(text: &str, typed: Typed) -> Vec<Result<(Literal, Option<&'static str>), Unread>> {
    read_typed(text, typed)
        .into_iter()
        .map(|reading| {
            reading.map(|read: Read| {
                (
                    read.literal().clone(),
                    read.dtype().map(Representative::name),
                )
            })
        })
        .collect()
}

fn text(value: &str) -> Result<(Literal, Option<&'static str>), Unread> {
    Ok((Literal::String(value.to_owned()), Some("String")))
}

fn integer(value: i64, dtype: &'static str) -> Result<(Literal, Option<&'static str>), Unread> {
    Ok((Literal::Integer(value), Some(dtype)))
}

fn float(value: f64) -> Result<(Literal, Option<&'static str>), Unread> {
    Ok((Literal::Float(value), Some("Float64")))
}

#[test]
fn a_number_typed_into_an_expression_reads_as_the_document_writes_it_and_as_text() {
    // A whole number is the narrowest integer it fits, a number with a fraction or an exponent
    // is a float, and the text itself is always a reading.
    for (typed, number) in [
        ("12", integer(12, "Int32")),
        ("-5", integer(-5, "Int32")),
        ("0", integer(0, "Int32")),
        ("3000000000", integer(3_000_000_000, "Int64")),
        ("1.5", float(1.5)),
        ("-0.25", float(-0.25)),
        ("1.0", float(1.0)),
        ("1e3", float(1000.0)),
        ("2.5E-1", float(0.25)),
    ] {
        assert_eq!(
            readings(typed, Typed::Expression),
            [number, text(typed)],
            "{typed}"
        );
    }
}

#[test]
fn white_space_around_a_number_is_not_part_of_it_and_the_text_is_kept_as_typed() {
    assert_eq!(
        readings(" 5\t", Typed::Expression),
        [integer(5, "Int32"), text(" 5\t")]
    );
}

#[test]
fn what_json_does_not_write_as_a_number_is_only_text() {
    // A leading zero, a plus, a bare fraction or exponent, a number that is more than one, and
    // what is no number at all.
    for typed in [
        "01", "+1", ".5", "1.", "1e", "1 2", "1,5", "0x10", "abc", "NaN", "inf", "1_000", "--1",
        "-",
    ] {
        assert_eq!(
            readings(typed, Typed::Expression),
            [text(typed)],
            "{typed:?}"
        );
    }
}

#[test]
fn a_whole_number_past_what_a_json_number_carries_exactly_reads_as_a_number_with_a_fraction() {
    // 2^53 - 1 is the largest whole number every one of whose predecessors an f64 holds.
    assert_eq!(
        readings("9007199254740991", Typed::Expression)[0],
        integer(9_007_199_254_740_991, "Int64")
    );
    assert_eq!(
        readings("-9007199254740991", Typed::Expression)[0],
        integer(-9_007_199_254_740_991, "Int64")
    );
    // The next one, one an i64 holds, and one no i64 holds.
    assert_eq!(
        readings("9007199254740992", Typed::Expression)[0],
        float(9_007_199_254_740_992.0)
    );
    assert_eq!(
        readings("99999999999999999999", Typed::Expression)[0],
        float(1e20)
    );
}

#[test]
fn nothing_typed_reads_as_nothing() {
    for typed in [
        Typed::Expression,
        Typed::Value(ValueType::Integer),
        Typed::Value(ValueType::Float),
        Typed::Value(ValueType::String),
        Typed::Value(ValueType::Date),
        Typed::Value(ValueType::Any),
        Typed::Duration,
        Typed::Pattern,
        Typed::Path,
    ] {
        assert!(read_typed("", typed).is_empty(), "{typed:?}");
    }
}

#[test]
fn a_slot_that_takes_a_whole_number_reads_one_and_says_why_it_is_not() {
    let whole = Typed::Value(ValueType::Integer);
    assert_eq!(readings("12", whole), [integer(12, "Int32")]);
    assert_eq!(
        readings("-3000000000", whole),
        [integer(-3_000_000_000, "Int64")]
    );
    for (typed, why) in [
        ("1.5", Unread::NotAWholeNumber),
        ("1.0", Unread::NotAWholeNumber),
        ("1e3", Unread::NotAWholeNumber),
        ("9007199254740992", Unread::TooLargeForAWholeNumber),
        ("99999999999999999999", Unread::TooLargeForAWholeNumber),
        ("01", Unread::LeadingZero),
        ("abc", Unread::NotANumber),
        ("1e999", Unread::OutOfRange),
    ] {
        assert_eq!(readings(typed, whole), [Err(why)], "{typed}");
    }
}

#[test]
fn a_slot_that_takes_a_number_with_a_fraction_reads_a_whole_number_as_one() {
    let number = Typed::Value(ValueType::Float);
    assert_eq!(readings("2", number), [float(2.0)]);
    assert_eq!(readings("2.5", number), [float(2.5)]);
    assert_eq!(readings("99999999999999999999", number), [float(1e20)]);
    assert_eq!(readings("abc", number), [Err(Unread::NotANumber)]);
    assert_eq!(readings("1e999", number), [Err(Unread::OutOfRange)]);
}

#[test]
fn a_slot_that_takes_a_number_or_text_reads_a_number_and_then_text() {
    assert_eq!(
        readings("7", Typed::Value(ValueType::Any)),
        [integer(7, "Int32"), text("7")]
    );
    assert_eq!(
        readings("seven", Typed::Value(ValueType::Any)),
        [text("seven")]
    );
}

#[test]
fn a_slot_that_takes_text_reads_it_as_it_is_even_if_it_is_a_number() {
    assert_eq!(readings("7", Typed::Value(ValueType::String)), [text("7")]);
    assert_eq!(
        readings("  two words ", Typed::Value(ValueType::String)),
        [text("  two words ")]
    );
}

#[test]
fn a_path_is_text_that_has_no_dtype() {
    assert_eq!(
        readings("data/documents.parquet", Typed::Path),
        [Ok((
            Literal::String("data/documents.parquet".to_owned()),
            None
        ))]
    );
}

#[test]
fn a_pattern_is_read_as_typed_and_has_no_dtype_even_where_it_is_no_regular_expression_yet() {
    // The slot reads what is typed as the pattern it is. Whether it is a regular expression
    // is for the step to say where it is built: a flag may make it plain text, and a pattern
    // typed halfway is the person's to finish.
    for typed in [r"\d+", "(?<year>\\d{4})", "(Comp", " ", "12"] {
        assert_eq!(
            readings(typed, Typed::Pattern),
            [Ok((Literal::String(typed.to_owned()), None))],
            "{typed}"
        );
    }
}

#[test]
fn the_words_that_say_why_a_text_is_not_read_are_those_a_person_reads() {
    for (why, words) in [
        (Unread::NotANumber, "not a number"),
        (Unread::LeadingZero, "a number has no leading zero"),
        (Unread::OutOfRange, "the number is too large"),
        (Unread::NotAWholeNumber, "not a whole number"),
        (
            Unread::TooLargeForAWholeNumber,
            "the whole number is too large to be written exactly; write it with a fraction",
        ),
        (Unread::NotADate("x".to_owned()), "x"),
        (Unread::NotADuration("y".to_owned()), "y"),
    ] {
        assert_eq!(why.to_string(), words);
    }
}

#[test]
fn the_smallest_and_largest_whole_numbers_an_i64_holds_are_read_without_overflowing() {
    // 2^53 - 1 is the largest whole number read as one, on either side of zero; the numbers
    // beyond it, up to and including the ends of an i64, read as the number with a fraction
    // nearest to them, and a slot that takes a whole number refuses them.
    let whole = Typed::Value(ValueType::Integer);
    for (typed, nearest) in [
        ("9007199254740991", None),
        ("-9007199254740991", None),
        ("9007199254740992", Some(9_007_199_254_740_992.0)),
        ("-9007199254740992", Some(-9_007_199_254_740_992.0)),
        ("9223372036854775807", Some(9_223_372_036_854_775_808.0)),
        ("-9223372036854775807", Some(-9_223_372_036_854_775_808.0)),
        ("-9223372036854775808", Some(-9_223_372_036_854_775_808.0)),
    ] {
        match nearest {
            None => {
                let value: i64 = typed.parse().expect("a whole number");
                assert_eq!(
                    readings(typed, Typed::Expression)[0],
                    integer(value, "Int64")
                );
                assert_eq!(readings(typed, whole), [integer(value, "Int64")]);
            }
            Some(value) => {
                assert_eq!(
                    readings(typed, Typed::Expression)[0],
                    float(value),
                    "{typed}"
                );
                assert_eq!(
                    readings(typed, whole),
                    [Err(Unread::TooLargeForAWholeNumber)],
                    "{typed}"
                );
                assert_eq!(
                    readings(typed, Typed::Value(ValueType::Float)),
                    [float(value)]
                );
            }
        }
    }
    // One past either end of an i64 is a whole number no i64 holds, and reads the same way.
    assert_eq!(
        readings("-9223372036854775809", Typed::Expression)[0],
        float(-9_223_372_036_854_775_808.0)
    );
}
