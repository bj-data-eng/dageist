//! The recorded list and array refusals use only catalogue eligibility and neutral dtypes.

use dageist_catalog::allowed::table::{DtypeLine, OptionLine, Tables};
use dageist_catalog::allowed::{Reason, forbids_receiver, recorded_refusal};
use dageist_engine_contract::{Dtype, RefusalSource, Rule, Stage};

/// The outcome the table of the lines `lines` records for the combination that begins with `key`,
/// where one line begins so.
fn recorded(lines: &[String], key: &str) -> String {
    let mut lines = lines
        .iter()
        .filter(|line| line.starts_with(&format!("{key} | ")));
    let line = lines.next().unwrap_or_else(|| panic!("no line for {key}"));
    assert!(lines.next().is_none(), "two lines for {key}");
    line.rsplit(" | ").next().expect("an outcome").to_owned()
}

#[test]
fn a_receiver_that_polars_panics_on_is_refused_by_the_rule_alone() {
    // The dtype at fault is the receiver's, which the case line shows beside the method.
    for (entry, dtype) in [
        ("Expr.arr.min", Dtype::Array(Box::new(Dtype::String), 2)),
        ("Expr.arr.max", Dtype::Array(Box::new(Dtype::Boolean), 3)),
        ("Expr.reverse", Dtype::Array(Box::new(Dtype::Date), 2)),
        ("Expr.list.mean", Dtype::List(Box::new(Dtype::Float16))),
    ] {
        assert_eq!(
            forbids_receiver(entry, &dtype),
            Some(Rule::ElementDtypeIsImplemented),
            "{entry}"
        );
    }
    // The inner dtypes Polars has a kernel for are not refused.
    for (entry, dtype) in [
        ("Expr.arr.max", Dtype::Array(Box::new(Dtype::Int64), 2)),
        ("Expr.reverse", Dtype::Array(Box::new(Dtype::Float32), 2)),
        ("Expr.list.mean", Dtype::List(Box::new(Dtype::Float32))),
    ] {
        assert_eq!(forbids_receiver(entry, &dtype), None, "{entry}");
    }
}

#[test]
fn the_tables_record_a_receiver_that_panics_as_the_name_of_the_rule_alone() {
    // The case line shows the method and the dtype it follows, so the line says no more.
    let dtypes: Vec<String> = Tables::committed()
        .dtypes
        .iter()
        .map(|((entry, parameter, receiver, argument), outcome)| {
            DtypeLine {
                entry,
                parameter,
                receiver,
                argument,
                outcome: outcome.clone(),
            }
            .render()
        })
        .collect();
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
            recorded(&dtypes, key),
            format!("refused rows: {rule}"),
            "{key}"
        );
    }
    let options: Vec<String> = Tables::committed()
        .options
        .iter()
        .map(|((entry, receiver, options), outcome)| {
            OptionLine {
                entry,
                receiver,
                options,
                outcome: outcome.clone(),
            }
            .render()
        })
        .collect();
    assert_eq!(
        recorded(
            &options,
            "Expr.rolling_mean | Struct(x: Int64, y: String) | center=false"
        ),
        "refused rows: rolling-values-are-not-a-struct"
    );
}

#[test]
fn a_line_that_is_the_name_of_a_rule_alone_is_that_rule_raised_alone() {
    let refusal = recorded_refusal(&Reason {
        stage: Stage::Execution,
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
        stage: Stage::Execution,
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
