//! The grids of this file hold `polars.scan_ndjson` to Polars. dageist judges the path and each
//! argument of the reader, opens the file and reads the opened file. The harness asks Polars by a
//! scan of its own of the path, as Python's `pl.scan_ndjson` scans it. `scan_ndjson` has no
//! `glob`, so a path that holds a pattern character is asked with that character in brackets. The
//! two agree where both refuse before the rows, or both give the same schema and the same rows.
//!
//! The grid `reader-scan-ndjson` crosses, each in the in-memory and the streaming engine and in
//! the one Polars picks:
//!
//! - the file: each of [`NdjsonContents`], among them files of rows and of no byte, each line end,
//!   blank lines at each place, a byte order mark, broken JSON, lines that are no object, a
//!   repeated key, rows without a key, bytes that are not UTF-8, compressed, cut and damaged bytes
//!   and files of other formats;
//! - the call of the reader. Its path has each form of the grid of `polars.scan_parquet`, alone and
//!   with a `schema`. The absolute path is crossed with each other parameter at its edges:
//!   `n_rows`, `row_index_name`, `row_index_offset` with and without a name, `infer_schema_length`,
//!   `ignore_errors`, `schema` and `schema_overrides` with the columns of the file, others, none
//!   and a key twice and a dtype that the reader parses no text into, and with the pairs of
//!   parameters that Polars reads together: a `schema` beside `schema_overrides`,
//!   `infer_schema_length`, `n_rows` or `ignore_errors`, `schema_overrides` beside
//!   `infer_schema_length` or `ignore_errors`, `infer_schema_length` beside `n_rows`, `n_rows`
//!   beside a row index or `ignore_errors`, and a row index beside `schema`, `schema_overrides` or
//!   `ignore_errors`;
//! - no step, or a step after the reader: `head`, `tail`, a `select` of `len()`, which counts the
//!   lines and parses no value, a `select` of a column, a `filter`, `slice(1, 1)` and `slice(-3,
//!   1)`, which takes fewer rows than it counts back;
//! - what is asked: the schema or the rows.
//!
//! The grid `reader-scan-ndjson-inference` crosses the files of [`NdjsonValues`], each of values
//! that decide the dtype that Polars infers, among them values past the lines that infer it, with
//! the arguments that decide how the dtypes are read and the same steps.
//!
//! The dtypes of `schema` and `schema_overrides` are crossed by the grid of
//! `reader_dtypes_ndjson.rs`.
//!
//! The harness writes what Python's wrapper and binding make of each argument apart from the
//! builder of the adapter, into Polars' reader of JSON lines. The steps, what is asked and the
//! judge of a cell are those of each reader entry.
//!
//! What the axes leave out, and why, each on its axis and named in the tally: the forms of a path
//! that the grid of `polars.scan_parquet` leaves out, the parameters that `scan_ndjson` holds at
//! their defaults, each refused for any argument, a line with objects nested a few hundred deep,
//! which can end the process, and whether a slice with an offset gives the right rows.

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::Arc;

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::dtype_samples::polars_dtype;
use dageist_polars_fuzz::files::{Folder, NdjsonContents, NdjsonValues, OUTSIDE};
use dageist_polars_fuzz::{panics, parity};
use polars::prelude::{
    DataType, Engine, IdxSize, LazyFileListReader, LazyFrame, LazyJsonLineReader, PlRefPath,
    RowIndex, Schema,
};

use super::readers::{
    After, Asked, Form, Kind, REFUSED_PATHS, Read, Written, asks, compared, dageist_says,
    leaving_paths_out, polars_says, write_cell,
};
use super::readers_csv::{Arg, Columns, Given};
use super::readers_ipc::{Asking, argument, askings, row_arguments};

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
const OVERRIDE_N: Columns = &[("n", "String")];
const OVERRIDE_N_FLOAT: Columns = &[("n", "Float64")];
const OVERRIDE_N_INTEGER: Columns = &[("n", "Int64")];
const OVERRIDE_ABSENT: Columns = &[("zz", "String")];
const OVERRIDE_TWICE: Columns = &[("n", "String"), ("n", "Float64")];
/// A dtype that the reader of JSON lines parses no text into, one of each kind.
const UNREAD: [Columns; 3] = [
    &[("n", "Time")],
    &[("n", "Duration(time_unit='us')")],
    &[("n", "List(Time)")],
];

/// The dtype of `word`, a dtype that a document writes, which may be a `List` at any depth.
pub(super) fn dtype_of(word: &str) -> DataType {
    match word
        .strip_prefix("List(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        Some(inner) => DataType::List(Box::new(dtype_of(inner))),
        None => polars_dtype(word),
    }
}

/// `path` with each character that Python reads as a pattern in brackets, which names that
/// character. The harness writes it apart from the text form.
fn literal_path(path: &str) -> String {
    path.replace('[', "[[]")
        .replace('*', "[*]")
        .replace('?', "[?]")
}

/// The scan of `path` as Python's `pl.scan_ndjson` builds it with `given`, which the harness
/// writes apart from the builder of the adapter: the check of the wrapper and the conversions of
/// the binding.
pub(super) fn python_scan(path: &str, given: &Given) -> Result<LazyFrame, String> {
    let length = argument(given, "infer_schema_length");
    if length == Some(Arg::Integer(0)) {
        return Err("'infer_schema_length' should be positive".to_owned());
    }
    let count = |parameter: &str| match argument(given, parameter) {
        Some(Arg::Integer(count)) => usize::try_from(count)
            .map(Some)
            .map_err(|_| format!("{parameter} is out of range for its unsigned type")),
        _ => Ok(None),
    };
    let infer_schema_length = match length {
        Some(Arg::Nothing) => None,
        _ => Some(count("infer_schema_length")?.unwrap_or(100)),
    };
    // A Python `dict` keeps the place of a key's first entry and the value of its last.
    let columns = |parameter: &str| {
        let columns: Vec<(&str, &str)> = match argument(given, parameter) {
            Some(Arg::Columns(columns)) => columns.to_vec(),
            Some(Arg::ColumnN(word)) => vec![("n", word)],
            _ => return None,
        };
        let mut schema = Schema::default();
        for (name, word) in columns {
            schema.insert(name.into(), dtype_of(word));
        }
        Some(Arc::new(schema))
    };
    let n_rows = count("n_rows")?;
    // The wrapper passes the offset only beside a name, and the binding converts it.
    let row_index = match argument(given, "row_index_name") {
        Some(Arg::String(name)) => {
            let offset = match argument(given, "row_index_offset") {
                Some(Arg::Integer(offset)) => offset,
                _ => 0,
            };
            let offset = IdxSize::try_from(offset)
                .map_err(|_| "row_index_offset is out of range for its unsigned type".to_owned())?;
            Some(RowIndex {
                name: name.into(),
                offset,
            })
        }
        _ => None,
    };
    // A `bool` of the binding takes no `None`.
    let ignore_errors = match argument(given, "ignore_errors") {
        Some(Arg::Boolean(Some(value))) => value,
        Some(Arg::Boolean(None)) => return Err("ignore_errors is None, and no bool".to_owned()),
        _ => false,
    };
    LazyJsonLineReader::new(PlRefPath::new(literal_path(path).as_str()))
        .with_infer_schema_length(infer_schema_length.and_then(NonZeroUsize::new))
        .with_batch_size(NonZeroUsize::new(1024))
        .with_n_rows(n_rows)
        .low_memory(false)
        .with_rechunk(false)
        .with_schema(columns("schema"))
        .with_schema_overwrite(columns("schema_overrides"))
        .with_row_index(row_index)
        .with_ignore_errors(ignore_errors)
        .finish()
        .map_err(|error| error.to_string())
}

/// The sets of two or three arguments that Polars reads together.
fn pairs() -> Vec<Given> {
    let one = |parameter, at| (parameter, Arg::Integer(at));
    let ignore = ("ignore_errors", Arg::Boolean(Some(true)));
    let index = |name| ("row_index_name", Arg::String(name));
    let length = |length| one("infer_schema_length", length);
    let schema = |columns| ("schema", Arg::Columns(columns));
    let overrides = |columns| ("schema_overrides", Arg::Columns(columns));
    let mut given = vec![
        vec![schema(EXACT), overrides(OVERRIDE_N)],
        vec![schema(EXACT), overrides(NO_COLUMNS)],
        vec![schema(NO_COLUMNS), overrides(OVERRIDE_N)],
        vec![schema(EXACT), length(0)],
        vec![schema(EXACT), length(-1)],
        vec![schema(EXACT), length(1)],
        vec![schema(EXACT), length(i64::MAX)],
        vec![schema(EXACT), one("n_rows", 0)],
        vec![schema(EXACT), one("n_rows", 1)],
        vec![schema(EXACT), ignore],
        vec![schema(N_STRING), ignore],
        vec![schema(N_FLOAT), ignore],
        vec![overrides(OVERRIDE_N), ignore],
        vec![overrides(OVERRIDE_N_INTEGER), ignore],
        vec![overrides(OVERRIDE_N), length(1)],
        vec![length(1), one("n_rows", 2)],
        vec![length(0), one("n_rows", -1)],
        vec![ignore, one("n_rows", 1)],
        vec![index("i"), ignore],
        vec![index("n"), overrides(OVERRIDE_N)],
        vec![index("zz"), overrides(OVERRIDE_ABSENT)],
    ];
    // A row index named as a column of `schema`, one that the file lacks and one that the columns
    // of the file have, and one of the file that `schema` leaves out.
    for (name, columns) in [
        ("i", EXACT),
        ("n", EXACT),
        ("s", EXACT),
        ("y", ABSENT_COLUMN),
        ("i", NO_COLUMNS),
        ("s", FEWER_COLUMNS),
    ] {
        given.push(vec![index(name), schema(columns)]);
    }
    given
}

/// Each set of arguments that the absolute path is crossed with.
fn arguments() -> Vec<Given> {
    let mut given = row_arguments();
    let mut each = |parameter: &'static str, values: &[Arg]| {
        given.extend(values.iter().map(|value| vec![(parameter, *value)]));
    };
    // The name of a row index: a new one, the column of one file, the columns of most, a name of
    // one character past ASCII, a selector of every column, a regular expression and empty.
    each(
        "row_index_name",
        &["i", "index", "n", "s", "é", "*", "^a$", ""].map(Arg::String),
    );
    // Every line, each side of 0 and of the 100 lines that the default reads, past a million and
    // the largest integer that a document holds, for which Polars reserves no memory.
    each("infer_schema_length", &[Arg::Nothing]);
    each(
        "infer_schema_length",
        &[-1, 0, 1, 2, 100, 101, 1_000_001, i64::MAX].map(Arg::Integer),
    );
    each(
        "ignore_errors",
        &[
            Arg::Boolean(Some(true)),
            Arg::Boolean(Some(false)),
            Arg::Boolean(None),
        ],
    );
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
            RENAMED,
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
    given.extend(pairs());
    given
}

/// The arguments of the grid of the inferred dtypes: what decides how the dtypes are read.
fn inference_arguments() -> Vec<Given> {
    let ignore = ("ignore_errors", Arg::Boolean(Some(true)));
    let length = |length| ("infer_schema_length", Arg::Integer(length));
    let overrides = |columns| ("schema_overrides", Arg::Columns(columns));
    let schema = |columns| ("schema", Arg::Columns(columns));
    vec![
        Vec::new(),
        vec![length(1)],
        vec![length(2)],
        vec![length(101)],
        vec![("infer_schema_length", Arg::Nothing)],
        vec![ignore],
        vec![length(1), ignore],
        vec![("row_index_name", Arg::String("i"))],
        vec![("n_rows", Arg::Integer(1))],
        vec![schema(EXACT)],
        vec![schema(N_FLOAT)],
        vec![schema(N_STRING), ignore],
        vec![overrides(OVERRIDE_N)],
        vec![overrides(OVERRIDE_N_FLOAT)],
        vec![overrides(OVERRIDE_N_INTEGER)],
        vec![overrides(OVERRIDE_N_INTEGER), ignore],
    ]
}

/// What the axes of a grid of this file set, whose files are of `C`.
struct Point<C> {
    contents: Option<C>,
    asking: Option<Asking>,
    after: Option<After>,
    asked: Option<Asked>,
    engine: Option<Engine>,
}

impl<C> Default for Point<C> {
    fn default() -> Self {
        Self {
            contents: None,
            asking: None,
            after: None,
            asked: None,
            engine: None,
        }
    }
}

/// Each form of a path with a `schema`, under which Polars reads no file for a schema.
fn forms_with_a_schema() -> impl Iterator<Item = Asking> {
    Form::ALL
        .into_iter()
        .filter(|form| *form != Form::Absolute)
        .map(|form| Asking {
            form,
            given: vec![("schema", Arg::Columns(EXACT))],
        })
}

fn calls() -> Choices<Asking> {
    leaving_paths_out(Choices::of(
        "call",
        askings(arguments())
            .into_iter()
            .chain(forms_with_a_schema())
            .map(|asking| (asking.label(), asking)),
    ))
    .leave_out(
        "each parameter that the entry holds",
        "each stays at its default, and the catalogue's tests hold that each argument of one is \
         refused",
    )
}

fn steps() -> Choices<After> {
    Choices::of(
        "step",
        [
            ("none", After::Nothing),
            ("head", After::Head),
            ("tail", After::Tail),
            ("len()", After::Len),
            ("a column", After::Column),
            ("filter", After::Filter),
            ("a slice from the start", After::Slice(1)),
            ("a slice from the end", After::Slice(-3)),
        ],
    )
    // Both sides scan with the same Polars, so a slice with an offset agrees where its rows are
    // wrong.
    .leave_out(
        "whether a slice with an offset gives the right rows",
        "in the pinned release, a slice of the lines of JSON that Polars pushes into the scan can \
         give other rows where it passes blank lines, and dageist and the Polars that judges it \
         share the fault (#292); a value test of the adapter shows the rows",
    )
}

/// What a cell says: dageist, which reads `call`, and Polars, asked of the scan of the harness.
fn judged(
    folder: &Folder,
    cell: &Written,
    asking: &Asking,
    after: After,
    asked: Asked,
    engine: Engine,
) -> Judged<Read> {
    if cell.read.as_deref().is_some_and(|read| !folder.holds(read)) {
        return Judged::new(Read::Unbuildable(OUTSIDE.to_owned())).second_judge(parity::unwired());
    }
    let call = asking.call("polars.scan_ndjson", &cell.text);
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
}

/// The files whose rows Polars refuses with each argument at its default, though it gives their
/// columns: a line that is no object, or that holds no JSON. `len()` answers for them.
const REFUSED_AT_THE_ROWS: [NdjsonContents; 3] = [
    NdjsonContents::NoBreakSpaceLine,
    NdjsonContents::FormFeedLine,
    NdjsonContents::NullLine,
];

/// The files whose columns and rows Polars gives with each argument at its default.
const READABLE: [NdjsonContents; 17] = [
    NdjsonContents::Rows,
    NdjsonContents::NoLastLineEnd,
    NdjsonContents::CrlfLineEnds,
    NdjsonContents::BlankLinesAtTheStart,
    NdjsonContents::BlankLinesInTheMiddle,
    NdjsonContents::BlankLinesAtTheEnd,
    NdjsonContents::EmptyObjects,
    NdjsonContents::RepeatedKey,
    NdjsonContents::RowsWithoutAKey,
    NdjsonContents::IndexColumn,
    NdjsonContents::EmptyKey,
    NdjsonContents::LoneSurrogate,
    NdjsonContents::Gzip,
    NdjsonContents::TwoGzipMembers,
    NdjsonContents::Zlib,
    NdjsonContents::Zstd,
    NdjsonContents::CutZlib,
];

/// The files whose columns Polars cannot infer, whose rows it gives by [`EXACT`]: a file of no
/// line.
const NO_LINE: [NdjsonContents; 3] = [
    NdjsonContents::Empty,
    NdjsonContents::OneLineEnd,
    NdjsonContents::BlankLinesAlone,
];

/// The label part of the call that gives [`EXACT`] as its `schema`, which each form of a path is
/// crossed with.
const EXACT_PART: &str = "schema={n: Int64; s: String}";

/// The labels of the files whose rows Polars refuses by [`EXACT`].
fn refused_at_the_rows_by_exact() -> Vec<&'static str> {
    NdjsonContents::ALL
        .into_iter()
        .filter(|contents| !READABLE.contains(contents) && !NO_LINE.contains(contents))
        .map(NdjsonContents::label)
        .collect()
}

/// The lines of the forms of a path that dageist refuses, each form alone: where Polars answers,
/// and where it refuses only the rows. A call of a form with a `schema` has lines of its own.
fn known_of_the_paths() -> Vec<Known<Kind>> {
    let answered: Vec<&str> = READABLE
        .iter()
        .chain(&REFUSED_AT_THE_ROWS)
        .map(|contents| contents.label())
        .collect();
    let mut lines = Vec::new();
    for &(forms, rule, reason) in &REFUSED_PATHS {
        let alone = || Pattern::new().one_of("call", forms.iter().copied());
        lines.push(
            Known::new(
                Kind::DageistRefusesOnly,
                alone().one_of("file", answered.iter().copied()),
                reason,
            )
            .saying(rule),
        );
        lines.push(
            Known::new(
                Kind::Differ,
                alone()
                    .one_of("file", REFUSED_AT_THE_ROWS.map(NdjsonContents::label))
                    .one_of("asked", ["the rows"]),
                "dageist refuses the path before the rows, and Polars, asked for the file that the \
                 path leads to, refuses only its rows",
            )
            .saying(rule),
        );
    }
    lines
}

/// The lines of the forms of a path that are crossed with a `schema`, under which Polars gives
/// the columns of a file without reading it.
fn known_of_a_path_with_a_schema() -> Vec<Known<Kind>> {
    let mut lines = Vec::new();
    for &(forms, rule, _) in &REFUSED_PATHS {
        let pattern = || {
            Pattern::new()
                .has_one_of("call", forms.iter().copied())
                .has_one_of("call", [EXACT_PART])
        };
        lines.push(
            Known::new(
                Kind::DageistRefusesOnly,
                pattern(),
                "dageist refuses the path, and with `schema` Polars gives the schema of it \
                 without reading a file, and the rows where it can read each line that the step \
                 needs",
            )
            .saying(rule),
        );
        lines.push(
            Known::new(
                Kind::Differ,
                pattern().one_of("file", refused_at_the_rows_by_exact()),
                "dageist refuses the path before the rows, and with `schema` Polars refuses only \
                 the rows of what it cannot read by the schema",
            )
            .saying(rule),
        );
    }
    // A path of no file and an empty path name no file of the cell, so each file is the same.
    for (form, saying, at_the_schema, at_the_rows) in [
        (
            "no file",
            "No such file",
            "a missing file is a problem of the node, since dageist opens the file before it asks \
             for a schema, and with `schema` Polars gives the schema without opening it",
            "dageist refuses a missing file when it opens it, and with `schema` Polars refuses it \
             only at the rows",
        ),
        (
            "an empty path",
            "A path must not be empty",
            "dageist refuses an empty path, and with `schema` Polars gives the schema without \
             opening a file",
            "dageist refuses an empty path before the rows, and with `schema` Polars refuses only \
             the rows, of a file that it cannot find",
        ),
    ] {
        let pattern = || {
            Pattern::new()
                .has_one_of("call", [form])
                .has_one_of("call", [EXACT_PART])
        };
        lines.push(Known::new(Kind::DageistRefusesOnly, pattern(), at_the_schema).saying(saying));
        lines.push(Known::new(Kind::Differ, pattern(), at_the_rows).saying(saying));
    }
    lines
}

/// The calls whose `schema` gives a dtype that the reader parses no text into, one of each such
/// dtype.
const UNREAD_BY_SCHEMA: [&str; 3] = [
    "absolute, schema={n: Time}",
    "absolute, schema={n: Duration(time_unit='us')}",
    "absolute, schema={n: List(Time)}",
];

/// The calls whose `schema_overrides` gives such a dtype.
const UNREAD_BY_OVERRIDES: [&str; 3] = [
    "absolute, schema_overrides={n: Time}",
    "absolute, schema_overrides={n: Duration(time_unit='us')}",
    "absolute, schema_overrides={n: List(Time)}",
];

/// The call whose `schema` holds a key twice.
const SCHEMA_KEY_TWICE: [&str; 1] = ["absolute, schema={n: Int64; s: String; n: Int64}"];

/// The call whose `schema_overrides` holds a key twice.
const OVERRIDES_KEY_TWICE: [&str; 1] = ["absolute, schema_overrides={n: String; n: Float64}"];

/// The calls that give `schema_overrides` beside `schema`.
const OVERRIDES_BESIDE_SCHEMA: [&str; 3] = [
    "absolute, schema={n: Int64; s: String}, schema_overrides={n: String}",
    "absolute, schema={n: Int64; s: String}, schema_overrides={}",
    "absolute, schema={}, schema_overrides={n: String}",
];

/// The calls whose `row_index_name` is a column of `schema`.
const INDEX_OF_SCHEMA: [&str; 3] = [
    "absolute, row_index_name=\"n\", schema={n: Int64; s: String}",
    "absolute, row_index_name=\"s\", schema={n: Int64; s: String}",
    "absolute, row_index_name=\"y\", schema={n: Int64; s: String; y: Int64}",
];

/// The lines of the rules on the columns and dtypes of a reader that Polars does not check.
fn known_of_the_columns() -> Vec<Known<Kind>> {
    let calls = |labels: &[&'static str]| Pattern::new().one_of("call", labels.iter().copied());
    let dtype = "The dtype of a column must be one that Polars reads from the file";
    let keys = "must name each column once, as a Python `dict` holds a key once";
    let overrides = "`schema_overrides` must not stand beside `schema`";
    let index = "`row_index_name` must not be a column of `schema`";
    let line = |kind, labels: &[&'static str], reason, rule| {
        Known::new(kind, calls(labels), reason).saying(rule)
    };
    let mut lines = Vec::new();
    // Each parameter and each dtype has lines of its own, so that a rule that leaves one out
    // leaves its lines with no cell. With `schema_overrides`, Polars infers the columns, and so
    // gives no schema of a file of no line.
    for (calls, reason) in [
        (
            &UNREAD_BY_SCHEMA,
            "Polars' reader of JSON lines parses no string as a `Time` or a `Duration`, and \
             dageist refuses the dtype before it reads; Polars gives the schema, and what needs no \
             value of the column, such as the rows of a file of no line or the `len()` of the rows",
        ),
        (
            &UNREAD_BY_OVERRIDES,
            "Polars' reader of JSON lines parses no string as a `Time` or a `Duration`, and \
             dageist refuses the dtype before it reads; Polars gives the schema of a file whose \
             columns it can infer, and what needs no value of the column, such as the `len()` of \
             the rows",
        ),
    ] {
        for unread in calls {
            let unread = std::slice::from_ref(unread);
            lines.extend([
                line(Kind::DageistRefusesOnly, unread, reason, dtype),
                line(
                    Kind::Differ,
                    unread,
                    "dageist refuses a dtype that the reader parses no string into before the \
                     rows, and Polars refuses only the rows of a file that it cannot read",
                    dtype,
                ),
            ]);
        }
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
                 that it cannot read",
                keys,
            ),
        ]);
    }
    lines.extend([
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
             where it can read the file by `schema`; a Polars bug candidate (#292)",
            index,
        ),
        line(
            Kind::Differ,
            &INDEX_OF_SCHEMA,
            "dageist refuses a row index named as a column of `schema` before the rows, and Polars \
             refuses only the rows of a file that it cannot read by `schema`",
            index,
        ),
    ]);
    lines
}

fn known() -> Vec<Known<Kind>> {
    let mut lines = known_of_the_paths();
    lines.extend(known_of_a_path_with_a_schema());
    lines.extend(known_of_the_columns());
    lines
}

#[test]
fn every_file_of_json_lines_a_reader_reads_is_what_polars_reads() {
    let folder = Folder::new(Path::new(env!("CARGO_TARGET_TMPDIR")), "reader-scan-ndjson")
        .expect("a folder of this run");
    let rows = NdjsonContents::Rows.bytes();
    let mut written: HashMap<(&'static str, &'static str), Arc<Written>> = HashMap::new();
    for (number, (contents, form)) in NdjsonContents::ALL
        .into_iter()
        .flat_map(|contents| Form::ALL.map(|form| (contents, form)))
        .enumerate()
    {
        written.insert(
            (contents.label(), form.label()),
            Arc::new(write_cell(
                &folder,
                number,
                &contents.bytes(),
                &rows,
                "ndjson",
                form,
            )),
        );
    }
    let verdicts = Grid::<Point<NdjsonContents>>::new("reader-scan-ndjson")
        .axis(
            Choices::of(
                "file",
                NdjsonContents::ALL.map(|contents| (contents.label(), contents)),
            )
            .leave_out(
                "a line with objects nested a few hundred deep",
                "it can end the process, and the files hold a test of their greatest depth",
            ),
            |point, contents| point.contents = Some(*contents),
        )
        .axis(calls(), |point, asking| point.asking = Some(asking.clone()))
        .axis(steps(), |point, after| point.after = Some(*after))
        .axis(asks(), |point, asked| point.asked = Some(*asked))
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine);
        })
        .judge(|point| {
            let contents = point.contents.expect("a file");
            let asking = point.asking.as_ref().expect("a call");
            let cell = &written[&(contents.label(), asking.form.label())];
            judged(
                &folder,
                cell,
                asking,
                point.after.expect("a step"),
                point.asked.expect("what is asked"),
                point.engine.expect("an engine"),
            )
        });
    verdicts.assert_agree(&known(), 100_000);
}

#[test]
fn every_dtype_that_a_reader_infers_from_json_lines_is_what_polars_infers() {
    let folder = Folder::new(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "reader-scan-ndjson-inference",
    )
    .expect("a folder of this run");
    let mut written: HashMap<&'static str, Arc<Written>> = HashMap::new();
    for (number, values) in NdjsonValues::ALL.into_iter().enumerate() {
        let bytes = values.bytes();
        written.insert(
            values.label(),
            Arc::new(write_cell(
                &folder,
                number,
                &bytes,
                &bytes,
                "ndjson",
                Form::Absolute,
            )),
        );
    }
    let verdicts = Grid::<Point<NdjsonValues>>::new("reader-scan-ndjson-inference")
        .axis(
            Choices::of(
                "file",
                NdjsonValues::ALL.map(|values| (values.label(), values)),
            ),
            |point, values| point.contents = Some(*values),
        )
        .axis(
            Choices::of(
                "call",
                inference_arguments().into_iter().map(|given| {
                    let asking = Asking {
                        form: Form::Absolute,
                        given,
                    };
                    (asking.label(), asking)
                }),
            )
            .leave_out(
                "the forms of a path and each other argument",
                "the grid `reader-scan-ndjson` crosses them",
            ),
            |point, asking| point.asking = Some(asking.clone()),
        )
        .axis(steps(), |point, after| point.after = Some(*after))
        .axis(asks(), |point, asked| point.asked = Some(*asked))
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine);
        })
        .judge(|point| {
            let values = point.contents.expect("a file");
            let asking = point.asking.as_ref().expect("a call");
            judged(
                &folder,
                &written[values.label()],
                asking,
                point.after.expect("a step"),
                point.asked.expect("what is asked"),
                point.engine.expect("an engine"),
            )
        });
    verdicts.assert_agree(&[], 10_000);
}
