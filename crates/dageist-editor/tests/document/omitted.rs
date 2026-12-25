//! The forms of a parameter that the catalogue omits, held to the walk: each listed form is
//! refused where a step holds it, by the rule the list names for it, and the refusal gives the
//! Polars issue that deprecates it, so the reason is recorded where the step is refused.

use dageist_catalog::{OmittedForm, omitted_forms};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{Dtype, Inputs, RefusalSource, Schema, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, many, schema, step,
};

fn table() -> Schema {
    schema([("a", Dtype::Int64), ("b", Dtype::Int64)])
}

/// A step that holds `form`, so that the walk has the form to refuse. A form the test is not
/// taught to build is a failure that names it, for the list is held to the walk.
fn step_holding(form: &OmittedForm) -> Value {
    match (form.entry(), form.parameter()) {
        // A column looked up in a column of its own dtype.
        ("Expr.is_in", "other") => step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![col_then(
                "a",
                vec![call("Expr.is_in", json!({ "other": column_argument("b") }))],
            )]) }),
        ),
        (entry @ ("polars.concat" | "polars.union"), "strict") => step(
            "s",
            entry,
            json!({ "items": { "list": [] }, "strict": { "boolean": true } }),
        ),
        (entry, parameter) => panic!(
            "teach this test to build a step that holds the omitted form of {parameter} of {entry}"
        ),
    }
}

fn walk_of(form: &OmittedForm) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    Document::read(
        &document(vec![step_holding(form)]),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
    .steps()[0]
        .walk(
            0,
            &table(),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

#[test]
fn a_step_that_holds_an_omitted_form_is_refused_by_its_rule_with_the_issue_that_deprecates_it() {
    for form in omitted_forms() {
        let walk = walk_of(form);
        let refusal = walk
            .refusal()
            .unwrap_or_else(|| {
                panic!(
                    "{} {} given {} is not refused",
                    form.entry(),
                    form.parameter(),
                    form.form()
                )
            })
            .refusal();
        match refusal.source() {
            RefusalSource::Rule(rule) => assert_eq!(rule.name(), form.rule(), "{}", form.entry()),
            other => panic!("{} is refused by {other:?}", form.entry()),
        }
        assert!(
            refusal.reason().contains(form.issue()),
            "the refusal of {} does not name {}: {}",
            form.entry(),
            form.issue(),
            refusal.reason()
        );
    }
}

#[test]
fn the_omitted_form_of_is_in_names_the_bug_that_prompted_the_omission() {
    let form = omitted_forms()
        .iter()
        .find(|form| form.entry() == "Expr.is_in" && form.parameter() == "other")
        .expect("the form of is_in is listed");
    assert_eq!(form.issue(), "pola-rs/polars#22149");
    assert_eq!(form.rule(), "is-in-takes-a-list");
    let bug = form.bug().expect("the form has a bug");
    assert!(
        bug.contains("pl.lit(5).is_in(pl.lit(1))") && bug.contains("panics"),
        "{bug}"
    );
}
