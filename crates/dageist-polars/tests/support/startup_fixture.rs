//! The serialized SQL witness used to test initialization in a fresh process.

use polars::prelude::*;
use polars::sql::SQLContext;

/// The variable that gives a process a SQL plan, as JSON.
const PLAN: &str = "DAGEIST_TEST_SQL_PLAN";

/// The variables a process needs to see whether Polars is set up: a plan written
/// in SQL, built here, in the process that starts it. Building one constructs an
/// SQL context, which registers the resolver in this process only; the process
/// that is started reads the plan as text and never constructs a context.
pub(super) fn plan_variables() -> Vec<(&'static str, String)> {
    let mut context = SQLContext::new();
    context.register(
        "numbers",
        df!("a" => [1_i64, 2, 3]).expect("a table").lazy(),
    );
    let plan = context
        .execute("SELECT a FROM numbers WHERE a > 1")
        .expect("the query is planned")
        .logical_plan;
    let mut json = Vec::new();
    plan.serialize_json_into(&mut json)
        .expect("the plan is written");
    vec![(PLAN, String::from_utf8(json).expect("the plan is text"))]
}

/// Collects the plan the process was given, which resolves its SQL.
pub(super) fn sql_resolves() {
    let json = std::env::var(PLAN).expect("the process is given a plan");
    let plan = DslPlan::deserialize_json_from_str(&json).expect("the plan is read");
    let rows = LazyFrame::from(plan)
        .collect()
        .expect("the query is resolved: Polars was set up");
    assert_eq!(rows.height(), 2);
}

pub(super) fn small_table() -> DataFrame {
    df!("a" => [3_i64, 1, 2]).expect("a table")
}
