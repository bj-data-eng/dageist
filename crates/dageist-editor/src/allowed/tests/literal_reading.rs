//! What an entered string reads as, against independent authorities: the grammar
//! of a JSON number (RFC 8259), the formats Polars lists for parsing a date and
//! the units it lists for a duration, and Polars executed on the same string.

use super::local::read_literal;

use crate::allowed::{Literal, LiteralTarget, Read, Unread};
use dageist_catalog::ValueType;
use dageist_catalog::allowed::Representative;

/// The readings of `text` entered for `target`, each by its literal and the name of its dtype, or
/// by why it is not read.
fn readings(
    text: &str,
    target: LiteralTarget,
) -> Vec<Result<(Literal, Option<&'static str>), Unread>> {
    read_literal(text, target)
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

fn string(value: &str) -> Result<(Literal, Option<&'static str>), Unread> {
    Ok((Literal::String(value.to_owned()), Some("String")))
}

fn integer(value: i64, dtype: &'static str) -> Result<(Literal, Option<&'static str>), Unread> {
    Ok((Literal::Integer(value), Some(dtype)))
}

fn float(value: f64) -> Result<(Literal, Option<&'static str>), Unread> {
    Ok((Literal::Float(value), Some("Float64")))
}

#[test]
fn a_numeric_literal_entered_for_an_expression_reads_as_the_document_writes_it_and_as_a_string() {
    // An integer is the narrowest integer dtype it fits, and a JSON number with a decimal point or
    // an exponent is a float. The string itself is always a reading.
    for (entered, numeric) in [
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
            readings(entered, LiteralTarget::Expression),
            [numeric, string(entered)],
            "{entered}"
        );
    }
}

#[test]
fn white_space_around_a_numeric_literal_is_not_part_of_it_and_the_string_is_kept_as_entered() {
    assert_eq!(
        readings(" 5\t", LiteralTarget::Expression),
        [integer(5, "Int32"), string(" 5\t")]
    );
}

#[test]
fn what_json_does_not_write_as_a_number_is_only_a_string() {
    // A leading zero, a plus, a bare fractional part or exponent, more than one number, and
    // what is no number at all.
    for entered in [
        "01", "+1", ".5", "1.", "1e", "1 2", "1,5", "0x10", "abc", "NaN", "inf", "1_000", "--1",
        "-",
    ] {
        assert_eq!(
            readings(entered, LiteralTarget::Expression),
            [string(entered)],
            "{entered:?}"
        );
    }
}

#[test]
fn an_integer_beyond_what_a_json_number_carries_exactly_reads_as_a_float() {
    // 2^53 - 1 is the largest integer every one of whose predecessors an f64 holds.
    assert_eq!(
        readings("9007199254740991", LiteralTarget::Expression)[0],
        integer(9_007_199_254_740_991, "Int64")
    );
    assert_eq!(
        readings("-9007199254740991", LiteralTarget::Expression)[0],
        integer(-9_007_199_254_740_991, "Int64")
    );
    // The next one, one an i64 holds, and one no i64 holds.
    assert_eq!(
        readings("9007199254740992", LiteralTarget::Expression)[0],
        float(9_007_199_254_740_992.0)
    );
    assert_eq!(
        readings("99999999999999999999", LiteralTarget::Expression)[0],
        float(1e20)
    );
}

#[test]
fn an_empty_string_reads_as_no_value() {
    for entered in [
        LiteralTarget::Expression,
        LiteralTarget::Value(ValueType::Integer),
        LiteralTarget::Value(ValueType::Float),
        LiteralTarget::Value(ValueType::String),
        LiteralTarget::Value(ValueType::Date),
        LiteralTarget::Value(ValueType::Any),
        LiteralTarget::Duration,
        LiteralTarget::Pattern,
        LiteralTarget::Path,
    ] {
        assert!(read_literal("", entered).is_empty(), "{entered:?}");
    }
}

#[test]
fn a_parameter_that_takes_an_integer_reads_one_and_says_why_it_is_not() {
    let integer_target = LiteralTarget::Value(ValueType::Integer);
    assert_eq!(readings("12", integer_target), [integer(12, "Int32")]);
    assert_eq!(
        readings("-3000000000", integer_target),
        [integer(-3_000_000_000, "Int64")]
    );
    for (entered, why) in [
        ("1.5", Unread::NotAnInteger),
        ("1.0", Unread::NotAnInteger),
        ("1e3", Unread::NotAnInteger),
        ("9007199254740992", Unread::AboveMaxSafeInteger),
        ("99999999999999999999", Unread::AboveMaxSafeInteger),
        ("01", Unread::LeadingZero),
        ("abc", Unread::NotNumeric),
        ("1e999", Unread::OutOfRange),
    ] {
        assert_eq!(readings(entered, integer_target), [Err(why)], "{entered}");
    }
}

#[test]
fn a_parameter_that_takes_a_float_reads_an_integer_as_one() {
    let float_target = LiteralTarget::Value(ValueType::Float);
    assert_eq!(readings("2", float_target), [float(2.0)]);
    assert_eq!(readings("2.5", float_target), [float(2.5)]);
    assert_eq!(
        readings("99999999999999999999", float_target),
        [float(1e20)]
    );
    assert_eq!(readings("abc", float_target), [Err(Unread::NotNumeric)]);
    assert_eq!(readings("1e999", float_target), [Err(Unread::OutOfRange)]);
}

#[test]
fn a_parameter_that_takes_a_numeric_or_string_literal_reads_a_numeric_literal_and_then_a_string() {
    assert_eq!(
        readings("7", LiteralTarget::Value(ValueType::Any)),
        [integer(7, "Int32"), string("7")]
    );
    assert_eq!(
        readings("seven", LiteralTarget::Value(ValueType::Any)),
        [string("seven")]
    );
}

#[test]
fn a_parameter_that_takes_a_string_reads_it_as_it_is_even_if_it_is_numeric() {
    assert_eq!(
        readings("7", LiteralTarget::Value(ValueType::String)),
        [string("7")]
    );
    assert_eq!(
        readings("  two words ", LiteralTarget::Value(ValueType::String)),
        [string("  two words ")]
    );
}

#[test]
fn a_path_is_a_string_that_has_no_dtype() {
    assert_eq!(
        readings("data/documents.parquet", LiteralTarget::Path),
        [Ok((
            Literal::String("data/documents.parquet".to_owned()),
            None
        ))]
    );
}

#[test]
fn a_pattern_is_read_as_entered_and_has_no_dtype_even_where_it_is_no_regular_expression_yet() {
    // The parameter reads what is entered as the pattern it is. Whether it is a regular
    // expression is for the step to say where it is built: a Boolean may make it a literal
    // string, and a pattern entered halfway is the person's to finish.
    for entered in [r"\d+", "(?<year>\\d{4})", "(Comp", " ", "12"] {
        assert_eq!(
            readings(entered, LiteralTarget::Pattern),
            [Ok((Literal::String(entered.to_owned()), None))],
            "{entered}"
        );
    }
}

#[test]
fn the_words_that_say_why_a_string_is_not_read_are_those_a_person_reads() {
    for (why, words) in [
        (Unread::NotNumeric, "not an integer or a float"),
        (
            Unread::LeadingZero,
            "an integer or float literal is written without a leading zero",
        ),
        (
            Unread::OutOfRange,
            "the literal is out of range for `Float64`",
        ),
        (Unread::NotAnInteger, "not an integer"),
        (
            Unread::AboveMaxSafeInteger,
            "the integer is too large to be held exactly; write it as a float",
        ),
        (Unread::NotADate("x".to_owned()), "x"),
        (Unread::NotADuration("y".to_owned()), "y"),
        (Unread::NotAListOfOneDtype("z".to_owned()), "z"),
    ] {
        assert_eq!(why.to_string(), words);
    }
}

#[test]
fn the_smallest_and_largest_integers_an_i64_holds_are_read_without_overflowing() {
    // 2^53 - 1 is the largest integer read as one, on either side of zero. The integers beyond it,
    // up to and including the ends of an i64, read as the nearest float. A parameter that takes an
    // integer refuses them.
    let integer_target = LiteralTarget::Value(ValueType::Integer);
    for (entered, nearest) in [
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
                let value: i64 = entered.parse().expect("an integer");
                assert_eq!(
                    readings(entered, LiteralTarget::Expression)[0],
                    integer(value, "Int64")
                );
                assert_eq!(readings(entered, integer_target), [integer(value, "Int64")]);
            }
            Some(value) => {
                assert_eq!(
                    readings(entered, LiteralTarget::Expression)[0],
                    float(value),
                    "{entered}"
                );
                assert_eq!(
                    readings(entered, integer_target),
                    [Err(Unread::AboveMaxSafeInteger)],
                    "{entered}"
                );
                assert_eq!(
                    readings(entered, LiteralTarget::Value(ValueType::Float)),
                    [float(value)]
                );
            }
        }
    }
    // One past either end of an i64 is an integer no i64 holds, and reads the same way.
    assert_eq!(
        readings("-9223372036854775809", LiteralTarget::Expression)[0],
        float(-9_223_372_036_854_775_808.0)
    );
}

fn boolean(value: bool) -> Result<(Literal, Option<&'static str>), Unread> {
    Ok((Literal::Boolean(value), Some("Boolean")))
}

fn list(
    items: Vec<Literal>,
    dtype: &'static str,
) -> Result<(Literal, Option<&'static str>), Unread> {
    Ok((Literal::List(items), Some(dtype)))
}

#[test]
fn a_boolean_entered_as_python_writes_it_reads_as_a_boolean_and_as_a_string() {
    for (entered, value) in [("True", true), ("False", false), (" True\t", true)] {
        assert_eq!(
            readings(entered, LiteralTarget::Expression),
            [boolean(value), string(entered)],
            "{entered:?}"
        );
        assert_eq!(
            readings(entered, LiteralTarget::Value(ValueType::Any)),
            [boolean(value), string(entered)],
            "{entered:?}"
        );
        assert_eq!(
            readings(entered, LiteralTarget::Value(ValueType::AnyOrList)),
            [boolean(value), string(entered)],
            "{entered:?}"
        );
    }
}

#[test]
fn a_word_that_python_does_not_write_as_a_boolean_is_only_a_string() {
    // The text form of a document reads these two words and no other case of them.
    for entered in [
        "true",
        "false",
        "TRUE",
        "Yes",
        "None",
        "True False",
        "1 True",
    ] {
        assert_eq!(
            readings(entered, LiteralTarget::Expression),
            [string(entered)],
            "{entered:?}"
        );
    }
}

#[test]
fn a_parameter_that_takes_one_type_of_value_reads_no_boolean() {
    assert_eq!(
        readings("True", LiteralTarget::Value(ValueType::Integer)),
        [Err(Unread::NotNumeric)]
    );
    assert_eq!(
        readings("True", LiteralTarget::Value(ValueType::String)),
        [string("True")]
    );
}

#[test]
fn a_list_of_literals_reads_as_the_list_python_makes_of_them_and_as_a_string() {
    let items = |written: &str| match readings(written, LiteralTarget::Expression)
        .into_iter()
        .next()
        .expect("a reading")
    {
        Ok((Literal::List(items), _)) => items,
        other => panic!("{written}: {other:?}"),
    };
    assert_eq!(
        readings("[1, 2, 3]", LiteralTarget::Expression),
        [
            list(
                vec![
                    Literal::Integer(1),
                    Literal::Integer(2),
                    Literal::Integer(3)
                ],
                "List(Int64)"
            ),
            string("[1, 2, 3]")
        ]
    );
    assert_eq!(
        items(r#" [ "a" , 'b\'c', "d\n" ] "#),
        [
            Literal::String("a".to_owned()),
            Literal::String("b'c".to_owned()),
            Literal::String("d\n".to_owned())
        ]
    );
    assert_eq!(
        items("[True, False,]"),
        [Literal::Boolean(true), Literal::Boolean(false)]
    );
    assert_eq!(
        items("[2.5, 1, -3e2]"),
        [
            Literal::Float(2.5),
            Literal::Integer(1),
            Literal::Float(-300.0)
        ]
    );
    assert_eq!(items("[]"), []);
    assert_eq!(items(r#"["a,b", "]"]"#).len(), 2);
}

#[test]
fn a_list_literal_has_the_dtype_python_gives_its_items() {
    let dtype = |written: &str| {
        readings(written, LiteralTarget::Expression)[0]
            .as_ref()
            .expect("read")
            .1
    };
    assert_eq!(dtype("[1, 2]"), Some("List(Int64)"));
    assert_eq!(dtype("[2.5, 1, True]"), Some("List(Float64)"));
    assert_eq!(dtype(r#"["a", "b"]"#), Some("List(String)"));
    assert_eq!(dtype("[True, False]"), Some("List(Boolean)"));
    assert_eq!(dtype("[]"), Some("List(Null)"));
}

#[test]
fn a_list_python_cannot_read_as_one_dtype_is_refused_with_its_words() {
    for entered in [r#"[1, "a"]"#, r#"["a", 1]"#, "[True, 1]", "[1, 2.5]"] {
        let found = readings(entered, LiteralTarget::Expression);
        let [Err(Unread::NotAListOfOneDtype(words)), read] = found.as_slice() else {
            panic!("{entered}: {found:?}");
        };
        assert!(
            words.starts_with("unexpected value while building Series of type"),
            "{words}"
        );
        assert_eq!(read, &string(entered), "{entered}");
    }
}

#[test]
fn what_is_in_square_brackets_but_is_no_list_of_literals_is_only_a_string() {
    for entered in [
        "[1, 2",
        "1, 2]",
        "[[1]]",
        "[a]",
        "[1 2]",
        "[1,, 2]",
        "[,]",
        "[,1]",
        r#"["a]"#,
        r#"["a" "b"]"#,
        r#"["\q"]"#,
        "[None]",
        "[01]",
        "[1] ",
        "[aeiou]",
    ] {
        let found = readings(entered, LiteralTarget::Expression);
        if entered == "[1] " {
            assert!(matches!(found[0], Ok((Literal::List(_), _))), "{entered}");
        } else {
            assert_eq!(found, [string(entered)], "{entered:?}");
        }
    }
}

#[test]
fn only_a_parameter_that_takes_a_list_reads_one() {
    let written = "[1, 2]";
    assert!(matches!(
        readings(written, LiteralTarget::Value(ValueType::AnyOrList))[0],
        Ok((Literal::List(_), _))
    ));
    for entered in [
        LiteralTarget::Value(ValueType::Any),
        LiteralTarget::Value(ValueType::String),
        LiteralTarget::Pattern,
        LiteralTarget::Path,
    ] {
        assert!(
            readings(written, entered)
                .iter()
                .all(|reading| !matches!(reading, Ok((Literal::List(_), _)))),
            "{entered:?}"
        );
    }
    assert_eq!(
        readings(written, LiteralTarget::Value(ValueType::Integer)),
        [Err(Unread::NotNumeric)]
    );
}

#[test]
fn a_boolean_and_a_list_are_shown_as_python_writes_them() {
    assert_eq!(Literal::Boolean(true).shown(), "True");
    assert_eq!(Literal::Boolean(false).shown(), "False");
    assert_eq!(
        Literal::List(vec![
            Literal::Integer(1),
            Literal::Float(2.0),
            Literal::String("a\"b".to_owned()),
            Literal::Boolean(true)
        ])
        .shown(),
        r#"[1, 2.0, "a\"b", True]"#
    );
    assert_eq!(Literal::List(Vec::new()).shown(), "[]");
}

#[test]
fn a_boolean_and_a_list_make_the_literal_a_document_holds_and_a_list_of_lists_is_refused() {
    use crate::document::literal_expression;
    use dageist_engine_contract::Value;

    let held = |literal: &Literal| {
        let made = literal_expression(literal).expect("a literal the catalogue takes");
        let dageist_engine_contract::Root::Call(call) = made.root() else {
            panic!("a call starts it");
        };
        call.argument("value").cloned()
    };
    assert_eq!(
        held(&Literal::Boolean(false)),
        Some(Value::Boolean(Some(false)))
    );
    assert_eq!(
        held(&Literal::List(vec![
            Literal::Integer(1),
            Literal::String("a".to_owned())
        ])),
        Some(Value::List(vec![
            Value::Integer(1),
            Value::String("a".to_owned())
        ]))
    );
    literal_expression(&Literal::List(vec![Literal::List(Vec::new())]))
        .expect_err("a list holds no list");
}
