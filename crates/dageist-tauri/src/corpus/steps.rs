//! The documents of steps: each step the catalogue has, as the editor adds it and with what it
//! needs, and each parameter of it given.

use dageist_catalog::allowed::{Outer, Representative};
use dageist_catalog::{Applies, EntryKind, Kind, Shape};
use dageist_editor::catalog::StepFrame;
use dageist_editor::document::{Document, Reader, Start, Writer, checked_expression};
use dageist_engine_contract::{
    DocumentDtype, Field, Location, Root, Schema, Segment, StepId, TimeZonePolicy, Value,
};

use super::Case;
use super::arguments::{give, sample, sample_for, with_required};
use super::documents::{call, call_at, column, filled, one_step};
use super::source::{ON_COLUMNS, OTHER, column_of, right_column_of};

/// The classes of the columns a new step is given to start from.
const STARTING: [Representative; 3] = [
    Representative::Int64,
    Representative::String,
    Representative::Boolean,
];

/// The columns a new step is given to start from, and the tables it can bring in.
fn frame_columns() -> Vec<String> {
    STARTING.map(column_of).to_vec()
}

/// The same columns with their dtypes.
fn frame_schema() -> Schema {
    Schema::try_from_columns(
        STARTING
            .map(|class| Field::new(column_of(class), class.example_dtype()))
            .to_vec(),
    )
    .expect("columns of different names")
}

/// The document with the step `id` added as the editor adds it: what the engine starts it with,
/// and no argument given that it leaves to be picked.
pub(super) fn added(id: &str) -> Document {
    let columns = frame_columns();
    let schema = frame_schema();
    let tables = vec![OTHER.to_owned(), ON_COLUMNS.to_owned()];
    Document::new(Vec::new())
        .expect("no steps")
        .add_step(
            0,
            id,
            &StepFrame {
                schema: Some(&schema),
                columns: &columns,
                tables: &tables,
            },
        )
        .unwrap_or_else(|error| panic!("{id} is not added: {error}"))
}

/// The location of the only step of `document`.
pub(super) fn step_location(document: &Document) -> Location {
    Location::of_step(0, Some(document.steps()[0].id().clone()))
}

/// The documents of every step of the catalogue: each as it is added, with what it needs, with each
/// parameter the engine offers given, on its own, and with two columns for each one that takes its
/// columns in one argument.
pub(super) fn step_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for entry in dageist_catalog::entries() {
        if entry.applies() != Applies::Frame {
            continue;
        }
        let id = entry.id().as_str();
        let base = added(id);
        let location = step_location(&base);
        cases.push(Case {
            name: format!("{id} as it is added"),
            document: base.clone(),
        });
        let mut needed = with_required(&base, &location, Outer::Select);
        // A pivot is of the values of a column, grouped by another: it needs one of the two.
        if id == "LazyFrame.pivot" {
            let index = sample_for(
                entry
                    .parameters()
                    .iter()
                    .find(|held| held.name() == "index")
                    .expect("pivot has index"),
                Outer::Select,
            );
            needed = give(&needed, &location, "index", index);
        }
        let needed = filled(&needed);
        cases.push(Case {
            name: format!("{id} with what it needs"),
            document: needed.clone(),
        });
        for parameter in entry.parameters().iter().filter(|held| held.offered()) {
            let step = &needed.steps()[0];
            if step.call().argument(parameter.name()).is_some() {
                continue;
            }
            let value = sample_for(parameter, Outer::Select);
            let document = filled(&give(&needed, &location, parameter.name(), value));
            cases.push(Case {
                name: format!("{id} given {}", parameter.name()),
                document,
            });
        }
        // A parameter that takes its columns in one argument is also given two of them.
        for parameter in entry.parameters().iter().filter(|held| {
            held.offered() && held.kind() == Kind::Column && held.shape() == Shape::One
        }) {
            let value = Value::Columns(vec![
                column_of(Representative::Int64),
                column_of(Representative::Float64),
            ]);
            let document = filled(&give(&needed, &location, parameter.name(), value));
            cases.push(Case {
                name: format!("{id} given two columns of {}", parameter.name()),
                document,
            });
        }
        // A parameter of columns and dtypes is also given as one dtype for every column.
        for parameter in entry
            .parameters()
            .iter()
            .filter(|held| held.kind() == Kind::ColumnDtypes)
        {
            let value = sample(Kind::Dtype, Outer::Select);
            let document = filled(&give(&needed, &location, parameter.name(), value));
            cases.push(Case {
                name: format!(
                    "{id} given one dtype for every column of {}",
                    parameter.name()
                ),
                document,
            });
        }
    }
    cases.push(joined_on_both_tables());
    cases.push(selected_from_an_empty_table());
    cases.push(selected_from_a_reader());
    cases.push(selected_from_a_csv_reader());
    cases.push(selected_from_a_csv_reader_of_a_schema());
    cases.push(selected_from_an_ipc_reader());
    cases.push(selected_from_a_lines_reader());
    cases.push(selected_from_a_json_lines_reader());
    cases.push(selected_from_a_json_lines_reader_of_a_schema());
    cases.push(selected_to_a_writer());
    cases.push(selected_to_a_csv_writer());
    cases.push(selected_to_an_ipc_writer());
    cases.push(selected_to_a_json_lines_writer());
    cases.extend(group_call_cases());
    cases
}

/// The document of a `join_where` whose predicate compares a column of each table, which no
/// parameter given on its own does.
fn joined_on_both_tables() -> Case {
    let id = "LazyFrame.join_where";
    let integer = Representative::Int64;
    let predicate = checked_expression(
        Root::Call(call(
            "polars.col",
            vec![("name", Value::Columns(vec![column_of(integer)]))],
        )),
        vec![call(
            "Expr.lt",
            vec![("other", column(&right_column_of(integer)))],
        )],
    )
    .expect("a comparison of two columns");
    Case {
        name: format!("{id} on a column of each table"),
        document: one_step(
            id,
            vec![
                ("other", Value::Table(OTHER.to_owned())),
                (
                    "predicates",
                    Value::List(vec![Value::Expression(predicate)]),
                ),
            ],
        ),
    }
}

/// The document of a query that starts empty, whose `select` makes its rows: no document of one
/// step on the node's table starts from another table.
fn selected_from_an_empty_table() -> Case {
    let id = "LazyFrame.select";
    let bound = |value: i64| {
        Value::Expression(
            checked_expression(
                Root::Call(call("polars.lit", vec![("value", Value::Integer(value))])),
                Vec::new(),
            )
            .expect("a literal"),
        )
    };
    let range = checked_expression(
        Root::Call(call(
            "polars.int_range",
            vec![("start", bound(1)), ("end", bound(4))],
        )),
        Vec::new(),
    )
    .expect("a range of two literals");
    Case {
        name: format!("{id} from an empty table"),
        document: one_step(
            id,
            vec![("exprs", Value::List(vec![Value::Expression(range)]))],
        )
        .with_start(Start::Empty)
        .expect("an empty table has no identifier"),
    }
}

/// The document of a query that starts from a reader given each argument it offers: its `select`
/// reads a column of the reader's table. The path names no file of a machine, since no report
/// reads it.
fn selected_from_a_reader() -> Case {
    let id = "LazyFrame.select";
    let dtype = DocumentDtype::parse("Int64", TimeZonePolicy::Validate).expect("a dtype");
    let schema = Value::Pairs(vec![(
        Value::Columns(vec![column_of(Representative::Int64).to_owned()]),
        Value::Dtype(dtype),
    )]);
    let reader = Reader::new(
        StepId::new("scan_parquet").expect("an identifier"),
        call(
            "polars.scan_parquet",
            vec![
                ("source", Value::Path("data/orders.parquet".to_owned())),
                ("n_rows", Value::Integer(100)),
                ("row_index_name", Value::String("index".to_owned())),
                ("row_index_offset", Value::Integer(1)),
                ("schema", schema),
                ("missing_columns", Value::Choice("insert".to_owned())),
                ("extra_columns", Value::Choice("ignore".to_owned())),
            ],
        ),
    )
    .expect("a reader of a path");
    Case {
        name: format!("{id} from a reader"),
        document: one_step(
            id,
            vec![(
                "exprs",
                Value::List(vec![column(&column_of(Representative::Int64))]),
            )],
        )
        .with_start(Start::Reader(reader))
        .expect("a reader and a step of different identifiers"),
    }
}

/// The document of a query that starts from a CSV reader given each argument it offers but
/// `schema`, beside which `schema_overrides` does not stand: its `select` reads a column of the
/// reader's table. The path names no file of a machine, since no report reads it.
fn selected_from_a_csv_reader() -> Case {
    let string = |text: &str| Value::String(text.to_owned());
    let flag = |flag| Value::Boolean(flag);
    let reader = Reader::new(
        StepId::new("scan_csv").expect("an identifier"),
        call(
            "polars.scan_csv",
            vec![
                ("source", Value::Path("data/orders.csv".to_owned())),
                ("has_header", flag(Some(true))),
                ("separator", string(";")),
                ("comment_prefix", string("#")),
                ("quote_char", string("'")),
                ("skip_rows", Value::Integer(0)),
                ("skip_lines", Value::Integer(1)),
                ("ignore_errors", flag(Some(true))),
                ("n_rows", Value::Integer(100)),
                ("encoding", Value::Choice("utf8-lossy".to_owned())),
                ("skip_rows_after_header", Value::Integer(1)),
                ("row_index_name", string("index")),
                ("row_index_offset", Value::Integer(1)),
                ("eol_char", string("\n")),
                ("truncate_ragged_lines", flag(None)),
                ("raise_if_empty", flag(Some(false))),
                (
                    "schema_overrides",
                    Value::Pairs(vec![(
                        Value::Columns(vec!["order_id".to_owned()]),
                        Value::Dtype(
                            DocumentDtype::parse("String", TimeZonePolicy::Validate)
                                .expect("a dtype"),
                        ),
                    )]),
                ),
                ("null_values", Value::List(vec![string("NA"), string("-")])),
                ("empty_string_is_null", flag(Some(false))),
                ("infer_schema", flag(Some(true))),
                ("infer_schema_length", Value::None),
                ("try_parse_dates", flag(Some(true))),
                (
                    "new_columns",
                    Value::List(vec![string("order_id"), string("ordered_at")]),
                ),
                ("decimal_comma", flag(Some(true))),
                ("extra_columns", Value::Choice("ignore".to_owned())),
                ("missing_columns", Value::Choice("insert".to_owned())),
            ],
        ),
    )
    .expect("a reader of a path");
    selected_over(reader, "a CSV reader")
}

/// The document of a query that starts from a CSV reader given `schema`, the argument that
/// [`selected_from_a_csv_reader`] leaves out.
fn selected_from_a_csv_reader_of_a_schema() -> Case {
    let dtype = DocumentDtype::parse("Int64", TimeZonePolicy::Validate).expect("a dtype");
    let schema = Value::Pairs(vec![(
        Value::Columns(vec![column_of(Representative::Int64).to_owned()]),
        Value::Dtype(dtype),
    )]);
    let reader = Reader::new(
        StepId::new("scan_csv").expect("an identifier"),
        call(
            "polars.scan_csv",
            vec![
                ("source", Value::Path("data/orders.csv".to_owned())),
                ("schema", schema),
            ],
        ),
    )
    .expect("a reader of a path");
    selected_over(reader, "a CSV reader of a schema")
}

/// The document of a query that starts from an IPC reader given each argument it offers: its
/// `select` reads a column of the reader's table. The path names no file of a machine, since no
/// report reads it.
fn selected_from_an_ipc_reader() -> Case {
    let reader = Reader::new(
        StepId::new("scan_ipc").expect("an identifier"),
        call(
            "polars.scan_ipc",
            vec![
                ("source", Value::Path("data/orders.arrow".to_owned())),
                ("n_rows", Value::Integer(100)),
                ("row_index_name", Value::String("index".to_owned())),
                ("row_index_offset", Value::Integer(1)),
            ],
        ),
    )
    .expect("a reader of a path");
    selected_over(reader, "an IPC reader")
}

/// The document of a query that starts from a reader of lines given each argument it offers: its
/// `select` reads a column of the reader's table. The path names no file of a machine, since no
/// report reads it.
fn selected_from_a_lines_reader() -> Case {
    let reader = Reader::new(
        StepId::new("scan_lines").expect("an identifier"),
        call(
            "polars.scan_lines",
            vec![
                ("source", Value::Path("data/orders.txt".to_owned())),
                ("name", Value::String(column_of(Representative::Int64))),
                ("n_rows", Value::Integer(100)),
                ("row_index_name", Value::String("index".to_owned())),
                ("row_index_offset", Value::Integer(1)),
            ],
        ),
    )
    .expect("a reader of a path");
    selected_over(reader, "a reader of lines")
}

/// The document of a query that starts from a reader of JSON lines given each argument it offers
/// but `schema`, which a rule refuses beside `schema_overrides`: its `select` reads a column of the
/// reader's table. The path names no file of a machine, since no report reads it.
fn selected_from_a_json_lines_reader() -> Case {
    let reader = Reader::new(
        StepId::new("scan_ndjson").expect("an identifier"),
        call(
            "polars.scan_ndjson",
            vec![
                ("source", Value::Path("data/orders.ndjson".to_owned())),
                (
                    "schema_overrides",
                    Value::Pairs(vec![(
                        Value::Columns(vec!["order_id".to_owned()]),
                        Value::Dtype(
                            DocumentDtype::parse("String", TimeZonePolicy::Validate)
                                .expect("a dtype"),
                        ),
                    )]),
                ),
                ("infer_schema_length", Value::None),
                ("n_rows", Value::Integer(100)),
                ("row_index_name", Value::String("index".to_owned())),
                ("row_index_offset", Value::Integer(1)),
                ("ignore_errors", Value::Boolean(Some(true))),
            ],
        ),
    )
    .expect("a reader of a path");
    selected_over(reader, "a reader of JSON lines")
}

/// The document of a query that starts from a reader of JSON lines given its `schema`: its
/// `select` reads the column that the schema gives. The path names no file of a machine, since no
/// report reads it.
fn selected_from_a_json_lines_reader_of_a_schema() -> Case {
    let reader = Reader::new(
        StepId::new("scan_ndjson").expect("an identifier"),
        call(
            "polars.scan_ndjson",
            vec![
                ("source", Value::Path("data/orders.ndjson".to_owned())),
                (
                    "schema",
                    Value::Pairs(vec![(
                        Value::Columns(vec![column_of(Representative::Int64)]),
                        Value::Dtype(
                            DocumentDtype::parse("Int64", TimeZonePolicy::Validate)
                                .expect("a dtype"),
                        ),
                    )]),
                ),
            ],
        ),
    )
    .expect("a reader of a path");
    selected_over(reader, "a JSON lines reader of a schema")
}

/// The document of a query that ends in a writer of a Parquet file given each argument it offers.
/// The path names no file of a machine, since no report writes it.
fn selected_to_a_writer() -> Case {
    let string = |text: &str| Value::String(text.to_owned());
    let flag = |flag| Value::Boolean(Some(flag));
    selected_to(
        "a writer",
        "sink_parquet",
        "LazyFrame.sink_parquet",
        vec![
            ("path", Value::Path("data/selected.parquet".to_owned())),
            ("compression", Value::Choice("gzip".to_owned())),
            ("compression_level", Value::Integer(9)),
            ("statistics", flag(false)),
            ("row_group_size", Value::Integer(100)),
            ("data_page_size", Value::Integer(1024)),
            ("maintain_order", flag(false)),
            (
                "metadata",
                Value::Pairs(vec![(string("source"), string("orders"))]),
            ),
            ("mkdir", flag(true)),
        ],
    )
}

/// The document of a query that ends in a writer of a CSV file given each argument it offers, as
/// [`selected_to_a_writer`] is for Parquet.
fn selected_to_a_csv_writer() -> Case {
    let string = |text: &str| Value::String(text.to_owned());
    let flag = |flag| Value::Boolean(Some(flag));
    selected_to(
        "a CSV writer",
        "sink_csv",
        "LazyFrame.sink_csv",
        vec![
            ("path", Value::Path("data/selected.csv.gz".to_owned())),
            ("include_bom", flag(true)),
            ("compression", Value::Choice("gzip".to_owned())),
            ("compression_level", Value::Integer(9)),
            ("check_extension", flag(true)),
            ("include_header", flag(false)),
            ("separator", string(";")),
            ("line_terminator", string("\r\n")),
            ("quote_char", string("'")),
            ("datetime_format", string("%F %T")),
            ("date_format", string("%Y%m%d")),
            ("time_format", string("%H%M")),
            ("float_scientific", flag(true)),
            ("float_precision", Value::Integer(2)),
            ("decimal_comma", flag(true)),
            ("null_value", string("NA")),
            ("quote_style", Value::Choice("non_numeric".to_owned())),
            ("maintain_order", flag(false)),
            ("mkdir", flag(true)),
        ],
    )
}

/// The document of a query that ends in a writer of an IPC file given each argument it offers, as
/// [`selected_to_a_writer`] is for Parquet.
fn selected_to_an_ipc_writer() -> Case {
    selected_to(
        "an IPC writer",
        "sink_ipc",
        "LazyFrame.sink_ipc",
        vec![
            ("path", Value::Path("data/selected.arrow".to_owned())),
            ("compression", Value::Choice("lz4".to_owned())),
            ("record_batch_size", Value::Integer(2)),
            ("maintain_order", Value::Boolean(Some(false))),
            ("mkdir", Value::Boolean(Some(true))),
        ],
    )
}

/// The document of a query that ends in a writer of a file of JSON lines given each argument it
/// offers, as [`selected_to_a_writer`] is for Parquet.
fn selected_to_a_json_lines_writer() -> Case {
    selected_to(
        "a JSON lines writer",
        "sink_ndjson",
        "LazyFrame.sink_ndjson",
        vec![
            ("path", Value::Path("data/selected.ndjson.zst".to_owned())),
            ("compression", Value::Choice("zstd".to_owned())),
            ("compression_level", Value::Integer(9)),
            ("check_extension", Value::Boolean(Some(true))),
            ("maintain_order", Value::Boolean(Some(false))),
            ("mkdir", Value::Boolean(Some(true))),
        ],
    )
}

/// The document whose `select` of one column ends in the writer of `entry` with `arguments`, which
/// `to` names.
fn selected_to(to: &str, writer: &str, entry: &str, arguments: Vec<(&str, Value)>) -> Case {
    let id = "LazyFrame.select";
    let writer = Writer::new(
        StepId::new(writer).expect("an identifier"),
        call(entry, arguments),
    )
    .expect("a writer of a path");
    Case {
        name: format!("{id} to {to}"),
        document: one_step(
            id,
            vec![(
                "exprs",
                Value::List(vec![column(&column_of(Representative::Int64))]),
            )],
        )
        .with_writer(Some(writer))
        .expect("a writer and a step of different identifiers"),
    }
}

/// The case of the document whose `select` reads a column of the table of `reader`, which `from`
/// names.
fn selected_over(reader: Reader, from: &str) -> Case {
    let id = "LazyFrame.select";
    Case {
        name: format!("{id} from {from}"),
        document: one_step(
            id,
            vec![(
                "exprs",
                Value::List(vec![column(&column_of(Representative::Int64))]),
            )],
        )
        .with_start(Start::Reader(reader))
        .expect("a reader and a step of different identifiers"),
    }
}

/// The documents of every call of a group by: each as it is put into a step that groups, with what
/// it needs, and with each parameter the engine offers given, on its own.
fn group_call_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for entry in dageist_catalog::entries() {
        if entry.applies() != Applies::Grouped {
            continue;
        }
        let id = entry.id().as_str();
        let base = added("LazyFrame.group_by");
        let step = step_location(&base);
        // A `having` goes before the call that finishes the grouping, and any other call takes its
        // place.
        let (document, at) = if matches!(entry.kind(), EntryKind::GroupedStep) {
            let made = base
                .insert_group_call(&step, 0, id)
                .unwrap_or_else(|error| panic!("{id} is not added: {error}"));
            (made, 0)
        } else {
            let made = base
                .swap_group_call(&step.clone().then(Segment::Method(0)), id)
                .unwrap_or_else(|error| panic!("{id} is not swapped in: {error}"));
            (made, 0)
        };
        let location = step.clone().then(Segment::Method(at));
        cases.push(Case {
            name: format!("{id} as it is put into a group by"),
            document: filled(&document),
        });
        let needed = filled(&with_required(&document, &location, Outer::Aggregate));
        cases.push(Case {
            name: format!("{id} with what it needs"),
            document: needed.clone(),
        });
        for parameter in entry.parameters().iter().filter(|held| held.offered()) {
            if call_at(&needed, &location)
                .argument(parameter.name())
                .is_some()
            {
                continue;
            }
            let outer = if id == "LazyGroupBy.having" {
                Outer::Having
            } else {
                Outer::Aggregate
            };
            let value = sample_for(parameter, outer);
            cases.push(Case {
                name: format!("{id} given {}", parameter.name()),
                document: filled(&give(&needed, &location, parameter.name(), value)),
            });
        }
    }
    cases
}
