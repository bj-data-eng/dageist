//! The grid of this file asks about the count of `repeat`, and of the other entries that the
//! catalogue counts in the same way. The count is a literal, or read from the rows in every dtype
//! that they hold it in. The grid asks in every context, on tables of zero and of three rows.
//!
//! The entries are `polars.repeat` and each entry whose count is what its arguments fix and that is
//! given a count `n`, which the catalogue says: `ones` and `zeros` make their value of a dtype,
//! under the name of what they are, which Polars refuses in a join's key as it does an alias.
//!
//! Polars' streaming engine reads the count of a repeat as the first value of a column and unwraps
//! the cast to a size, so that it panics on a count that is null or negative where the rows decide
//! it, and the in-memory engine refuses it with an error. The engine refuses such a count in the
//! words of the in-memory engine before the streaming one is asked, and leaves to Polars every
//! count it accepts: a count of a float that Polars casts to a size is still cast by it. The counts
//! are a few at most, so that no cell makes more than a few values.

use dageist_catalog::allowed::Context;
use dageist_catalog::{Applies, Counting};
use dageist_fuzz::grid::{Choices, Judged, Known, Pattern};
use dageist_polars_fuzz::contexts::contexts;
use dageist_polars_fuzz::doc::{call, column_then, expression_from, integer_literal};
use polars::prelude::{DataType, NamedFrom, Series, col, lit, repeat};
use serde_json::json;

use super::panic_support::{
    Cell, Kind, Made, Verdict, at, polars_of, ran, sort, tables, with_worker,
};
use super::support;

/// How the count is given.
#[derive(Debug, Clone, Copy)]
enum Count {
    /// An integer literal.
    Literal(i64),
    /// A sum of two integer literals, which is no literal the builder reads.
    Sum(i64),
    /// The first value of a column of the table of this name.
    Rows(&'static str),
}

#[derive(Default)]
struct Point {
    entry: Option<&'static str>,
    context: Option<Context>,
    count: Option<Count>,
    rows: Option<usize>,
}

/// Every entry that makes values by a count `n` that its arguments fix, from the catalogue:
/// `repeat` and those the catalogue counts as it does, which a range is not, for it has no count
/// `n`.
fn entries() -> Choices<&'static str> {
    Choices::of(
        "entry",
        dageist_catalog::entries()
            .iter()
            .filter(|entry| {
                entry.applies() == Applies::Function
                    && Counting::of(entry, &[]) == Some(Counting::TheArguments)
                    && entry
                        .parameters()
                        .iter()
                        .any(|parameter| parameter.name() == "n")
            })
            .map(|entry| (entry.id().as_str(), entry.id().as_str())),
    )
}

fn counts() -> Choices<Count> {
    Choices::of(
        "count",
        [
            ("literal 3", Count::Literal(3)),
            ("literal 0", Count::Literal(0)),
            ("literal -1", Count::Literal(-1)),
            ("a literal sum of 3", Count::Sum(3)),
            ("a literal sum of 0", Count::Sum(0)),
            ("a literal sum of -1", Count::Sum(-1)),
            ("rows: 3", Count::Rows("q_three")),
            ("rows: 0", Count::Rows("q_none")),
            ("rows: -1", Count::Rows("q_below")),
            ("rows: null", Count::Rows("q_null")),
            ("rows: 3 as an unsigned byte", Count::Rows("q_byte")),
            ("rows: 3.0", Count::Rows("q_float")),
            ("rows: -1.0", Count::Rows("q_float_below")),
            ("rows: a float that is null", Count::Rows("q_float_null")),
            ("rows: 3 as a string", Count::Rows("q_text")),
        ],
    )
}

fn rows() -> Choices<usize> {
    Choices::of("table", [("no rows", 0), ("3 rows", 3)])
}

/// The columns of counts the table holds, each of three rows that are alike.
fn counts_held() -> Vec<Series> {
    let all = |name: &str, values: Series| values.with_name(name.into());
    vec![
        all("q_three", Series::new("".into(), [3_i64; 3])),
        all("q_none", Series::new("".into(), [0_i64; 3])),
        all("q_below", Series::new("".into(), [-1_i64; 3])),
        all("q_null", Series::new("".into(), [None::<i64>; 3])),
        all(
            "q_byte",
            Series::new("".into(), [3_u8; 3])
                .cast(&DataType::UInt8)
                .unwrap(),
        ),
        all("q_float", Series::new("".into(), [3.0_f64; 3])),
        all("q_float_below", Series::new("".into(), [-1.0_f64; 3])),
        all("q_float_null", Series::new("".into(), [None::<f64>; 3])),
        all("q_text", Series::new("".into(), ["3"; 3])),
    ]
}

/// The call of `entry`: a value repeated as many times as the count says. `repeat` is given its
/// value; `ones` and `zeros` make their own, a float, under the name of what they are.
fn made(entry: &'static str, count: Count) -> Made {
    let n = match count {
        Count::Literal(number) => integer_literal(number),
        Count::Sum(number) => expression_from(
            call("polars.lit", json!({ "value": { "integer": number - 1 } })),
            vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
        ),
        Count::Rows(name) => column_then(name, vec![call("Expr.first", json!({}))]),
    };
    let arguments = if entry == "polars.repeat" {
        json!({ "value": integer_literal(1), "n": n })
    } else {
        json!({ "n": n })
    };
    Made {
        json: expression_from(call(entry, arguments), vec![]),
        native: Box::new(move |prefix| {
            let n = match count {
                Count::Literal(number) => lit(number),
                Count::Sum(number) => lit(number - 1) + lit(1),
                Count::Rows(name) => col(format!("{prefix}{name}")).first(),
            };
            match entry {
                "polars.repeat" => repeat(lit(1), n),
                "polars.ones" => repeat(lit(1.0_f64), n).alias("ones"),
                "polars.zeros" => repeat(lit(0.0_f64), n).alias("zeros"),
                other => panic!("the grid builds no call of {other} for Polars by hand"),
            }
        }),
        is_string: false,
    }
}

fn cell(point: &Point) -> Result<Cell, String> {
    let context = point.context.expect("a context");
    let count = point.count.expect("a count");
    let rows = point.rows.expect("a table");
    let (table, other) = tables(&[], &counts_held(), rows);
    let entry = point.entry.expect("an entry");
    at(context, made(entry, count), table, other)
}

fn judged(point: &Point) -> Judged<Verdict> {
    let context = point.context.expect("a context");
    let cell = match cell(point) {
        Ok(cell) => cell,
        Err(reason) => return Judged::new(Verdict(Kind::Unbuildable, reason)),
    };
    let engine = ran(&cell);
    let polars = polars_of(&cell);
    let judged = Judged::new(sort(&cell, context, &engine, Some(&polars))).decided_by("the rows");
    with_worker(&cell, &engine, judged)
}

fn known() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::Stricter,
            Pattern::new(),
            "the tables record Polars refusing a count of values that is neither a scalar nor the \
             table's rows where it ends an expression of the context, with the words of lengths \
             that do not match, and the walk refuses it whatever the count, the entry, the context \
             and the table are: stricter by design, for Polars accepts the count that is as many \
             as the rows, and skips a part it has no row to evaluate (a table of zero rows, a \
             window it orders by the values)",
        )
        .saying(
            "An expression whose length the data or the arguments decide, neither 1 nor the height \
             of the table, cannot end in",
        ),
        Known::new(
            Kind::Stricter,
            Pattern::new().one_of(
                "count",
                [
                    "rows: 3.0",
                    "rows: -1.0",
                    "rows: a float that is null",
                    "rows: 3 as a string",
                ],
            ),
            "the tables record the in-memory engine refusing a count that is not an integer, with \
             the words of the dtype it expects, and the walk refuses every count of a float or a \
             string from the rows: stricter than the streaming engine, which casts a float or a \
             string that is a size",
        )
        .saying("expected expression of dtype 'integer'"),
        Known::new(
            Kind::Stricter,
            Pattern::new().contains_one_of("context", ["condition."]),
            "in the contexts of a condition, Polars accepts a count of values that the rows \
             decide where it is one value or as many as the rows. The walk refuses it there by the \
             rule values-meet-in-count, whatever the count is: stricter by design",
        )
        .saying("values-meet-in-count"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of(
                    "count",
                    [
                        "a literal sum of 3",
                        "a literal sum of 0",
                        "a literal sum of -1",
                    ],
                )
                .is("table", "no rows"),
            "a table of zero rows has no group to evaluate the order of a window for, which Polars \
             skips, and the walk refuses the key of a window in an aggregate or a having that \
             holds a repeat by a count it cannot read as a literal, by the rule \
             key-is-elementwise: stricter by design, where Polars skips a part",
        )
        .saying("key-is-elementwise"),
        Known::new(
            Kind::Stricter,
            Pattern::new().is("table", "no rows"),
            "a table of zero rows has no group to evaluate the key of a window for, so that Polars \
             accepts the window, and the walk refuses a key that is not elementwise: stricter by \
             design, where Polars skips a part",
        )
        .saying("window expression with non-elementwise"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("count", "literal -1")
                .is("table", "no rows"),
            "a table of zero rows has no group or row to evaluate the repeat for, so that Polars \
             accepts a negative count it refuses where it makes the values, and the walk refuses \
             it by the rule range-is-valid: stricter by design, where Polars skips a part",
        )
        .saying("range-is-valid"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("context", "having")
                .is("table", "no rows"),
            "a table of zero rows has no group to evaluate a having's predicate for, so that \
             Polars accepts a predicate that gives a list for each group, and the walk refuses it \
             by the rule having-gives-one-value: stricter by design, where Polars skips a part",
        )
        .saying("having-gives-one-value"),
    ]
}

#[test]
fn a_repeat_by_a_count_the_rows_decide_is_held_to_polars_in_every_context() {
    const TEST: &str =
        "repeat_count::a_repeat_by_a_count_the_rows_decide_is_held_to_polars_in_every_context";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let verdicts = super::panic_support::grid_in_a_process_of_its_own::<Point>("repeat-count")
            .axis(entries(), |point, entry| point.entry = Some(*entry))
            .axis(contexts("context"), |point, context| {
                point.context = Some(*context)
            })
            .axis(counts(), |point, count| point.count = Some(*count))
            .axis(rows(), |point, rows| point.rows = Some(*rows))
            .judge(judged);
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known(), 100);
    });
}
