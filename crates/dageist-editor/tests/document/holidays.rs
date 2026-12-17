//! The rule that refuses the holidays of a business-day call that are not a list of dates, which
//! Polars refuses whatever the rows are, and whatever the call follows. The grid of the adapter's
//! harness holds the rule to Polars; these are the walk's own answers to the document, at the
//! boundary of each arm of what the holidays are.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::RangeCount;
use dageist_engine_contract::{Dtype, Inputs, RefusalSource, TimeUnit, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, col_then, column_argument, document, expression_from,
    schema, step,
};

const RULE: &str = "holidays-are-a-list-of-dates";

fn walked(select: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)));
    let context = engine.context(&request);
    let list = |element: Dtype| Dtype::List(Box::new(element));
    Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": { "list": [select] } }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
    .steps()[0]
        .walk(
            0,
            &schema([
                ("d", Dtype::Date),
                ("i", Dtype::Int64),
                ("s", Dtype::String),
                ("dl", list(Dtype::Date)),
                ("li", list(Dtype::Int64)),
                ("ll", list(list(Dtype::Date))),
                ("la", Dtype::Array(Box::new(Dtype::Date), 2)),
                ("lt", list(Dtype::Datetime(TimeUnit::Microseconds, None))),
            ]),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the scripted editor questions are answered")
}

/// The rule that refused the document, or `None` where it is allowed.
fn refused_by(walk: &Walk) -> Option<String> {
    walk.refusal()
        .map(|refusal| match refusal.refusal().source() {
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            other => format!("{other:?}: {refusal:?}"),
        })
}

fn lit(value: Value, dtype: Option<&str>) -> Value {
    let mut arguments = json!({ "value": value });
    if let Some(dtype) = dtype {
        arguments["dtype"] = json!({ "dtype": dtype });
    }
    expression_from(call("polars.lit", arguments), vec![])
}

/// `d.dt.is_business_day(holidays=holidays)`.
fn is_business_day(holidays: Value) -> Walk {
    walked(col_then(
        "d",
        vec![call(
            "Expr.dt.is_business_day",
            json!({ "holidays": holidays }),
        )],
    ))
}

/// `d.dt.add_business_days(1, holidays=holidays)`.
fn add_business_days(holidays: Value) -> Walk {
    walked(col_then(
        "d",
        vec![call(
            "Expr.dt.add_business_days",
            json!({ "n": lit(json!({ "integer": 1 }), None), "holidays": holidays }),
        )],
    ))
}

/// `business_day_count(d, d, holidays=holidays)`.
fn business_day_count(holidays: Value) -> Walk {
    walked(expression_from(
        call(
            "polars.business_day_count",
            json!({ "start": column_argument("d"), "end": column_argument("d"), "holidays": holidays }),
        ),
        vec![],
    ))
}

/// The walk of a numeric literal without an explicit dtype, as the receiver of `is_business_day`.
fn is_business_day_of_a_number(holidays: Value) -> Walk {
    walked(expression_from(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![call(
            "Expr.dt.is_business_day",
            json!({ "holidays": holidays }),
        )],
    ))
}

fn every_call(holidays: &Value) -> Vec<Walk> {
    vec![
        is_business_day(holidays.clone()),
        add_business_days(holidays.clone()),
        business_day_count(holidays.clone()),
    ]
}

#[test]
fn holidays_that_are_not_a_list_of_dates_are_refused_by_their_rule_beside_any_receiver() {
    let refused = [
        (
            "a literal without an explicit dtype",
            lit(json!({ "integer": 1 }), None),
        ),
        (
            "a number with a fraction",
            lit(json!({ "float": 1.5 }), None),
        ),
        ("a null", lit(json!({ "boolean": null }), None)),
        ("a date", column_argument("d")),
        ("a whole number", column_argument("i")),
        ("a text", column_argument("s")),
        ("a list of whole numbers", column_argument("li")),
        ("a list of lists of dates", column_argument("ll")),
        ("an array of dates", column_argument("la")),
        (
            "a list typed in of whole numbers",
            lit(json!({ "list": [{ "integer": 1 }] }), None),
        ),
        (
            "a list typed in of nothing",
            lit(json!({ "list": [] }), None),
        ),
        (
            "a null of a list of whole numbers",
            lit(json!({ "boolean": null }), Some("List(Int64)")),
        ),
        ("a list of moments", column_argument("lt")),
        (
            "a null of a list of floats",
            lit(json!({ "boolean": null }), Some("List(Float64)")),
        ),
    ];
    for (what, holidays) in &refused {
        for (call, walk) in ["is_business_day", "add_business_days", "business_day_count"]
            .into_iter()
            .zip(every_call(holidays))
        {
            assert_eq!(refused_by(&walk).as_deref(), Some(RULE), "{call}: {what}");
        }
        assert_eq!(
            refused_by(&is_business_day_of_a_number(holidays.clone())).as_deref(),
            Some(RULE),
            "a number typed without a dtype follows: {what}"
        );
    }
}

#[test]
fn holidays_that_are_a_list_of_dates_are_taken() {
    let taken = [
        ("a column of lists of dates", column_argument("dl")),
        (
            "a null of a list of dates",
            lit(json!({ "boolean": null }), Some("List(Date)")),
        ),
        (
            "a list typed in, given the dtype of a list of dates",
            lit(
                json!({ "list": [{ "string": "2020-01-06" }] }),
                Some("List(Date)"),
            ),
        ),
    ];
    for (what, holidays) in &taken {
        for (call, walk) in ["is_business_day", "add_business_days", "business_day_count"]
            .into_iter()
            .zip(every_call(holidays))
        {
            assert_eq!(refused_by(&walk), None, "{call}: {what}");
        }
    }
}

#[test]
fn holidays_the_walk_does_not_know_the_dtype_of_are_not_refused() {
    // The first row of a column of lists of lists is a list of lists, which the walk gives no class
    // and does not tell: the rule reads what it knows.
    let holidays = expression_from(
        call("polars.col", json!({ "name": { "columns": ["ll"] } })),
        vec![call("Expr.first", json!({}))],
    );
    assert_eq!(refused_by(&is_business_day(holidays)), None);
}

#[test]
fn a_week_mask_python_refuses_is_refused_before_the_holidays_are_read() {
    // Python reads the week mask before it asks Polars, which reads the holidays when it works out
    // the schema, so a call given both refused is refused for the week mask.
    let mask = json!({ "list": [{ "boolean": true }] });
    let walk = walked(col_then(
        "d",
        vec![call(
            "Expr.dt.is_business_day",
            json!({ "week_mask": mask, "holidays": column_argument("d") }),
        )],
    ));
    assert_eq!(
        refused_by(&walk).as_deref(),
        Some("week-mask-is-seven-flags")
    );
}

#[test]
fn the_refusal_names_the_dtype_the_holidays_are() {
    let said = |walk: Walk| {
        walk.refusal()
            .expect("refused")
            .refusal()
            .reason()
            .to_owned()
    };
    let list = "dtype of holidays list must be List(Date), got";
    // A number typed without a dtype has no dtype to name, a column has the one it holds, and
    // a call the walk gives only a class reads that class.
    for (walk, got) in [
        (
            is_business_day(lit(json!({ "integer": 1 }), None)),
            "a literal without an explicit dtype",
        ),
        (is_business_day(column_argument("li")), "List(Int64)"),
        (is_business_day(column_argument("d")), "Date"),
    ] {
        let said = said(walk);
        assert!(said.ends_with(&format!("{list} {got} instead")), "{said}");
    }
}
