//! The grid of this file asks about a shift of a column, filled with a numeric literal without an
//! explicit dtype. The shift stands in every context, and methods that read the shifted values
//! follow it.
//!
//! Polars resolves the shift of a `Date`, a `Datetime`, a `Duration` or a `Time` filled with an
//! unresolved literal as the dtype of the column at schema resolution and builds the fill as
//! another, and panics in its streaming engine at execution where the mismatch is read. Whether it
//! is read depends on where the shifted values go and on what reads them: a select gives them as a
//! column, which is read, a filter's predicate answers a null test or a comparison and panics where
//! a test of whether the values are unique reads them, and a method that reads the values, such as
//! the maximum or the count of distinct values, reads them before whatever follows it. The walk
//! does not follow the shift to a context: it requires the fill to have an explicit dtype, wherever
//! the shift stands. The grid of the shift's fill crosses the methods the unresolved literal is
//! followed by in a select and in a group by; this one crosses the contexts the tables measure with
//! what follows the shift, for the fills that stand for them, and asks Polars in the in-memory and
//! the streaming engine, as the grids of the other calls Polars panics on do.

use dageist_catalog::allowed::{Context, boolean_needed};
use dageist_fuzz::grid::{Choices, Judged, Known, Pattern};
use dageist_polars_fuzz::contexts::{self, contexts};
use dageist_polars_fuzz::doc::{call, column, column_call, expression_from, integer_literal, many};
use dageist_polars_fuzz::world::Column;
use serde_json::{Value, json};

use super::panic_support::{
    Cell, Kind, Verdict, polars_of_every_engine, ran, sort, tables, with_worker,
};
use super::shift_fill::{columns, counts, fills};
use super::support;

/// What follows the shift.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Then {
    /// No method: the shifted column is what stands in the context.
    NoMethod,
    /// A test of whether each value is a null, which is a Boolean whatever the shift gives.
    NullTest,
    /// A comparison with the column that was shifted, which is a Boolean whatever the shift gives.
    Compared,
    /// A window over the groups of a column, which evaluates the shift of the values of each group.
    Window,
    /// A test of whether each value is unique, first or last of its value, or duplicated, which
    /// reads the values to tell them apart.
    Distinct(&'static str),
    /// The maximum of the values and a test of whether it is a null: a method that reads the
    /// values, and a Boolean after it.
    MaximumNullTest,
    /// The count of distinct values and a comparison of it with one: a method that reads the
    /// values, and a Boolean after it.
    DistinctCountCompared,
}

#[derive(Default)]
struct Point {
    context: Option<Context>,
    column: Option<Column>,
    fill: Option<Value>,
    count: Option<Option<i64>>,
    then: Option<Then>,
}

/// What follows the shift. A context that reads a predicate is given a Boolean to read where no
/// method, or only a window, follows, so that the cell is the one of a null test there.
fn follows() -> Choices<Then> {
    Choices::of(
        "then",
        [
            ("no method", Then::NoMethod),
            ("a null test", Then::NullTest),
            ("a comparison with the column", Then::Compared),
            ("a window over a group", Then::Window),
            ("is_unique", Then::Distinct("Expr.is_unique")),
            (
                "is_first_distinct",
                Then::Distinct("Expr.is_first_distinct"),
            ),
            ("is_last_distinct", Then::Distinct("Expr.is_last_distinct")),
            ("is_duplicated", Then::Distinct("Expr.is_duplicated")),
            ("the maximum, then a null test", Then::MaximumNullTest),
            (
                "the count of distinct values, then a comparison with one",
                Then::DistinctCountCompared,
            ),
        ],
    )
}

/// The fills that stand for the others: a numeric literal without an explicit dtype, an integer and
/// a float, alone and through a method that leaves its dtype unresolved, and numbers of a dtype of
/// their own. The walk follows an unresolved literal through each method alike in every context,
/// which the grid of the shift's fill holds to Polars for every method in a select and in a group
/// by.
fn standing() -> Choices<Value> {
    fills().keep_unless(|label, _| {
        let stands = matches!(
            label,
            "an open integer, no call"
                | "an open integer, Expr.abs"
                | "an open number with a fraction, no call"
                | "an open number with a fraction, Expr.abs"
                | "an Int32 literal"
                | "a Float64 literal"
        );
        (!stands).then(|| {
            "it stands for no context of its own: the grid of the shift's fill crosses it with a \
             select and a group by"
                .to_owned()
        })
    })
}

fn cell(point: &Point) -> Result<Cell, String> {
    let context = point.context.ok_or("no context")?;
    let held = point.column.as_ref().ok_or("no column")?;
    let then = point.then.ok_or("nothing follows")?;
    let mut arguments = json!({ "fill_value": point.fill.clone().ok_or("no fill")? });
    if let Some(count) = point.count.ok_or("no count")? {
        arguments["n"] = integer_literal(count);
    }
    let mut methods = vec![call("Expr.shift", arguments)];
    if then == Then::Window {
        methods.push(call(
            "Expr.over",
            json!({ "partition_by": many(vec![column("k")]) }),
        ));
    }
    let boolean_here = boolean_needed(context);
    match then {
        Then::Compared => methods.push(call("Expr.eq", json!({ "other": column(&held.name) }))),
        Then::NullTest => methods.push(call("Expr.is_not_null", json!({}))),
        Then::NoMethod | Then::Window if boolean_here => {
            methods.push(call("Expr.is_not_null", json!({})));
        }
        Then::Distinct(name) => methods.push(call(name, json!({}))),
        Then::MaximumNullTest => {
            methods.push(call("Expr.max", json!({})));
            methods.push(call("Expr.is_not_null", json!({})));
        }
        Then::DistinctCountCompared => {
            methods.push(call("Expr.n_unique", json!({})));
            methods.push(call("Expr.gt", json!({ "other": integer_literal(1) })));
        }
        Then::NoMethod | Then::Window => {}
    }
    let shifted = expression_from(column_call(&held.name), methods);
    let (table, other) = tables(&[&held.label], &[], 3);
    let case = contexts::at(context, shifted, table.clone())?;
    Ok(Cell {
        document: case.document,
        table,
        other,
        native: None,
        compares_values: false,
        reference: None,
    })
}

fn judged(point: &Point) -> Judged<Verdict> {
    let cell = match cell(point) {
        Ok(cell) => cell,
        Err(reason) => return Judged::new(Verdict(Kind::Unbuildable, reason)),
    };
    let context = point.context.expect("a context");
    let engine = ran(&cell);
    let polars = polars_of_every_engine(&cell);
    let judged = Judged::new(sort(&cell, context, &engine, Some(&polars))).decided_by("the rows");
    with_worker(&cell, &engine, judged)
}

/// The temporal columns of the world: a `Date`, a naive and a time-zone-aware `Datetime`, a
/// `Duration` and a `Time`.
const TEMPORAL_COLUMNS: [&str; 5] = [
    "Date",
    "Datetime(us)",
    "Datetime(us, UTC)",
    "Duration(us)",
    "Time",
];

/// The fills that are a numeric literal without an explicit dtype, an integer and a float, alone
/// and through a method that leaves its dtype unresolved.
const LITERALS_WITHOUT_DTYPE: [&str; 4] = [
    "an open integer, no call",
    "an open integer, Expr.abs",
    "an open number with a fraction, no call",
    "an open number with a fraction, Expr.abs",
];

/// What follows the shift in the cells that read the values and are not elementwise.
const READING: [&str; 2] = [
    "the maximum, then a null test",
    "the count of distinct values, then a comparison with one",
];

fn known() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of("column", TEMPORAL_COLUMNS)
                .one_of("fill", LITERALS_WITHOUT_DTYPE),
            "the walk requires a fill with an explicit dtype for the shift of a temporal column, \
             by design, in every context: a literal without an explicit dtype makes Polars panic \
             in some contexts (the column of a select in its streaming engine, a test of whether \
             the values are unique in a filter, a window that partitions and orders by it) and \
             answers in others, such as a filter's null test, and following every context and \
             every method that reads the values was not tractable. Polars answers these cells",
        )
        .saying("moment-is-not-shifted-in-an-open-number"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of(
                    "context",
                    [
                        "aggregate > over.partition_by",
                        "aggregate > over.order_by",
                        "having > over.partition_by",
                        "having > over.order_by",
                    ],
                )
                .one_of("then", READING),
            "the engine's own execution refuses the key of a window in what a group by evaluates \
             as not elementwise where it reads the values, and Polars accepts the query the asker \
             builds of the same window; the refusal is the engine's rule of the key, not the \
             shift's",
        )
        .saying("window expression with non-elementwise"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("context", "join_left")
                .one_of("then", READING),
            "the engine's own schema resolution refuses a join's key that reads the values as not \
             elementwise, and Polars accepts the join the asker builds of it; the refusal is the \
             engine's rule of the key, not the shift's",
        )
        .saying("all join key expressions must be elementwise"),
        Known::new(
            Kind::Stricter,
            Pattern::new().is("context", "filter > condition.value"),
            "the walk refuses every method that stands as the value of a condition in a filter, a \
             Boolean column among them, and Polars accepts it where the condition gives Booleans: \
             the shift is not why",
        )
        .saying("filter-predicate-is-boolean"),
    ]
}

#[test]
fn a_shifted_temporal_column_is_held_to_polars_in_every_context() {
    const TEST: &str =
        "shift_contexts::a_shifted_temporal_column_is_held_to_polars_in_every_context";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let verdicts =
            super::panic_support::grid_in_a_process_of_its_own::<Point>("shift-contexts")
                .axis(
                    contexts("context").leave_out(
                        "over.partition_by with over.order_by",
                        "the framework's contexts give a window's partition and its order one at a \
                     time, never together, so that an ordered window with a partition is not \
                     crossed: Polars' streaming engine panics on one whose order is a shifted \
                     temporal column, and the walk refuses that shift in every context",
                    ),
                    |point, context| point.context = Some(*context),
                )
                .axis(columns(), |point, held| point.column = Some(held.clone()))
                .axis(standing(), |point, fill| point.fill = Some(fill.clone()))
                .axis(counts(), |point, count| point.count = Some(*count))
                .axis(follows(), |point, then| point.then = Some(*then))
                .judge(judged);
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known(), 200);
    });
}
