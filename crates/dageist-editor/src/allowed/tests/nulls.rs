//! What the tables and the offers say of the nulls, checks and casts, against what Polars
//! does when its own API is called straight, which is the oracle of each test.

use super::local::offer;

use crate::allowed::{After, Chosen, Ending, InsertionPoint, Verdict};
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
fn a_fill_is_offered_with_a_strategy_and_no_value_and_with_a_value_and_no_strategy() {
    let insertion_point = select_after(Representative::Int64);
    let by_value = offer(
        entry("Expr.fill_null"),
        &insertion_point,
        &Chosen::default().with_arguments(&[("value", Representative::Int64)]),
    );
    assert_eq!(
        result_of(&by_value).as_deref(),
        Some("Int64"),
        "{by_value:?}"
    );
    let by_strategy = offer(
        entry("Expr.fill_null"),
        &insertion_point,
        &Chosen::default().with_options(&[("strategy", "forward")]),
    );
    assert_eq!(
        result_of(&by_strategy).as_deref(),
        Some("Int64"),
        "{by_strategy:?}"
    );
    // No choice made is judged for some value that fits.
    assert!(
        offer(
            entry("Expr.fill_null"),
            &insertion_point,
            &Chosen::default()
        )
        .is_allowed()
    );
}

#[test]
fn a_strategy_that_some_dtype_runs_is_not_refused_when_no_dtype_is_asked_of() {
    // The options name no dtype. Their check thus accepts each strategy that Polars executes on
    // some dtype. An example is `mean`, for a numeric column.
    assert!(options(entry("Expr.fill_null"), &[("strategy", "mean")]).is_ok());
    assert!(options(entry("Expr.fill_null"), &[("strategy", "forward")]).is_ok());
}

#[test]
fn a_cast_given_no_dtype_gives_no_dtype_and_is_not_known_to_end_a_predicate() {
    // The dtype table measured a cast to the dtype it follows; what a cast gives is what it is
    // told, so until it is told no dtype is said of it.
    let insertion_point = at(
        Context::step(Outer::Filter),
        Representative::Int64,
        ResultLength::FrameLength,
    );
    let told_nothing = offer(entry("Expr.cast"), &insertion_point, &Chosen::default());
    assert_eq!(
        result_of(&told_nothing).as_deref(),
        None,
        "{told_nothing:?}"
    );
    assert!(matches!(
        told_nothing
            .allowance()
            .map(|allowance| allowance.can_end()),
        Some(Ending::NotKnown(_))
    ));
    let boolean = offer(
        entry("Expr.cast"),
        &insertion_point,
        &Chosen::default().with_options(&[("dtype", "Boolean")]),
    );
    assert_eq!(
        result_of(&boolean).as_deref(),
        Some("Boolean"),
        "{boolean:?}"
    );
}

#[test]
fn a_strict_replacement_to_a_dtype_no_class_stands_for_gives_no_dtype() {
    // What a strict replacement gives is the dtype it is told to return, where a class is the
    // dtype's: a word that is no class is a dtype the walk holds no class of, so it says no dtype
    // of the result.
    let insertion_point = at(
        Context::step(Outer::Select),
        Representative::Int64,
        ResultLength::FrameLength,
    );
    let told = |word: &str| {
        let options = [("return_dtype", word)];
        let chosen = Chosen::default().with_options(&options);
        result_of(&offer(
            entry("Expr.replace_strict"),
            &insertion_point,
            &chosen,
        ))
    };
    assert_eq!(told("Boolean").as_deref(), Some("Boolean"));
    assert_eq!(told("Binary").as_deref(), Some("Binary"));
    assert_eq!(told("Categorical"), None);
}

#[test]
fn a_test_for_nan_of_a_float_is_a_boolean_that_may_end_a_filters_predicate() {
    let insertion_point = at(
        Context::step(Outer::Filter),
        Representative::Float64,
        ResultLength::FrameLength,
    );
    let verdict = offer(entry("Expr.is_nan"), &insertion_point, &Chosen::default());
    assert_eq!(
        verdict.allowance().map(|allowance| allowance.can_end()),
        Some(&Ending::Allowed),
        "{verdict:?}"
    );
    let count = offer(
        entry("Expr.null_count"),
        &at(
            Context::step(Outer::Filter),
            Representative::Float64,
            ResultLength::FrameLength,
        ),
        &Chosen::default(),
    );
    assert!(
        count
            .allowance()
            .is_some_and(|allowance| matches!(allowance.can_end(), Ending::Refused(_))),
        "a count of nulls is no Boolean: {count:?}"
    );
}
