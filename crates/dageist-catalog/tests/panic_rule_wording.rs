//! The recorded list and array refusals use only catalogue eligibility and neutral dtypes.

use dageist_catalog::allowed::table::{DTYPES, OPTIONS};
use dageist_catalog::allowed::{Reason, forbids_receiver, recorded_refusal};
use dageist_engine_contract::{Dtype, RefusalSource, Rule, Stage};

/// The outcome the table `text` records for the combination that begins with `key`, where one
/// line begins so.
fn recorded(text: &str, key: &str) -> String {
    let mut lines = text
        .lines()
        .filter(|line| line.starts_with(&format!("{key} | ")));
    let line = lines.next().unwrap_or_else(|| panic!("no line for {key}"));
    assert!(lines.next().is_none(), "two lines for {key}");
    line.rsplit(" | ").next().expect("an outcome").to_owned()
}

#[test]
fn an_unimplemented_array_element_names_the_element_and_operation() {
    let dtype = Dtype::Array(Box::new(Dtype::String), 2);
    for (entry, expected) in [
        ("Expr.arr.min", "`arr.min` of an `Array` of `String`"),
        ("Expr.arr.max", "`arr.max` of an `Array` of `String`"),
        ("Expr.reverse", "`reverse` of an `Array` of `String`"),
    ] {
        let (rule, reason) = forbids_receiver(entry, &dtype).expect("the element is refused");
        assert_eq!(rule, Rule::ElementDtypeIsImplemented);
        assert_eq!(reason, expected);
    }
}

#[test]
fn a_mean_of_float16_list_elements_names_the_element() {
    let dtype = Dtype::List(Box::new(Dtype::Float16));
    let (rule, reason) =
        forbids_receiver("Expr.list.mean", &dtype).expect("the element is refused");
    assert_eq!(rule, Rule::ElementDtypeIsImplemented);
    assert_eq!(reason, "`list.mean` of a `List` of `Float16`");
}

#[test]
fn the_tables_record_a_receiver_that_panics_as_the_name_of_the_rule_alone() {
    // The case line shows the method and the dtype it follows, so the line says no more.
    for (key, rule) in [
        (
            "Expr.arr.max | - | Array(Boolean, 2) | -",
            "element-dtype-is-implemented",
        ),
        (
            "Expr.arr.min | - | Array(String, 2) | -",
            "element-dtype-is-implemented",
        ),
        (
            "Expr.reverse | - | Array(Date, 2) | -",
            "element-dtype-is-implemented",
        ),
        (
            "Expr.list.mean | - | List(Float16) | -",
            "element-dtype-is-implemented",
        ),
        (
            "Expr.rolling_mean_by | by | Struct(x: Int64, y: String) | Boolean",
            "rolling-values-are-not-a-struct",
        ),
    ] {
        assert_eq!(
            recorded(DTYPES, key),
            format!("refused rows: {rule}"),
            "{key}"
        );
    }
    assert_eq!(
        recorded(
            OPTIONS,
            "Expr.rolling_mean | Struct(x: Int64, y: String) | center=false"
        ),
        "refused rows: rolling-values-are-not-a-struct"
    );
}

#[test]
fn a_line_that_is_the_name_of_a_rule_alone_is_that_rule_raised_alone() {
    let refusal = recorded_refusal(&Reason {
        stage: Stage::Rows,
        text: "element-dtype-is-implemented".to_owned(),
    });
    assert_eq!(
        refusal.source(),
        RefusalSource::Rule(Rule::ElementDtypeIsImplemented)
    );
    assert_eq!(
        refusal.reason(),
        "On an `Array`, `arr.min`, `arr.max` and `reverse` need an integer or float inner dtype; `list.mean` takes no `List(Float16)`; and `list.set_union` and the other set methods take no inner dtypes with a `Struct` supertype, nor `Null` beside `Null`, `List` or `Array`. Cast the inner dtype."
    );
    let refusal = recorded_refusal(&Reason {
        stage: Stage::Rows,
        text: "rolling-values-are-not-a-struct".to_owned(),
    });
    assert_eq!(
        refusal.source(),
        RefusalSource::Rule(Rule::RollingValuesAreNotAStruct)
    );
    assert_eq!(
        refusal.reason(),
        "`rolling_mean`, `rolling_median`, `rolling_quantile`, `rolling_std` and `rolling_var`, and their `_by` forms, do not take a `Struct`. Apply it to a field, as `struct.field(\"<name>\")` does, or to another column."
    );
}
