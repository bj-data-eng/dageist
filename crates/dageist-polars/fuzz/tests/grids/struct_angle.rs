//! The grid of this file asks about `arctan2`, the angle of a point, with a `Struct` column as the
//! `y` and as the `x`. The other operand is a column of another class, or the `Struct` column
//! itself.
//!
//! Polars reads the `y` as numerics and overflows its stack where a row of a struct holds a value,
//! which ends the process in the in-memory and the streaming engine, whatever the fields are; it
//! panics where it unwraps the cast of a struct given as the `x`. The cells are asked in a child
//! process each, the engine and Polars both, for the process that is asked a `y` that is a struct
//! ends. The engine refuses the angle of a struct by the rule `angle-is-not-of-a-struct`, before
//! Polars is asked, and the grid holds that to what Polars does of the same call: it ends, panics
//! or refuses it.

use dageist_catalog::allowed::{Context, Outer};
use dageist_fuzz::grid::{Choices, Judged, Known, Pattern};
use dageist_polars_fuzz::doc::{call, column, expression_from};
use dageist_polars_fuzz::parity;
use dageist_polars_fuzz::world::World;
use serde_json::json;

use super::child::{Cells, serve};
use super::panic_support::{Cell, Kind, Verdict, asked_at, tables};

const GRID: &str = "struct-angle";
const SERVES: &str = "struct_angle::serves_cells_for_its_parent";

static CELLS: Cells = Cells::new(GRID, SERVES);

/// The class of the struct column.
const STRUCT: &str = "Struct(x: Int64, y: String)";

#[derive(Default)]
struct Point {
    side: Option<bool>,
    beside: Option<&'static str>,
    rows: Option<usize>,
}

/// The columns beside the struct: an integer, a float, a string, a Boolean, a date, a `Datetime`
/// and the struct.
const BESIDE: [&str; 7] = [
    "Int64",
    "Float64",
    "String",
    "Boolean",
    "Date",
    "Datetime(us)",
    STRUCT,
];

fn sides() -> Choices<bool> {
    Choices::of(
        "side",
        [
            ("the struct as the y", true),
            ("the struct as the x", false),
        ],
    )
}

fn besides() -> Choices<&'static str> {
    Choices::of("beside", BESIDE.map(|label| (label, label)))
}

fn rows() -> Choices<usize> {
    Choices::of("table", [("no rows", 0), ("3 rows", 3)])
}

fn id_of(point: &Point) -> String {
    format!(
        "{}|{}|{}",
        u8::from(point.side.expect("a side")),
        point.beside.expect("a column beside"),
        point.rows.expect("a table")
    )
}

fn cell_of(id: &str) -> Result<(Cell, Context), String> {
    let parts: Vec<&str> = id.split('|').collect();
    let [side, beside, rows] = parts[..] else {
        return Err(format!("not a cell: {id}"));
    };
    let held = World::get().column(STRUCT).name.clone();
    let other = World::get().column(beside).name.clone();
    let (y, x) = if side == "1" {
        (column(&held), column(&other))
    } else {
        (column(&other), column(&held))
    };
    let json = expression_from(call("polars.arctan2", json!({ "y": y, "x": x })), vec![]);
    let rows = rows.parse::<usize>().map_err(|error| error.to_string())?;
    let (table, joined) = tables(&[STRUCT, beside], &[], 3);
    let (table, joined) = (table.head(Some(rows)), joined.head(Some(rows)));
    let context = Context::step(Outer::Select);
    Ok((asked_at(context, json, table, joined)?, context))
}

fn judged(point: &Point) -> Judged<Verdict> {
    let id = id_of(point);
    let (cell, context) = match cell_of(&id) {
        Ok(made) => made,
        Err(reason) => return Judged::new(Verdict(Kind::Unbuildable, reason)),
    };
    Judged::new(CELLS.judge(&id, &cell, context))
        .decided_by("the rows")
        .second_judge(parity::unwired())
}

fn known() -> Vec<Known<Kind>> {
    vec![Known::new(
        Kind::Stricter,
        Pattern::new().is("table", "no rows"),
        "a table of zero rows holds no struct for Polars to read, so it gives zero rows and does \
         not end, where the rule refuses the angle of a struct whatever the rows are, which are \
         not known where the step is built: stricter by design",
    )
    .saying("angle-is-not-of-a-struct")]
}

/// Serves the cells of the grid to the test that asks for them in a process of its own.
#[test]
fn serves_cells_for_its_parent() {
    serve(GRID, cell_of);
}

#[test]
fn the_angle_of_a_struct_is_what_polars_says_as_the_y_and_as_the_x() {
    let verdicts = CELLS
        .grid::<Point>()
        .axis(sides(), |point, side| point.side = Some(*side))
        .axis(besides(), |point, beside| point.beside = Some(*beside))
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .judge(judged);
    verdicts.assert_agree(&known(), 20);
}
