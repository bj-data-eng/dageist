//! The grids of this file ask about a comparison of a column of integers with a literal, as the key
//! of a join. The comparisons include the forms that also compare nulls. The walk refuses a key
//! that is not elementwise, where Polars refuses it.
//!
//! Every class of integers, every comparison of the catalogue given a literal on either side, and
//! every literal at the edges with every dtype, Polars as the oracle. The comparison is cast
//! to `Int64` on each side. The original grid of `eq_missing` and `ne_missing` holds the same
//! comparison on the left and an `Int64` column on the right.

use super::rolling::where_a_literal_does_not_cast;
use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_engine_contract::{RefusalSource, Rule};
use dageist_fuzz::grid::{Choices, Grid, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes::{self, Param};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{call, column, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Literal, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{Engine, IntoLazy, col, df};
use serde_json::{Value, json};

#[derive(Default)]
struct Point {
    column: Option<Column>,
    param: Option<Param>,
    first: bool,
    literal: Literal,
}

fn integer_columns() -> Choices<Column> {
    World::get().classes("column").keep_unless(|_, column| {
        let dtype_group = axes::dtype_group_of_class(column.class.expect("a class"));
        (!dtype_group.ends_with("integer")).then(|| "no integer class".to_owned())
    })
}

fn comparisons() -> Choices<Param> {
    axes::literal_parameters("method").keep_unless(|_, param| {
        (param.entry.family() != dageist_catalog::Family::Compare)
            .then(|| "it is no comparison".to_owned())
    })
}

fn grid() -> Grid<Point> {
    Grid::<Point>::new("missing-comparisons")
        .axis(integer_columns(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(comparisons(), |point, param| point.param = Some(*param))
        .axis(axes::orders("order"), |point, first| point.first = *first)
        .axis(literals::values_of_run(4), |point, value| {
            point.literal.value = Some(value.clone());
        })
        .axis(literals::dtype_words_of_run(), |point, word| {
            point.literal.word.clone_from(word);
        })
}

fn key_question() -> Question {
    Question {
        walk_counts: |refusal| {
            matches!(
                refusal.refusal().source(),
                RefusalSource::Rule(Rule::KeyIsElementwise)
            )
        },
        polars_counts: |reason| reason.contains("elementwise"),
        depth: Depth::SchemaResolution,
        dtypes: false,
        cannot_tell_counts: |_| false,
        empty_table: false,
        dtypes_beyond_the_rows: false,
        engine: Engine::Auto,
        names: false,
        none_held: false,
    }
}

fn compared_key(point: &Point, column: &Column) -> Result<Value, String> {
    axes::method_given(
        point.param.as_ref().expect("a comparison"),
        &point.literal,
        column,
        point.first,
    )
    .map(|compared| {
        then(
            compared,
            [call("Expr.cast", json!({ "dtype": { "dtype": "Int64" } }))],
        )
    })
}

fn verdicts() -> Verdicts<Outcome> {
    let question = key_question();
    grid().judge(|point| {
        let column = point.column.as_ref().expect("a column");
        question.judge(compared_key(point, column).and_then(|key| {
            contexts::at(
                Context::step(Outer::JoinLeft),
                key,
                World::get().of(&[&column.label]),
            )
        }))
    })
}

fn known_literal_casts() -> Vec<Known<Kind>> {
    where_a_literal_does_not_cast(
        Kind::BuildRefusesOnly,
        "the value does not fit the dtype it is given, or is a string given Boolean, so the \
         catalogue builds no literal to compare and the step engine refuses the step before the \
         walk is asked (#225)",
        &["conversion from", "casting from", "cannot cast "],
    )
}

fn known() -> Vec<Known<Kind>> {
    let mut known = known_literal_casts();
    known.extend([
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("value", "null").one_of(
                "method",
                [
                    "Expr.eq(other)",
                    "Expr.ne(other)",
                    "Expr.gt(other)",
                    "Expr.ge(other)",
                    "Expr.lt(other)",
                    "Expr.le(other)",
                    "Expr.is_between(lower_bound)",
                    "Expr.is_between(upper_bound)",
                ],
            ),
            "a column compared with a null with an explicit dtype, by a comparison that does not \
             compare nulls, is folded by Polars into a null, which leaves the key not elementwise; \
             the rule key-is-elementwise refuses a column compared with a null literal without an \
             explicit dtype and not one with an explicit dtype (#228)",
        )
        .saying("must be elementwise"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .starts("column", "Int")
                .is("dtype", "UInt128")
                .one_of(
                    "method",
                    [
                        "Expr.eq(other)",
                        "Expr.ne(other)",
                        "Expr.gt(other)",
                        "Expr.ge(other)",
                        "Expr.lt(other)",
                        "Expr.le(other)",
                        "Expr.is_between(lower_bound)",
                        "Expr.is_between(upper_bound)",
                    ],
                )
                .one_of(
                    "value",
                    [
                        r#""170141183460469231731687303715884105728""#,
                        r#""340282366920938463463374607431768211455""#,
                        "1.7014118346046923e38",
                        "3.4028234663852886e38",
                    ],
                ),
            "a UInt128 literal above the Int128 range becomes null when Polars coerces a \
             comparison with a signed column. Polars folds the null comparison into a \
             non-elementwise key, which the walk does not recognize (#279)",
        )
        .saying("must be elementwise"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().is("dtype", "Date").one_of(
                "value",
                ["-2147483648", "-2147483648.0", "2147483647", "2147483647.0"],
            ),
            "Polars panics when it reads a Date literal whose day count falls outside the \
             calendar range it supports (a Polars bug candidate, #292)",
        )
        .saying("Polars panicked: out-of-range date"),
        Known::new(
            Kind::SetAside,
            Pattern::new().contains_one_of(
                "dtype",
                [
                    "Binary",
                    "Categorical",
                    "Date",
                    "Duration",
                    "Time",
                    "String",
                    "none",
                ],
            ),
            "Polars refuses to compare the two dtypes at all, a string, a binary, a \
             `Categorical` or a date literal with a column of integers, which the grid of \
             comparisons with a literal judges; this grid asks only whether the key is \
             elementwise",
        )
        .saying_one_of(&[
            "cannot compare categorical with",
            "cannot compare string with numeric",
            "could not determine supertype of",
            "could not evaluate",
            "got invalid or ambiguous dtypes",
        ]),
    ]);
    known
}

#[test]
fn the_walk_refuses_a_missing_comparison_with_a_literal_for_the_columns_polars_refuses_it_for() {
    verdicts().assert_agree(&known(), 15_760);
}

/// The fixed inputs of the original column-key grid, including values between the class edges.
fn original_literals() -> Choices<Literal> {
    let integers = [
        -1,
        0,
        1,
        127,
        128,
        255,
        256,
        300,
        65_536,
        70_000,
        (1 << 24) - 1,
        1 << 24,
        100_000_000,
        1 << 31,
        (1 << 53) - 1,
        1 << 53,
        1 << 60,
        i64::MIN,
        i64::MAX,
        -129,
    ];
    let floats = [
        -1.0,
        0.0,
        100.0,
        300.0,
        1.5,
        -1.5,
        16_777_216.0,
        16_777_217.5,
        9_007_199_254_740_992.0,
        1e18,
        2e38,
    ];
    let strings = [
        "300",
        "-1",
        "1.5",
        "100000000",
        "170141183460469231731687303715884105727",
        "170141183460469231731687303715884105728",
        "340282366920938463463374607431768211455",
    ];
    let dtypes = literals::dtype_words().keep_unless(|label, word| {
        let dtype_group = Representative::from_name(label).map(axes::dtype_group_of_class);
        (word.is_some()
            && !matches!(
                dtype_group,
                Some("signed integer" | "unsigned integer" | "float" | "Boolean")
            ))
        .then(|| "the original comparisons use only numeric and Boolean dtype words".to_owned())
    });
    let values = integers
        .into_iter()
        .map(Written::Integer)
        .chain(floats.into_iter().map(Written::Float))
        .chain(
            strings
                .into_iter()
                .map(|string| Written::String(string.to_owned())),
        );
    let mut literals = Choices::new("literal");
    for excluded in dtypes.left_out() {
        literals = literals.leave_out(format!("dtype {}", excluded.label), excluded.reason.clone());
    }
    for value in values {
        for (_, word) in dtypes.iter() {
            if word.is_none() && matches!(value, Written::String(_)) {
                literals = literals.leave_out(
                    value.label(),
                    "the original grid uses a string as the spelling of a numeric or Boolean value with an explicit dtype",
                );
                continue;
            }
            literals = literals.with(
                value.label_as(word.as_deref()),
                Literal {
                    value: Some(value.clone()),
                    word: word.clone(),
                },
            );
        }
    }
    literals
}

fn original_case(point: &Point) -> Result<Case, String> {
    let mut compared = point.column.clone().expect("a column");
    "x".clone_into(&mut compared.name);
    let working = df!("x" => [1_i64, 1, 2])
        .expect("the table")
        .lazy()
        .select([col("x").cast(compared.dtype.clone())])
        .collect()
        .expect("the column cast to its dtype");
    let other = df!("ra" => [1_i64, 2, 3], "rk" => [1_i64, 2, 3]).expect("the other table");
    Case::of_step(
        "LazyFrame.join",
        json!({
            "left_on": many(vec![compared_key(point, &compared)?]),
            "right_on": many(vec![column("rk")]),
            "other": { "table": "other" },
        }),
        working,
        Connections::new().table("other", other),
    )
}

#[test]
fn a_missing_comparison_cast_to_int64_agrees_with_polars_as_a_key_beside_a_column() {
    let methods = comparisons().keep_unless(|_, param| {
        (!matches!(param.method(), "Expr.eq_missing" | "Expr.ne_missing"))
            .then(|| "the original grid compares nulls as values".to_owned())
    });
    let grid = Grid::<Point>::new("missing-comparisons-against-a-column")
        .axis(integer_columns(), |point, column| {
            point.column = Some(column.clone());
        })
        .axis(methods, |point, param| point.param = Some(*param))
        .axis(axes::orders("order"), |point, first| point.first = *first)
        .axis(original_literals(), |point, literal| {
            point.literal.clone_from(literal);
        });
    assert_eq!(grid.size(), 22_520);
    grid.judge(|point| key_question().judge(original_case(point)))
        .assert_agree(&known_literal_casts(), 15_760);
}
