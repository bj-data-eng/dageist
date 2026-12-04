//! A shift of a column filled with a number typed without a dtype, in every place an expression
//! stands, and followed by each call that tells what Polars does with the shifted values.
//!
//! Polars plans the shift of a date, a moment, a length of time or a time of day filled with an
//! open number as the dtype of the column and builds the fill as another, and panics in its
//! streaming engine where the rows run and the mismatch is read. Whether it is read depends on
//! where the shifted values go: a select gives them as a column, which is read, a null test of
//! them is a flag, and a window over a group evaluates the shift of the values of each group; a
//! filter's predicate answers in each of them, and the key of a sort, of a group by or of a
//! window panics in some. The grid of the shift's fill crosses the calls the open number is
//! followed by in a select and in a group by; this one crosses the places the tables measure with
//! what follows the shift, for the fills that stand for them, and asks Polars in each of its
//! engines, as the grids of the other calls Polars panics on do.

use dageist_catalog::allowed::{Context, Nested, Outer, boolean_needed};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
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

/// The labels of the places `held` says.
fn labels(held: impl Fn(Outer, Option<Nested>) -> bool) -> Vec<String> {
    Context::all()
        .into_iter()
        .filter(|context| held(context.outer(), context.nested()))
        .map(|context| context.to_string())
        .collect()
}

/// The places where Polars panics for the shifted values that stand there as they are: the
/// column of a select, a sort key, a key of a group by and the keys a window partitions by, and the
/// values a condition gives there.
fn where_the_shifted_values_panic() -> Vec<String> {
    labels(|outer, nested| match nested {
        None | Some(Nested::ConditionValue) => {
            matches!(outer, Outer::Select | Outer::Sort | Outer::GroupKey)
        }
        Some(Nested::PartitionBy) => matches!(
            outer,
            Outer::Select | Outer::Sort | Outer::GroupKey | Outer::Filter
        ),
        Some(_) => false,
    })
}

/// The places where Polars panics for the shifted values that stand there as they are, and where
/// it answers a date filled with a whole number: a key that is only grouped or partitioned by.
fn where_a_date_filled_with_a_whole_number_answers() -> Vec<String> {
    labels(|outer, nested| match nested {
        None | Some(Nested::ConditionValue) => outer == Outer::GroupKey,
        Some(Nested::PartitionBy) => matches!(
            outer,
            Outer::Select | Outer::Sort | Outer::GroupKey | Outer::Filter
        ),
        Some(_) => false,
    })
}

const SOME_OF_THE_ROWS: [&str; 4] = ["the default of one", "1", "-1", "2"];
const NONE_OR_ALL_OF_THE_ROWS: [&str; 4] = ["0", "3", "-3", "100"];

fn known() -> Vec<Known<Kind>> {
    /// What every line of the count says, then what is particular to the places it names.
    macro_rules! by_design {
        ($particular:literal) => {
            concat!(
                "Polars panics where a shift keeps some of the rows of a moment and fills the \
                 others with a number typed without a dtype, and gives a column where the count \
                 keeps none of the three rows, or all of them, which the rows decide and the walk \
                 does not read: it refuses every such shift, stricter by design where the count \
                 keeps none, or all, of the rows. ",
                $particular
            )
        };
    }
    vec![
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of("place", where_the_shifted_values_panic())
                .is("then", "nothing")
                .one_of("count", NONE_OR_ALL_OF_THE_ROWS),
            by_design!("The values stand as they are here."),
        )
        .saying("moment-is-not-shifted-in-an-open-number"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of(
                    "place",
                    [
                        "sort",
                        "sort > condition.value",
                        "sort > condition.predicate",
                    ],
                )
                .one_of("then", ["a null test", "a comparison with the column"])
                .one_of("count", NONE_OR_ALL_OF_THE_ROWS),
            by_design!(
                "A sort panics whatever follows the shift, a null test of it and a comparison \
                 with its column among them."
            ),
        )
        .saying("moment-is-not-shifted-in-an-open-number"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("place", "sort > condition.predicate")
                .is("then", "nothing")
                .one_of("count", NONE_OR_ALL_OF_THE_ROWS),
            by_design!(
                "A sort panics whatever follows the shift, and the predicate is the null test the \
                 place reads."
            ),
        )
        .saying("moment-is-not-shifted-in-an-open-number"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of("place", where_a_date_filled_with_a_whole_number_answers())
                .is("column", "Date")
                .is("then", "nothing")
                .one_of(
                    "fill",
                    [
                        "an open whole number, no call",
                        "an open whole number, Expr.abs",
                    ],
                )
                .one_of("count", SOME_OF_THE_ROWS),
            "Polars answers a date filled with a whole number typed without a dtype where the \
             shifted values are only grouped or partitioned by, and panics for the other moments \
             and for a number with a fraction: the walk does not tell the whole numbers from the \
             fractions through the calls that keep an open number, so it refuses both",
        )
        .saying("moment-is-not-shifted-in-an-open-number"),
        Known::new(
            Kind::Stricter,
            Pattern::new().is("place", "filter > condition.value"),
            "the walk refuses every call that stands as the value of a condition in a filter, a \
             column of flags among them, and Polars takes it where the condition gives flags",
        )
        .saying("filter-predicate-is-boolean"),
    ]
}

#[test]
fn a_shifted_moment_is_held_to_polars_in_every_place() {
    const TEST: &str = "shift_places::a_shifted_moment_is_held_to_polars_in_every_place";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let verdicts = Grid::<Point>::new("shift-places")
            .axis(places("place"), |point, context| {
                point.place = Some(*context)
            })
            .axis(columns(), |point, held| point.column = Some(held.clone()))
            .axis(standing(), |point, fill| point.fill = Some(fill.clone()))
            .axis(counts(), |point, count| point.count = Some(*count))
            .axis(follows(), |point, then| point.then = Some(*then))
            .judge(judged);
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known(), 200);
    });
}
