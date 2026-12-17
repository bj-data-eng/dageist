//! Order and count facts from the walk over a known schema.

use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_editor::allowed::{After, InsertionPoint};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{
    Dtype, Inputs, RefusalSource, Rule, Schema, Segment, TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, fixture_engine,
    many, schema, step,
};

/// The column `name` followed by the one method `entry` given `arguments`.
pub(crate) fn method(name: &str, entry: &str, arguments: Value) -> Value {
    col_then(name, vec![call(entry, arguments)])
}

pub(crate) fn word(choice: &str) -> Value {
    json!({ "choice": choice })
}

/// Appends `then` after the expression `root` gives.
pub(crate) fn after(root: &Value, then: Vec<Value>) -> Value {
    let mut with_methods = root.clone();
    with_methods["expression"]["methods"]
        .as_array_mut()
        .expect("methods")
        .extend(then);
    with_methods
}

fn source() -> Schema {
    schema([
        ("a", Dtype::Int64),
        ("b", Dtype::String),
        ("f", Dtype::Boolean),
        ("k", Dtype::Int64),
    ])
}

pub(crate) fn select_walk(expression: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let written = document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression]) }),
    )]);
    Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &source(),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers")
}

/// Where a method added after the select item would stand: what the item gives.
pub(crate) fn gives(walk: &Walk) -> Option<InsertionPoint> {
    walk.expressions()
        .iter()
        .find(|expression| {
            expression.location().path()
                == [Segment::Parameter("exprs".to_owned()), Segment::Item(0)]
        })
        .and_then(|expression| expression.insertion_points().last().copied().flatten())
}

pub(crate) fn select_after(
    dtype: Representative,
    result_length: ResultLength,
) -> Option<InsertionPoint> {
    Some(InsertionPoint::new(
        Context::step(Outer::Select),
        After::Value {
            dtype,
            result_length,
        },
    ))
}

#[test]
fn the_walk_gives_a_value_for_each_row_after_a_method_that_keeps_the_rows_and_one_after_a_count() {
    let each = |entry: &str, arguments: Value, dtype: Representative| {
        assert_eq!(
            gives(&select_walk(method("a", entry, arguments))),
            select_after(dtype, ResultLength::FrameLength),
            "{entry}"
        );
    };
    each("Expr.sort", json!({}), Representative::Int64);
    each("Expr.reverse", json!({}), Representative::Int64);
    each("Expr.set_sorted", json!({}), Representative::Int64);
    each(
        "Expr.set_sorted",
        json!({ "descending": { "boolean": true }, "nulls_last": { "boolean": true } }),
        Representative::Int64,
    );
    each("Expr.shuffle", json!({}), Representative::Int64);
    each(
        "Expr.shuffle",
        json!({ "seed": { "integer": 1 } }),
        Representative::Int64,
    );
    each("Expr.diff", json!({}), Representative::Int64);
    each("Expr.pct_change", json!({}), Representative::Float64);
    each("Expr.rank", json!({}), Representative::Float64);
    each(
        "Expr.rank",
        json!({ "method": word("dense") }),
        Representative::UInt32,
    );
    each("Expr.arg_sort", json!({}), Representative::UInt32);
    each("Expr.rle_id", json!({}), Representative::UInt32);
    each(
        "Expr.sort_by",
        json!({ "by": many(vec![column_argument("k")]) }),
        Representative::Int64,
    );
    for entry in ["Expr.n_unique", "Expr.count"] {
        assert_eq!(
            gives(&select_walk(method("a", entry, json!({})))),
            select_after(Representative::UInt32, ResultLength::Scalar),
            "{entry}"
        );
    }
}

#[test]
fn a_sort_by_of_a_scalar_by_a_column_is_a_value_for_each_row_as_polars_gives() {
    // The sum of `a` sorted by `k` is the sum broadcast to each of the rows of `k`, and a column sorted
    // by the sum is the column.
    let summed = after(
        &column_argument("a"),
        vec![
            call("Expr.sum", json!({})),
            call(
                "Expr.sort_by",
                json!({ "by": many(vec![column_argument("k")]) }),
            ),
        ],
    );
    assert_eq!(
        gives(&select_walk(summed)),
        select_after(Representative::Int64, ResultLength::FrameLength)
    );
    let by_the_sum = method(
        "a",
        "Expr.sort_by",
        json!({ "by": many(vec![col_then("k", vec![call("Expr.sum", json!({}))])]) }),
    );
    assert_eq!(
        gives(&select_walk(by_the_sum)),
        select_after(Representative::Int64, ResultLength::FrameLength)
    );
    let both_one = after(
        &column_argument("a"),
        vec![
            call("Expr.sum", json!({})),
            call(
                "Expr.sort_by",
                json!({ "by": many(vec![col_then("k", vec![call("Expr.sum", json!({}))])]) }),
            ),
        ],
    );
    assert_eq!(
        gives(&select_walk(both_one)),
        select_after(Representative::Int64, ResultLength::Scalar)
    );
}

/// The walk of a join of the table on `ra` with the key `key` on the left.
pub(crate) fn join_walk(key: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            "other",
            "Other",
            &fixture_engine().frame(schema([("ra", Dtype::Int64)])),
        )
        .expect("an input");
    let written = document(vec![step(
        "s",
        "LazyFrame.join",
        json!({
            "other": { "table": "other" },
            "left_on": many(vec![key]),
            "right_on": many(vec![column_argument("ra")]),
        }),
    )]);
    Document::read(&written, TimeZonePolicy::Validate)
        .expect("a document")
        .steps()[0]
        .walk(
            0,
            &source(),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the in-process engine answers")
}

#[test]
fn a_method_that_is_not_elementwise_is_refused_by_polars_as_a_join_key() {
    for (entry, arguments) in [
        ("Expr.sort", json!({})),
        ("Expr.reverse", json!({})),
        ("Expr.shuffle", json!({})),
        ("Expr.shuffle", json!({ "seed": { "integer": 1 } })),
        ("Expr.rank", json!({ "method": word("dense") })),
        ("Expr.arg_sort", json!({})),
        ("Expr.diff", json!({})),
        ("Expr.rle_id", json!({})),
    ] {
        let walk = join_walk(method("a", entry, arguments));
        let refusal = walk
            .refusal()
            .unwrap_or_else(|| panic!("{entry} is no join key"));
        assert!(
            matches!(refusal.refusal().source(), RefusalSource::Polars(_)),
            "{entry}: {:?}",
            refusal.refusal().source()
        );
    }
}

#[test]
fn a_count_beside_a_column_is_refused_in_a_join_key_as_any_aggregate_is() {
    // The count of the distinct values of `a` is one value, which a join's key may not hold beside
    // the column `k`.
    for entry in ["Expr.n_unique", "Expr.count"] {
        let key = col_then(
            "a",
            vec![
                call(entry, json!({})),
                call("Expr.gt", json!({ "other": column_argument("k") })),
            ],
        );
        let walk = join_walk(key);
        let refusal = walk
            .refusal()
            .unwrap_or_else(|| panic!("{entry} beside a column is no join key"));
        assert_eq!(
            refusal.refusal().source(),
            RefusalSource::Rule(Rule::KeyIsElementwise),
            "{entry}"
        );
    }
}

/// A claim of an order is no key that Polars refuses: it is the column it follows, as many values,
/// so a join may hold it, as Polars resolves it at schema resolution.
#[test]
fn a_claim_of_an_order_is_an_elementwise_join_key() {
    for arguments in [json!({}), json!({ "descending": { "boolean": true } })] {
        let walk = join_walk(method("a", "Expr.set_sorted", arguments));
        assert_eq!(
            walk.refusal().map(|refusal| refusal.refusal().source()),
            None
        );
    }
}

/// The seed of every method that takes one is a non-negative integer, which Python passes to
/// Polars as an unsigned one: the rule `seed-is-unsigned` refuses a negative one in each of
/// them, whatever the method of a rank, and takes no seed, zero and the largest a document holds.
#[test]
fn a_negative_seed_is_refused_by_one_rule_in_every_method_that_takes_one() {
    let seeded = |entry: &str, seed: i64, others: Value| {
        let mut arguments = others;
        arguments["seed"] = json!({ "integer": seed });
        select_walk(method("a", entry, arguments))
    };
    let window = json!({ "window_size": { "integer": 2 } });
    for (entry, others) in [
        ("Expr.hash", json!({})),
        ("Expr.rank", json!({})),
        ("Expr.rank", json!({ "method": word("random") })),
        ("Expr.shuffle", json!({})),
        ("Expr.rolling_rank", window.clone()),
        (
            "Expr.rolling_rank",
            json!({ "window_size": { "integer": 2 }, "min_samples": { "integer": 3 } }),
        ),
    ] {
        for seed in [-1, i64::MIN] {
            let walk = seeded(entry, seed, others.clone());
            let refusal = walk
                .refusal()
                .unwrap_or_else(|| panic!("{entry} took the seed {seed}"));
            assert_eq!(
                refusal.refusal().source(),
                RefusalSource::Rule(Rule::SeedIsUnsigned),
                "{entry}, seed {seed}: {others}"
            );
        }
        if others.get("min_samples").is_none() {
            for seed in [0, 1, i64::MAX] {
                assert_eq!(
                    seeded(entry, seed, others.clone())
                        .refusal()
                        .map(|refusal| refusal.refusal().source()),
                    None,
                    "{entry}, seed {seed}"
                );
            }
        }
    }
}
