//! Executing a `join_where` step: what its predicates read, and where one is refused.

use dageist_editor::document::{Document, Outcome, Report};
use dageist_engine_contract::{
    Dtype, Inputs, Location, RefusalSource, Resolution, Rule, RunCause, Segment, StepId, StepRows,
    TimeZonePolicy,
};
use polars::prelude::*;
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, fixture_engine,
    many, step, working_rows,
};

/// Three rows of a key `k` and an integer `v`.
fn table() -> DataFrame {
    df!("k" => [1_i64, 2, 5], "v" => [1_i64, 2, 3]).expect("a table")
}

/// The second table: three rows of a key `k` and an integer `w`.
fn other() -> DataFrame {
    df!("k" => [2_i64, 3, 0], "w" => [10_i64, 20, 30]).expect("a table")
}

/// The run of a `join_where` of the second table with `predicates`.
fn run(predicates: Vec<Value>) -> Report {
    run_with(json!({ "other": { "table": "other" }, "predicates": many(predicates) }))
}

/// The run of a `join_where` of the second table with `arguments`.
fn run_with(arguments: Value) -> Report {
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "other",
            "Other",
            &fixture_engine().frame_from_lazy(other().lazy()),
        )
        .expect("a name once");
    let text = document(vec![step("j", "LazyFrame.join_where", arguments)]);
    Document::read(&text, TimeZonePolicy::Validate)
        .expect("a document")
        .run_on(
            &inputs,
            &working_rows(&table()),
            engine_context(&RequestContext::within(std::time::Duration::from_secs(
                3600,
            ))),
        )
        .expect("the table has a schema")
}

/// The expression that compares `k` with the column `k_right` of the second table.
fn k_under_k_right() -> Value {
    col_then(
        "k",
        vec![call(
            "Expr.lt",
            json!({ "other": column_argument("k_right") }),
        )],
    )
}

fn item(at: usize) -> Location {
    Location::of_step(0, Some(StepId::new("j").expect("an id")))
        .then(Segment::Parameter("predicates".to_owned()))
        .then(Segment::Item(at))
}

#[test]
fn the_predicates_read_the_columns_of_both_tables_and_the_step_gives_them() {
    // The pairs in which `k` is less than the `k` of the second table are (1, 2), (1, 3) and
    // (2, 3), as `lf.join_where(other, pl.col("k") < pl.col("k_right"))` of Python Polars 2.2.0
    // gives.
    let report = run(vec![k_under_k_right()]);
    let [joined] = report.steps() else {
        panic!("one step")
    };
    let Outcome::Valid { schema, .. } = joined.outcome() else {
        panic!("{:?}", joined.outcome())
    };
    let columns: Vec<(&str, &Dtype)> = schema
        .iter()
        .map(|field| (field.name(), field.dtype()))
        .collect();
    assert_eq!(
        columns,
        [
            ("k", &Dtype::Int64),
            ("v", &Dtype::Int64),
            ("k_right", &Dtype::Int64),
            ("w", &Dtype::Int64),
        ]
    );
    // The dtypes of the predicate are those of the columns of both tables: `k_right` is an
    // `Int64` of the second table, and the comparison a `Boolean`.
    let operand = item(0)
        .then(Segment::Method(0))
        .then(Segment::Parameter("other".to_owned()));
    let dtypes = |location: &Location| {
        joined
            .expressions()
            .iter()
            .find(|expression| expression.location() == location)
            .unwrap_or_else(|| panic!("no dtypes at {location:?}"))
    };
    assert!(
        matches!(dtypes(&operand).root(), Resolution::Dtype(Dtype::Int64)),
        "{:?}",
        dtypes(&operand)
    );
    assert!(
        matches!(
            dtypes(&item(0)).methods(),
            [Resolution::Dtype(Dtype::Boolean)]
        ),
        "{:?}",
        dtypes(&item(0))
    );
    let StepRows::Counted(rows) = joined.rows() else {
        panic!("{:?}", joined.rows())
    };
    assert_eq!((rows.received(), rows.kept()), (3, 3));
}

#[test]
fn a_predicate_that_is_not_elementwise_is_refused_at_its_item() {
    // `pl.col("w").max() > pl.col("k")` aggregates the column: Polars takes it, and the rows of a
    // predicate that aggregates can depend on `how`, so the engine refuses it at the second
    // predicate.
    let aggregated = col_then(
        "w",
        vec![
            call("Expr.max", json!({})),
            call("Expr.gt", json!({ "other": column_argument("k") })),
        ],
    );
    let report = run(vec![k_under_k_right(), aggregated]);
    let [joined] = report.steps() else {
        panic!("one step")
    };
    let Outcome::Refused(refusal) = joined.outcome() else {
        panic!("{:?}", joined.outcome())
    };
    assert_eq!(refusal.location(), &item(1));
    let RunCause::NotAllowed(said) = refusal.cause() else {
        panic!("{:?}", refusal.cause())
    };
    assert_eq!(
        said.source(),
        RefusalSource::Rule(Rule::JoinWherePredicateIsElementwise)
    );
}

#[test]
fn a_predicate_that_polars_cannot_resolve_is_refused_by_polars() {
    // The column `nowhere` is in neither table: whether the predicate is elementwise is not
    // answered, and Polars gives its own refusal.
    let report = run(vec![col_then(
        "nowhere",
        vec![call("Expr.gt", json!({ "other": column_argument("k") }))],
    )]);
    let [joined] = report.steps() else {
        panic!("one step")
    };
    let Outcome::Refused(refusal) = joined.outcome() else {
        panic!("{:?}", joined.outcome())
    };
    assert!(
        matches!(refusal.cause(), RunCause::SchemaResolution(_)),
        "{:?}",
        refusal.cause()
    );
}

#[test]
fn a_predicate_reads_a_column_of_the_second_table_under_the_suffix_of_the_step() {
    // `k` is in both tables, so that of the second one is `k_x` under the suffix `_x`. The pairs in
    // which `k` is less than `k_x` are (1, 2), (1, 3) and (2, 3). The greatest `k_x` is an
    // aggregation, which the rule refuses, as the engine reads the column under the suffix.
    let joined = |predicate: Value| {
        run_with(json!({
            "other": { "table": "other" },
            "predicates": many(vec![predicate]),
            "suffix": { "string": "_x" },
        }))
    };
    let below = joined(col_then(
        "k",
        vec![call("Expr.lt", json!({ "other": column_argument("k_x") }))],
    ));
    let StepRows::Counted(rows) = below.steps()[0].rows() else {
        panic!("{:?}", below.steps()[0].rows())
    };
    assert_eq!(rows.kept(), 3);
    let greatest = joined(col_then(
        "k_x",
        vec![
            call("Expr.max", json!({})),
            call("Expr.gt", json!({ "other": column_argument("k") })),
        ],
    ));
    let Outcome::Refused(refusal) = greatest.steps()[0].outcome() else {
        panic!("{:?}", greatest.steps()[0].outcome())
    };
    let RunCause::NotAllowed(said) = refusal.cause() else {
        panic!("{:?}", refusal.cause())
    };
    assert_eq!(
        said.source(),
        RefusalSource::Rule(Rule::JoinWherePredicateIsElementwise)
    );
}
