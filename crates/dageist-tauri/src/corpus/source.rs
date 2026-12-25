//! The node the corpus runs on: one table with a column of every class of dtype the tables
//! cover, a second table of the same, and a connected value and list.
//!
//! The document-timing sample has five columns of three dtypes, so an expression from it reaches
//! few of the contexts and values the engine allows an entry after. A column of every class puts
//! every method after the values the tables have lines for.

use std::collections::BTreeSet;

use dageist_catalog::allowed::Representative;
use dageist_editor::document::{Document, Start};
use dageist_engine_contract::{Call, EngineContext, Inputs, ListOrigin, Root, Value};
use dageist_engine_contract::{Dtype, RequestContext, Scalar, ScalarValue};
use dageist_polars::polars_types::try_to_polars_dtype;
use polars::prelude::{Column, DataFrame, IntoLazy, NamedFrom, Series};

use crate::report::RunView;

/// The name of the table a join brings in.
pub(super) const OTHER: &str = "other";

/// The name of the table that gives a pivot its columns.
pub(super) const ON_COLUMNS: &str = "pivot_columns";

/// The name of the connected value.
pub(super) const VALUE: &str = "limit";

/// The name of the connected list.
pub(super) const LIST: &str = "names";

/// How many rows the tables hold. Every cell is null: the report is about the schema and what
/// running counts.
const ROWS: usize = 3;

/// The words a dtype's name is written with in a column's name: its letters and digits, lower
/// case, and one underscore between them.
fn slug(name: &str) -> String {
    let mut slug = String::new();
    for letter in name.chars() {
        if letter.is_ascii_alphanumeric() {
            slug.push(letter.to_ascii_lowercase());
        } else if !slug.ends_with('_') {
            slug.push('_');
        }
    }
    slug.trim_matches('_').to_owned()
}

/// The name of the column of the table the steps start from that has the class `class`.
pub(super) fn column_of(class: Representative) -> String {
    slug(class.name())
}

/// The name of the column of the other table that has the class `class`.
pub(super) fn right_column_of(class: Representative) -> String {
    format!("r_{}", slug(class.name()))
}

/// A table with a column of each class of dtype in `classes`, named by `name`.
fn table(classes: &BTreeSet<Representative>, name: fn(Representative) -> String) -> DataFrame {
    let columns: Vec<Column> = Representative::ALL
        .into_iter()
        .filter(|class| classes.contains(class))
        .map(|class| {
            let dtype = try_to_polars_dtype(&class.example_dtype())
                .expect("a measured dtype has an exact Polars representation");
            Column::full_null(name(class).into(), ROWS, &dtype)
        })
        .collect();
    DataFrame::new(ROWS, columns).expect("columns of one length")
}

/// The classes of the columns a document that selects columns by index is given, in the order the
/// table holds them: four, so that `first`, `last` and the indices `nth` is given by default are in
/// it.
const BY_INDEX: [Representative; 4] = [
    Representative::Int64,
    Representative::Float64,
    Representative::String,
    Representative::Boolean,
];

/// The classes of the columns `document` names, of the table the steps start from and of the other
/// table, which it names by the words of [`column_of`] and [`right_column_of`].
fn classes_named(document: &Document) -> (BTreeSet<Representative>, BTreeSet<Representative>) {
    fn in_call(call: &Call, names: &mut BTreeSet<String>) {
        // A root call that selects columns by index names no column, and needs some to read.
        if matches!(
            call.entry_id(),
            "polars.first" | "polars.last" | "polars.nth"
        ) {
            names.extend(BY_INDEX.into_iter().map(column_of));
        }
        for given in call.arguments() {
            in_value(given.value(), names);
        }
    }
    fn in_value(value: &Value, names: &mut BTreeSet<String>) {
        match value {
            Value::Columns(columns) => names.extend(columns.iter().cloned()),
            Value::List(items) => items.iter().for_each(|item| in_value(item, names)),
            Value::Pairs(pairs) => {
                for (key, entry) in pairs {
                    in_value(key, names);
                    in_value(entry, names);
                }
            }
            Value::Expression(expression) => {
                if let Root::Call(root) = expression.root() {
                    in_call(root, names);
                }
                expression
                    .methods()
                    .iter()
                    .for_each(|method| in_call(method, names));
            }
            _ => {}
        }
    }
    let mut names = BTreeSet::new();
    for step in document.steps() {
        for call in step.calls() {
            in_call(call, &mut names);
        }
    }
    let named = |name: fn(Representative) -> String| -> BTreeSet<Representative> {
        Representative::ALL
            .into_iter()
            .filter(|class| names.contains(&name(*class)))
            .collect()
    };
    (named(column_of), named(right_column_of))
}

/// The tables and values connected to the node, with the columns of the other table that the
/// document reads.
pub(super) fn inputs(other: &BTreeSet<Representative>) -> Inputs {
    let engine = crate::test_support::fixture_engine();
    let mut inputs = Inputs::new();
    inputs
        .add_frame(
            OTHER,
            "Other",
            &engine.frame_from_lazy(table(other, right_column_of).lazy()),
        )
        .expect("a name once");
    let on_columns = DataFrame::new(
        1,
        vec![Column::new(column_of(Representative::String).into(), ["a"])],
    )
    .expect("one column");
    inputs
        .add_frame(
            ON_COLUMNS,
            "Pivot columns",
            &engine.frame_from_lazy(on_columns.lazy()),
        )
        .expect("a name once");
    inputs
        .add_parameter(
            VALUE,
            Scalar::new(Dtype::Int64, ScalarValue::Integer(3)).expect("an integer"),
        )
        .expect("a name once");
    inputs
        .add_list(
            LIST,
            ListOrigin::Parameter,
            engine.connected_column_from_native(Series::new("names".into(), ["a", "b"])),
        )
        .expect("a name once");
    inputs
}

/// The table that `document` runs on: the node's columns that it reads, which stand in for the
/// table of a reader too, or the empty table where its query starts empty.
fn starting_table(document: &Document, left: &BTreeSet<Representative>) -> DataFrame {
    match document.start() {
        Start::ConnectedTable | Start::Reader(_) => table(left, column_of),
        Start::Empty => DataFrame::new(0, Vec::new()).expect("a table of no column and no row"),
    }
}

/// What the engine says of `document` without execution: the walk of every step, and
/// whether Polars accepts it.
pub(super) fn report(document: &Document) -> dageist_editor::document::Report {
    let editor_request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = crate::test_support::fixture_engine();
    let context = EngineContext::new(engine.as_ref(), &editor_request);
    let (left, right) = classes_named(document);
    let frame = engine.frame_from_lazy(starting_table(document, &left).lazy());
    document
        .run_frame(&inputs(&right), &frame, context)
        .expect("the schema of the corpus table is worked out")
}

/// What running `document` reports, on a table of the columns it reads. A report holds the
/// columns of the table and each step's, so a table of the whole set of classes would make every
/// report as long as the set.
pub(super) fn run(document: &Document) -> RunView {
    let editor_request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = crate::test_support::fixture_engine();
    let context = EngineContext::new(engine.as_ref(), &editor_request);
    let (left, right) = classes_named(document);
    let working = engine.working_rows_from_native(starting_table(document, &left));
    let report = document
        .run_on(&inputs(&right), &working, context)
        .expect("the schema of the corpus table is worked out");
    RunView::of_report(&report, document)
}
