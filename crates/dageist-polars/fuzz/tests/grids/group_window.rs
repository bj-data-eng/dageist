//! The grids of this file ask about a window in the aggregates of a group by, or in the condition
//! of its `having`. The keys make as many groups as the table has rows, or fewer, or more.
//!
//! The keys are these:
//!
//! - the result of each call of the catalogue that makes a count of values;
//! - a column;
//! - a numeric literal;
//! - a range of one value, and an empty range.
//!
//! The table has zero, one, two or three rows.
//!
//! The window is the result of each call of the catalogue that keeps or aggregates values, made of
//! a numeric literal over a numeric literal. The grids cross it with the options of `over`. It
//! is in one of these contexts:
//!
//! - in a named or a positional aggregate, beside another aggregate or alone;
//! - in the condition of `having`, which every call that finishes a group by follows.
//!
//! Polars plans a window of a group by against the rows of the table, and where the keys make more
//! groups than the table has rows, and the aggregates read no column of it, its query plan reads
//! out of bounds of the memory it holds: its process may end with a signal, a segmentation fault
//! among them, which no handler in the process catches, or it may refuse the group by or give the
//! groups, by what the memory holds, which differs by build profile and from one run to the next.
//! Each cell is asked in a child process, the engine and Polars both, so that a cell that ends a
//! process ends only its child, and the grid reads that as what the cell did.
//!
//! The engine refuses a group by whose keys make values with no key that reads the table, where an
//! aggregate or the condition of `having` holds a window, by the rule
//! `group-window-reads-the-table` before Polars is asked: it cannot say what the keys' count is
//! against the table's rows, which the table decides.

use std::sync::{LazyLock, Mutex, PoisonError};

use dageist_catalog::allowed::{Context, Outer};
use dageist_catalog::{Applies, Counting, Entry, EntryKind};
use dageist_editor::document::Document;
use dageist_fuzz::grid::{Choices, Judged, Known, Pattern, Scale};
use dageist_polars_fuzz::axes::{self, Does};
use dageist_polars_fuzz::doc::{
    call, column, column_then, document, expression_from, grouping, integer_literal, many, named,
    then,
};
use dageist_polars_fuzz::literals;
use dageist_polars_fuzz::parity;
use serde_json::{Value, json};

use super::child::{Cells, serve};
use super::group_keys::{calls, made};
use super::panic_support::{Cell, Kind, Verdict, tables};

const GRID: &str = "group-window";
const SERVES: &str = "group_window::serves_cells_for_its_parent";
const HAVING_GRID: &str = "group-window-having";
const HAVING_SERVES: &str = "group_window::serves_the_cells_of_having_for_its_parent";

static CELLS: Cells = Cells::new(GRID, SERVES);
static HAVING_CELLS: Cells = Cells::new(HAVING_GRID, HAVING_SERVES);

#[derive(Default)]
struct Point {
    keys: Option<usize>,
    window: Option<usize>,
    aggregate_form: Option<usize>,
    finish: Option<usize>,
    rows: Option<usize>,
}

/// How the keys of the group by are given: by position and by name.
#[derive(Clone)]
pub(super) struct Keys {
    positional: Vec<Value>,
    named: Vec<(&'static str, Value)>,
}

fn range(end: i64) -> Value {
    expression_from(
        call(
            "polars.int_range",
            json!({ "start": integer_literal(0), "end": integer_literal(end) }),
        ),
        vec![],
    )
}

fn over(expression: Value, arguments: Value) -> Value {
    then(expression, [call("Expr.over", arguments)])
}

/// The arguments of `over` that partition by a numeric literal.
fn by_an_integer() -> Value {
    json!({ "partition_by": many(vec![integer_literal(2)]) })
}

/// The keys of the group by: the calls of the catalogue that make a count of values, each made
/// alone, beside a column and added to one, and the keys that make no call: a column, a numeric
/// literal, its head, a range of one value and an empty range, which count the groups the calls
/// make three of otherwise.
fn keys() -> Choices<Keys> {
    let calls = calls();
    let mut axis = Choices::new("keys");
    for (label, entry) in calls.iter() {
        let Ok(made) = made(entry) else { continue };
        let alone = |key: Value| Keys {
            positional: vec![],
            named: vec![("made", key)],
        };
        axis = axis
            .with(label.to_owned(), alone(made.clone()))
            .with(
                format!("a column and {label}"),
                Keys {
                    positional: vec![column("n")],
                    named: vec![("made", made.clone())],
                },
            )
            .with(
                format!("{label} added to a column"),
                alone(then(
                    made,
                    [call("Expr.add", json!({ "other": column("n") }))],
                )),
            );
    }
    for left in calls.left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    let alone = |key: Value| Keys {
        positional: vec![],
        named: vec![("made", key)],
    };
    axis.with(
        "a column",
        Keys {
            positional: vec![column("n")],
            named: vec![],
        },
    )
    .with("a numeric literal", alone(integer_literal(2)))
    .with(
        "the head of a numeric literal",
        alone(then(
            integer_literal(1),
            [call("Expr.head", json!({ "n": integer_literal(1) }))],
        )),
    )
    .with("polars.int_range of one value", alone(range(1)))
    .with("an empty polars.int_range", alone(range(0)))
}

/// Keeps one call of each behaviour the tables measure: of two that the tables measured alike, in
/// one family, the first stands for both.
fn alike(choices: Choices<&'static Entry>) -> Choices<&'static Entry> {
    let seen = Mutex::new(Vec::<(String, String)>::new());
    choices.keep_unless(|label, entry| {
        let behaviour = axes::behaviour(entry);
        let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, first)) = seen.iter().find(|(held, _)| *held == behaviour) {
            Some(format!(
                "the tables measure it alike {first}: one family, and what it does after every \
                 measured class is the same"
            ))
        } else {
            seen.push((behaviour, label.to_owned()));
            None
        }
    })
}

/// The calls of the catalogue that give a window its value: those that keep the values they follow
/// and those that aggregate them, given a numeric literal.
fn functions() -> Choices<&'static Entry> {
    alike(
        axes::calls_that_do("call", Does::Aggregates, &literals::FALLBACKS).and(
            axes::calls_that_do("call", Does::Keeps, &literals::FALLBACKS),
        ),
    )
}

/// The windows: each function over a numeric literal, the sum of a numeric literal over another
/// with each option of `over` the catalogue gives, and the windows that read a column or make
/// several values.
fn windows() -> Choices<Value> {
    let number_over = |function: Value| over(then(integer_literal(1), [function]), by_an_integer());
    let mut axis = Choices::new("window");
    let functions = functions();
    for (label, entry) in functions.iter() {
        let Ok(function) = axes::call_of(entry, None) else {
            continue;
        };
        axis = axis.with(
            format!("{label} of a numeric literal, over a numeric literal"),
            number_over(function),
        );
    }
    for left in functions.left_out() {
        axis = axis.leave_out(left.label.clone(), left.reason.clone());
    }
    axis = axis.with(
        "a numeric literal over a numeric literal",
        over(integer_literal(1), by_an_integer()),
    );
    for (label, arguments) in over_options() {
        axis = axis.with(
            format!("the sum of a numeric literal over a numeric literal, with {label}"),
            over(
                then(integer_literal(1), [call("Expr.sum", json!({}))]),
                arguments,
            ),
        );
    }
    axis.with(
        "the sum of the range over a numeric literal",
        over(
            then(range(3), [call("Expr.sum", json!({}))]),
            by_an_integer(),
        ),
    )
    .with(
        "a numeric literal over a column",
        over(
            integer_literal(1),
            json!({ "partition_by": many(vec![column("n")]) }),
        ),
    )
    .with(
        "a column over a numeric literal",
        over(column("m"), by_an_integer()),
    )
    .with(
        "the sum of a column over a numeric literal",
        over(
            column_then("m", vec![call("Expr.sum", json!({}))]),
            by_an_integer(),
        ),
    )
}

/// The options of `over` the catalogue gives, each as the arguments that partition by a numeric
/// literal and take that option: an order is given where an option reads one.
pub(super) fn over_options() -> Vec<(String, Value)> {
    let over = dageist_catalog::entries()
        .iter()
        .find(|entry| entry.id().as_str() == "Expr.over")
        .expect("the catalogue holds over");
    axes::settings(over, None)
        .expect("over needs no parameter a grid cannot give")
        .into_iter()
        .map(|setting| {
            let mut arguments = setting.arguments;
            arguments["partition_by"] = many(vec![integer_literal(2)]);
            if setting.label.starts_with("descending") || setting.label.starts_with("nulls_last") {
                arguments["order_by"] = many(vec![integer_literal(3)]);
            }
            (setting.label, arguments)
        })
        .collect()
}

/// How the group by is finished, from the calls of the catalogue that finish one: each is given
/// what it needs, and the aggregates of `agg` are given by position and by name, of a column and of
/// a numeric literal.
pub(super) fn finishes() -> Choices<Vec<Value>> {
    let aggregate = |arguments: Value| vec![call("LazyGroupBy.agg", arguments)];
    let sum_of_a_column = || column_then("m", vec![call("Expr.sum", json!({}))]);
    axes::entries("finish", Applies::Grouped)
        .keep_unless(|_, entry| {
            (entry.kind() != EntryKind::GroupedEnd)
                .then(|| "it filters the groups, and a call that finishes follows it".to_owned())
        })
        .keep_unless(|_, entry| axes::call_of(entry, None).err())
        .map(|entry| vec![axes::call_of(entry, None).expect("a call of the entry")])
        .with(
            "LazyGroupBy.agg, the sum of a column by position",
            aggregate(json!({ "aggs": many(vec![sum_of_a_column()]) })),
        )
        .with(
            "LazyGroupBy.agg, the sum of a column by name",
            aggregate(json!({ "named_aggs": named(vec![("out", sum_of_a_column())]) })),
        )
        .with(
            "LazyGroupBy.agg, a numeric literal by position",
            aggregate(json!({ "aggs": many(vec![integer_literal(1)]) })),
        )
        .with(
            "LazyGroupBy.agg, a numeric literal by name",
            aggregate(json!({ "named_aggs": named(vec![("out", integer_literal(1))]) })),
        )
}

/// How the aggregates hold the window.
fn aggregate_forms() -> Choices<usize> {
    Choices::of(
        "aggregate_form",
        [
            ("a named aggregate", 0),
            ("a positional aggregate", 1),
            ("a named aggregate, beside the sum of a column", 2),
            ("a positional aggregate, beside the sum of a column", 3),
        ],
    )
}

fn finish_of_the_form(at: usize, window: &Value) -> Vec<Value> {
    let sum_of_a_column = || column_then("m", vec![call("Expr.sum", json!({}))]);
    vec![call(
        "LazyGroupBy.agg",
        match at {
            0 => json!({ "named_aggs": named(vec![("x", window.clone())]) }),
            1 => json!({ "aggs": many(vec![window.clone()]) }),
            2 => json!({ "named_aggs": named(vec![
                ("x", window.clone()),
                ("y", sum_of_a_column()),
            ]) }),
            _ => json!({ "aggs": many(vec![window.clone(), sum_of_a_column()]) }),
        },
    )]
}

/// The rows the table keeps: the first of them.
fn rows() -> Choices<usize> {
    Choices::of(
        "table",
        [("no rows", 0), ("1 row", 1), ("2 rows", 2), ("3 rows", 3)],
    )
}

static KEYS: LazyLock<Vec<(String, Keys)>> = LazyLock::new(|| {
    keys()
        .iter()
        .map(|(label, keys)| (label.to_owned(), keys.clone()))
        .collect()
});
static WINDOWS: LazyLock<Vec<(String, Value)>> = LazyLock::new(|| {
    windows()
        .iter()
        .map(|(label, window)| (label.to_owned(), window.clone()))
        .collect()
});
static FINISHES: LazyLock<Vec<(String, Vec<Value>)>> = LazyLock::new(|| {
    finishes()
        .iter()
        .map(|(label, finish)| (label.to_owned(), finish.clone()))
        .collect()
});

fn keys_at() -> Choices<usize> {
    Choices::of(
        "keys",
        KEYS.iter()
            .enumerate()
            .map(|(at, (label, _))| (label.clone(), at)),
    )
}

fn windows_at() -> Choices<usize> {
    Choices::of(
        "window",
        WINDOWS
            .iter()
            .enumerate()
            .map(|(at, (label, _))| (label.clone(), at)),
    )
}

/// The keys at the run's [`Scale`]: a quick run keeps the first root that makes a count of values
/// alone, beside a column and added to one, and every key that makes no call. The calls make three
/// values each, which is what the rules read of them.
fn keys_of_run() -> Choices<usize> {
    let calls = call_labels();
    keys_at().one_of_each(
        Scale::of_run(),
        "way a call that makes a count of values stands as a key, and every key that makes none",
        move |label, _| {
            if calls.iter().any(|call| call == label) {
                "a call alone".to_owned()
            } else if label
                .strip_prefix("a column and ")
                .is_some_and(|call| calls.iter().any(|each| each == call))
            {
                "a call beside a column".to_owned()
            } else if label
                .strip_suffix(" added to a column")
                .is_some_and(|call| calls.iter().any(|each| each == call))
            {
                "a call added to a column".to_owned()
            } else {
                label.to_owned()
            }
        },
    )
}

/// The windows at the run's [`Scale`]: a quick run keeps, each of a numeric literal over a numeric
/// literal, the first function that aggregates, the first that keeps the values and the first that
/// gives a count of values of its own, and every other window, each of which stands for a way a
/// window reads or sizes the rows.
fn windows_of_run() -> Choices<usize> {
    let aggregates: Vec<String> =
        axes::calls_that_do("call", Does::Aggregates, &literals::FALLBACKS)
            .iter()
            .map(|(label, _)| label.to_owned())
            .collect();
    let functions: Vec<(String, &'static str)> = functions()
        .iter()
        .map(|(label, entry)| {
            let kind = if aggregates.iter().any(|each| each == label) {
                "a function that aggregates"
            } else if Counting::of(entry, &[]).is_some() {
                "a function that gives a count of values of its own"
            } else {
                "a function that keeps the values"
            };
            (label.to_owned(), kind)
        })
        .collect();
    windows_at().one_of_each(
        Scale::of_run(),
        "function that aggregates, keeps the values or gives a count of its own, and every other \
         window",
        move |label, _| {
            label
                .strip_suffix(" of a numeric literal, over a numeric literal")
                .and_then(|function| functions.iter().find(|(each, _)| each == function))
                .map_or_else(|| label.to_owned(), |(_, kind)| (*kind).to_owned())
        },
    )
}

/// The windows of the condition of `having`: the sum of a numeric literal over a numeric literal
/// with each mapping strategy of `over`, and a window of a numeric literal, of a column and of a
/// range, each with every finish. The functions of the catalogue stand in the aggregates, over
/// every count of groups; here each call that finishes a group by follows the condition, and the
/// other windows are held by the grid of the aggregates alone.
fn windows_of_having() -> Choices<usize> {
    const KEPT: [&str; 7] = [
        "the sum of a numeric literal over a numeric literal, with defaults",
        "the sum of a numeric literal over a numeric literal, with mapping_strategy join",
        "the sum of a numeric literal over a numeric literal, with mapping_strategy explode",
        "a numeric literal over a numeric literal",
        "the sum of the range over a numeric literal",
        "a numeric literal over a column",
        "the sum of a column over a numeric literal",
    ];
    windows_at().keep_unless(|label, _| {
        (!KEPT.contains(&label)).then(|| {
            "the grid of the aggregates holds it over every count of groups; a condition holds \
             the windows that stand for each way a window reads or sizes the rows"
                .to_owned()
        })
    })
}

fn finishes_at() -> Choices<usize> {
    Choices::of(
        "finish",
        FINISHES
            .iter()
            .enumerate()
            .map(|(at, (label, _))| (label.clone(), at)),
    )
}

fn id_of(point: &Point) -> String {
    format!(
        "{},{},{},{},{}",
        point.keys.expect("keys"),
        point.window.expect("a window"),
        point
            .aggregate_form
            .or(point.finish)
            .expect("where it stands"),
        point.rows.expect("a table"),
        usize::from(point.finish.is_some()),
    )
}

/// The id of the cell of the keys, the window and what finishes the group by with these labels,
/// over `rows` rows, the window in the aggregates.
fn id_named(keys: &str, window: &str, aggregate_form: usize, rows: usize) -> String {
    let at = |labels: Vec<&str>, label: &str| {
        labels
            .iter()
            .position(|each| *each == label)
            .unwrap_or_else(|| panic!("no choice labelled {label}"))
    };
    let keys = at(KEYS.iter().map(|(label, _)| label.as_str()).collect(), keys);
    let window = at(
        WINDOWS.iter().map(|(label, _)| label.as_str()).collect(),
        window,
    );
    format!("{keys},{window},{aggregate_form},{rows},0")
}

fn cell_of(id: &str) -> Result<(Cell, Context), String> {
    let at: Vec<usize> = id.split(',').filter_map(|part| part.parse().ok()).collect();
    let [keys, window, aggregate_form, rows, having] = at[..] else {
        return Err(format!("not a cell: {id}"));
    };
    let (_, keys) = &KEYS[keys];
    let (_, window) = &WINDOWS[window];
    let steps = if having == 1 {
        let (_, finish) = &FINISHES[aggregate_form];
        let condition = then(
            window.clone(),
            [call("Expr.gt", json!({ "other": integer_literal(0) }))],
        );
        let mut steps = vec![call(
            "LazyGroupBy.having",
            json!({ "predicates": many(vec![condition]) }),
        )];
        steps.extend(finish.clone());
        steps
    } else {
        finish_of_the_form(aggregate_form, window)
    };
    let (table, other) = tables(&[], &[], 3);
    let (table, other) = (table.head(Some(rows)), other.head(Some(rows)));
    let mut arguments = serde_json::Map::new();
    if !keys.positional.is_empty() {
        arguments.insert("by".to_owned(), many(keys.positional.clone()));
    }
    if !keys.named.is_empty() {
        arguments.insert("named_by".to_owned(), named(keys.named.clone()));
    }
    let written = document(vec![grouping("s", Value::Object(arguments), steps)]);
    let document = Document::read(&written, dageist_polars_fuzz::asked_policy())
        .map_err(|error| format!("not a document: {error}"))?;
    Ok((
        Cell {
            document,
            table,
            other,
            native: None,
            compares_values: true,
            reference: None,
        },
        Context::step(Outer::GroupKey),
    ))
}

fn judged(point: &Point) -> Judged<Verdict> {
    let id = id_of(point);
    let (cell, context) = match cell_of(&id) {
        Ok(made) => made,
        Err(reason) => return Judged::new(Verdict(Kind::Unbuildable, reason)),
    };
    let cells = if point.finish.is_some() {
        &HAVING_CELLS
    } else {
        &CELLS
    };
    Judged::new(cells.judge(&id, &cell, context))
        .decided_by("the rows")
        .second_judge(parity::unwired())
}

/// The labels of the calls of the catalogue that make a count of values, which stand as keys.
fn call_labels() -> Vec<String> {
    calls().iter().map(|(label, _)| label.to_owned()).collect()
}

/// The keys of the calls beside a column and added to one.
fn calls_with_a_column() -> Vec<String> {
    call_labels()
        .into_iter()
        .flat_map(|label| {
            [
                format!("a column and {label}"),
                format!("{label} added to a column"),
            ]
        })
        .collect()
}

/// What the grids of the aggregates and of the condition of `having` hold of the rule that refuses
/// a window where no key, aggregate or condition reads a column: Polars takes the group by where
/// its plan has no group to size the window for, or no more than the table has rows for.
fn known_of_the_rule() -> Vec<Known<Kind>> {
    let aggregate_form = |keys: Vec<String>, tables: &[&str]| {
        Pattern::new()
            .one_of("keys", keys)
            .one_of("table", tables.iter().copied())
    };
    vec![
        Known::new(
            Kind::Stricter,
            aggregate_form(call_labels(), &["3 rows"])
                .one_of("aggregate_form", ["a named aggregate", "a positional aggregate"]),
            "the calls make three groups, and a table of three rows has no fewer rows than groups,  \
                 which Polars plans a window for and takes; the engine does not know how many rows the  \
                 table has where the group by is built, so it refuses the window whatever they are:  \
                 stricter by design",
        )
        .saying("group-window-reads-the-table"),
        Known::new(
            Kind::Stricter,
            aggregate_form(
                vec![
                    "polars.int_range of one value".to_owned(),
                    "the head of a numeric literal".to_owned(),
                ],
                &["1 row", "2 rows", "3 rows"],
            )
            .one_of("aggregate_form", ["a named aggregate", "a positional aggregate"]),
            "the keys make one group, and a table of a row or more has no fewer rows than groups,  \
                 which Polars plans a window for and takes; the engine does not know how many rows the  \
                 table has where the group by is built, so it refuses the window whatever they are:  \
                 stricter by design",
        )
        .saying("group-window-reads-the-table"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("keys", "an empty polars.int_range")
                .one_of("aggregate_form", ["a named aggregate", "a positional aggregate"]),
            "the keys make no group, so that Polars evaluates no window of the aggregates and takes  \
                 the group by, whatever the table is; the engine does not know how many rows the table  \
                 has where the group by is built, so it refuses the window whatever they are: stricter by  \
                 design",
        )
        .saying("group-window-reads-the-table"),
    ]
}

/// What the grids of the aggregates and of the condition of `having` hold where the keys make more
/// groups than the table has rows: the calls that make three values over a table of no rows, of
/// one and of two. Polars plans the window against the rows of the table and reads out of the
/// memory it holds there, in its in-memory engine and its streaming engine, so that what it does is
/// the memory's to say: it ends its process by a signal, refuses or gives the groups, in one
/// profile or another and from one run to the next, and the engine refuses the cell in every run,
/// by the rule `group-window-reads-the-table`. The line names the cells in which Polars gives the
/// groups, the one outcome that this grid's other lines name only where the groups do not outnumber
/// the rows. It is shared, as it names a cell in some runs only; `in_the_aggregates` says which
/// grid it is for, by the axis that tells where the window stands.
fn known_where_the_groups_outnumber_the_rows(in_the_aggregates: bool) -> Known<Kind> {
    let reason = if in_the_aggregates {
        "the keys make more groups than the table has rows, where Polars plans the window in the \
         aggregates of the group by against the rows of the table and reads out of the memory it \
         holds, in its in-memory engine and its streaming engine: its process ends by a signal, \
         it refuses the group by or it gives the groups, by the memory beside the rows and not \
         by the step, in one build profile or another and from one run to the next, so that no \
         result of it is one to compare; the engine refuses the window by the rule \
         `group-window-reads-the-table` whatever the rows are: stricter by design (#354)"
    } else {
        "the keys make more groups than the table has rows, where Polars plans the window in the \
         condition of `having` against the rows of the table and reads out of the memory it \
         holds, in its in-memory engine and its streaming engine: its process ends by a signal, \
         it refuses the group by or it gives the groups, by the memory beside the rows and not \
         by the step, in one build profile or another and from one run to the next, so that no \
         result of it is one to compare; the engine refuses the window by the rule \
         `group-window-reads-the-table` whatever the rows are: stricter by design (#354)"
    };
    let pattern = Pattern::new()
        .one_of("keys", call_labels())
        .one_of("table", ["no rows", "1 row", "2 rows"]);
    let pattern = if in_the_aggregates {
        pattern.one_of(
            "aggregate_form",
            ["a named aggregate", "a positional aggregate"],
        )
    } else {
        pattern
    };
    Known::new(Kind::Stricter, pattern, reason)
        .saying("group-window-reads-the-table")
        .shared()
}

fn known() -> Vec<Known<Kind>> {
    let mut lines = known_of_the_rule();
    lines.push(known_where_the_groups_outnumber_the_rows(true));
    lines.extend([
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of("keys", calls_with_a_column())
                .is("table", "3 rows"),
            "the call makes as many values as the table has rows, which Polars takes beside a column \
             or added to one, and the walk refuses a count of values that the data or the arguments \
             decide beside a column by the rule values-meet-in-count, whatever the count is: stricter \
             by design",
        )
        .saying("values-meet-in-count"),
        Known::new(
            Kind::Stricter,
            Pattern::new().is(
                "window",
                "Expr.bottom_k of a numeric literal, over a numeric literal",
            ),
            "the walk refuses a window whose input is a count of values that the arguments decide, by \
             the rule window-input-is-not-counted, whatever the partition is: stricter by design",
        )
        .saying("window-input-is-not-counted"),
    ]);
    lines
}

fn known_of_having() -> Vec<Known<Kind>> {
    let finishes_of_agg = [
        "LazyGroupBy.agg",
        "LazyGroupBy.agg, a numeric literal by name",
        "LazyGroupBy.agg, a numeric literal by position",
    ];
    let mut lines = vec![known_where_the_groups_outnumber_the_rows(false)];
    lines.extend(vec![
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("finish", "LazyGroupBy.len")
                .one_of(
                    "keys",
                    [
                        "an empty polars.int_range",
                        "polars.int_range of one value",
                        "the head of a numeric literal",
                    ],
                ),
            "the rule group-keys-depend-on-the-table reads the keys and the finish that counts the \
             groups. It refuses a group by whose keys no column of the table decides and one is \
             not a scalar, as Polars' plan of the groups would panic on where no aggregate reads \
             the table. These keys make no group or one, which Polars plans and takes, and the engine \
             does not ask the rows: stricter by design",
        )
        .saying("group-keys-depend-on-the-table"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("keys", "an empty polars.int_range")
                .one_of("finish", finishes_of_agg),
            "the keys make no group, so that Polars evaluates no window of the condition and takes the \
             group by, whatever the table is; the engine does not know how many rows the table has \
             where the group by is built, so it refuses the window whatever they are: stricter by \
             design",
        )
        .saying("group-window-reads-the-table"),
    ]);
    lines
}

/// Serves the cells of the grid to the test that asks for them in a process of its own.
#[test]
fn serves_cells_for_its_parent() {
    serve(GRID, cell_of);
}

/// Serves the cells of the grid of `having` to the test that asks for them in a process of its own.
#[test]
fn serves_the_cells_of_having_for_its_parent() {
    serve(HAVING_GRID, cell_of);
}

/// The id of the cell of the keys, the window and the finish with these labels, over `rows` rows,
/// the window in the condition of `having`.
fn id_having(keys: &str, window: &str, finish: &str, rows: usize) -> String {
    let at = |labels: Vec<&str>, label: &str| {
        labels
            .iter()
            .position(|each| *each == label)
            .unwrap_or_else(|| panic!("no choice labelled {label}"))
    };
    let keys = at(KEYS.iter().map(|(label, _)| label.as_str()).collect(), keys);
    let window = at(
        WINDOWS.iter().map(|(label, _)| label.as_str()).collect(),
        window,
    );
    let finish = at(
        FINISHES.iter().map(|(label, _)| label.as_str()).collect(),
        finish,
    );
    format!("{keys},{window},{finish},{rows},1")
}

/// The control of the cells where the keys make more groups than the table has rows, and of the
/// cells where they make as many or fewer. Where a window that reads no column stands in an
/// aggregate or in the condition of `having`, Polars plans it against the rows of the table and,
/// where the groups outnumber the rows, reads out of the memory it holds: its process may end by a
/// signal, or it may refuse or give the groups, which the memory and the build profile decide, so
/// that the control accepts every answer of Polars there and holds that the engine refuses the
/// cell. Where the groups do not outnumber the rows, or an aggregate reads a column, Polars gives
/// the groups, and its process does not end.
#[test]
fn the_engine_refuses_where_the_keys_make_more_groups_than_the_table_has_rows() {
    let window = "the sum of a numeric literal over a numeric literal, with defaults";
    let mut asked = Vec::new();
    for (keys, rows, outnumbered) in [
        ("polars.int_range", 0, true),
        ("polars.int_range", 1, true),
        ("polars.int_range", 2, true),
        ("polars.int_range", 3, false),
        ("polars.int_range of one value", 0, true),
        ("polars.int_range of one value", 1, false),
        ("an empty polars.int_range", 0, false),
    ] {
        asked.push((
            keys,
            rows,
            outnumbered,
            id_named(keys, window, 0, rows),
            &CELLS,
            "in an aggregate",
        ));
        asked.push((
            keys,
            rows,
            outnumbered,
            id_having(keys, window, "LazyGroupBy.len", rows),
            &HAVING_CELLS,
            "in the condition of having",
        ));
    }
    asked.push((
        "polars.int_range",
        1,
        false,
        id_named("polars.int_range", window, 2, 1),
        &CELLS,
        "in an aggregate beside the sum of a column",
    ));
    for (keys, rows, outnumbered, id, cells, aggregate_form) in asked {
        let said = cells.polars_says(&id);
        assert!(
            !said.starts_with("failed"),
            "{keys}, {rows} rows: the harness failed: {said}"
        );
        if outnumbered {
            let (cell, context) = cell_of(&id).expect("the cell of the control");
            let Verdict(kind, said) = cells.judge(&id, &cell, context);
            assert!(
                matches!(kind, Kind::BothRefuse | Kind::Stricter),
                "{keys}, a window {aggregate_form}, {rows} rows: the engine does not refuse it: \
                 {kind:?}, {said}"
            );
        } else {
            assert!(
                !said.starts_with("ends:"),
                "{keys}, a window {aggregate_form}, {rows} rows: Polars says {said}"
            );
        }
    }
}

#[test]
fn a_window_in_the_aggregates_of_a_group_by_is_held_to_polars_over_every_count_of_groups() {
    let verdicts = CELLS
        .grid::<Point>()
        .axis(keys_of_run(), |point, keys| point.keys = Some(*keys))
        .axis(windows_of_run(), |point, window| {
            point.window = Some(*window)
        })
        .axis(aggregate_forms(), |point, aggregate_form| {
            point.aggregate_form = Some(*aggregate_form);
        })
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .judge(judged);
    verdicts.assert_agree(&known(), 100);
}

#[test]
fn a_window_in_the_condition_of_having_is_held_to_polars_over_every_finish_and_count_of_groups() {
    let verdicts = HAVING_CELLS
        .grid::<Point>()
        .axis(keys_of_run(), |point, keys| point.keys = Some(*keys))
        .axis(windows_of_having(), |point, window| {
            point.window = Some(*window)
        })
        .axis(finishes_at(), |point, finish| point.finish = Some(*finish))
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .judge(judged);
    verdicts.assert_agree(&known_of_having(), 100);
}
