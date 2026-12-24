//! `str.json_decode`: the dtype the walk gives the call, which is the one it is given, in full,
//! and the receiver it refuses. The grids of the adapter's harness hold both to Polars.

use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{Dtype, Inputs, RefusalSource, Stage, TimeUnit, TimeZonePolicy};
use serde_json::json;

use crate::support::{
    RequestContext, call, document, engine_context, expression_from, schema, step,
};

/// The walk of `select(col(column).str.json_decode(dtype))` on a table of a `String` column `s` and
/// an `Int64` column `n`.
fn decoded(column: &str, dtype: &str) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let expression = expression_from(
        call("polars.col", json!({ "name": { "columns": [column] } })),
        vec![call(
            "Expr.str.json_decode",
            json!({ "dtype": { "dtype": dtype } }),
        )],
    );
    let written = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": { "list": [expression] } }),
    )]);
    Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &schema([("s", Dtype::String), ("n", Dtype::Int64)]),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers")
}

/// The dtype the walk gives the last call of the expression the step holds.
fn given(walk: &Walk) -> Option<&Dtype> {
    walk.expressions()
        .last()?
        .calls()
        .last()?
        .verdict()?
        .allowance()?
        .result()?
        .dtype()
}

#[test]
fn json_decode_gives_the_dtype_it_is_given_with_its_time_unit_and_time_zone() {
    let tokyo = "Datetime(time_unit='ms', time_zone='Asia/Tokyo')";
    let walk = decoded("s", tokyo);
    assert!(walk.refusal().is_none(), "{:?}", walk.refusal());
    assert_eq!(
        given(&walk),
        Some(&Dtype::Datetime(
            TimeUnit::Milliseconds,
            Some("Asia/Tokyo".to_owned())
        ))
    );
    let nested = decoded("s", "List(List(Duration(time_unit='ns')))");
    assert_eq!(
        given(&nested),
        Some(&Dtype::List(Box::new(Dtype::List(Box::new(
            Dtype::Duration(TimeUnit::Nanoseconds)
        )))))
    );
}

#[test]
fn json_decode_of_a_column_that_is_no_string_is_refused_as_polars_refuses_it() {
    let walk = decoded("n", "Int64");
    let refusal = walk.refusal().expect("an integer column is refused");
    assert_eq!(
        refusal.refusal().source(),
        RefusalSource::Polars(Stage::Execution)
    );
    assert_eq!(
        refusal.refusal().reason(),
        "invalid series dtype: expected `String`, got `i64`"
    );
}
