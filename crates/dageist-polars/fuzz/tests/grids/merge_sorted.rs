//! The grids of this file hold to Polars the step `LazyFrame.merge_sorted`. They check that the
//! walk and Polars both allow or both refuse the step of each cell.
//!
//! Python gives `key`, one name or several, to Polars as a list, as `lazyframe/frame.py` of the
//! release reads. Polars refuses a list of no name as the plan is built. At schema resolution it
//! refuses two tables whose columns differ in name, order or dtype, and a key that is no column.
//! It does not check the order of the rows. The walk leaves each of these to Polars.
//!
//! What the grids cross:
//!
//! - every pair of the dtypes of two tables, as the key beside another column, the key alone, one
//!   of two keys and a column beside the key, on tables of rows, of no rows and of nulls, in each
//!   of Polars' engines;
//! - every dtype in both tables, with `maintain_order` omitted, true and false, in the same
//!   columns, on the same tables and engines;
//! - two tables of two columns that differ in the names, the order or the number of the columns,
//!   with each list of key names and `maintain_order` omitted, true and false, on the same tables
//!   and engines.
//!
//! The grids compare what is allowed and refused. Whether the rows of the result are in the order
//! of the key is the data's, which Polars does not check, and the value tests of the builder hold
//! the rows of sorted tables.

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes::{TableRows, engines, shaped, table_rows};
use dageist_polars_fuzz::doc::{columns, many};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::two_tables::{UNEQUAL, dtype_pairs, dtypes, table};
use polars::prelude::{DataFrame, Engine, NamedFrom, Series};
use serde_json::{Value, json};

const MERGE_SORTED: &str = "LazyFrame.merge_sorted";

/// Every refusal of the walk and of Polars answers, and each cell runs its rows.
fn question() -> Question {
    Question::any_refusal().at(Depth::Execution)
}

/// The columns the dtypes of a cell stand in, and the keys of the merge.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Stands {
    #[default]
    KeyBesideAColumn,
    KeyAlone,
    OneOfTwoKeys,
    ColumnBesideTheKey,
}

fn stands() -> Choices<Stands> {
    Choices::of(
        "stands",
        [
            ("the key, beside a column", Stands::KeyBesideAColumn),
            ("the key, alone", Stands::KeyAlone),
            ("one of two keys", Stands::OneOfTwoKeys),
            ("a column beside the key", Stands::ColumnBesideTheKey),
        ],
    )
}

fn maintain_order() -> Choices<Option<bool>> {
    Choices::of(
        "maintain_order",
        [
            ("omitted", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ],
    )
}

#[derive(Default, Clone)]
struct Point {
    pair: Option<(Series, Series)>,
    stands: Stands,
    maintain_order: Option<bool>,
    left_rows: Option<TableRows>,
    right_rows: Option<TableRows>,
    engine: Option<Engine>,
}

/// The arguments of a merge of the other table by the keys `key`.
fn arguments(key: &[&str], maintain_order: Option<bool>) -> Value {
    let mut arguments = json!({
        "other": { "table": "other" },
        "key": many(key.iter().map(|name| columns(&[name])).collect()),
    });
    if let Some(maintain_order) = maintain_order {
        arguments["maintain_order"] = json!({ "boolean": maintain_order });
    }
    arguments
}

/// The other column of a table, which is the key or beside it: integers, one of them null.
fn integers(values: [i64; 3]) -> Series {
    Series::new("integers".into(), values)
}

/// The table of the column `held`, the dtypes of a cell, where `stands` puts it, and the keys.
fn sided(stands: Stands, held: &Series, others: [i64; 3]) -> (DataFrame, Vec<&'static str>) {
    let other = integers(others);
    match stands {
        Stands::KeyBesideAColumn => (table(&[("k", held), ("w", &other)]), vec!["k"]),
        Stands::KeyAlone => (table(&[("k", held)]), vec!["k"]),
        Stands::OneOfTwoKeys => (table(&[("k", held), ("w", &other)]), vec!["k", "w"]),
        Stands::ColumnBesideTheKey => (table(&[("u", &other), ("v", held)]), vec!["u"]),
    }
}

fn judged(point: &Point, left: DataFrame, right: DataFrame, key: &[&str]) -> Judged<Outcome> {
    let built = Case::of_step(
        MERGE_SORTED,
        arguments(key, point.maintain_order),
        shaped(&left, point.left_rows.unwrap_or(TableRows::AsTheyAre)),
        Connections::new().table(
            "other",
            shaped(&right, point.right_rows.unwrap_or(TableRows::AsTheyAre)),
        ),
    );
    question()
        .on(point.engine.unwrap_or(Engine::Auto))
        .judge(built)
}

fn judged_pair(point: &Point) -> Judged<Outcome> {
    let (first, second) = point.pair.as_ref().expect("a pair of dtypes");
    let (left, key) = sided(point.stands, first, [1, 2, 3]);
    let (right, _) = sided(point.stands, second, [4, 5, 6]);
    judged(point, left, right, &key)
}

// ---------------------------------------------------------------------------
// The dtypes

fn pairs_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("merge-sorted-dtypes")
        .axis(dtype_pairs("dtypes"), |point, pair| {
            point.pair = Some(pair.clone());
        })
        .axis(stands(), |point, stands| point.stands = *stands)
        .axis(table_rows().named("left rows"), |point, rows| {
            point.left_rows = Some(*rows);
        })
        .axis(table_rows().named("right rows"), |point, rows| {
            point.right_rows = Some(*rows);
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_pair)
}

/// The cells Polars refuses because the two dtypes of a column differ.
fn schemas_differ() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().starts("dtypes", UNEQUAL),
        "Polars refuses two tables whose columns differ in dtype at schema resolution, and the \
         walk leaves the schemas to Polars",
    )
    .saying_one_of(&[
        "mismatching fields in schema",
        "found different number of fields",
    ])
}

/// The cells of a key that is the one column of the dtype `Null` beside a column that is not all
/// of that dtype, with rows in both tables.
fn a_null_key_panics() -> Known<Kind> {
    Known::new(
        Kind::PolarsPanicked,
        Pattern::new()
            .is("dtypes", "Null")
            .is("stands", "the key, beside a column")
            .one_of("left rows", ["three rows, a null among them", "every column all null"])
            .one_of("right rows", ["three rows, a null among them", "every column all null"]),
        "a Polars bug candidate: Polars panics at execution where the key is the one column of \
         the dtype `Null`, another column is of another dtype and both tables have rows, since it \
         takes every row from `other`; it takes such a key beside a table of no rows, as one of two \
         keys and alone, so it is meant to take it (#292)",
    )
    .saying("unwrap")
}

#[test]
fn a_merge_of_every_pair_of_dtypes_is_what_polars_says() {
    pairs_verdicts().assert_agree(&[schemas_differ(), a_null_key_panics()], 5_000);
}

// ---------------------------------------------------------------------------
// The option

fn options_verdicts() -> Verdicts<Outcome> {
    Grid::<Point>::new("merge-sorted-maintain-order")
        .axis(
            dtypes("dtype").leave_out(
                "a pair of dtypes",
                "the grid of the pairs crosses them; maintain_order orders the rows of equal keys \
                 and reads no dtype",
            ),
            |point, series| point.pair = Some((series.clone(), series.clone())),
        )
        .axis(stands(), |point, stands| point.stands = *stands)
        .axis(maintain_order(), |point, given| {
            point.maintain_order = *given
        })
        .axis(table_rows().named("left rows"), |point, rows| {
            point.left_rows = Some(*rows);
        })
        .axis(table_rows().named("right rows"), |point, rows| {
            point.right_rows = Some(*rows);
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_pair)
}

#[test]
fn a_merge_of_every_dtype_with_each_maintain_order_is_what_polars_says() {
    options_verdicts().assert_agree(
        &[Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("dtype", "Null")
                .is("stands", "the key, beside a column")
                .one_of(
                    "left rows",
                    ["three rows, a null among them", "every column all null"],
                )
                .one_of(
                    "right rows",
                    ["three rows, a null among them", "every column all null"],
                ),
            "a Polars bug candidate: Polars panics at execution where the key is the one column \
             of the dtype `Null`, another column is of another dtype and both tables have rows, \
             since it takes every row from `other` (#292)",
        )
        .saying("unwrap")],
        1_000,
    );
}

// ---------------------------------------------------------------------------
// The names, the order and the number of the columns, and the keys

/// The table of the columns `columns`, the key `k` integers and `v` and `w` strings.
fn held(columns: &[&str]) -> DataFrame {
    let series: Vec<(&str, Series)> = columns
        .iter()
        .map(|name| {
            let series = if *name == "k" || *name == "kk" {
                Series::new((*name).into(), [1_i64, 2, 3])
            } else {
                Series::new((*name).into(), ["a", "b", "c"])
            };
            (*name, series)
        })
        .collect();
    let columns: Vec<(&str, &Series)> = series.iter().map(|(name, held)| (*name, held)).collect();
    if columns.is_empty() {
        return DataFrame::empty();
    }
    table(&columns)
}

/// The columns of the two tables, the first of `k` and `v`.
fn shapes() -> Choices<(&'static [&'static str], &'static [&'static str])> {
    Choices::of(
        "schemas",
        [
            ("the same", (&["k", "v"][..], &["k", "v"][..])),
            ("the columns in another order", (&["k", "v"], &["v", "k"])),
            ("another name of the key", (&["k", "v"], &["kk", "v"])),
            ("another name of a column", (&["k", "v"], &["k", "w"])),
            ("a column more", (&["k", "v"], &["k", "v", "w"])),
            ("a column fewer", (&["k", "v"], &["k"])),
            ("no column in the other table", (&["k", "v"], &[])),
            ("no column in either table", (&[], &[])),
            ("a key alone in both", (&["k"], &["k"])),
            (
                "a name of the form ^...$ in both",
                (&["k", "^k$"], &["k", "^k$"]),
            ),
        ],
    )
}

fn keys() -> Choices<&'static [&'static str]> {
    Choices::of(
        "keys",
        [
            ("k", &["k"][..]),
            ("v", &["v"][..]),
            ("k and v", &["k", "v"]),
            ("k twice", &["k", "k"]),
            ("none, an empty list", &[]),
            ("a name no column has", &["zz"]),
            ("a name no column has after k", &["k", "zz"]),
            ("a name of the form ^...$", &["^k$"]),
        ],
    )
}

#[derive(Default, Clone)]
struct Schemas {
    shape: (&'static [&'static str], &'static [&'static str]),
    key: &'static [&'static str],
    point: Point,
}

fn schemas_verdicts() -> Verdicts<Outcome> {
    Grid::<Schemas>::new("merge-sorted-schemas")
        .axis(shapes(), |point, shape| point.shape = *shape)
        .axis(keys(), |point, key| point.key = key)
        .axis(maintain_order(), |point, given| {
            point.point.maintain_order = *given;
        })
        .axis(table_rows().named("left rows"), |point, rows| {
            point.point.left_rows = Some(*rows);
        })
        .axis(table_rows().named("right rows"), |point, rows| {
            point.point.right_rows = Some(*rows);
        })
        .axis(engines(), |point, engine| {
            point.point.engine = Some(*engine)
        })
        .judge(|point| {
            judged(
                &point.point,
                held(point.shape.0),
                held(point.shape.1),
                point.key,
            )
        })
}

#[test]
fn a_merge_of_each_pair_of_schemas_by_each_list_of_keys_is_what_polars_says() {
    let refused_by_polars = |pattern: Pattern, reason: &'static str| {
        Known::new(Kind::PolarsRefusesOnly, pattern, reason)
    };
    schemas_verdicts().assert_agree(
        &[
            refused_by_polars(
                Pattern::new().one_of(
                    "schemas",
                    [
                        "the columns in another order",
                        "another name of the key",
                        "another name of a column",
                        "a column more",
                        "a column fewer",
                        "no column in the other table",
                    ],
                ),
                "Polars refuses two tables whose columns differ in name, order or number at \
                 schema resolution, and the walk leaves the schemas to Polars",
            )
            .saying_one_of(&[
                "mismatching fields in schema",
                "found different number of fields",
            ]),
            Known::new(
                Kind::BuildRefusesOnly,
                Pattern::new().is("keys", "none, an empty list"),
                "Polars refuses a merge by no key as the plan is built, so the catalogue refuses \
                 to build the step, and the walk leaves the keys to Polars",
            )
            .saying("merge_sorted requires at least one key column"),
            refused_by_polars(
                Pattern::new().one_of(
                    "keys",
                    [
                        "a name no column has",
                        "a name no column has after k",
                        "a name of the form ^...$",
                    ],
                ),
                "Polars refuses a key that is no column of the tables at schema resolution, a \
                 name of the form ^...$ read as it is written, and the walk leaves the names of \
                 the keys to Polars",
            )
            .saying("not found"),
            refused_by_polars(
                Pattern::new()
                    .is("schemas", "no column in either table")
                    .one_of("keys", ["k", "v", "k and v", "k twice"]),
                "Polars refuses a key that two tables of no column lack, at schema resolution, \
                 and the walk leaves the names of the keys to Polars",
            )
            .saying("not found"),
            refused_by_polars(
                Pattern::new()
                    .is("schemas", "a key alone in both")
                    .one_of("keys", ["v", "k and v"]),
                "Polars refuses the key `v`, which tables of the one column `k` lack, at schema \
                 resolution, and the walk leaves the names of the keys to Polars",
            )
            .saying("not found"),
            refused_by_polars(
                Pattern::new()
                    .is("schemas", "a name of the form ^...$ in both")
                    .one_of("keys", ["v", "k and v"]),
                "Polars refuses the key `v`, which tables of the columns `k` and `^k$` lack, at \
                 schema resolution, and the walk leaves the names of the keys to Polars",
            )
            .saying("not found"),
        ],
        1_000,
    );
}
