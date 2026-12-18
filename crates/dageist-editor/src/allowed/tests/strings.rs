//! What the tables and the offers say of the `str` methods, against what Polars does when its
//! own API is called straight, which is the oracle of each test.

use super::local::{fit, offer};

use crate::allowed::{
    After, ArgumentSlot, Candidate, Chosen, InsertionPoint, Literal, Slot, Verdict,
};
use dageist_catalog::allowed::Representative;
use dageist_catalog::allowed::{Context, Outer, ResultLength, options};

fn entry(id: &str) -> &'static dageist_catalog::Entry {
    dageist_catalog::entry(id).unwrap_or_else(|| panic!("no entry {id}"))
}

fn at(context: Context, dtype: Representative, result_length: ResultLength) -> InsertionPoint {
    InsertionPoint::new(
        context,
        After::Value {
            dtype,
            result_length,
        },
    )
}

fn select_after(dtype: Representative) -> InsertionPoint {
    at(
        Context::step(Outer::Select),
        dtype,
        ResultLength::FrameLength,
    )
}

fn result_of(verdict: &Verdict) -> Option<String> {
    verdict
        .allowance()
        .and_then(|allowance| allowance.result())
        .map(ToString::to_string)
}

#[test]
fn a_split_gives_many_lists_of_strings_and_a_join_gives_one_string() {
    let insertion_point = select_after(Representative::String);
    let split = offer(
        entry("Expr.str.split"),
        &insertion_point,
        &Chosen::default().with_arguments(&[("by", Representative::String)]),
    );
    assert_eq!(
        result_of(&split).as_deref(),
        Some("List(String)"),
        "{split:?}"
    );
    assert_eq!(
        split
            .allowance()
            .map(crate::allowed::Allowance::result_length),
        Some(ResultLength::FrameLength)
    );
    let join = offer(entry("Expr.str.join"), &insertion_point, &Chosen::default());
    assert_eq!(result_of(&join).as_deref(), Some("String"), "{join:?}");
    // One value for the rows: an aggregation, which Polars may hold beside a column in a select and
    // not in a join's own key.
    assert_eq!(
        join.allowance()
            .map(crate::allowed::Allowance::result_length),
        Some(ResultLength::Scalar)
    );
}

#[test]
fn a_split_is_offered_by_a_pattern_and_by_a_literal_string_and_with_either_boolean_beside_them() {
    assert!(options(entry("Expr.str.split"), &[("literal", "true")]).is_ok());
    let by_a_pattern = options(entry("Expr.str.split"), &[("literal", "false")]);
    assert!(by_a_pattern.is_ok(), "{by_a_pattern:?}");
    for pair in [
        [("inclusive", "true"), ("literal", "true")],
        [("inclusive", "true"), ("literal", "false")],
        [("literal", "false"), ("strict", "false")],
    ] {
        let verdict = options(entry("Expr.str.split"), &pair);
        assert!(verdict.is_ok(), "{pair:?}: {verdict:?}");
    }
}

#[test]
fn a_string_a_join_makes_may_be_in_a_select_beside_a_column_and_not_as_a_joins_own_key() {
    let key = offer(
        entry("Expr.str.join"),
        &at(
            Context::step(Outer::JoinLeft),
            Representative::String,
            ResultLength::FrameLength,
        ),
        &Chosen::default(),
    );
    // A join key is elementwise, and a join of the values is an aggregation: the walk holds the
    // key to it; the entry itself may stand, as `sum` may.
    let sum = offer(
        entry("Expr.sum"),
        &at(
            Context::step(Outer::JoinLeft),
            Representative::Int64,
            ResultLength::FrameLength,
        ),
        &Chosen::default(),
    );
    assert_eq!(key.is_allowed(), sum.is_allowed(), "{key:?} {sum:?}");
}

/// What a literal given as the argument `parameter` of `id` after a string gives, as the offers
/// say.
fn given_a_literal(id: &str, parameter: &'static str, literal: Literal) -> Option<String> {
    let insertion_point = InsertionPoint::new(
        Context::step(Outer::Select),
        After::Value {
            dtype: Representative::String,
            result_length: ResultLength::FrameLength,
        },
    );
    let slot = Slot::new(
        None,
        Some(ArgumentSlot::new(entry(id), parameter, insertion_point)),
    )
    .expect("a slot");
    let found = fit(&Candidate::Literal(literal), &slot).expect("a class");
    let allowance = found.verdict().allowance().expect("the tables allow it");
    allowance.result().map(|result| result.to_string())
}

#[test]
fn an_integer_literal_given_as_a_count_is_that_dtype_and_a_string_is_what_the_call_gives() {
    for (id, parameter) in [
        ("Expr.str.head", "n"),
        ("Expr.str.tail", "n"),
        ("Expr.str.slice", "offset"),
        ("Expr.str.pad_start", "length"),
        ("Expr.str.zfill", "length"),
    ] {
        assert_eq!(
            given_a_literal(id, parameter, Literal::Integer(3)).as_deref(),
            Some("String"),
            "{id}"
        );
    }
}

#[test]
fn a_call_whose_pattern_names_the_fields_it_gives_gives_no_dtype_until_it_is_told_the_pattern() {
    let insertion_point = select_after(Representative::String);
    let told = |pattern: &'static str| {
        offer(
            entry("Expr.str.extract_groups"),
            &insertion_point,
            &Chosen::default().with_patterns(&[("pattern", pattern)]),
        )
    };
    // The dtype table measured one pattern, whose fields are not the call's.
    let untold = offer(
        entry("Expr.str.extract_groups"),
        &insertion_point,
        &Chosen::default(),
    );
    assert!(untold.is_allowed(), "{untold:?}");
    assert_eq!(result_of(&untold).as_deref(), None);
    // Told the pattern, it gives the struct Polars works out of its groups.
    assert_eq!(
        result_of(&told("(?<year>\\d{4})-(\\d{2})")).as_deref(),
        Some("Struct(year: String, 2: String)")
    );
    assert_eq!(
        result_of(&told("(a)")).as_deref(),
        Some("Struct(1: String)")
    );
    assert_eq!(result_of(&told("a")).as_deref(), Some("Struct()"));
    let class = told("(a)")
        .allowance()
        .and_then(|allowance| allowance.result())
        .and_then(|result| result.class());
    assert_eq!(class, Some(Representative::Struct));
    // The methods that do not name the fields of their result give what the table says, whatever
    // pattern they are told.
    let extracted = offer(
        entry("Expr.str.extract"),
        &insertion_point,
        &Chosen::default().with_patterns(&[("pattern", "(a)")]),
    );
    assert_eq!(result_of(&extracted).as_deref(), Some("String"));
}

#[test]
fn the_options_of_the_methods_that_take_a_pattern_are_free_beside_each_other() {
    for (id, pair) in [
        (
            "Expr.str.contains",
            [("literal", "true"), ("strict", "false")],
        ),
        (
            "Expr.str.contains",
            [("literal", "false"), ("strict", "true")],
        ),
        ("Expr.str.find", [("literal", "true"), ("strict", "true")]),
    ] {
        let verdict = options(entry(id), &pair);
        assert!(verdict.is_ok(), "{id} {pair:?}: {verdict:?}");
    }
    for id in [
        "Expr.str.count_matches",
        "Expr.str.replace",
        "Expr.str.replace_all",
    ] {
        for word in ["true", "false"] {
            assert!(
                options(entry(id), &[("literal", word)]).is_ok(),
                "{id} {word}"
            );
        }
    }
}

#[test]
fn an_integer_parsed_from_a_string_is_refused_for_a_dtype_that_is_no_integer() {
    let insertion_point = select_after(Representative::String);
    for word in ["Boolean", "Date", "Float64", "String"] {
        let verdict = offer(
            entry("Expr.str.to_integer"),
            &insertion_point,
            &Chosen::default().with_options(&[("dtype", word)]),
        );
        assert!(verdict.allowance().is_none(), "{word}: {verdict:?}");
    }
    let verdict = offer(
        entry("Expr.str.to_integer"),
        &insertion_point,
        &Chosen::default().with_options(&[("dtype", "Int8")]),
    );
    assert!(verdict.allowance().is_some(), "{verdict:?}");
}
