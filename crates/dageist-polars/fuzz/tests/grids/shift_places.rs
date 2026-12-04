//! A shift of a column filled with a number typed without a dtype, in every place an expression
//! stands, and followed by calls that read the shifted values.
//!
//! Polars plans the shift of a date, a moment, a length of time or a time of day filled with an
//! open number as the dtype of the column and builds the fill as another, and panics in its
//! streaming engine where the rows run and the mismatch is read. Whether it is read depends on
//! where the shifted values go and on what reads them: a select gives them as a column, which is
//! read, a filter's predicate answers a null test or a comparison and panics where a test of
//! whether the values are unique reads them, and a call that reads the values, such as the
//! maximum or the count of distinct values, reads them before whatever follows it. The walk does
//! not follow the shift to a place: it requires the fill to have a dtype, wherever the shift
//! stands. The grid of the shift's fill crosses the calls the open number is followed by in a
//! select and in a group by; this one crosses the places the tables measure with what follows the
//! shift, for the fills that stand for them, and asks Polars in each of its engines, as the grids
//! of the other calls Polars panics on do.

use dageist_catalog::allowed::{Context, boolean_needed};
use dageist_fuzz::grid::{Choices, Judged, Known, Pattern};
use dageist_polars_fuzz::doc::{call, chain, column, column_call, many, whole};
use dageist_polars_fuzz::places::{self, places};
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
    /// Nothing: the shifted column is what stands at the place.
    Nothing,
    /// A test of whether each value is a null, which is a flag whatever the shift gives.
    NullTest,
    /// A comparison with the column that was shifted, which is a flag whatever the shift gives.
    Compared,
    /// A window over the groups of a column, which evaluates the shift of the values of each group.
    Window,
    /// A test of whether each value is unique, first or last of its kind, or duplicated, which
    /// reads the values to tell them apart.
    Distinct(&'static str),
    /// The maximum of the values and a test of whether it is a null: a call that reads the
    /// values, and a flag after it.
    MaximumNullTest,
    /// The count of distinct values and a comparison of it with one: a call that reads the
    /// values, and a flag after it.
    DistinctCountCompared,
}

#[derive(Default)]
struct Point {
    place: Option<Context>,
    column: Option<Column>,
    fill: Option<Value>,
    count: Option<Option<i64>>,
    then: Option<Then>,
}

/// What follows the shift. A place that reads a predicate is given a flag to read where nothing, or
/// only a window, follows, so that the cell is the one of a null test there.
fn follows() -> Choices<Then> {
    Choices::of(
        "then",
        [
            ("nothing", Then::Nothing),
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

/// The fills that stand for the others: a number typed without a dtype, whole and with a fraction,
/// alone and through a call that keeps it open, and numbers of a dtype of their own. The walk
/// follows an open number through each call alike at every place, which the grid of the shift's
/// fill holds to Polars for every call in a select and in a group by.
fn standing() -> Choices<Value> {
    fills().keep_unless(|label, _| {
        let stands = matches!(
            label,
            "an open whole number, no call"
                | "an open whole number, Expr.abs"
                | "an open number with a fraction, no call"
                | "an open number with a fraction, Expr.abs"
                | "an Int32 typed in"
                | "a Float64 typed in"
        );
        (!stands).then(|| {
            "it stands for no place of its own: the grid of the shift's fill crosses it with a \
             select and a group by"
                .to_owned()
        })
    })
}

fn cell(point: &Point) -> Result<Cell, String> {
    let context = point.place.ok_or("no place")?;
    let held = point.column.as_ref().ok_or("no column")?;
    let then = point.then.ok_or("nothing follows")?;
    let mut arguments = json!({ "fill_value": point.fill.clone().ok_or("no fill")? });
    if let Some(count) = point.count.ok_or("no count")? {
        arguments["n"] = whole(count);
    }
    let mut links = vec![call("Expr.shift", arguments)];
    if then == Then::Window {
        links.push(call(
            "Expr.over",
            json!({ "partition_by": many(vec![column("k")]) }),
        ));
    }
    let flag_here = boolean_needed(context);
    match then {
        Then::Compared => links.push(call("Expr.eq", json!({ "other": column(&held.name) }))),
        Then::NullTest => links.push(call("Expr.is_not_null", json!({}))),
        Then::Nothing | Then::Window if flag_here => {
            links.push(call("Expr.is_not_null", json!({})));
        }
        Then::Distinct(name) => links.push(call(name, json!({}))),
        Then::MaximumNullTest => {
            links.push(call("Expr.max", json!({})));
            links.push(call("Expr.is_not_null", json!({})));
        }
        Then::DistinctCountCompared => {
            links.push(call("Expr.n_unique", json!({})));
            links.push(call("Expr.gt", json!({ "other": whole(1) })));
        }
        Then::Nothing | Then::Window => {}
    }
    let shifted = chain(column_call(&held.name), links);
    let (table, other) = tables(&[&held.label], &[], 3);
    let case = places::at(context, shifted, table.clone())?;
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
    let context = point.place.expect("a place");
    let engine = ran(&cell);
    let polars = polars_of_every_engine(&cell);
    let judged = Judged::new(sort(&cell, context, &engine, Some(&polars))).decided_by("the rows");
    with_worker(&cell, &engine, judged)
}

/// The columns of the moments of the world: a date, a moment with and without a time zone, a
/// length of time and a time of day.
const MOMENTS: [&str; 5] = [
    "Date",
    "Datetime(us)",
    "Datetime(us, UTC)",
    "Duration(us)",
    "Time",
];

/// The fills that are a number typed without a dtype, whole and with a fraction, alone and through
/// a call that keeps it open.
const OPEN_NUMBERS: [&str; 4] = [
    "an open whole number, no call",
    "an open whole number, Expr.abs",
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
                .one_of("column", MOMENTS)
                .one_of("fill", OPEN_NUMBERS),
            "the walk requires a typed fill for the shift of a moment, by design, wherever the \
             shift stands: a number typed without a dtype makes Polars panic in some places (the \
             column of a select in its streaming engine, a test of whether the values are unique \
             in a filter, a window that partitions and orders by it) and answers in others, such \
             as a filter's null test, and following every place and every call that reads the \
             values was not tractable. Polars answers these cells",
        )
        .saying("moment-is-not-shifted-in-an-open-number"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of(
                    "place",
                    [
                        "aggregate > over.partition_by",
                        "aggregate > over.order_by",
                        "having > over.partition_by",
                        "having > over.order_by",
                    ],
                )
                .one_of("then", READING),
            "the engine's own question of the rows refuses the key of a window in what a group by \
             evaluates as not elementwise where it reads the values, and Polars takes the plan the \
             asker builds of the same window; the refusal is the engine's rule of the key, not the \
             shift's",
        )
        .saying("window expression with non-elementwise"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("place", "join_left")
                .one_of("then", READING),
            "the engine's own question of the schema refuses a join's key that reads the values as \
             not elementwise, and Polars takes the join the asker builds of it; the refusal is the \
             engine's rule of the key, not the shift's",
        )
        .saying("all join key expressions must be elementwise"),
        Known::new(
            Kind::Stricter,
            Pattern::new().is("place", "filter > condition.value"),
            "the walk refuses every call that stands as the value of a condition in a filter, a \
             column of flags among them, and Polars takes it where the condition gives flags: the \
             shift is not why",
        )
        .saying("filter-predicate-is-boolean"),
    ]
}

#[test]
fn a_shifted_moment_is_held_to_polars_in_every_place() {
    const TEST: &str = "shift_places::a_shifted_moment_is_held_to_polars_in_every_place";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let verdicts = super::panic_support::grid_in_a_process_of_its_own::<Point>("shift-places")
            .axis(
                places("place").leave_out(
                    "over.partition_by with over.order_by",
                    "the framework's places give a window's partition and its order one at a \
                     time, never together, so that an ordered window with a partition is not \
                     crossed: Polars' streaming engine panics on one whose order is a shifted \
                     moment, and the walk refuses that shift wherever it stands",
                ),
                |point, context| point.place = Some(*context),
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
