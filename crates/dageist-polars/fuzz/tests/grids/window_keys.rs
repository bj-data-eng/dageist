//! The grid of this file asks about the keys of a group by that are a window over a numeric
//! literal.
//!
//! The window is the sum, the maximum, the first value or the running sum of a call that makes
//! values, over a numeric literal. The grid crosses each option of `over` that the catalogue gives.
//! The window is also over a column, beside a column or added to a column. A key is given by name
//! or by position.
//!
//! Each key stands with every call of the catalogue that finishes a group by. It also stands with
//! `agg`, given aggregations of a column and of a numeric literal, by position and by name. The
//! table has zero, one, two or three rows.
//!
//! Polars gives the keys of such a group by values it never wrote where no aggregation reads a
//! column of the table: the window gives one value, of the count of values of the call, and the
//! keys are as many as the table has rows, of which the first is that value and the rest are the
//! bytes of memory that were never written, which are different from one run to the next. The cell
//! is held to Polars by what Polars gives of the same keys made a column of the table by a select,
//! where the sum of the call over a numeric literal is that value in each row: the keys of the
//! group by are those values, once each, or they are not what Polars wrote. Each cell is asked in a
//! child process, the engine and Polars both, for a window of values read from memory that was not
//! written may be read from memory that is not held.
//!
//! The engine refuses a key whose window reads no column of the table, with a call that makes
//! values and no aggregation that reads a column of the table, by the rule
//! `group-window-reads-the-table`, before Polars is asked.

use std::sync::LazyLock;

use dageist_catalog::Entry;
use dageist_catalog::allowed::{Context, Outer};
use dageist_editor::document::Document;
use dageist_fuzz::grid::{Choices, Judged, Known, Pattern};
use dageist_polars_fuzz::doc::{column, document, grouping, integer_literal, many, named, step};
use dageist_polars_fuzz::parity;
use serde_json::{Value, json};

use super::child::{Cells, serve};
use super::group_keys::{calls, made, with_method};
use super::group_window::{finishes, over_options};
use super::panic_support::{Cell, Kind, Reference, Verdict, tables};

const GRID: &str = "window-keys";
const SERVES: &str = "window_keys::serves_cells_for_its_parent";

static CELLS: Cells = Cells::new(GRID, SERVES);

#[derive(Default)]
struct Point {
    call: Option<&'static Entry>,
    keys: Option<usize>,
    finish: Option<usize>,
    rows: Option<usize>,
}

/// The keys of a group by: those given by position and those given by name.
struct Made {
    positional: Vec<Value>,
    named: Vec<(&'static str, Value)>,
}

/// How the keys are made of the call.
struct Keys {
    label: String,
    build: Box<dyn Fn(&Value) -> Made + Send + Sync>,
}

fn partition(partition: Value) -> Value {
    json!({ "partition_by": many(vec![partition]) })
}

fn over(expression: &Value, arguments: Value) -> Value {
    with_method(expression, "Expr.over", arguments)
}

fn sum(expression: &Value) -> Value {
    with_method(expression, "Expr.sum", json!({}))
}

fn keys_of() -> Vec<Keys> {
    let mut shapes = Vec::new();
    let mut add = |label: &'static str, window: fn(&Value) -> Value| {
        shapes.push(Keys {
            label: label.to_owned(),
            build: Box::new(move |c| Made {
                positional: vec![],
                named: vec![("made", window(c))],
            }),
        });
    };
    add("the maximum of the call over a numeric literal", |c| {
        over(
            &with_method(c, "Expr.max", json!({})),
            partition(integer_literal(2)),
        )
    });
    add("the first of the call over a numeric literal", |c| {
        over(
            &with_method(c, "Expr.first", json!({})),
            partition(integer_literal(2)),
        )
    });
    add("the running sum of the call over a numeric literal", |c| {
        over(
            &with_method(c, "Expr.cum_sum", json!({})),
            partition(integer_literal(2)),
        )
    });
    add("the sum of the call over a column", |c| {
        over(&sum(c), partition(column("n")))
    });
    add(
        "the sum of the call added to a column, over a numeric literal",
        |c| {
            over(
                &sum(&with_method(c, "Expr.add", json!({ "other": column("n") }))),
                partition(integer_literal(2)),
            )
        },
    );
    add(
        "the sum of the call over a numeric literal, added to a column",
        |c| {
            with_method(
                &over(&sum(c), partition(integer_literal(2))),
                "Expr.add",
                json!({ "other": column("n") }),
            )
        },
    );
    add(
        "the sum of a numeric literal over a numeric literal",
        |_| over(&sum(&integer_literal(1)), partition(integer_literal(2))),
    );
    add("the sum of a column over a numeric literal", |_| {
        over(&sum(&column("m")), partition(integer_literal(2)))
    });
    add("a numeric literal over a numeric literal", |_| {
        over(&integer_literal(1), partition(integer_literal(2)))
    });
    for (label, arguments) in over_options() {
        shapes.push(Keys {
            label: format!("the sum of the call over a numeric literal, with {label}"),
            build: Box::new(move |c| Made {
                positional: vec![],
                named: vec![("made", over(&sum(c), arguments.clone()))],
            }),
        });
    }
    shapes.push(Keys {
        label: "the sum of the call over a numeric literal, given by position".to_owned(),
        build: Box::new(|c| Made {
            positional: vec![over(&sum(c), partition(integer_literal(2)))],
            named: vec![],
        }),
    });
    shapes.push(Keys {
        label: "the sum of the call over a numeric literal, beside a column".to_owned(),
        build: Box::new(|c| Made {
            positional: vec![column("n")],
            named: vec![("made", over(&sum(c), partition(integer_literal(2))))],
        }),
    });
    shapes
}

static KEYS: LazyLock<Vec<Keys>> = LazyLock::new(keys_of);

fn keys() -> Choices<usize> {
    Choices::of(
        "keys",
        KEYS.iter()
            .enumerate()
            .map(|(at, keys)| (keys.label.clone(), at)),
    )
}

static FINISHES: LazyLock<Vec<(String, Vec<Value>)>> = LazyLock::new(|| {
    finishes()
        .iter()
        .map(|(label, finish)| (label.to_owned(), finish.clone()))
        .collect()
});

fn finishes_at() -> Choices<usize> {
    Choices::of(
        "finish",
        FINISHES
            .iter()
            .enumerate()
            .map(|(at, (label, _))| (label.clone(), at)),
    )
}

fn rows() -> Choices<usize> {
    Choices::of(
        "table",
        [("no rows", 0), ("1 row", 1), ("2 rows", 2), ("3 rows", 3)],
    )
}

fn id_of(point: &Point) -> String {
    format!(
        "{},{},{},{}",
        point.call.expect("a call").id().as_str(),
        point.keys.expect("keys"),
        point.finish.expect("a finish"),
        point.rows.expect("a table")
    )
}

fn cell_of(id: &str) -> Result<(Cell, Context), String> {
    let parts: Vec<&str> = id.split(',').collect();
    let [name, keys, finish_at, rows] = parts[..] else {
        return Err(format!("not a cell: {id}"));
    };
    let entry = dageist_catalog::entries()
        .iter()
        .find(|entry| entry.id().as_str() == name)
        .ok_or_else(|| format!("no entry {name}"))?;
    let number = |text: &str| text.parse::<usize>().map_err(|error| error.to_string());
    let (keys, finish_at, rows) = (&KEYS[number(keys)?], number(finish_at)?, number(rows)?);
    let Made {
        positional,
        named: named_keys,
    } = (keys.build)(&made(entry)?);
    let (table, other) = tables(&[], &[], 3);
    let (table, other) = (table.head(Some(rows)), other.head(Some(rows)));
    let mut arguments = serde_json::Map::new();
    if !positional.is_empty() {
        arguments.insert("by".to_owned(), many(positional.clone()));
    }
    if !named_keys.is_empty() {
        arguments.insert("named_by".to_owned(), named(named_keys.clone()));
    }
    let written = document(vec![grouping(
        "s",
        Value::Object(arguments),
        FINISHES[finish_at].1.clone(),
    )]);
    let document = Document::read(&written, dageist_polars_fuzz::asked_policy())
        .map_err(|error| format!("not a document: {error}"))?;
    // The same keys made a column of the table by a select, where the window gives its value in
    // each row.
    let selected = document_of_select(&positional, &named_keys)?;
    Ok((
        Cell {
            document,
            table,
            other,
            native: None,
            compares_values: true,
            reference: Some(Reference {
                document: selected,
                keys: positional.len() + named_keys.len(),
            }),
        },
        Context::step(Outer::GroupKey),
    ))
}

fn document_of_select(
    positional: &[Value],
    named_keys: &[(&'static str, Value)],
) -> Result<Document, String> {
    let mut arguments = serde_json::Map::new();
    if !positional.is_empty() {
        arguments.insert("exprs".to_owned(), many(positional.to_vec()));
    }
    if !named_keys.is_empty() {
        arguments.insert("named_exprs".to_owned(), named(named_keys.to_vec()));
    }
    let written = document(vec![step(
        "s",
        "LazyFrame.select",
        Value::Object(arguments),
    )]);
    Document::read(&written, dageist_polars_fuzz::asked_policy())
        .map_err(|error| format!("not a document: {error}"))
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
    let no_column_finish = Pattern::new().one_of(
        "finish",
        [
            "LazyGroupBy.len",
            "LazyGroupBy.agg",
            "LazyGroupBy.agg, a numeric literal by name",
            "LazyGroupBy.agg, a numeric literal by position",
        ],
    );
    // The windows that count their rows alone, which give as many keys as the call makes, and which
    // read no column.
    let scalar_windows = || {
        KEYS.iter().map(|key| key.label.as_str()).filter(|label| {
            matches!(
                *label,
                "the maximum of the call over a numeric literal"
                    | "the first of the call over a numeric literal"
                    | "the sum of the call over a numeric literal, given by position"
            ) || (label.starts_with("the sum of the call over a numeric literal, with ")
                && !label.ends_with("mapping_strategy explode"))
        })
    };
    // With more rows than one, the unwritten keys of such a window sometimes match the reference
    // keys, in a run on any system: the memory decides, so the line is shared.
    let unwritten_keys = Known::new(
        Kind::Stricter,
        no_column_finish
            .clone()
            .one_of("keys", scalar_windows())
            .one_of("table", ["2 rows", "3 rows"]),
        "the keys of this window with two rows or more are read from memory Polars did not write, \
         and sometimes match the reference keys, so that Polars gives the groups of a window that \
         the engine refuses at every row count, by the rule `group-window-reads-the-table` (#345)",
    )
    .saying("group-window-reads-the-table")
    .shared();
    let (window_without_a_column, window_reason) = if cfg!(windows) {
        // The zero- and one-row cells also hold this line when every multi-row comparison
        // shows differing keys.
        (
            no_column_finish
                .clone()
                .one_of("keys", scalar_windows())
                .one_of("table", ["no rows", "1 row", "2 rows", "3 rows"]),
            "zero or one row gives no key or the single key Polars writes. With more rows, the \
             unwritten keys in this window sometimes match the reference keys on Windows (#345). \
             The engine refuses the same counted reduction without a column at every row count",
        )
    } else {
        (
            no_column_finish
                .clone()
                .one_of("table", ["no rows", "1 row"]),
            "a table of zero rows makes no group, and one of one row makes one, whose key is the \
             one value the window gives its row, which Polars writes. The rows are the table's and \
             are not known where the group by is built, so the engine refuses the window whatever \
             they are: stricter by design",
        )
    };
    vec![
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("keys", "the running sum of the call over a numeric literal")
                .one_of(
                    "call",
                    [
                        "polars.date_range",
                        "polars.datetime_range",
                        "polars.time_range",
                    ],
                )
                .is("table", "no rows"),
            "the engine asks Polars of the rows of the step before it executes it, and Polars \
             refuses a running sum of a Date, a Datetime or a Time at schema resolution; the query \
             the asker builds of a table of zero rows evaluates no window, so it accepts the group \
             by: stricter by design, as the engine is where Polars skips a part",
        )
        .saying("operation not supported for dtype"),
        Known::new(
            Kind::Stricter,
            Pattern::new().is(
                "keys",
                "the sum of the call added to a column, over a numeric literal",
            ),
            "the call makes as many values as the table has rows, which Polars accepts beside a \
             column or added to one, and the walk refuses a count of values that the data or the \
             arguments decide beside a column by the rule values-meet-in-count, whatever the count \
             is: stricter by design",
        )
        .saying("values-meet-in-count"),
        Known::new(Kind::Stricter, window_without_a_column, window_reason)
            .saying("group-window-reads-the-table"),
        unwritten_keys,
    ]
}

/// Serves the cells of the grid to the test that asks for them in a process of its own.
#[test]
fn serves_cells_for_its_parent() {
    serve(GRID, cell_of);
}

#[test]
fn a_window_as_a_key_of_a_group_by_is_held_to_what_polars_gives_of_the_same_keys_as_a_column() {
    let verdicts = CELLS
        .grid::<Point>()
        .axis(calls(), |point, entry| point.call = Some(*entry))
        .axis(keys(), |point, keys| point.keys = Some(*keys))
        .axis(finishes_at(), |point, finish| point.finish = Some(*finish))
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .judge(judged);
    verdicts.assert_agree(&known(), 100);
}
