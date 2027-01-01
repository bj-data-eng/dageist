//! The grids of this file hold to Polars the step `LazyFrame.set_sorted` and the catalogued steps
//! that follow it. They check that the walk and Polars both allow or both refuse the steps of each
//! cell.
//!
//! What Python does before it asks Polars, as `lazyframe/frame.py` of the release and its binding
//! (`hint_sorted`) read: the columns are the names of `column`, one or a list, followed by those of
//! `more_columns`, each a name as it is written; one Boolean of `descending` or `nulls_last` is a
//! list of one; a list that holds a `None` is refused, and then a list whose length is neither the
//! count of columns nor one, `descending` before `nulls_last`. Polars accepts the claim at schema
//! resolution. Where it executes the step it looks up the first column alone and marks it as
//! sorted, and refuses a name that the table lacks; a later step that reads the plan reads the
//! claim of every column of the list. Polars does not check the claim.
//!
//! What the grids cross:
//!
//! - a column of every class and dtype of the world, with each Boolean omitted, true and false, on
//!   a table of rows, of no rows and of nulls, in each of Polars' engines; no order is true of the
//!   world's rows, but for the column of the `Null` dtype, whose rows are all null;
//! - the lists of columns (none; one; two; three; a name given twice; `column` as a list alone and
//!   beside `more_columns`; a name of the form `^...$` that is a column and one that is not; a
//!   first and a later column that the table lacks) with each Boolean omitted, true, false, and a
//!   list of each length from zero to four, with a `None` among them, on the same tables and
//!   engines;
//! - every catalogued step of a table, a join of every `how`, and a merge and an update by the
//!   column, the other table of each as it is and holding the claim too, after a claim of a column
//!   of every class, alone and before the column `n`, with each setting of `descending` and
//!   `nulls_last`, on rows the claim is true of, on rows in the reverse order, on rows with a null
//!   between two values, on no rows and on rows of nulls, in each of Polars' engines, run as one
//!   plan, as the output of a document is, and step by step, as the rows of a run are counted;
//! - the same steps after a claim whose first column, or a later one, the table lacks, on rows with
//!   a null between two values, on no rows and on rows of nulls.
//!
//! The grids compare what is allowed and refused. Whether the rows a later step gives are right
//! where the claim is false is the data's, which Polars does not check.
//!
//! What the axes leave out, and why, each on its axis and named in the tally.
//!
//! The engine worker judges the cells of the grids of the step alone. It is given no cell of the
//! grids of the steps after it, whose judge asks two steps.

use std::collections::BTreeSet;

use dageist_catalog::EntryKind;
use dageist_editor::document::{Document, WalkRefusal};
use dageist_engine_contract::{Inputs, RefusalSource};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars::polars_types::from_polars_schema;
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::axes::{
    BooleansPerKey, TableRows, booleans_per_key, engines, shaped, table_rows,
};
use dageist_polars_fuzz::doc::{self, call, column, column_then, many};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::world::{Column, World};
use dageist_polars_fuzz::{asked_policy, fixture_engine, panics, parity, with_engine};
use polars::prelude::{
    DataFrame, Engine, IntoLazy, IntoSeries, LazyFrame, ListChunked, NamedFrom, Series,
    SortMultipleOptions, StructChunked,
};
use serde_json::{Map, Value, json};

use super::explode_elements::{by_in_memory_engine, in_memory_line, streaming_line};
use super::shared_lines::no_value_to_cast;

const SET_SORTED: &str = "LazyFrame.set_sorted";

// ---------------------------------------------------------------------------
// The step alone

/// The settings of one Boolean parameter where the columns are one: omitted and one Boolean.
fn booleans(name: &'static str) -> Choices<BooleansPerKey> {
    Choices::of(
        name,
        [
            ("omitted", BooleansPerKey::Omitted),
            ("true", BooleansPerKey::One(true)),
            ("false", BooleansPerKey::One(false)),
        ],
    )
    .leave_out(
        "a list of Booleans",
        "the grid of the lists of columns crosses a list of each length with each list of columns; \
         what a list is refused for does not depend on the class of a column",
    )
}

/// The columns a step names: those of `column`, one name or a list, and those of
/// `more_columns`.
#[derive(Debug, Clone, Default)]
struct Names {
    column: Vec<String>,
    more: Vec<String>,
}

fn names(column: &[&str], more: &[&str]) -> Names {
    let owned = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    Names {
        column: owned(column),
        more: owned(more),
    }
}

fn names_of(names: &Names) -> Map<String, Value> {
    let mut arguments = Map::new();
    arguments.insert("column".to_owned(), json!({ "columns": names.column }));
    if !names.more.is_empty() {
        let more = names
            .more
            .iter()
            .map(|name| json!({ "columns": [name] }))
            .collect();
        arguments.insert("more_columns".to_owned(), many(more));
    }
    arguments
}

/// The lists of columns, over the helpers `k`, `n` and `m` and a column named `^k$`. `zz` and `^n$`
/// name no column of the table.
fn lists_of_columns() -> Choices<Names> {
    Choices::of(
        "columns",
        [
            ("none, an empty list", names(&[], &[])),
            ("one", names(&["n"], &[])),
            ("two", names(&["n"], &["m"])),
            ("three", names(&["n"], &["m", "k"])),
            ("a list of two", names(&["n", "m"], &[])),
            ("a list of two and one more", names(&["n", "m"], &["k"])),
            ("an empty list and one more", names(&[], &["n"])),
            ("one twice", names(&["n"], &["n"])),
            ("one twice in a list", names(&["n", "n"], &[])),
            (
                "a name of the form ^...$ that is a column",
                names(&["^k$"], &[]),
            ),
            (
                "a name of the form ^...$ that is no column",
                names(&["^n$"], &[]),
            ),
            (
                "a later name of the form ^...$ that is no column",
                names(&["n"], &["^n$"]),
            ),
            ("the first lacking", names(&["zz"], &[])),
            ("the first lacking before one", names(&["zz"], &["n"])),
            ("the first lacking in a list", names(&["zz", "n"], &[])),
            (
                "the first lacking in more_columns",
                names(&[], &["zz", "n"]),
            ),
            ("a later lacking", names(&["n"], &["zz"])),
            ("a later lacking in a list", names(&["n", "zz"], &[])),
        ],
    )
}

#[derive(Default, Clone)]
struct Point {
    column: Option<Column>,
    names: Names,
    descending: BooleansPerKey,
    nulls_last: BooleansPerKey,
    rows: Option<TableRows>,
    engine: Option<Engine>,
}

/// The arguments of the claim of `names` with the Booleans given.
fn arguments(names: &Names, descending: &BooleansPerKey, nulls_last: &BooleansPerKey) -> Value {
    let mut arguments = names_of(names);
    for (parameter, given) in [("descending", descending), ("nulls_last", nulls_last)] {
        if let Some(value) = given.json() {
            arguments.insert(parameter.to_owned(), value);
        }
    }
    Value::Object(arguments)
}

/// The helpers and a column named `^k$`, which a claim reads as the name it is.
fn helpers_and_a_pattern_name() -> DataFrame {
    let mut table = World::get().of(&[]);
    table
        .with_column(Series::new("^k$".into(), [1_i64, 2, 3]).into())
        .expect("a column of three rows");
    table
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .cannot_tell(|_| true)
        .with_dtypes()
}

fn judged(point: &Point, table: DataFrame) -> Judged<Outcome> {
    let built = Case::of_step(
        SET_SORTED,
        arguments(&point.names, &point.descending, &point.nulls_last),
        shaped(&table, point.rows.unwrap_or(TableRows::AsTheyAre)),
        Connections::new(),
    );
    question()
        .on(point.engine.unwrap_or(Engine::Auto))
        .judge(built)
}

fn column_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("set-sorted-column")
        .axis(World::get().columns("column"), |point, held| {
            point.names = names(&[&held.name], &[]);
            point.column = Some(held.clone());
        })
        .axis(booleans("descending"), |point, given| {
            point.descending = given.clone();
        })
        .axis(booleans("nulls_last"), |point, given| {
            point.nulls_last = given.clone();
        })
        .axis(table_rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let held = point.column.as_ref().expect("a column");
            judged(point, World::get().of(&[held.label.as_str()]))
        })
}

#[test]
fn a_claim_of_a_column_of_every_class_is_what_polars_says() {
    column_verdicts().assert_agree(&[], 1_000);
}

fn columns_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("set-sorted-columns")
        .axis(lists_of_columns(), |point, listed| {
            point.names = listed.clone();
        })
        .axis(booleans_per_key("descending", 3), |point, given| {
            point.descending = given.clone();
        })
        .axis(booleans_per_key("nulls_last", 3), |point, given| {
            point.nulls_last = given.clone();
        })
        .axis(table_rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, helpers_and_a_pattern_name()))
}

#[test]
fn a_claim_of_each_list_of_columns_with_each_list_of_booleans_is_what_polars_says() {
    columns_verdicts().assert_agree(&[], 5_000);
}

// ---------------------------------------------------------------------------
// The steps after a claim

/// What the step after a claim reads of the claim: the claimed column and the claim's Booleans.
struct Claim<'a> {
    column: &'a str,
    descending: bool,
    nulls_last: bool,
}

/// A step that follows a claim.
struct After {
    label: &'static str,
    step: fn(&Claim<'_>) -> Value,
    /// Whether the other table of a join holds the claim too.
    other_is_marked: bool,
    /// A column the step reads beside those of the table, which no claim names.
    beside: Option<Beside>,
}

/// A column a step that reshapes a table reads.
#[derive(Debug, Clone, Copy)]
enum Beside {
    /// `l`, a `List` of one integer in each row.
    List,
    /// `s`, a `Struct` of one integer field.
    Struct,
}

fn after(label: &'static str, step: fn(&Claim<'_>) -> Value) -> After {
    After {
        label,
        step,
        other_is_marked: false,
        beside: None,
    }
}

fn after_beside(label: &'static str, beside: Beside, step: fn(&Claim<'_>) -> Value) -> After {
    After {
        beside: Some(beside),
        ..after(label, step)
    }
}

/// The two steps of a join of one `how`: the other table as it is, and holding the claim too.
fn after_join(
    label: &'static str,
    marked: &'static str,
    step: fn(&Claim<'_>) -> Value,
) -> [After; 2] {
    [
        after(label, step),
        After {
            other_is_marked: true,
            ..after(marked, step)
        },
    ]
}

fn greatest_over(entry: &str, claim: &Claim<'_>) -> Value {
    then(
        entry,
        json!({ "named_exprs": doc::named(vec![(
            "w",
            column_then(
                claim.column,
                vec![
                    call("Expr.max", json!({})),
                    call(
                        "Expr.over",
                        json!({ "partition_by": many(vec![column(claim.column)]) }),
                    ),
                ],
            ),
        )]) }),
    )
}

fn cast_to(claim: &Claim<'_>, dtype: &str) -> Value {
    then(
        "LazyFrame.cast",
        json!({ "dtypes": { "pairs": [[one_column(claim.column), { "dtype": dtype }]] } }),
    )
}

/// A pivot of `on` by `index`, whose cells hold `aggregate` of `values`.
fn pivoted(on: &str, on_columns: &str, index: &str, values: &str, aggregate: &str) -> Value {
    then(
        "LazyFrame.pivot",
        json!({
            "on": one_column(on),
            "on_columns": { "table": on_columns },
            "index": one_column(index),
            "values": one_column(values),
            "aggregate_function": doc::expression_from(
                call("polars.element", json!({})),
                vec![call(aggregate, json!({}))],
            ),
        }),
    )
}

fn then(entry: &str, arguments: Value) -> Value {
    doc::step("t", entry, arguments)
}

fn sorted_by(by: &[&str], descending: bool, nulls_last: bool) -> Value {
    then(
        "LazyFrame.sort",
        json!({
            "by": many(by.iter().map(|name| column(name)).collect()),
            "descending": doc::boolean(descending),
            "nulls_last": doc::boolean(nulls_last),
        }),
    )
}

fn ranked(entry: &str, claim: &Claim<'_>) -> Value {
    then(
        entry,
        json!({ "k": doc::integer(2), "by": many(vec![column(claim.column)]) }),
    )
}

fn grouped(keys: &[&str], finish: Value) -> Value {
    doc::grouping(
        "t",
        json!({ "by": many(keys.iter().map(|name| column(name)).collect()) }),
        vec![finish],
    )
}

/// `group_by_dynamic` over `index` by windows at each `every`, the maximum of `n` in each.
fn dynamic(index: &str, every: &str) -> Value {
    doc::window_grouping(
        "t",
        "LazyFrame.group_by_dynamic",
        json!({ "index_column": { "columns": [index] }, "every": { "duration": every } }),
        vec![call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![column_then("n", vec![call("Expr.max", json!({}))])]) }),
        )],
    )
}

/// `rolling` over `index` by windows of `period`, the maximum of `n` in each.
fn rolled(index: &str, period: &str) -> Value {
    doc::window_grouping(
        "t",
        "LazyFrame.rolling",
        json!({ "index_column": { "columns": [index] }, "period": { "duration": period } }),
        vec![call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![column_then("n", vec![call("Expr.max", json!({}))])]) }),
        )],
    )
}

fn one_column(name: &str) -> Value {
    json!({ "columns": [name] })
}

fn joined(claim: &Claim<'_>, how: &str) -> Value {
    then(
        "LazyFrame.join",
        json!({
            "other": { "table": "other" },
            "on": many(vec![column(claim.column)]),
            "how": doc::choice(how),
        }),
    )
}

/// The other table put together with the table of the cell by `entry`, a `concat` or a `union`.
fn put_together(entry: &str, how: &str) -> Value {
    then(
        entry,
        json!({
            "items": many(vec![json!({ "table": "other" })]),
            "how": doc::choice(how),
        }),
    )
}

fn filled(strategy: &str) -> Value {
    then(
        "LazyFrame.fill_null",
        json!({ "strategy": doc::choice(strategy) }),
    )
}

/// The labels of the two steps of `join_where`, the other table as it is and marked.
const JOIN_WHERE_STEPS: [&str; 2] = [
    "join_where, the column below that of the other table",
    "join_where, the column below that of the other table, which is marked",
];

/// The catalogued steps that follow a claim: every step of a table, a join of every `how`, and an
/// asof join, a `join_where` by an inequality, a merge and an update by the column, the other
/// table of each as it is and holding the claim too. A `concat` and a `union` put that table below
/// the table of the cell, and align the two by `align` and by `align_right`, which join them on
/// every column and sort the rows by those.
fn afters() -> Vec<After> {
    let mut steps = vec![
        after("sort as claimed", |claim| {
            sorted_by(&[claim.column], claim.descending, claim.nulls_last)
        }),
        after("sort, descending the other way", |claim| {
            sorted_by(&[claim.column], !claim.descending, claim.nulls_last)
        }),
        after("sort, nulls at the other end", |claim| {
            sorted_by(&[claim.column], claim.descending, !claim.nulls_last)
        }),
        after("sort by the column, then n", |claim| {
            sorted_by(&[claim.column, "n"], claim.descending, claim.nulls_last)
        }),
        after("top_k", |claim| ranked("LazyFrame.top_k", claim)),
        after("bottom_k", |claim| ranked("LazyFrame.bottom_k", claim)),
        after("group_by the column, len", |claim| {
            grouped(&[claim.column], call("LazyGroupBy.len", json!({})))
        }),
        after("group_by the column and n, len", |claim| {
            grouped(&[claim.column, "n"], call("LazyGroupBy.len", json!({})))
        }),
        after("group_by the column, max of n", |claim| {
            grouped(
                &[claim.column],
                call(
                    "LazyGroupBy.agg",
                    json!({ "aggs": many(vec![column_then("n", vec![call("Expr.max", json!({}))])]) }),
                ),
            )
        }),
        after("group_by_dynamic over the column, every 2i", |claim| {
            dynamic(claim.column, "2i")
        }),
        after("group_by_dynamic over the column, every 2d", |claim| {
            dynamic(claim.column, "2d")
        }),
        after("rolling over the column, windows of 2i", |claim| {
            rolled(claim.column, "2i")
        }),
        after("rolling over the column, windows of 2d", |claim| {
            rolled(claim.column, "2d")
        }),
        after("unique by the column", |claim| {
            then(
                "LazyFrame.unique",
                json!({ "subset": many(vec![column(claim.column)]) }),
            )
        }),
        after("unique", |_| then("LazyFrame.unique", json!({}))),
        after("max", |_| then("LazyFrame.max", json!({}))),
        after("min", |_| then("LazyFrame.min", json!({}))),
        after("median", |_| then("LazyFrame.median", json!({}))),
        after("quantile", |_| {
            then(
                "LazyFrame.quantile",
                json!({ "quantile": doc::float_literal(0.5) }),
            )
        }),
        after("mean", |_| then("LazyFrame.mean", json!({}))),
        after("sum", |_| then("LazyFrame.sum", json!({}))),
        after("std", |_| then("LazyFrame.std", json!({}))),
        after("var", |_| then("LazyFrame.var", json!({}))),
        after("count", |_| then("LazyFrame.count", json!({}))),
        after("null_count", |_| then("LazyFrame.null_count", json!({}))),
        after("fill_null forward", |_| filled("forward")),
        after("fill_null backward", |_| filled("backward")),
        after("fill_null max", |_| filled("max")),
        after("interpolate", |_| then("LazyFrame.interpolate", json!({}))),
        after("drop_nulls of the column", |claim| {
            then(
                "LazyFrame.drop_nulls",
                json!({ "subset": one_column(claim.column) }),
            )
        }),
        after("filter on the column", |claim| {
            then(
                "LazyFrame.filter",
                json!({ "predicates": many(vec![column_then(
                    claim.column,
                    vec![call("Expr.is_not_null", json!({}))],
                )]) }),
            )
        }),
        after("reverse", |_| then("LazyFrame.reverse", json!({}))),
        after("head of one row", |_| {
            then("LazyFrame.head", json!({ "n": doc::integer(1) }))
        }),
        after("shift", |_| then("LazyFrame.shift", json!({}))),
        after("drop the column", |claim| {
            then(
                "LazyFrame.drop",
                json!({ "columns": many(vec![one_column(claim.column)]) }),
            )
        }),
        after("drop n", |_| {
            then(
                "LazyFrame.drop",
                json!({ "columns": many(vec![one_column("n")]) }),
            )
        }),
        after("select n", |_| {
            then(
                "LazyFrame.select",
                json!({ "exprs": many(vec![column("n")]) }),
            )
        }),
        after("match the schema of n alone", |_| {
            then(
                "LazyFrame.match_to_schema",
                json!({
                    "schema": { "pairs": [[one_column("n"), { "dtype": "Int64" }]] },
                    "extra_columns": doc::choice("ignore"),
                }),
            )
        }),
        after("select the column", |claim| {
            then(
                "LazyFrame.select",
                json!({ "exprs": many(vec![column(claim.column)]) }),
            )
        }),
        after("rename the column", |claim| {
            then(
                "LazyFrame.rename",
                json!({ "mapping": { "pairs": [[one_column(claim.column), { "string": "renamed" }]] } }),
            )
        }),
        after("set_sorted of n", |_| {
            then(SET_SORTED, json!({ "column": one_column("n") }))
        }),
        after("the greatest over the column", |claim| {
            greatest_over("LazyFrame.with_columns", claim)
        }),
        after("with_row_index", |_| {
            then("LazyFrame.with_row_index", json!({}))
        }),
        after("cast the column to String", |claim| {
            cast_to(claim, "String")
        }),
        after("cast the column to Float64", |claim| {
            cast_to(claim, "Float64")
        }),
        after("clear", |_| then("LazyFrame.clear", json!({}))),
        after("drop_nans", |_| then("LazyFrame.drop_nans", json!({}))),
        after("fill_nan", |_| {
            then("LazyFrame.fill_nan", json!({ "value": doc::float(0.5) }))
        }),
        after("first", |_| then("LazyFrame.first", json!({}))),
        after("last", |_| then("LazyFrame.last", json!({}))),
        after("limit of one row", |_| {
            then("LazyFrame.limit", json!({ "n": doc::integer(1) }))
        }),
        after("tail of one row", |_| {
            then("LazyFrame.tail", json!({ "n": doc::integer(1) }))
        }),
        after("slice from the second row", |_| {
            then("LazyFrame.slice", json!({ "offset": doc::integer(1) }))
        }),
        after("gather_every second row", |_| {
            then("LazyFrame.gather_every", json!({ "n": doc::integer(2) }))
        }),
        after("gather the first row", |_| {
            then(
                "LazyFrame.gather",
                json!({
                    "indices": many(vec![doc::integer(0)]),
                    "null_on_oob": doc::boolean(true),
                }),
            )
        }),
        after("remove the nulls of the column", |claim| {
            then(
                "LazyFrame.remove",
                json!({ "predicates": many(vec![column_then(
                    claim.column,
                    vec![call("Expr.is_null", json!({}))],
                )]) }),
            )
        }),
        after("select_seq the column", |claim| {
            then(
                "LazyFrame.select_seq",
                json!({ "exprs": many(vec![column(claim.column)]) }),
            )
        }),
        after("with_columns_seq, the greatest over the column", |claim| {
            greatest_over("LazyFrame.with_columns_seq", claim)
        }),
        after_beside("explode a list beside the column", Beside::List, |_| {
            then("LazyFrame.explode", json!({ "columns": one_column("l") }))
        }),
        after_beside("unnest a struct beside the column", Beside::Struct, |_| {
            then("LazyFrame.unnest", json!({ "columns": one_column("s") }))
        }),
        after("unpivot n and m beside the column", |claim| {
            then(
                "LazyFrame.unpivot",
                json!({
                    "on": { "columns": ["n", "m"] },
                    "index": one_column(claim.column),
                }),
            )
        }),
        after("pivot by the column, the sum of m", |claim| {
            pivoted("n", "on_n", claim.column, "m", "Expr.sum")
        }),
        after("pivot the greatest of the column", |claim| {
            pivoted("k", "on_k", "n", claim.column, "Expr.max")
        }),
    ];
    for joins in [
        after_join(
            "inner join on the column",
            "inner join on the column, the other table marked",
            |claim| joined(claim, "inner"),
        ),
        after_join(
            "left join on the column",
            "left join on the column, the other table marked",
            |claim| joined(claim, "left"),
        ),
        after_join(
            "right join on the column",
            "right join on the column, the other table marked",
            |claim| joined(claim, "right"),
        ),
        after_join(
            "full join on the column",
            "full join on the column, the other table marked",
            |claim| joined(claim, "full"),
        ),
        after_join(
            "semi join on the column",
            "semi join on the column, the other table marked",
            |claim| joined(claim, "semi"),
        ),
        after_join(
            "anti join on the column",
            "anti join on the column, the other table marked",
            |claim| joined(claim, "anti"),
        ),
        after_join("cross join", "cross join, the other table marked", |_| {
            then(
                "LazyFrame.join",
                json!({ "other": { "table": "other" }, "how": doc::choice("cross") }),
            )
        }),
        after_join(
            "join_asof on the column",
            "join_asof on the column, the other table marked",
            |claim| {
                then(
                    "LazyFrame.join_asof",
                    json!({ "other": { "table": "other" }, "on": column(claim.column) }),
                )
            },
        ),
        after_join(JOIN_WHERE_STEPS[0], JOIN_WHERE_STEPS[1], |claim| {
            let other = format!("{}_right", claim.column);
            then(
                "LazyFrame.join_where",
                json!({
                    "other": { "table": "other" },
                    "predicates": many(vec![column_then(
                        claim.column,
                        vec![call("Expr.lt", json!({ "other": column(&other) }))],
                    )]),
                }),
            )
        }),
        after_join(
            "merge_sorted by the column",
            "merge_sorted by the column, the other table marked",
            |claim| {
                then(
                    "LazyFrame.merge_sorted",
                    json!({
                        "other": { "table": "other" },
                        "key": many(vec![one_column(claim.column)]),
                    }),
                )
            },
        ),
        after_join(
            "concat, vertical",
            "concat, vertical, the other table marked",
            |_| put_together("polars.concat", "vertical"),
        ),
        after_join(
            "concat, align",
            "concat, align, the other table marked",
            |_| put_together("polars.concat", "align"),
        ),
        after_join(
            "concat, align_right",
            "concat, align_right, the other table marked",
            |_| put_together("polars.concat", "align_right"),
        ),
        after_join(
            "union, vertical",
            "union, vertical, the other table marked",
            |_| put_together("polars.union", "vertical"),
        ),
        after_join(
            "union, align",
            "union, align, the other table marked",
            |_| put_together("polars.union", "align"),
        ),
        after_join(
            "union, align_right",
            "union, align_right, the other table marked",
            |_| put_together("polars.union", "align_right"),
        ),
        after_join(
            "update on the column",
            "update on the column, the other table marked",
            |claim| {
                then(
                    "LazyFrame.update",
                    json!({
                        "other": { "table": "other" },
                        "on": many(vec![one_column(claim.column)]),
                    }),
                )
            },
        ),
    ] {
        steps.extend(joins);
    }
    steps
}

fn after_axis() -> Choices<usize> {
    Choices::of(
        "step",
        afters()
            .iter()
            .enumerate()
            .map(|(at, after)| (after.label, at)),
    )
    .leave_out(
        "`having`, and the calls that finish a grouped step other than `len` and `agg`: `all`, \
         `first`, `head`, `last`, `max`, `mean`, `median`, `min`, `n_unique`, `quantile`, `sum` \
         and `tail`",
        "the keys of the `group_by` read the claim and are crossed, and what a lacking column \
         does depends on which columns the finish reads",
    )
    .leave_out(
        "`concat` and `union` with `vertical_relaxed`, `diagonal` or `diagonal_relaxed`",
        "the two tables have the same columns and dtypes, so that Polars plans these as \
         `vertical`",
    )
    .leave_out(
        "`concat` and `union` with `horizontal` or `horizontal_extend`",
        "every column name of one table is in the other, which Polars refuses side by side \
         whatever the claim",
    )
    .leave_out(
        "`concat` and `union` with `align_full`",
        "it is built as `align` is, with a full join",
    )
    .leave_out(
        "`concat` and `union` with `align_inner` or `align_left`",
        "the plan of each differs from that of `align` in the type of its join alone, on tables \
         with rows and with none. The join is on every column, more than a claim names, so that \
         no engine of Polars joins by the order of the claim",
    )
}

/// Every step of a table that the catalogue holds follows a claim in the grids.
#[test]
fn every_step_of_a_table_follows_a_claim() {
    let claim = Claim {
        column: "c",
        descending: false,
        nulls_last: false,
    };
    let crossed: BTreeSet<String> = afters()
        .iter()
        .map(|after| {
            let step = (after.step)(&claim);
            step["call"]["entry"].as_str().expect("an entry").to_owned()
        })
        .collect();
    let steps: BTreeSet<String> = dageist_catalog::entries()
        .iter()
        .filter(|entry| matches!(entry.kind(), EntryKind::Frame | EntryKind::Grouping))
        .map(|entry| entry.id().as_str().to_owned())
        .collect();
    assert_eq!(crossed, steps);
}

/// The columns a claim names beside the claimed column.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Claimed {
    #[default]
    Alone,
    BeforeN,
    AfterLacking,
    BeforeLacking,
}

fn claimed_columns() -> Choices<Claimed> {
    Choices::of(
        "claimed",
        [
            ("the column", Claimed::Alone),
            ("the column, then n", Claimed::BeforeN),
        ],
    )
}

fn claimed_beside_a_lacking_column() -> Choices<Claimed> {
    Choices::of(
        "claimed",
        [
            (
                "a column the table lacks, then the column",
                Claimed::AfterLacking,
            ),
            (
                "the column, then a column the table lacks",
                Claimed::BeforeLacking,
            ),
        ],
    )
}

/// The rows a claim is made of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Data {
    /// The rows in the order the claim says, which it is true of.
    Ordered,
    /// The rows with `descending` the other way, which the claim is false of where they differ.
    Reversed,
    /// The world's rows: a value, a null and another value, which no claim of an order is true of.
    /// The rows of the column of the `Null` dtype are all null.
    #[default]
    NullBetween,
    NoRows,
    AllNull,
}

fn data() -> Choices<Data> {
    Choices::of(
        "data",
        [
            ("in the claimed order", Data::Ordered),
            ("in the other order", Data::Reversed),
            ("a null between two values", Data::NullBetween),
            ("no rows", Data::NoRows),
            ("every column all null", Data::AllNull),
        ],
    )
}

fn settings_of_the_claim() -> Choices<(bool, bool)> {
    Choices::of(
        "claim",
        [
            ("ascending, nulls first", (false, false)),
            ("ascending, nulls last", (false, true)),
            ("descending, nulls first", (true, false)),
            ("descending, nulls last", (true, true)),
        ],
    )
}

/// How the two steps are executed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Run {
    #[default]
    OnePlan,
    StepByStep,
}

fn runs() -> Choices<Run> {
    Choices::of(
        "run",
        [
            ("as one plan", Run::OnePlan),
            ("step by step", Run::StepByStep),
        ],
    )
}

#[derive(Default, Clone)]
struct Then {
    column: Option<Column>,
    claimed: Claimed,
    setting: (bool, bool),
    data: Data,
    after: usize,
    run: Run,
    engine: Option<Engine>,
}

/// The table of the cell: the column and the helpers, the column its step reads beside them, with
/// the rows of its data.
fn table_of(point: &Then, held: &Column, beside: Option<Beside>) -> Result<DataFrame, String> {
    let mut table = World::get().of(&[held.label.as_str()]);
    let added = match beside {
        Some(Beside::List) => Some(
            ListChunked::from_iter((1..=3_i64).map(|item| Some(Series::new("".into(), [item]))))
                .into_series()
                .with_name("l".into()),
        ),
        Some(Beside::Struct) => Some(
            StructChunked::from_series(
                "s".into(),
                3,
                [Series::new("x".into(), [1_i64, 2, 3])].iter(),
            )
            .map_err(|error| error.to_string())?
            .into_series(),
        ),
        None => None,
    };
    if let Some(added) = added {
        table
            .with_column(added.into())
            .map_err(|error| error.to_string())?;
    }
    let (descending, nulls_last) = point.setting;
    let by: Vec<&str> = match point.claimed {
        Claimed::BeforeN => vec![held.name.as_str(), "n"],
        _ => vec![held.name.as_str()],
    };
    Ok(match point.data {
        Data::NullBetween => table,
        Data::NoRows => shaped(&table, TableRows::None),
        Data::AllNull => shaped(&table, TableRows::AllNull),
        Data::Ordered | Data::Reversed => {
            let descending = descending != (point.data == Data::Reversed);
            let options = SortMultipleOptions::default()
                .with_order_descending(descending)
                .with_nulls_last(nulls_last);
            panics::watch(|| table.sort(by.clone(), options.clone()))
                .map_err(|panic| format!("Polars cannot sort {}: {panic}", held.label))?
                .map_err(|error| format!("Polars cannot sort {}: {error}", held.label))?
        }
    })
}

/// The tables connected to the second step of a cell: the other table of a join, and the values a
/// pivot makes columns for.
struct Others {
    other: DataFrame,
    /// The other table as a join is given it: its plan, which holds the claim where the step says.
    other_plan: LazyFrame,
    on_n: DataFrame,
    on_k: DataFrame,
}

impl Others {
    /// The other table is the table of the cell. Where `marked` holds a claim, its plan ends with
    /// that claim, as the output of a transform whose last step is `set_sorted` does.
    fn new(table: &DataFrame, marked: Option<Value>) -> Result<Self, String> {
        let plan = table.clone().lazy();
        let other_plan = match marked {
            Some(claim) => {
                let text = doc::document(vec![doc::step("s", SET_SORTED, claim)]);
                let document = Document::read(&text, asked_policy())
                    .map_err(|error| format!("not a document: {error}"))?;
                let none = |_: &str| None;
                let literals = |_: &str| None;
                ask::plan_of(document.steps(), plan, Connected::new(&none, &literals))?
            }
            None => plan,
        };
        let of = |series: Series| {
            DataFrame::new(2, vec![series.into()]).map_err(|error| error.to_string())
        };
        Ok(Self {
            other: table.clone(),
            other_plan,
            on_n: of(Series::new("n".into(), [1_i64, 2]))?,
            on_k: of(Series::new("k".into(), ["a", "b"]))?,
        })
    }

    fn plan(&self, name: &str) -> Option<LazyFrame> {
        match name {
            "other" => Some(self.other_plan.clone()),
            "on_n" => Some(self.on_n.clone().lazy()),
            "on_k" => Some(self.on_k.clone().lazy()),
            _ => None,
        }
    }

    fn inputs(&self) -> Inputs {
        let mut inputs = Inputs::new();
        for (name, table) in [
            ("other", &self.other),
            ("on_n", &self.on_n),
            ("on_k", &self.on_k),
        ] {
            inputs
                .add_frame(
                    name,
                    name,
                    &fixture_engine().frame_from_lazy(table.clone().lazy()),
                )
                .expect("a table that is connected once");
        }
        inputs
    }
}

fn execute(
    run: Run,
    engine: Engine,
    document: &Document,
    table: &DataFrame,
    others: &Others,
) -> Result<DataFrame, String> {
    let tables = |name: &str| others.plan(name);
    let literals = |_: &str| None;
    let connected = Connected::new(&tables, &literals);
    match run {
        Run::OnePlan => ask::collect_plan_on(engine, document.steps(), table, connected, 100),
        Run::StepByStep => document
            .steps()
            .iter()
            .enumerate()
            .try_fold(table.clone(), |held, (index, step)| {
                ask::collect_on(engine, step, index, &held, connected, 100)
            }),
    }
}

/// What the walk refuses with, as the judge of a cell says it.
fn walk_words(found: &WalkRefusal) -> String {
    let source = match found.refusal().source() {
        RefusalSource::Rule(rule) => format!("rule {}", rule.name()),
        RefusalSource::Polars(stage) => format!("tables of Polars at {stage:?}"),
        RefusalSource::Structure => "structure".to_owned(),
    };
    let reason = found.refusal().reason();
    format!("{source}: {}", ask::first_line(reason))
}

/// The two steps of a cell judged: the walk of each, and Polars' execution of both.
fn judged_after(point: &Then) -> Judged<Outcome> {
    let unbuildable = |reason: String| Judged::new(Outcome::Unbuildable(reason));
    let held = point.column.as_ref().expect("a column");
    let steps = afters();
    let step = &steps[point.after];
    let table = match table_of(point, held, step.beside) {
        Ok(table) => table,
        Err(reason) => return unbuildable(reason),
    };
    let (descending, nulls_last) = point.setting;
    let claimed = match point.claimed {
        Claimed::Alone => names(&[&held.name], &[]),
        Claimed::BeforeN => names(&[&held.name], &["n"]),
        Claimed::AfterLacking => names(&["zz"], &[&held.name]),
        Claimed::BeforeLacking => names(&[&held.name], &["zz"]),
    };
    let claim = Claim {
        column: &held.name,
        descending,
        nulls_last,
    };
    let claim_of = |columns: &Names| {
        arguments(
            columns,
            &BooleansPerKey::One(descending),
            &BooleansPerKey::One(nulls_last),
        )
    };
    // The other table holds no `zz`, so that it claims the columns it has.
    let marked = step.other_is_marked.then(|| {
        claim_of(&match point.claimed {
            Claimed::BeforeN => names(&[&held.name], &["n"]),
            _ => names(&[&held.name], &[]),
        })
    });
    let others = match Others::new(&table, marked) {
        Ok(others) => others,
        Err(reason) => return unbuildable(reason),
    };
    let text = doc::document(vec![
        doc::step("s", SET_SORTED, claim_of(&claimed)),
        (step.step)(&claim),
    ]);
    let document = match Document::read(&text, asked_policy()) {
        Ok(document) => document,
        Err(error) => return unbuildable(format!("not a document: {error}")),
    };
    let inputs = others.inputs();
    let schema = from_polars_schema(table.schema());
    let walked = with_engine(|context| {
        let mut refusal = None;
        let mut not_known = None;
        for (index, step) in document.steps().iter().enumerate() {
            let walk = step
                .walk(
                    index,
                    &schema,
                    &inputs.facts(context.engine, context.request),
                    context.questions(),
                )
                .expect("the in-process engine answers");
            refusal = refusal.or_else(|| walk.refusal().map(walk_words));
            not_known = not_known.or_else(|| walk.not_known().map(str::to_owned));
        }
        (refusal, not_known)
    });
    let engine = point.engine.unwrap_or(Engine::Auto);
    let ran = panics::watch(|| execute(point.run, engine, &document, &table, &others));
    let outcome = match (ran, walked) {
        (Err(_) | Ok(Err(_)), (Some(_), _)) => Outcome::BothRefuse,
        (Err(panic), (None, _)) => Outcome::PolarsPanicked(panic.to_string()),
        (Ok(Err(_)), (None, Some(_))) => Outcome::CannotTellPolarsRefuses,
        (Ok(Err(polars)), (None, None)) => Outcome::PolarsRefusesOnly { polars },
        (Ok(Ok(_)), (Some(walk), _)) => Outcome::WalkRefusesOnly { walk },
        (Ok(Ok(_)), (None, Some(walk))) => Outcome::CannotTellPolarsAllows { walk },
        (Ok(Ok(_)), (None, None)) => Outcome::BothAllow,
    };
    // The worker is given no cell: the judge of a cell is the one of one step.
    Judged::new(outcome)
        .decided_by("the rows")
        .second_judge(parity::unwired())
}

fn then_grid(
    name: &'static str,
    claimed: Choices<Claimed>,
    data: Choices<Data>,
    claims: Choices<(bool, bool)>,
) -> Verdicts<Outcome> {
    Grid::<Then>::new(name)
        .axis(World::get().columns_of_run("column"), |point, held| {
            point.column = Some(held.clone());
        })
        .axis(claimed, |point, claimed| point.claimed = *claimed)
        .axis(claims, |point, setting| point.setting = *setting)
        .axis(data, |point, data| point.data = *data)
        .axis(after_axis(), |point, at| point.after = *at)
        .axis(runs(), |point, run| point.run = *run)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_after)
}

#[test]
fn each_step_after_a_claim_true_or_false_of_the_rows_is_what_polars_says() {
    then_grid(
        "set-sorted-then",
        claimed_columns(),
        data(),
        settings_of_the_claim(),
    )
    .assert_agree(&known_of_the_steps(), 10_000);
}

#[test]
fn each_step_after_a_claim_of_a_column_the_table_lacks_is_what_polars_says() {
    then_grid(
        "set-sorted-then-lacking",
        claimed_beside_a_lacking_column(),
        Choices::of(
            "data",
            [
                ("a null between two values", Data::NullBetween),
                ("no rows", Data::NoRows),
                ("every column all null", Data::AllNull),
            ],
        )
        .leave_out(
            "the rows in the claimed order and in the other order",
            "they are the rows with a null between two values in another order, which does not \
             change whether Polars accepts or refuses a claim of a column the table lacks",
        ),
        Choices::of("claim", [("ascending, nulls first", (false, false))]).leave_out(
            "every other setting",
            "what Polars says of a column the table lacks does not depend on the Booleans",
        ),
    )
    .assert_agree(
        &known_of_the_steps()
            .into_iter()
            .chain(known_of_a_lacking_column())
            .collect::<Vec<_>>(),
        500,
    );
}

/// The columns of the world of a float, a temporal value or a `Decimal`, each of which a full run
/// of the grid holds.
fn columns_of_floats_temporals_and_decimals() -> Vec<String> {
    World::get()
        .columns("column")
        .labels()
        .filter(|label| {
            ["Float", "Date", "Duration(", "Decimal("]
                .iter()
                .any(|start| label.starts_with(start))
                || *label == "Time"
        })
        .map(str::to_owned)
        .collect()
}

/// What the steps after a claim say of the step itself, whatever the claim, and what a claim that
/// is false of the rows breaks in Polars. Each line is held by both grids of the steps.
fn known_of_the_steps() -> Vec<Known<Kind>> {
    let lists = || Pattern::new().contains_one_of("column", ["List(", "Array("]);
    let fills = ["fill_null forward", "fill_null backward", "fill_null max"];
    let casts = ["cast the column to String", "cast the column to Float64"];
    // The data of a table that holds no value to cast.
    let no_values = ["no rows", "every column all null"];
    // A claim on a column that holds no value leaves the cast nothing to read.
    let of_no_value = |column: &str| {
        no_value_to_cast(
            Pattern::new()
                .is("column", column)
                .one_of("data", no_values)
                .is("step", "cast the column to Float64"),
        )
    };
    let mut known = vec![
        of_no_value("Categorical"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", "Struct(x: Int64, y: String)")
                .one_of("data", no_values)
                .is("step", "cast the column to Float64"),
            "the rule refuses a cast of a `Struct` to a dtype other than `String`, whatever the \
             rows; Polars casts no value of a table of no rows or of nulls alone, and gives the \
             dtype it plans: stricter by design",
        )
        .saying("rule cast-gives-the-named-dtype"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .contains_one_of("column", ["List(Struct", "Array(Struct"])
                .one_of("data", no_values)
                .one_of("step", casts),
            "the rule refuses a cast of a `List` or an `Array` of `Struct` to any dtype but a list \
             or an array of `String`, whatever the rows; Polars casts no value of a table of no \
             rows or of nulls alone, and gives the dtype it plans: stricter by design",
        )
        .saying("rule cast-gives-the-named-dtype"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(
                "step",
                [
                    "rolling over the column, windows of 2i",
                    "rolling over the column, windows of 2d",
                    "group_by_dynamic over the column, every 2i",
                    "group_by_dynamic over the column, every 2d",
                ],
            ),
            "`rolling` and `group_by_dynamic` refuse each of these cells, whose index holds a null on \
             a table with rows, as the data decide. Polars names the null, or says first that the \
             index is not sorted. The streaming engine of `group_by_dynamic` checks the null, and \
             skips the check of the order (#292)",
        )
        .saying_one_of(&[
            "null values in `rolling`",
            "null values in dynamic group_by",
            "null values in `group_by_dynamic`",
            "is not sorted",
        ]),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("column", "Null")
                .one_of(
                    "step",
                    [
                        "merge_sorted by the column",
                        "merge_sorted by the column, the other table marked",
                    ],
                )
                .one_of(
                    "data",
                    [
                        "in the claimed order",
                        "in the other order",
                        "a null between two values",
                        "every column all null",
                    ],
                ),
            "a Polars bug candidate: Polars panics at execution where the key is the one column \
             of the dtype `Null`, another column is of another dtype and both tables have rows, \
             since it takes every row from `other` (#292)",
        )
        .saying("unwrap"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("step", "interpolate")
                .one_of("engine", ["streaming", "the one Polars picks"]),
            "the linear `interpolate` of a table gives the `Boolean` column `f` as its `Boolean` \
             values under the `Float64` of the schema, and the streaming engine, which the one \
             Polars picks may be, can panic where it reads them, such as beside a null that \
             stands before a value that is not null; whether it does depends on the count of \
             threads and the rows (#292)",
        )
        .saying("SchemaMismatch"),
        super::interpolate::known_of_a_refused_array(
            "column",
            &Pattern::new().is("step", "interpolate"),
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .contains_one_of("column", ["List(", "Array(", "Struct("])
                .one_of("step", JOIN_WHERE_STEPS)
                .is("data", "no rows")
                .one_of("engine", ["streaming", "the one Polars picks"]),
            "the tables record that Polars refuses an order comparison of lists, arrays or structs \
             where it compares values, and the walk refuses it as in a `filter`; a table of no rows makes no \
             pair of rows to compare, and the streaming engine, which the one Polars picks may be, \
             answers: stricter by design",
        )
        .saying("tables of Polars at Execution: cannot perform '<' comparison"),
        Known::new(
            Kind::WalkRefusesOnly,
            lists().one_of("step", fills),
            "the tables do not measure the method on a list or an array of that inner dtype, which \
             Polars may panic on, so the rule element-dtype-is-measured leaves it out: stricter by \
             design",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            lists().one_of("step", casts).one_of("data", no_values),
            "the tables do not measure the method on a list or an array of that inner dtype, which \
             Polars may panic on, so the rule element-dtype-is-measured leaves it out, where Polars \
             casts no value of a table of no row or of nulls alone: stricter by design",
        )
        .saying("rule element-dtype-is-measured"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .contains_one_of("column", ["List(", "Array(", "Struct(", "Duration("])
                .one_of("step", casts)
                .one_of("data", no_values),
            "Polars refuses such a cast only where it converts a value, and accepts it on a table \
             of no row or of nulls alone; the tables were measured on a column that holds values: \
             stricter by design",
        )
        .saying_one_of(&[
            "tables of Polars at Execution: cannot cast ",
            "tables of Polars at Execution: casting from ",
            "tables of Polars at Execution: conversion from `struct",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", "Binary")
                .is("step", "cast the column to Float64")
                .one_of("data", no_values),
            "Polars refuses a cast of a `Binary` to a float only where it casts a value, and \
             accepts it on a table of no row or of nulls alone; the tables were measured on a \
             column that holds values: stricter by design",
        )
        .saying("tables of Polars at Execution: casting from BinaryView to Float64"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("column", "String")
                .is("step", "cast the column to Float64"),
            "the tables were measured with the string 1d, which is not numeric, and the world's \
             strings are of digits, which Polars parses as the numeric values it casts them to; a \
             table of no row or of nulls alone holds no string to parse; the walk does not read \
             the values and refuses the cast (#226)",
        )
        .saying("tables of Polars at Execution: conversion from `str` to `f"),
        Known::new(
            Kind::WalkRefusesOnly,
            lists()
                .is("step", "fill_null max")
                .one_of("data", ["no rows", "every column all null"]),
            "Polars refuses a strategy that a dtype does not take, the largest of a list or an \
             array, only where the column holds a null it computes the fill of, and resolves and \
             executes the same step on a table of no row or of nulls alone; the tables were \
             measured on a column that holds nulls: stricter by design",
        )
        .saying("tables of Polars at Execution: fill null strategy not yet supported"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .contains_one_of("column", ["Struct("])
                .is("step", "fill_null max"),
            "Polars refuses a strategy other than forward and backward of a Struct where a Struct \
             of the column is null beside ones that are not, and accepts the world's column, whose \
             Structs are not null, a column of null Structs alone and a table of no row: the rule \
             refuses every such strategy, stricter by design",
        )
        .saying("rule struct-is-filled-forward-or-backward"),
    ];
    let reverse = || {
        Pattern::new()
            .contains_one_of("column", ["Array("])
            .is("step", "reverse")
    };
    let words = "reverse for FixedSizeList with non-numeric dtypes not yet supported";
    known.push(in_memory_line(
        reverse(),
        words,
        "`reverse` of an Array of a dtype that is not numeric panics Polars, with a claim or \
         without one, on rows and on none, in the in-memory engine, and the walk allows the step \
         (#597): a Polars bug candidate (#292)",
    ));
    known.push(streaming_line(
        reverse(),
        words,
        "`reverse` of an Array of a dtype that is not numeric panics Polars on rows in the \
         streaming engine, which the one Polars picks may be, where Polars has one or two threads \
         and not where it has three or four, so that a run names these cells or none by the \
         threads Polars has, and the walk allows the step (#597): a Polars bug candidate (#292)",
    ));
    // The columns that hold one value in each row, of the dtypes whose greatest value Polars reads
    // from the mark of an order.
    let unordered: Vec<String> = World::get()
        .columns("column")
        .labels()
        .filter(|label| {
            !["List(", "Array(", "Struct("]
                .iter()
                .any(|nested| label.starts_with(nested))
                && !["Boolean", "Null", "Categorical", "empty lists"].contains(label)
        })
        .map(str::to_owned)
        .collect();
    if cfg!(debug_assertions) {
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new()
                    .is("data", "a null between two values")
                    .is("step", "interpolate"),
                "a column that is claimed as sorted and holds a null between two values is not \
                 sorted, so that the claim is false; a debug build of Polars asserts, where \
                 `interpolate` reads by the claim where the nulls stand, that the claim is true \
                 there (#292)",
            )
            .saying("incorrect sorted flag"),
        );
    } else {
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new()
                    .is("data", "a null between two values")
                    .is("step", "interpolate")
                    .one_of("column", columns_of_floats_temporals_and_decimals()),
                "a column that is claimed as sorted and holds a null between two values is not \
                 sorted, so that the claim is false; a release build can panic where \
                 `interpolate` reads such a column by the claim, such as in the in-memory engine; \
                 whether it does depends on the engine and the count of threads; a debug build \
                 asserts the claim there (#292)",
            )
            .saying("validity mask length must match the number of values"),
        );
    }
    if cfg!(debug_assertions) {
        // A vertical `concat` and `union` append the column of the other table, and `unpivot`
        // repeats the index column by appending it to itself, a `Boolean` one too.
        let appended: Vec<String> = unordered
            .iter()
            .cloned()
            .chain(["Boolean".to_owned()])
            .collect();
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new()
                    .one_of("column", appended.clone())
                    .is("data", "a null between two values")
                    .one_of(
                        "step",
                        [
                            "concat, vertical, the other table marked",
                            "union, vertical, the other table marked",
                        ],
                    )
                    .is("engine", "in memory"),
                "a debug build of Polars asserts, where the in-memory engine appends a column that \
                 is marked as sorted to another, that the row the mark takes for its last value \
                 that is no null holds one; rows with a null between two values, which a claim of \
                 an order is false of, break it; a release build does not check it, so that a claim \
                 that is false of the rows is the data's",
            )
            .saying("incorrect sorted flag"),
        );
        known.extend(by_in_memory_engine(
            move || {
                Pattern::new()
                    .one_of("column", appended.clone())
                    .is("data", "a null between two values")
                    .is("step", "unpivot n and m beside the column")
            },
            "incorrect sorted flag",
            "a debug build of Polars asserts, where `unpivot` appends the index column to itself \
             and the column is marked as sorted, that the row the mark takes for its last value \
             that is no null holds one; rows with a null between two values, which a claim of an \
             order is false of, break it, in the in-memory engine; a release build does not check \
             it, so that a claim that is false of the rows is the data's",
            "a debug build of Polars asserts, where `unpivot` appends the index column to itself \
             and the column is marked as sorted, that the row the mark takes for its last value \
             that is no null holds one; rows with a null between two values break it, in the \
             streaming engine, which the one Polars picks may be, where Polars has one thread and \
             not where it has two, three or four, so that a run names these cells or none by the \
             threads Polars has; a release build does not check it, so that a claim that is false \
             of the rows is the data's",
        ));
        known.extend(by_in_memory_engine(
            move || {
                Pattern::new()
                    .one_of("column", unordered.clone())
                    .is("data", "a null between two values")
                    .one_of(
                        "step",
                        ["max", "min", "fill_null backward", "fill_null max"],
                    )
            },
            "incorrect sorted flag",
            "a debug build of Polars asserts, where it reads the greatest or the least value of a \
             column marked as sorted, or the last row that is no null to fill from it, that the row \
             it takes there is no null; rows that hold a null between two values, which a claim of \
             an order is false of, break it, in the in-memory engine; a release build does not \
             check it, so that a claim that is false of the rows is the data's",
            "a debug build of Polars asserts, where it reads the greatest or the least value of a \
             column marked as sorted, or the last row that is no null to fill from it, that the row \
             it takes there is no null; rows that hold a null between two values break it, in the \
             streaming engine, which the one Polars picks may be, where Polars has one thread and \
             not where it has two, three or four, so that a run names these cells or none by the \
             threads Polars has; a release build does not check it, so that a claim that is false \
             of the rows is the data's",
        ));
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new()
                    .one_of("step", JOIN_WHERE_STEPS)
                    .one_of("data", ["in the other order", "a null between two values"])
                    .is("run", "as one plan")
                    .one_of("engine", ["streaming", "the one Polars picks"]),
                "a debug build of Polars asserts, where the streaming engine joins by a range, \
                 that the side it searches is sorted, which it takes from the claim without \
                 sorting it; rows that the claim of an order is false of break it, in the \
                 streaming engine, which the one Polars picks may be, where Polars has two or \
                 more threads, so that a run names more or fewer of these cells, or none, by the \
                 threads Polars has; a release build does not check it and may give other pairs, \
                 so that a claim that is false of the rows is the data's",
            )
            .saying("point input to range-join node is not sorted correctly"),
        );
        known.push(
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new()
                    .one_of("column", ["Binary", "Boolean", "String"])
                    .is("step", JOIN_WHERE_STEPS[1])
                    .is("data", "a null between two values")
                    .is("engine", "in memory"),
                "a debug build of Polars asserts, where the in-memory engine reads the last value \
                 that is no null of the column of the other table, which is marked as sorted, \
                 that the row it takes there holds one; rows with a null between two values break \
                 it, where Polars has one or two threads and not where it has three or four, so \
                 that a run names these cells or none by the threads Polars has; a release build \
                 does not check it, so that a claim that is false of the rows is the data's",
            )
            .saying("incorrect sorted flag"),
        );
    } else {
        known.extend(fills_that_find_no_value(unordered));
    }
    known.push(
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of(
                    "step",
                    [
                        "join_asof on the column",
                        "join_asof on the column, the other table marked",
                    ],
                )
                .one_of(
                    "data",
                    [
                        "in the claimed order",
                        "in the other order",
                        "a null between two values",
                    ],
                ),
            "`join_asof` takes its key in ascending order with its nulls first, and refuses at \
             execution rows in another order where it checks them, which the data, the claim and \
             the engine decide, and in the streaming engine how many threads Polars has: the walk \
             allows the step",
        )
        .saying("is not sorted"),
    );
    known.into_iter().map(Known::shared).collect()
}

/// What a release build of Polars refuses where a debug build asserts: a fill by the greatest value
/// of rows that a claim of an ascending order is false of. `unordered` are the columns a debug
/// build asserts it of.
fn fills_that_find_no_value(unordered: Vec<String>) -> [Known<Kind>; 2] {
    let columns: Vec<String> = unordered
        .into_iter()
        .filter(|label| !["String", "Binary", "Enum"].contains(&label.as_str()))
        .collect();
    let fills = move || {
        Pattern::new()
            .one_of("column", columns.clone())
            .is("data", "a null between two values")
            .one_of("claim", ["ascending, nulls first", "ascending, nulls last"])
            .is("step", "fill_null max")
    };
    let words = "could not determine the fill value";
    [
        Known::new(
            Kind::PolarsRefusesOnly,
            fills().is("engine", "in memory"),
            "a release build of Polars finds no greatest value to fill with in a column marked as \
             sorted in ascending order whose rows hold a null between two values, which the claim \
             is false of, where it fills them without the mark, in the in-memory engine; a debug \
             build asserts instead: the rows decide it, and a claim that is false of them is the \
             data's",
        )
        .saying(words),
        Known::new(
            Kind::PolarsRefusesOnly,
            fills().one_of("engine", ["streaming", "the one Polars picks"]),
            "a release build of Polars finds no greatest value to fill with in a column marked as \
             sorted in ascending order whose rows hold a null between two values, in the streaming \
             engine, which the one Polars picks may be, where Polars has one thread and not where \
             it has two, three or four, so that a run names these cells or none by the threads \
             Polars has; a debug build asserts instead: the rows decide it, and a claim that is \
             false of them is the data's",
        )
        .saying(words),
    ]
}

/// What the walk refuses of a claim whose first column the table lacks and Polars accepts after a
/// later step, as it runs both as one plan: it refuses the claim of each step collected alone.
fn known_of_a_lacking_column() -> Vec<Known<Kind>> {
    let lacking = || {
        Pattern::new()
            .is("claimed", "a column the table lacks, then the column")
            .is("run", "as one plan")
    };
    let rule = "rule first-sorted-column-is-in-the-table";
    let streaming = || lacking().one_of("engine", ["streaming", "the one Polars picks"]);
    let projected = "Polars' projection pushdown drops a claim whose first column the table lacks \
         where a later step has Polars read a projection of the table past it, and accepts the \
         query, which is wrong whatever the rows: the walk refuses the claim, stricter by design";
    [
        Known::new(
            Kind::WalkRefusesOnly,
            lacking().one_of(
                "step",
                [
                    "group_by the column, len",
                    "group_by the column and n, len",
                    "group_by the column, max of n",
                    "select n",
                    "match the schema of n alone",
                    "select the column",
                    "select_seq the column",
                    "drop the column",
                    "drop n",
                    "unpivot n and m beside the column",
                    "pivot by the column, the sum of m",
                    "pivot the greatest of the column",
                    "median",
                    "quantile",
                    "mean",
                    "sum",
                    "std",
                    "var",
                ],
            ),
            projected,
        ),
        // A greatest or a least value of nulls, and a count of a Struct, read no column whole.
        Known::new(
            Kind::WalkRefusesOnly,
            lacking()
                .is("column", "Null")
                .one_of("step", ["max", "min"]),
            projected,
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            lacking()
                .contains_one_of("column", ["Struct("])
                .one_of("step", ["count", "null_count"]),
            projected,
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            lacking().is("step", "clear"),
            "`clear` takes no row of the plan, and Polars accepts it after a claim of a column the \
             table lacks, on a table with rows and on one with none: the walk refuses the claim, \
             which is wrong whatever the rows, stricter by design",
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            streaming().is("data", "no rows").one_of(
                "step",
                [
                    "concat, align",
                    "concat, align, the other table marked",
                    "union, align",
                    "union, align, the other table marked",
                    "concat, align_right, the other table marked",
                    "union, align_right",
                    "union, align_right, the other table marked",
                ],
            ),
            "on a table with no rows the streaming engine, which the one Polars picks may be, \
             accepts a claim of a column the table lacks before an `align` of `concat` or \
             `union`, before an `align_right` of `union` and before an `align_right` of \
             `concat` whose other table is marked: the walk refuses the claim, which is wrong \
             whatever the rows, stricter by design",
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            streaming()
                .is("data", "no rows")
                .is("column", "Null")
                .is("step", "concat, align_right"),
            "where the column that the claim names beside the missing one is of the `Null` dtype, \
             the streaming engine, which the one Polars picks may be, also takes a table with no \
             rows through an `align_right` of `concat` with the other table as it is, which it \
             refuses for other dtypes: the walk refuses the claim, which is wrong whatever the \
             rows, stricter by design",
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            streaming().is("data", "no rows").one_of(
                "step",
                [
                    "sort as claimed",
                    "sort, descending the other way",
                    "sort, nulls at the other end",
                    "sort by the column, then n",
                    "top_k",
                    "bottom_k",
                    "filter on the column",
                    "drop_nulls of the column",
                    "remove the nulls of the column",
                ],
            ),
            "on a table with no rows the streaming engine, which the one Polars picks may be, \
             looks up no column of a claim before a top_k, a bottom_k, a sort whose rows the grid \
             limits, which is a top_k, or a filter that Polars pushes below the claim, and accepts \
             the query: the walk refuses the claim, which is wrong whatever the rows, stricter by \
             design",
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            streaming()
                .is("data", "no rows")
                .starts("column", "Float")
                .is("step", "drop_nans"),
            "`drop_nans` of a table with a float column is a filter, which Polars pushes below the \
             claim, of which the streaming engine, which the one Polars picks may be, looks up no \
             column on a table with no rows: the walk refuses the claim, stricter by design",
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            streaming().is("data", "every column all null").one_of(
                "step",
                [
                    "filter on the column",
                    "drop_nulls of the column",
                    "remove the nulls of the column",
                ],
            ),
            "a filter of the nulls of a column of nulls alone keeps no row, and Polars pushes it \
             below the claim, of which the streaming engine, which the one Polars picks may be, \
             looks up no column where no row reaches it, where it looks it up on rows with a \
             value: the walk refuses the claim, stricter by design",
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            streaming()
                .is("data", "a null between two values")
                .is("column", "Null")
                .one_of(
                    "step",
                    [
                        "filter on the column",
                        "drop_nulls of the column",
                        "remove the nulls of the column",
                    ],
                ),
            "the rows of a column of the `Null` dtype are all null, so that a filter of its nulls \
             keeps no row; Polars pushes it below the claim, of which the streaming engine, which \
             the one Polars picks may be, looks up no column where no row reaches it: the walk \
             refuses the claim, stricter by design",
        ),
    ]
    .into_iter()
    .map(|line| line.saying(rule))
    .chain([super::interpolate::known_of_a_refused_array(
        "column",
        &Pattern::new().is("step", "interpolate"),
    )])
    .collect()
}
