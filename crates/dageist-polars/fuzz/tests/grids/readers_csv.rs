//! The grid of this file holds `polars.scan_csv` to Polars. dageist judges the path and each
//! argument of the reader, opens the file and reads the opened file. The harness asks Polars by a
//! scan of its own of the path, as Python's `pl.scan_csv` with `glob=False` scans it. The two
//! agree where both refuse before the rows, or both give the same schema and the same rows.
//!
//! The grid is named `reader-scan-csv`. What it crosses, each in the in-memory and the streaming
//! engine and in the one Polars picks:
//!
//! - the file: each of [`CsvContents`], among them files of rows, of a header alone and of no byte,
//!   files with a byte order mark, blank lines, short and long lines, each line end, quotes,
//!   comment lines, bytes that are not UTF-8, compressed bytes, other formats, a column named as
//!   the row index, dates and times, floats with a decimal comma or a dot and `NA` fields;
//! - the call of the reader. Its path has each form of the grid of `polars.scan_parquet`. The
//!   absolute path is crossed with each parameter at its edges, and with the pairs of parameters
//!   that Polars reads together: the two counts of lines, a count of lines beside `comment_prefix`,
//!   `has_header` or `raise_if_empty`, `raise_if_empty` beside `has_header`, `schema` or an empty
//!   `comment_prefix`, `n_rows` beside a row index and `comment_prefix`, the bytes beside each
//!   other, `ignore_errors` beside `encoding`, `truncate_ragged_lines`, `schema` or an empty
//!   `quote_char`, `schema` beside `has_header`, `extra_columns`, `missing_columns`,
//!   `schema_overrides`, `new_columns`, `infer_schema`, `infer_schema_length`, `try_parse_dates`
//!   and `truncate_ragged_lines`, `schema_overrides` beside `new_columns` and `infer_schema`,
//!   `new_columns` beside `has_header`, `extra_columns`, `missing_columns`, `truncate_ragged_lines`
//!   and `schema` without a header, `row_index_name` beside a name of `schema`, `schema_overrides`
//!   or `new_columns`, `empty_string_is_null` beside `null_values` or a `quote_char` of `None`,
//!   `decimal_comma` beside `separator` and `schema`, `infer_schema_length` beside `infer_schema`
//!   and `has_header`, and `extra_columns` beside `truncate_ragged_lines`;
//! - no step, or a step after the reader: `head`, `tail`, a `select` of `len()`, which counts the
//!   lines and parses no field, a `select` of a column and a `filter`;
//! - what is asked: the schema or the rows.
//!
//! The harness writes what Python's wrapper and binding make of each argument apart from the
//! builder of the adapter, into the options that Polars' reader of CSV holds. Polars is not asked
//! of a cell whose `infer_schema_length` it would read and reserve memory for past the bound of
//! [`infer_length`], and dageist's refusal of its path and arguments is asked alone. The dtypes of
//! `schema` and `schema_overrides` are crossed by the grid of `reader_dtypes.rs`.
//!
//! What the axes leave out, and why, each on its axis and named in the tally: the forms of a path
//! that the grid of `polars.scan_parquet` leaves out, and the parameters that `scan_csv` holds at
//! their defaults, each refused for any argument.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use dageist_engine_contract::{Call, DocumentDtype, NamedArgument, TimeZonePolicy, Value};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::dtype_samples::polars_dtype;
use dageist_polars_fuzz::files::{CsvContents, Folder, OUTSIDE};
use dageist_polars_fuzz::{infer_length, panics, parity};
use polars::prelude::{
    CastColumnsPolicy, CommentPrefix, CsvEncoding, CsvParseOptions, CsvReadOptions, DslBuilder,
    Engine, ExtraColumnsPolicy, HiveOptions, IdxSize, LazyFrame, MissingColumnsPolicy, NullValues,
    PlRefPath, RowIndex, ScanSources, Schema, Slice, UnifiedScanArgs,
};

use super::readers::{
    After, Asked, Form, Kind, REFUSED_PATHS, Read, Written, afters, asks, compared, dageist_says,
    known_of_a_path, leaving_paths_out, polars_says, write_cell,
};

/// The columns of a `schema` or a `schema_overrides`, in order, each with the word of its dtype.
pub(super) type Columns = &'static [(&'static str, &'static str)];

/// The argument that a cell gives a parameter beside `source`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Arg {
    /// A Boolean, or Python's `None`.
    Boolean(Option<bool>),
    String(&'static str),
    Integer(i64),
    /// A word of a choice.
    Choice(&'static str),
    /// Python's `None`, of a parameter that takes it as a value of its own.
    Nothing,
    Strings(&'static [&'static str]),
    Columns(Columns),
    /// The one column `n` of a `schema` or a `schema_overrides`, with the word of its dtype.
    ColumnN(&'static str),
}

/// The `schema` or `schema_overrides` of `columns`, as a document writes it.
fn column_pairs_of(columns: &[(&str, &str)]) -> Value {
    Value::Pairs(
        columns
            .iter()
            .map(|(name, word)| {
                let dtype = DocumentDtype::parse(word, TimeZonePolicy::Validate)
                    .expect("a dtype of a document");
                (
                    Value::Columns(vec![(*name).to_owned()]),
                    Value::Dtype(dtype),
                )
            })
            .collect(),
    )
}

/// The label of the `schema` or `schema_overrides` of `columns`, given to `parameter`.
fn columns_part(parameter: &str, columns: &[(&str, &str)]) -> String {
    let columns: Vec<String> = columns
        .iter()
        .map(|(name, dtype)| {
            let name = if name.is_empty() { "\"\"" } else { name };
            format!("{name}: {dtype}")
        })
        .collect();
    format!("{parameter}={{{}}}", columns.join("; "))
}

impl Arg {
    pub(super) fn value(self) -> Value {
        let string = |string: &str| Value::String(string.to_owned());
        match self {
            Self::Boolean(flag) => Value::Boolean(flag),
            Self::String(value) => string(value),
            Self::Integer(integer) => Value::Integer(integer),
            Self::Choice(word) => Value::Choice(word.to_owned()),
            Self::Nothing => Value::None,
            Self::Strings(values) => {
                Value::List(values.iter().map(|value| string(value)).collect())
            }
            Self::Columns(columns) => column_pairs_of(columns),
            Self::ColumnN(word) => column_pairs_of(&[("n", word)]),
        }
    }

    /// The part of the label of a cell that names the argument of `parameter`.
    pub(super) fn part(self, parameter: &str) -> String {
        match self {
            Self::Boolean(Some(true)) => format!("{parameter}=True"),
            Self::Boolean(Some(false)) => format!("{parameter}=False"),
            Self::Boolean(None) | Self::Nothing => format!("{parameter}=None"),
            Self::String(string) => format!("{parameter}={string:?}"),
            Self::Integer(integer) => format!("{parameter}={integer}"),
            Self::Choice(word) => format!("{parameter}={word}"),
            Self::Strings(values) => {
                let values: Vec<String> = values.iter().map(|value| format!("{value:?}")).collect();
                format!("{parameter}=[{}]", values.join("; "))
            }
            Self::Columns(columns) => columns_part(parameter, columns),
            Self::ColumnN(word) => columns_part(parameter, &[("n", word)]),
        }
    }
}

/// What a cell gives its reader beside `source`.
pub(super) type Given = Vec<(&'static str, Arg)>;

/// The largest offset at which the three rows of a file have a row index each: their offset and
/// their count of rows fit a `UInt32`.
const LAST_OFFSET: i64 = 4_294_967_292;

// The `schema` and `schema_overrides` of the file of rows, whose columns are `n` and `s`.
const EXACT: Columns = &[("n", "Int64"), ("s", "String")];
const REORDERED: Columns = &[("s", "String"), ("n", "Int64")];
const N_STRING: Columns = &[("n", "String"), ("s", "String")];
const N_FLOAT: Columns = &[("n", "Float64"), ("s", "String")];
const ABSENT_COLUMN: Columns = &[("n", "Int64"), ("s", "String"), ("y", "Int64")];
const FEWER_COLUMNS: Columns = &[("n", "Int64")];
const NO_COLUMNS: Columns = &[];
const KEY_TWICE: Columns = &[("n", "Int64"), ("s", "String"), ("n", "Int64")];
const EMPTY_KEY: Columns = &[("", "Int64")];
const RENAMED: Columns = &[("x", "Int64"), ("y", "String")];
const DECIMALS: Columns = &[("n", "Float64"), ("s", "String")];
const OVERRIDE_N: Columns = &[("n", "String")];
const OVERRIDE_N_FLOAT: Columns = &[("n", "Float64")];
const OVERRIDE_ABSENT: Columns = &[("zz", "String")];
const OVERRIDE_TWICE: Columns = &[("n", "String"), ("n", "Float64")];
const OVERRIDE_X: Columns = &[("x", "String")];
/// A dtype of which the CSV reader reads no value.
const UNREAD: [Columns; 3] = [
    &[("n", "Null")],
    &[("n", "Duration(time_unit='us')")],
    &[("n", "List(Int64)")],
];

/// Each set of arguments that the absolute path is crossed with.
fn arguments() -> Vec<Given> {
    let mut given: Vec<Given> = Vec::new();
    let mut each = |parameter: &'static str, values: &[Arg]| {
        given.extend(values.iter().map(|value| vec![(parameter, *value)]));
    };
    let booleans = [
        Arg::Boolean(Some(true)),
        Arg::Boolean(Some(false)),
        Arg::Boolean(None),
    ];
    for parameter in [
        "has_header",
        "truncate_ragged_lines",
        "raise_if_empty",
        "ignore_errors",
    ] {
        each(parameter, &booleans);
    }
    // No byte, two bytes, one character of two bytes, the default of each of the three bytes
    // and the separator of a file.
    each(
        "separator",
        &[
            "", ",", ";", "\t", "|", " ", "\"", "'", "\n", "\r", "ab", "é",
        ]
        .map(Arg::String),
    );
    each(
        "quote_char",
        &["", "\"", "'", ",", "\n", "\r", ";", "ab", "é"].map(Arg::String),
    );
    each(
        "eol_char",
        &["", "\n", "\r", ";", ",", "\"", "ab", "\r\n", "é"].map(Arg::String),
    );
    // Empty, one ASCII byte, several, one character of two bytes, a prefix of the names and one
    // that holds a line end.
    each(
        "comment_prefix",
        &["", "#", "//", "é", "n", "\n", "#c\n"].map(Arg::String),
    );
    // Each count at each side of 0, past the rows of the files, past `UInt32` and at the largest
    // integer that a document holds.
    let counts = [-1, 0, 1, 2, i64::from(u32::MAX), 1 << 32, i64::MAX].map(Arg::Integer);
    for parameter in [
        "skip_rows",
        "skip_lines",
        "skip_rows_after_header",
        "n_rows",
    ] {
        each(parameter, &counts);
    }
    each(
        "encoding",
        &["utf8", "utf8-lossy", "latin1"].map(Arg::Choice),
    );
    // The name of a row index: a new one, the column of one file, a column of most, and empty.
    each("row_index_name", &["i", "index", "n", ""].map(Arg::String));
    // The offset without a name, which Polars ignores.
    each("row_index_offset", &[-1, 1 << 32].map(Arg::Integer));
    let index = ("row_index_name", Arg::String("i"));
    let offset = |offset| ("row_index_offset", Arg::Integer(offset));
    // The offset beside a name at each side of 0, of the largest offset that three rows take and
    // of the range of `UInt32`.
    given.extend(
        [
            -1,
            0,
            1,
            LAST_OFFSET,
            LAST_OFFSET + 1,
            i64::from(u32::MAX),
            1 << 32,
            i64::MAX,
        ]
        .map(|at| vec![index, offset(at)]),
    );
    column_arguments(&mut given);
    given.extend(pairs());
    given.extend(column_pairs());
    given
}

/// Each parameter that names, fills and types the columns at its edges.
fn column_arguments(given: &mut Vec<Given>) {
    let mut each = |parameter: &'static str, values: &[Arg]| {
        given.extend(values.iter().map(|value| vec![(parameter, *value)]));
    };
    let booleans = [
        Arg::Boolean(Some(true)),
        Arg::Boolean(Some(false)),
        Arg::Boolean(None),
    ];
    for parameter in [
        "infer_schema",
        "empty_string_is_null",
        "try_parse_dates",
        "decimal_comma",
    ] {
        each(parameter, &booleans);
    }
    // Every row, each side of 0, of the 100 rows that the default reads and of the bound of the
    // rule, and the largest integer that a document holds.
    each("infer_schema_length", &[Arg::Nothing]);
    each(
        "infer_schema_length",
        &[-1, 0, 1, 2, 100, 101, 1_000_000, 1_000_001, i64::MAX].map(Arg::Integer),
    );
    each("quote_char", &[Arg::Nothing]);
    // No string, the empty string, the strings of the files, one that the quotes of a field would
    // hold and two.
    each(
        "null_values",
        &[
            &[][..],
            &[""],
            &["NA"],
            &["\"NA\""],
            &["a"],
            &["1"],
            &["NA", "a"],
        ]
        .map(Arg::Strings),
    );
    // No name, one, two in each order, one twice, three, empty names and names of the files.
    each(
        "new_columns",
        &[
            &[][..],
            &["x"],
            &["x", "y"],
            &["y", "x"],
            &["x", "x"],
            &["x", "y", "z"],
            &["x", "y", "x"],
            &["", ""],
            &["a", "a"],
        ]
        .map(Arg::Strings),
    );
    each("extra_columns", &["ignore", "raise"].map(Arg::Choice));
    each("missing_columns", &["insert", "raise"].map(Arg::Choice));
    each(
        "schema",
        &[
            EXACT,
            REORDERED,
            N_STRING,
            N_FLOAT,
            ABSENT_COLUMN,
            FEWER_COLUMNS,
            NO_COLUMNS,
            KEY_TWICE,
            EMPTY_KEY,
        ]
        .map(Arg::Columns),
    );
    each("schema", &UNREAD.map(Arg::Columns));
    each(
        "schema_overrides",
        &[
            OVERRIDE_N,
            OVERRIDE_N_FLOAT,
            OVERRIDE_ABSENT,
            NO_COLUMNS,
            OVERRIDE_TWICE,
        ]
        .map(Arg::Columns),
    );
    each("schema_overrides", &UNREAD.map(Arg::Columns));
}

/// The sets of arguments that name, fill and type the columns, which Polars reads together.
fn column_pairs() -> Vec<Given> {
    let flag = |parameter, value| (parameter, Arg::Boolean(Some(value)));
    let unset = |parameter| (parameter, Arg::Boolean(None));
    let choice = |parameter, word| (parameter, Arg::Choice(word));
    let length = |length| ("infer_schema_length", Arg::Integer(length));
    let schema = |columns| ("schema", Arg::Columns(columns));
    let overrides = |columns| ("schema_overrides", Arg::Columns(columns));
    let names = |names| ("new_columns", Arg::Strings(names));
    let nulls = |nulls| ("null_values", Arg::Strings(nulls));
    let index = |name| ("row_index_name", Arg::String(name));
    let ignore = choice("extra_columns", "ignore");
    let insert = choice("missing_columns", "insert");
    let no_header = flag("has_header", false);
    let mut given: Vec<Given> = Vec::new();
    for columns in [EXACT, REORDERED, FEWER_COLUMNS] {
        given.push(vec![schema(columns), no_header]);
    }
    for columns in [EXACT, FEWER_COLUMNS, ABSENT_COLUMN, NO_COLUMNS] {
        given.push(vec![schema(columns), ignore]);
    }
    given.push(vec![schema(ABSENT_COLUMN), insert]);
    given.push(vec![schema(EXACT), insert]);
    given.push(vec![schema(NO_COLUMNS), ignore, insert]);
    given.push(vec![schema(ABSENT_COLUMN), ignore, insert]);
    // Without a header the columns of `schema` are taken by their position, and a `schema` with no
    // name of the file gives columns of nulls alone.
    given.push(vec![schema(FEWER_COLUMNS), no_header, ignore]);
    given.push(vec![schema(ABSENT_COLUMN), no_header, insert]);
    given.push(vec![schema(RENAMED), ignore, insert]);
    given.extend([
        vec![schema(EXACT), overrides(OVERRIDE_N)],
        vec![schema(EXACT), overrides(NO_COLUMNS)],
        vec![schema(RENAMED), names(&["x", "y"])],
        vec![schema(EXACT), names(&["x", "y"])],
        vec![schema(EXACT), names(&["x", "y"]), no_header],
        vec![schema(EXACT), flag("infer_schema", false)],
        vec![schema(EXACT), length(-1)],
        vec![schema(EXACT), length(1_000_001)],
        vec![schema(EXACT), length(i64::MAX)],
        vec![schema(EXACT), flag("try_parse_dates", true)],
        vec![schema(EXACT), flag("truncate_ragged_lines", true)],
        vec![schema(EXACT), flag("ignore_errors", true)],
        vec![schema(EXACT), flag("raise_if_empty", true)],
        vec![schema(EXACT), flag("raise_if_empty", false)],
        vec![overrides(OVERRIDE_X), names(&["x", "y"])],
        vec![overrides(OVERRIDE_N), names(&["x", "y"])],
        vec![overrides(OVERRIDE_N), flag("infer_schema", false)],
        vec![names(&["x"]), ignore],
        vec![names(&["x", "x"]), ignore],
        vec![names(&["x", "y", "z"]), ignore],
        vec![names(&["x", "y", "z"]), insert],
        vec![names(&["x", "x"]), flag("truncate_ragged_lines", true)],
        vec![names(&["x", "y"]), no_header],
        vec![names(&["x", "x"]), no_header],
        // Without a header Polars takes the names of `schema`: names of `new_columns` that order
        // them another way, fewer names and no name.
        vec![schema(EXACT), names(&["s", "n"]), no_header],
        vec![schema(EXACT), names(&["x"]), no_header],
        vec![schema(EXACT), names(&[]), no_header],
        vec![nulls(&[""]), flag("empty_string_is_null", false)],
        vec![nulls(&["NA"]), flag("empty_string_is_null", false)],
        vec![
            flag("empty_string_is_null", false),
            ("quote_char", Arg::Nothing),
        ],
    ]);
    // A row index named as a column of `schema`, one that the file lacks and one that the columns
    // of the file have: alone, and with each policy that lets the index take the place of one.
    for (name, columns) in [
        ("i", EXACT),
        ("n", EXACT),
        ("s", EXACT),
        ("y", ABSENT_COLUMN),
    ] {
        given.push(vec![index(name), schema(columns)]);
        given.push(vec![index(name), schema(columns), ignore]);
    }
    given.push(vec![index("y"), schema(ABSENT_COLUMN), ignore, insert]);
    given.extend([
        // A column of the file that `schema_overrides` names, and a name that the file lacks.
        vec![index("n"), overrides(OVERRIDE_N)],
        vec![index("zz"), overrides(OVERRIDE_ABSENT)],
        // A name of `new_columns`, and one that `new_columns` renames away.
        vec![index("x"), names(&["x", "y"])],
        vec![index("n"), names(&["x", "y"])],
    ]);
    let comma = flag("decimal_comma", true);
    let semicolon = ("separator", Arg::String(";"));
    given.extend([
        vec![comma, semicolon],
        vec![comma, ("separator", Arg::String(","))],
        vec![comma, semicolon, schema(DECIMALS)],
        vec![flag("infer_schema", false), length(-1)],
        vec![flag("infer_schema", false), length(1_000_001)],
        vec![flag("infer_schema", false), length(i64::MAX)],
        vec![unset("infer_schema"), length(-1)],
        vec![flag("infer_schema", true), length(1_000_001)],
        vec![("infer_schema_length", Arg::Nothing), no_header],
        vec![ignore, flag("truncate_ragged_lines", false)],
        vec![ignore, flag("truncate_ragged_lines", true)],
        vec![ignore, unset("truncate_ragged_lines")],
        vec![
            choice("extra_columns", "raise"),
            flag("truncate_ragged_lines", false),
        ],
        vec![
            ("quote_char", Arg::Nothing),
            ("separator", Arg::String("\"")),
        ],
        vec![
            ("quote_char", Arg::Nothing),
            ("eol_char", Arg::String("\"")),
        ],
    ]);
    given
}

/// The sets of two or three arguments that Polars reads together.
fn pairs() -> Vec<Given> {
    let one = |parameter, at| (parameter, Arg::Integer(at));
    let flag = |parameter, value| (parameter, Arg::Boolean(Some(value)));
    let text = |parameter, value| (parameter, Arg::String(value));
    let index = text("row_index_name", "i");
    let comment = text("comment_prefix", "#");
    let lossy = ("encoding", Arg::Choice("utf8-lossy"));
    vec![
        // The two counts of lines, of which Polars takes one that is above 0.
        vec![one("skip_rows", 1), one("skip_lines", 1)],
        vec![one("skip_rows", 0), one("skip_lines", 1)],
        vec![one("skip_rows", 1), one("skip_lines", 0)],
        vec![one("skip_rows", 1), comment],
        vec![one("skip_lines", 1), comment],
        vec![one("skip_rows_after_header", 1), comment],
        vec![one("skip_rows", 1), flag("has_header", false)],
        vec![one("skip_rows", 9), flag("raise_if_empty", false)],
        vec![flag("has_header", false), flag("raise_if_empty", false)],
        vec![flag("has_header", false), flag("raise_if_empty", true)],
        vec![text("comment_prefix", ""), flag("raise_if_empty", false)],
        // A row index beside `n_rows`: no row at the largest offset, and then, at one offset near
        // the edge, two rows whose index fits and three rows that overflow it.
        vec![
            index,
            one("row_index_offset", i64::from(u32::MAX)),
            one("n_rows", 0),
        ],
        vec![
            index,
            one("row_index_offset", LAST_OFFSET + 1),
            one("n_rows", 2),
        ],
        vec![
            index,
            one("row_index_offset", LAST_OFFSET + 1),
            one("n_rows", 3),
        ],
        vec![one("n_rows", 1), comment, index],
        // The bytes beside each other.
        vec![text("quote_char", ";"), text("separator", ";")],
        vec![text("quote_char", "'"), text("separator", "\"")],
        vec![text("quote_char", ""), text("separator", "\"")],
        vec![text("quote_char", ","), text("separator", ";")],
        vec![text("eol_char", ";"), text("separator", ";")],
        vec![text("eol_char", ";"), text("separator", "\t")],
        vec![text("quote_char", "'"), text("eol_char", "\"")],
        vec![text("quote_char", ""), text("eol_char", "\"")],
        vec![text("quote_char", ";"), text("eol_char", ";")],
        vec![flag("ignore_errors", true), lossy],
        vec![
            flag("ignore_errors", true),
            flag("truncate_ragged_lines", true),
        ],
        vec![flag("ignore_errors", true), text("quote_char", "")],
    ]
}

/// The call of a cell: the form of the path, and what it gives beside it.
#[derive(Debug, Clone)]
struct Asking {
    form: Form,
    given: Given,
}

impl Asking {
    /// The form of the path and each argument, joined by `", "`.
    fn label(&self) -> String {
        let mut parts = vec![self.form.label().to_owned()];
        parts.extend(
            self.given
                .iter()
                .map(|(parameter, value)| value.part(parameter)),
        );
        parts.join(", ")
    }

    /// The call of the reader of `source` with these arguments, as a document writes it.
    fn call(&self, source: &str) -> Call {
        let source = NamedArgument::new("source", Value::Path(source.to_owned()));
        let given = self
            .given
            .iter()
            .map(|(parameter, value)| NamedArgument::new(*parameter, value.value()));
        Call::from_parts(
            "polars.scan_csv",
            std::iter::once(source).chain(given).collect(),
        )
    }
}

/// Every call: each form of a path alone, and the absolute path with each set of arguments.
fn askings() -> Vec<Asking> {
    let forms = Form::ALL.map(|form| Asking {
        form,
        given: Vec::new(),
    });
    forms
        .into_iter()
        .chain(arguments().into_iter().map(|given| Asking {
            form: Form::Absolute,
            given,
        }))
        .collect()
}

/// The scan of `path` as Python's `pl.scan_csv(path, glob=False, ...)` builds it with `given`,
/// which the harness writes apart from the builder of the adapter: the checks of the wrapper, the
/// conversions of the binding and what the wrapper computes where an argument is `None`.
pub(super) fn python_scan(path: &str, given: &Given) -> Result<LazyFrame, String> {
    let argument = |parameter: &str| {
        given
            .iter()
            .find(|(name, _)| *name == parameter)
            .map(|(_, value)| *value)
    };
    let string = |parameter: &str| match argument(parameter) {
        Some(Arg::String(string)) => Some(string),
        _ => None,
    };
    // The wrapper takes one byte of `separator`, and one or none of `quote_char`.
    let separator = string("separator").unwrap_or(",");
    let quote_char = match argument("quote_char") {
        Some(Arg::Nothing) => "",
        _ => string("quote_char").unwrap_or("\""),
    };
    if separator.len() != 1 || quote_char.len() > 1 {
        return Err("a byte of the wrapper is not one byte".to_owned());
    }
    // A `bool` of the binding takes no `None`.
    let boolean = |parameter: &str, default: bool| match argument(parameter) {
        Some(Arg::Boolean(Some(value))) => Ok(value),
        Some(Arg::Boolean(None)) => Err(format!("{parameter} is None, and no bool")),
        _ => Ok(default),
    };
    let or_computed = |parameter: &str, computed: bool| match argument(parameter) {
        Some(Arg::Boolean(Some(value))) => value,
        _ => computed,
    };
    // The wrapper reads an `extra_columns` of `None` as `raise`, and computes what truncates.
    let extra = match argument("extra_columns") {
        Some(Arg::Choice("ignore")) => ExtraColumnsPolicy::Ignore,
        _ => ExtraColumnsPolicy::Raise,
    };
    let ignored = extra == ExtraColumnsPolicy::Ignore;
    if ignored && argument("truncate_ragged_lines") == Some(Arg::Boolean(Some(false))) {
        return Err(
            "cannot set truncate_ragged_lines=False with extra_columns='ignore'".to_owned(),
        );
    }
    let count = |parameter: &str| match argument(parameter) {
        Some(Arg::Integer(count)) => usize::try_from(count)
            .map(Some)
            .map_err(|_| format!("{parameter} is out of range for its unsigned type")),
        _ => Ok(None),
    };
    // The wrapper sets the length to 0 where `infer_schema` is `False` or `None`.
    let inferred = !matches!(
        argument("infer_schema"),
        Some(Arg::Boolean(Some(false) | None))
    );
    let infer_schema_length = if !inferred {
        Some(0)
    } else {
        match argument("infer_schema_length") {
            Some(Arg::Nothing) => None,
            _ => Some(count("infer_schema_length")?.unwrap_or(100)),
        }
    };
    let encoding = match argument("encoding") {
        None | Some(Arg::Choice("utf8")) => CsvEncoding::Utf8,
        Some(Arg::Choice("utf8-lossy")) => CsvEncoding::LossyUtf8,
        Some(_) => return Err("csv `encoding` must be one of the two words".to_owned()),
    };
    // The wrapper passes the offset only beside a name, and the binding converts it.
    let row_index = string("row_index_name")
        .map(|name| {
            let offset = match argument("row_index_offset") {
                Some(Arg::Integer(offset)) => offset,
                _ => 0,
            };
            IdxSize::try_from(offset).map(|offset| RowIndex {
                name: name.into(),
                offset,
            })
        })
        .transpose()
        .map_err(|_| "row_index_offset is out of range for its unsigned type".to_owned())?;
    let has_header = boolean("has_header", true)?;
    let n_rows = count("n_rows")?;
    // A Python `dict` keeps the place of a key's first entry and the value of its last.
    let columns = |parameter: &str| {
        let columns: Vec<(&str, &str)> = match argument(parameter) {
            Some(Arg::Columns(columns)) => columns.to_vec(),
            Some(Arg::ColumnN(word)) => vec![("n", word)],
            _ => return None,
        };
        let mut schema = Schema::default();
        for (name, word) in columns {
            schema.insert(name.into(), polars_dtype(word));
        }
        Some(Arc::new(schema))
    };
    let schema = columns("schema");
    // Python takes one string as a `str`, and more as a list of strings.
    let null_values = match argument("null_values") {
        Some(Arg::Strings([one])) => Some(NullValues::AllColumnsSingle((*one).into())),
        Some(Arg::Strings(values)) => Some(NullValues::AllColumns(
            values.iter().map(|value| (*value).into()).collect(),
        )),
        _ => None,
    };
    let new_columns = match argument("new_columns") {
        Some(Arg::Strings(names)) => Some(names.iter().map(|name| (*name).into()).collect()),
        _ => None,
    };
    let missing = match argument("missing_columns") {
        Some(Arg::Choice("insert")) => MissingColumnsPolicy::Insert,
        _ => MissingColumnsPolicy::Raise,
    };
    // The binding takes the first byte of `eol_char`, and refuses an empty one.
    let eol_char = string("eol_char")
        .unwrap_or("\n")
        .bytes()
        .next()
        .ok_or_else(|| "`eol_char` cannot be empty".to_owned())?;
    // `LazyCsvReader::with_comment_prefix`: one ASCII byte, or the string.
    let comment_prefix =
        string("comment_prefix").map(|prefix| match (prefix.len(), prefix.bytes().next()) {
            (1, Some(byte)) if byte.is_ascii() => CommentPrefix::Single(byte),
            _ => CommentPrefix::Multi(prefix.into()),
        });
    let parse = CsvParseOptions {
        separator: separator.as_bytes()[0],
        quote_char: quote_char.bytes().next(),
        eol_char,
        encoding,
        null_values,
        missing_is_null: boolean("empty_string_is_null", true)?,
        truncate_ragged_lines: or_computed("truncate_ragged_lines", ignored),
        comment_prefix,
        try_parse_dates: boolean("try_parse_dates", false)?,
        decimal_comma: boolean("decimal_comma", false)?,
    };
    let options = CsvReadOptions {
        rechunk: false,
        low_memory: false,
        n_rows,
        row_index: row_index.clone(),
        parse_options: Arc::new(parse),
        has_header,
        skip_rows: count("skip_rows")?.unwrap_or(0),
        skip_lines: count("skip_lines")?.unwrap_or(0),
        skip_rows_after_header: count("skip_rows_after_header")?.unwrap_or(0),
        infer_schema_length,
        raise_if_empty: or_computed("raise_if_empty", schema.is_none() || has_header),
        ignore_errors: boolean("ignore_errors", false)?,
        column_names_overwrite: new_columns,
        schema_overwrite: columns("schema_overrides"),
        schema,
        ..CsvReadOptions::default()
    };
    let scan = UnifiedScanArgs {
        hive_options: HiveOptions::new_disabled(),
        cache: true,
        glob: false,
        expand_paths: true,
        row_index,
        pre_slice: n_rows.map(|len| Slice::Positive { offset: 0, len }),
        cast_columns_policy: CastColumnsPolicy::ERROR_ON_MISMATCH,
        missing_columns_policy: missing,
        extra_columns_policy: extra,
        ..UnifiedScanArgs::default()
    };
    let sources = ScanSources::Paths(vec![PlRefPath::new(path)].into());
    DslBuilder::scan_csv(sources, options, scan)
        .map(|plan| plan.build().into())
        .map_err(|error| error.to_string())
}

#[derive(Default)]
struct Point {
    contents: Option<CsvContents>,
    asking: Option<Asking>,
    after: Option<After>,
    asked: Option<Asked>,
    engine: Option<Engine>,
}

fn files() -> Choices<CsvContents> {
    Choices::of(
        "file",
        CsvContents::ALL.map(|contents| (contents.label(), contents)),
    )
}

fn calls() -> Choices<Asking> {
    leaving_paths_out(Choices::of(
        "call",
        askings().into_iter().map(|asking| (asking.label(), asking)),
    ))
    .leave_out(
        "the list form of `schema_overrides` and the dict form of `null_values`",
        "dageist does not offer them yet, and the catalogue's and the text form's tests hold that \
         each is refused",
    )
    .leave_out(
        "each parameter that the entry holds",
        "each stays at its default, and the catalogue's tests hold that each argument of one is \
         refused",
    )
}

/// The files whose columns Polars refuses with each argument at its default.
const REFUSED_AT_THE_SCHEMA: [CsvContents; 6] = [
    CsvContents::Empty,
    CsvContents::ByteOrderMarkAlone,
    CsvContents::BlankLinesAlone,
    CsvContents::ClashingName,
    CsvContents::CutGzip,
    CsvContents::BeginsAsZlib,
];

/// The files whose columns Polars gives, and whose rows it refuses, with each argument at its
/// default.
const REFUSED_AT_THE_ROWS: [CsvContents; 13] = [
    CsvContents::LongLine,
    CsvContents::TrailingSeparator,
    CsvContents::QuotedLineBeforeTheHeader,
    CsvContents::OpenQuote,
    CsvContents::QuoteInsideAField,
    CsvContents::SingleQuotes,
    CsvContents::Semicolons,
    CsvContents::CommentLines,
    CsvContents::NotUtf8,
    CsvContents::LateValue,
    CsvContents::Parquet,
    CsvContents::Ipc,
    CsvContents::DecimalCommas,
];

/// The lines of the forms of a path that dageist refuses: where Polars answers, and where it
/// refuses only the rows.
fn known_of_the_paths() -> Vec<Known<Kind>> {
    let answered: Vec<&str> = CsvContents::ALL
        .iter()
        .filter(|contents| !REFUSED_AT_THE_SCHEMA.contains(contents))
        .map(|contents| contents.label())
        .collect();
    let mut lines = known_of_a_path(&answered);
    let rows_refused = REFUSED_AT_THE_ROWS.map(CsvContents::label);
    lines.extend(REFUSED_PATHS.iter().map(|&(forms, rule, _)| {
        Known::new(
            Kind::Differ,
            Pattern::new()
                .has_one_of("call", forms.iter().copied())
                .one_of("file", rows_refused),
            "dageist refuses the path before the rows, and Polars, asked for the file that the \
             path leads to, refuses only its rows",
        )
        .saying(rule)
    }));
    lines
}

/// The calls whose `quote_char` is the byte of the `separator` or of the `eol_char`.
const QUOTES_THAT_COLLIDE: [&str; 6] = [
    "absolute, quote_char=\",\"",
    "absolute, quote_char=\"\\n\"",
    "absolute, separator=\"\\\"\"",
    "absolute, eol_char=\"\\\"\"",
    "absolute, quote_char=\";\", separator=\";\"",
    "absolute, quote_char=\";\", eol_char=\";\"",
];

/// The calls whose `eol_char` is more than one byte.
const LONG_LINE_ENDS: [&str; 3] = [
    "absolute, eol_char=\"ab\"",
    "absolute, eol_char=\"\\r\\n\"",
    "absolute, eol_char=\"é\"",
];

/// The lines of the rules on the bytes and lines of a CSV that Polars does not check.
fn known_of_the_arguments() -> Vec<Known<Kind>> {
    let calls = |labels: &[&'static str]| Pattern::new().one_of("call", labels.iter().copied());
    let line_end = "Polars splits a CSV file at single bytes";
    let quote = "`quote_char` must differ from `separator`";
    vec![
        Known::new(
            Kind::DageistRefusesOnly,
            calls(&LONG_LINE_ENDS),
            "Python gives Polars the first byte of a longer `eol_char` with no check, so the lines \
             end at another byte than the string says; a Polars bug candidate (#292)",
        )
        .saying(line_end),
        Known::new(
            Kind::Differ,
            calls(&LONG_LINE_ENDS),
            "dageist refuses a longer `eol_char` before the rows, and Polars, which takes its first \
             byte, refuses only the rows of a file that it cannot read by that byte",
        )
        .saying(line_end),
        Known::new(
            Kind::DageistRefusesOnly,
            calls(&QUOTES_THAT_COLLIDE),
            "Polars does not check a byte that is both the quote and the end of a field or a line: \
             it gives the columns, and where it gives rows they can be fewer than the file holds; a \
             Polars bug candidate (#292)",
        )
        .saying(quote),
        Known::new(
            Kind::Differ,
            calls(&QUOTES_THAT_COLLIDE),
            "dageist refuses a byte that is both the quote and the end of a field or a line before \
             the rows, and Polars refuses only the rows that it cannot read with that byte",
        )
        .saying(quote),
        Known::new(
            Kind::DageistRefusesOnly,
            calls(&["absolute, comment_prefix=\"\", raise_if_empty=False"]),
            "Polars reads each line as a comment of an empty `comment_prefix`, and gives a table of \
             no column and no row where `raise_if_empty` is `False`",
        )
        .saying("`comment_prefix` must not be empty"),
    ]
}

/// The calls whose `schema` or `schema_overrides` gives a dtype of which the CSV reader reads no
/// value: one of each parameter and of each dtype group that it reads none of.
const UNREAD_DTYPES: [&str; 6] = [
    "absolute, schema={n: Null}",
    "absolute, schema={n: Duration(time_unit='us')}",
    "absolute, schema={n: List(Int64)}",
    "absolute, schema_overrides={n: Null}",
    "absolute, schema_overrides={n: Duration(time_unit='us')}",
    "absolute, schema_overrides={n: List(Int64)}",
];

/// The calls whose `new_columns` holds a name twice.
const NAMES_TWICE: [&str; 7] = [
    "absolute, new_columns=[\"x\"; \"x\"]",
    "absolute, new_columns=[\"x\"; \"y\"; \"x\"]",
    "absolute, new_columns=[\"\"; \"\"]",
    "absolute, new_columns=[\"a\"; \"a\"]",
    "absolute, new_columns=[\"x\"; \"x\"], extra_columns=ignore",
    "absolute, new_columns=[\"x\"; \"x\"], truncate_ragged_lines=True",
    "absolute, new_columns=[\"x\"; \"x\"], has_header=False",
];

/// The calls whose `new_columns` holds a name beside `schema` without a header.
const NAMES_BESIDE_SCHEMA: [&str; 3] = [
    "absolute, schema={n: Int64; s: String}, new_columns=[\"x\"; \"y\"], has_header=False",
    "absolute, schema={n: Int64; s: String}, new_columns=[\"s\"; \"n\"], has_header=False",
    "absolute, schema={n: Int64; s: String}, new_columns=[\"x\"], has_header=False",
];

/// The call whose `schema` holds a key twice.
const SCHEMA_KEY_TWICE: [&str; 1] = ["absolute, schema={n: Int64; s: String; n: Int64}"];

/// The call whose `schema_overrides` holds a key twice.
const OVERRIDES_KEY_TWICE: [&str; 1] = ["absolute, schema_overrides={n: String; n: Float64}"];

/// The calls that give `schema_overrides` beside `schema`.
const OVERRIDES_BESIDE_SCHEMA: [&str; 2] = [
    "absolute, schema={n: Int64; s: String}, schema_overrides={n: String}",
    "absolute, schema={n: Int64; s: String}, schema_overrides={}",
];

/// The calls whose `row_index_name` is a column of `schema`.
const INDEX_OF_SCHEMA: [&str; 7] = [
    "absolute, row_index_name=\"n\", schema={n: Int64; s: String}",
    "absolute, row_index_name=\"n\", schema={n: Int64; s: String}, extra_columns=ignore",
    "absolute, row_index_name=\"s\", schema={n: Int64; s: String}",
    "absolute, row_index_name=\"s\", schema={n: Int64; s: String}, extra_columns=ignore",
    "absolute, row_index_name=\"y\", schema={n: Int64; s: String; y: Int64}",
    "absolute, row_index_name=\"y\", schema={n: Int64; s: String; y: Int64}, extra_columns=ignore",
    "absolute, row_index_name=\"y\", schema={n: Int64; s: String; y: Int64}, extra_columns=ignore, \
     missing_columns=insert",
];

/// The calls whose `infer_schema_length` the guard of the harness holds back from Polars.
const LENGTHS_HELD_BACK: [&str; 3] = [
    "absolute, infer_schema_length=1000001",
    "absolute, infer_schema_length=9223372036854775807",
    "absolute, infer_schema=True, infer_schema_length=1000001",
];

/// The lines of the rules on the columns and dtypes of a CSV that Polars does not check.
fn known_of_the_columns() -> Vec<Known<Kind>> {
    let calls = |labels: &[&'static str]| Pattern::new().one_of("call", labels.iter().copied());
    let dtype = "The dtype of a column must be one that Polars reads from the file";
    let new_columns = "`new_columns` must name each column once";
    let beside_schema = "`new_columns` must hold no name beside `schema`";
    let keys = "must name each column once, as a Python `dict` holds a key once";
    let overrides = "`schema_overrides` must not stand beside `schema`";
    let index = "`row_index_name` must not be a column of `schema`";
    let line = |kind, labels: &[&'static str], reason, rule| {
        Known::new(kind, calls(labels), reason).saying(rule)
    };
    let mut lines = Vec::new();
    // Each parameter and each dtype group has lines of its own, so that a rule that leaves one out
    // leaves its lines with no cell.
    for unread in &UNREAD_DTYPES {
        let unread = std::slice::from_ref(unread);
        lines.extend([
            line(
                Kind::DageistRefusesOnly,
                unread,
                "Polars' CSV reader reads no value of `Null`, `Duration` or `List`, and dageist \
                 refuses the dtype before it reads; Polars gives the schema, and what needs no \
                 value of the column, such as the rows of a file with no row or the `len()` of \
                 the rows",
                dtype,
            ),
            line(
                Kind::Differ,
                unread,
                "dageist refuses a dtype of which the CSV reader reads no value before the rows, \
                 and Polars refuses only the rows of a file that it cannot read",
                dtype,
            ),
        ]);
    }
    // Each parameter has lines of its own, so that a rule that leaves one out leaves its lines
    // with no cell.
    for twice in [&SCHEMA_KEY_TWICE, &OVERRIDES_KEY_TWICE] {
        lines.extend([
            line(
                Kind::DageistRefusesOnly,
                twice,
                "a Python `dict` holds a key once, so Python cannot pass a column twice; Polars, \
                 asked of the `dict` that keeps the last dtype, answers",
                keys,
            ),
            line(
                Kind::Differ,
                twice,
                "dageist refuses a column that a `dict` names twice before the rows, and Polars, \
                 asked of the `dict` that keeps the last dtype, refuses only the rows of a file \
                 that it cannot read by it",
                keys,
            ),
        ]);
    }
    lines.extend([
        line(
            Kind::DageistRefusesOnly,
            &NAMES_TWICE,
            "Polars keeps one column for a name that `new_columns` holds twice: it gives the \
             columns that are left, and it gives the rows where each line can be read by them, as \
             with `extra_columns` at `ignore` or a file with no row; a Polars bug candidate (#292)",
            new_columns,
        ),
        line(
            Kind::Differ,
            &NAMES_TWICE,
            "dageist refuses a name that `new_columns` holds twice before the rows, and Polars \
             refuses only the rows that it cannot read by the columns that are left",
            new_columns,
        ),
        line(
            Kind::DageistRefusesOnly,
            &NAMES_BESIDE_SCHEMA,
            "without a header Polars names the columns by `schema` and does not read the names of \
             `new_columns`, with no error where their number is that of the columns of the file or \
             the file has no row; a Polars bug candidate (#292)",
            beside_schema,
        ),
        line(
            Kind::Differ,
            &NAMES_BESIDE_SCHEMA,
            "dageist refuses `new_columns` beside `schema` without a header before the rows, and \
             Polars, which checks only the number of the names, refuses only the rows",
            beside_schema,
        ),
        line(
            Kind::DageistRefusesOnly,
            &OVERRIDES_BESIDE_SCHEMA,
            "Polars skips `schema_overrides` beside `schema` with no error, so that the argument \
             has no effect; a Polars bug candidate (#292)",
            overrides,
        ),
        line(
            Kind::Differ,
            &OVERRIDES_BESIDE_SCHEMA,
            "dageist refuses `schema_overrides` beside `schema` before the rows, and Polars, which \
             skips it, refuses only the rows of a file that it cannot read by `schema`",
            overrides,
        ),
        line(
            Kind::DageistRefusesOnly,
            &INDEX_OF_SCHEMA,
            "Polars does not check a row index named as a column of `schema`: it puts the row index \
             in the place of that column and gives the schema, and it gives the rows with no error \
             where no column of the file is then left over, as with `extra_columns` at `ignore`, \
             and the `len()` of the rows; a Polars bug candidate (#292)",
            index,
        ),
        line(
            Kind::Differ,
            &INDEX_OF_SCHEMA,
            "dageist refuses a row index named as a column of `schema` before the rows, and Polars \
             refuses only the rows: a column of the file is then an extra one, a column of \
             `schema` is not in the file, or the file cannot be read",
            index,
        ),
        line(
            Kind::Unbuildable,
            &LENGTHS_HELD_BACK,
            "Polars reserves memory for the rows of an `infer_schema_length` before it reads one, \
             so the harness does not ask it of one past 1,000,000; dageist refuses it",
            "`infer_schema_length` of `scan_csv` must be at most",
        ),
    ]);
    lines
}

fn known() -> Vec<Known<Kind>> {
    let mut lines = known_of_the_paths();
    lines.extend(known_of_the_arguments());
    lines.extend(known_of_the_columns());
    lines
}

/// What a cell is that the guard of the harness holds back: Polars is not asked, and dageist's
/// refusal of the path and the arguments is asked alone. A cell that dageist takes is a
/// difference, since the engine would ask Polars of it.
fn held_back(cell: &Written, call: &Call) -> Read {
    match cell.refused_by_the_reader_rules(call) {
        Some(words) => Read::Unbuildable(format!(
            "{}; dageist says: {words}",
            infer_length::HELD_BACK
        )),
        None => Read::Differ(format!("dageist takes what {}", infer_length::HELD_BACK)),
    }
}

/// The path that a cell's reader reads, and what Python reads it as, written once for each file
/// and form before a cell is judged.
fn fixtures(folder: &Folder) -> HashMap<(&'static str, &'static str), Arc<Written>> {
    let mut written = HashMap::new();
    let rows = CsvContents::Rows.bytes();
    for (number, (contents, form)) in CsvContents::ALL
        .into_iter()
        .flat_map(|contents| Form::ALL.map(|form| (contents, form)))
        .enumerate()
    {
        written.insert(
            (contents.label(), form.label()),
            Arc::new(write_cell(
                folder,
                number,
                &contents.bytes(),
                &rows,
                "csv",
                form,
            )),
        );
    }
    written
}

#[test]
fn every_csv_file_a_reader_reads_is_what_polars_reads() {
    let folder = Folder::new(Path::new(env!("CARGO_TARGET_TMPDIR")), "reader-scan-csv")
        .expect("a folder of this run");
    let written = fixtures(&folder);
    let verdicts = Grid::<Point>::new("reader-scan-csv")
        .axis(files(), |point, contents| point.contents = Some(*contents))
        .axis(calls(), |point, asking| point.asking = Some(asking.clone()))
        .axis(afters(), |point, after| point.after = Some(*after))
        .axis(asks(), |point, asked| point.asked = Some(*asked))
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine);
        })
        .judge(|point| {
            let contents = point.contents.expect("a file");
            let asking = point.asking.as_ref().expect("a call");
            let after = point.after.expect("a step");
            let asked = point.asked.expect("what is asked");
            let engine = point.engine.expect("an engine");
            let cell = &written[&(contents.label(), asking.form.label())];
            if cell.read.as_deref().is_some_and(|read| !folder.holds(read)) {
                return Judged::new(Read::Unbuildable(OUTSIDE.to_owned()))
                    .second_judge(parity::unwired());
            }
            let call = asking.call(&cell.text);
            if infer_length::reads_too_long_a_length(&call) {
                return Judged::new(held_back(cell, &call)).second_judge(parity::unwired());
            }
            let outcome = panics::watch(|| {
                compared(
                    dageist_says(cell, &call, after, "n", asked, engine),
                    polars_says(
                        python_scan(&cell.python, &asking.given),
                        after,
                        "n",
                        asked,
                        engine,
                    ),
                )
            })
            .unwrap_or_else(|panic| Read::PolarsPanicked(panic.message().to_owned()));
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(&known(), 100_000);
}
