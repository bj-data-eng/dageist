//! Aggregate and running shape facts from the walk.

use dageist_catalog::allowed::{Representative, ResultLength};
use dageist_engine_contract::{RefusalSource, Rule};
use serde_json::{Value, json};

use crate::order::{gives, join_walk, method, select_after, select_walk};
use crate::support::{call, col_then, column_argument, expression_from};

/// The expression argument `polars.lit(number)` of a float.
fn float(number: f64) -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "float": number } })),
        vec![],
    )
}

fn dtype(name: &str) -> Value {
    json!({ "dtype": name })
}

/// Every aggregate of the batch, with what it gives of the integer `a` and what it is given.
fn aggregates() -> Vec<(&'static str, Value, Representative)> {
    vec![
        ("Expr.mean", json!({}), Representative::Float64),
        ("Expr.median", json!({}), Representative::Float64),
        ("Expr.std", json!({}), Representative::Float64),
        ("Expr.var", json!({}), Representative::Float64),
        (
            "Expr.quantile",
            json!({ "quantile": float(0.5) }),
            Representative::Float64,
        ),
        ("Expr.product", json!({}), Representative::Int64),
        ("Expr.skew", json!({}), Representative::Float64),
        ("Expr.kurtosis", json!({}), Representative::Float64),
        ("Expr.entropy", json!({}), Representative::Float64),
        ("Expr.arg_max", json!({}), Representative::UInt32),
        ("Expr.arg_min", json!({}), Representative::UInt32),
        ("Expr.nan_max", json!({}), Representative::Int64),
        ("Expr.nan_min", json!({}), Representative::Int64),
        ("Expr.approx_n_unique", json!({}), Representative::UInt32),
        (
            "Expr.approx_quantile",
            json!({ "quantile": float(0.5) }),
            Representative::Int64,
        ),
        ("Expr.bitwise_and", json!({}), Representative::Int64),
        ("Expr.bitwise_or", json!({}), Representative::Int64),
        ("Expr.bitwise_xor", json!({}), Representative::Int64),
        ("Expr.any", json!({}), Representative::Boolean),
        ("Expr.all", json!({}), Representative::Boolean),
    ]
}

#[test]
fn the_walk_gives_one_value_after_each_aggregate_and_the_dtype_polars_gives() {
    for (entry, arguments, dtype) in aggregates() {
        assert_eq!(
            gives(&select_walk(method("a", entry, arguments))),
            select_after(dtype, ResultLength::Scalar),
            "{entry}"
        );
    }
}

#[test]
fn the_walk_gives_a_value_for_each_row_after_the_running_and_bitwise_methods_that_keep_the_rows() {
    let each = |entry: &str, arguments: Value, dtype: Representative| {
        assert_eq!(
            gives(&select_walk(method("a", entry, arguments))),
            select_after(dtype, ResultLength::FrameLength),
            "{entry}"
        );
    };
    each("Expr.cum_min", json!({}), Representative::Int64);
    each("Expr.cum_prod", json!({}), Representative::Int64);
    for entry in [
        "Expr.bitwise_count_ones",
        "Expr.bitwise_count_zeros",
        "Expr.bitwise_leading_ones",
        "Expr.bitwise_leading_zeros",
        "Expr.bitwise_trailing_ones",
        "Expr.bitwise_trailing_zeros",
    ] {
        each(entry, json!({}), Representative::UInt32);
    }
}

#[test]
fn an_aggregate_beside_a_column_is_refused_in_a_join_key_as_any_aggregate_is() {
    // Each aggregate is one value, which a join's key may not hold beside the column `k`; it is cast
    // to an integer first, so that the refusal is for the key and not for the comparison.
    for (entry, arguments, _) in aggregates() {
        let key = col_then(
            "a",
            vec![
                call(entry, arguments),
                call("Expr.cast", json!({ "dtype": dtype("Int64") })),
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

#[test]
fn an_aggregate_alone_is_a_join_key_polars_takes_as_one_value() {
    for (entry, arguments, _) in aggregates() {
        let key = col_then(
            "a",
            vec![
                call(entry, arguments),
                call("Expr.cast", json!({ "dtype": dtype("Int64") })),
            ],
        );
        let walk = join_walk(key);
        assert!(
            walk.refusal().is_none(),
            "{entry} alone is a key: {:?}",
            walk.refusal().map(|refusal| refusal.refusal().source())
        );
    }
}

#[test]
fn a_bit_count_is_elementwise_so_a_join_may_key_on_it() {
    let key = col_then(
        "a",
        vec![
            call("Expr.bitwise_count_ones", json!({})),
            call("Expr.cast", json!({ "dtype": dtype("Int64") })),
        ],
    );
    let walk = join_walk(key);
    assert!(
        walk.refusal().is_none(),
        "{:?}",
        walk.refusal().map(|refusal| refusal.refusal().source())
    );
}
