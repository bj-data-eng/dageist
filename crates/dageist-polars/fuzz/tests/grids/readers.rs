//! The grid of this file holds `polars.scan_parquet` to Polars. dageist judges the path and each
//! argument of the reader, opens the file and reads the opened file. The harness asks Polars by a
//! scan of its own of the path, as Python's `pl.scan_parquet` with `glob=False` scans it. The two
//! agree where both refuse before the rows, or both give the same schema and the same rows.
//!
//! The grid is named `reader-scan-parquet`. What it crosses, each in the in-memory and the
//! streaming engine and in the one Polars picks:
//!
//! - the file: rows, a header alone, no column, nulls, an empty file, a file of another format, a
//!   cut file and a file with a column named as the row index;
//! - the call of the reader. Its path has a form: absolute, relative to the folder of the
//!   workspace, a name with a pattern character beside a file that the name matches, a `.`, a `..`
//!   or an empty part, a `file:` URL, a name that begins with `~`, a name with `:`, the folder that
//!   holds the file, a path of no file and an empty path. Each form is crossed alone and with a
//!   `schema`. The absolute path is crossed with each other parameter at its edges: `n_rows`,
//!   `row_index_name`, `row_index_offset` with and without a name, `schema` with each policy of
//!   `missing_columns` and `extra_columns`, a row index beside `n_rows` and beside `schema`;
//! - no step, or a step after the reader: `head`, `tail`, a `select` of `len()`, a `select` of a
//!   column and a `filter`;
//! - what is asked: the schema or the rows.
//!
//! The harness writes what Python's wrapper and binding make of each argument apart from the
//! builder of the adapter: an integer is converted to its unsigned type, the offset of a row index
//! only beside a name, and a `schema` is a Python `dict`, which keeps the last value of a key.
//!
//! The forms of a path, the steps, what is asked and the judge of a cell are those of each reader
//! entry: `readers_csv.rs` crosses them for `polars.scan_csv`, `readers_ipc.rs` for
//! `polars.scan_ipc`, `readers_lines.rs` for `polars.scan_lines` and `readers_ndjson.rs` for
//! `polars.scan_ndjson`.
//!
//! What the axes leave out, and why, each on its axis and named in the tally:
//!
//! - `~/...` and `~user/...`, which Python reads in a home folder, outside the folder of the run,
//!   and a URL of cloud storage, which names no file of the run. The catalogue's path table
//!   (`dageist-catalog`, `src/tests/readers.rs`) and the editor's `tests/document/start.rs` hold
//!   the rule that refuses each;
//! - a relative path where the session has no workspace, which Polars has no side of. The editor's
//!   `tests/document/start.rs` holds the rule that refuses it;
//! - a FIFO, a device and a socket, which a scan of Polars by its path may not end on. The
//!   adapter's tests hold that the engine refuses each before Polars is asked.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dageist_editor::document::{Document, reader_file};
use dageist_engine_contract::{
    Call, DocumentDtype, FrameScans, Inputs, NamedArgument, RequestContext, TimeZonePolicy, Value,
};
use dageist_fuzz::grid::{self, Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::doc::{call, column_then, document, expression_from, many, step};
use dageist_polars_fuzz::files::{Contents, Folder, OUTSIDE};
use dageist_polars_fuzz::{fixture_engine, panics, parity, with_engine};
use polars::prelude::{
    DataFrame, DataType, DslBuilder, Engine, ExtraColumnsPolicy, HiveOptions, IdxSize, LazyFrame,
    MissingColumnsPolicy, ParallelStrategy, ParquetOptions, PlRefPath, RowIndex, ScanSources,
    Schema, SchemaRef, Slice, UnifiedScanArgs,
};
use polars_core::query_result::QueryResult;
use serde_json::json;

/// The forms of a path that the grids of the readers write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Form {
    Absolute,
    Relative,
    Star,
    Question,
    Bracket,
    DotPart,
    ParentPart,
    AbsoluteParentPart,
    EmptyPart,
    FileUrl,
    Tilde,
    Colon,
    Folder,
    Missing,
    EmptyPath,
}

impl Form {
    pub(super) const ALL: [Self; 15] = [
        Self::Absolute,
        Self::Relative,
        Self::Star,
        Self::Question,
        Self::Bracket,
        Self::DotPart,
        Self::ParentPart,
        Self::AbsoluteParentPart,
        Self::EmptyPart,
        Self::FileUrl,
        Self::Tilde,
        Self::Colon,
        Self::Folder,
        Self::Missing,
        Self::EmptyPath,
    ];

    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Absolute => "absolute",
            Self::Relative => "relative",
            Self::Star => "a name with `*`",
            Self::Question => "a name with `?`",
            Self::Bracket => "a name with `[1]`",
            Self::DotPart => "a `.` part",
            Self::ParentPart => "a `..` part",
            Self::AbsoluteParentPart => "an absolute path with a `..` part",
            Self::EmptyPart => "an empty part",
            Self::FileUrl => "a `file:` URL",
            Self::Tilde => "a name that begins with `~`",
            Self::Colon => "a name with `:`",
            Self::Folder => "the folder of the file",
            Self::Missing => "no file",
            Self::EmptyPath => "an empty path",
        }
    }

    /// The name of the file of this form with `extension`, and the name of a second file that the
    /// first one matches as a pattern, where there is one.
    fn names(self, extension: &str) -> (String, Option<String>) {
        let (name, other) = match self {
            Self::Star => ("any*", Some("anyone")),
            Self::Question => ("one?", Some("one1")),
            Self::Bracket => ("set[1]", Some("set1")),
            Self::Tilde => ("~data", None),
            Self::Colon => ("ab:c", None),
            _ => ("data", None),
        };
        let named = |name: &str| format!("{name}.{extension}");
        (named(name), other.map(named))
    }
}

/// The columns of a `schema`, in order, each with the word of its dtype.
type Columns = &'static [(&'static str, &'static str)];

/// The columns of the file of rows.
const EXACT: Columns = &[("n", "Int64"), ("s", "String")];
const REORDERED: Columns = &[("s", "String"), ("n", "Int64")];
const WRONG_DTYPE: Columns = &[("n", "String"), ("s", "String")];
const ABSENT_COLUMN: Columns = &[("n", "Int64"), ("s", "String"), ("y", "Int64")];
const FEWER_COLUMNS: Columns = &[("n", "Int64")];
const NO_COLUMNS: Columns = &[];
const KEY_TWICE: Columns = &[("n", "Int64"), ("s", "String"), ("n", "Int64")];

/// The largest offset at which the three rows of a file have a row index each: their offset and
/// their count of rows fit a `UInt32`.
const LAST_OFFSET: i64 = 4_294_967_292;

/// What a cell gives its reader beside `source`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Given {
    n_rows: Option<i64>,
    row_index_name: Option<&'static str>,
    row_index_offset: Option<i64>,
    schema: Option<Columns>,
    missing_columns: Option<&'static str>,
    extra_columns: Option<&'static str>,
}

impl Given {
    const fn rows(n_rows: i64) -> Self {
        Self {
            n_rows: Some(n_rows),
            ..Self::NONE
        }
    }

    const fn index(name: &'static str) -> Self {
        Self {
            row_index_name: Some(name),
            ..Self::NONE
        }
    }

    const fn schema(columns: Columns) -> Self {
        Self {
            schema: Some(columns),
            ..Self::NONE
        }
    }

    const NONE: Self = Self {
        n_rows: None,
        row_index_name: None,
        row_index_offset: None,
        schema: None,
        missing_columns: None,
        extra_columns: None,
    };

    const fn offset(mut self, offset: i64) -> Self {
        self.row_index_offset = Some(offset);
        self
    }

    const fn missing(mut self, word: &'static str) -> Self {
        self.missing_columns = Some(word);
        self
    }

    const fn extra(mut self, word: &'static str) -> Self {
        self.extra_columns = Some(word);
        self
    }

    const fn with_rows(mut self, n_rows: i64) -> Self {
        self.n_rows = Some(n_rows);
        self
    }

    /// The parts of the label of a cell that name the arguments.
    fn parts(self) -> Vec<String> {
        let schema = self.schema.map(|columns| {
            let columns: Vec<String> = columns
                .iter()
                .map(|(name, dtype)| format!("{name}: {dtype}"))
                .collect();
            format!("schema={{{}}}", columns.join("; "))
        });
        [
            self.n_rows.map(|n| format!("n_rows={n}")),
            self.row_index_name
                .map(|name| format!("row_index_name={name:?}")),
            self.row_index_offset
                .map(|offset| format!("row_index_offset={offset}")),
            schema,
            self.missing_columns
                .map(|word| format!("missing_columns={word}")),
            self.extra_columns
                .map(|word| format!("extra_columns={word}")),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// The call of the reader of `source` with these arguments, as a document writes it.
    fn call(self, source: &str) -> Call {
        let dtype = |word| {
            Value::Dtype(DocumentDtype::parse(word, TimeZonePolicy::Validate).expect("a dtype"))
        };
        let schema = self.schema.map(|columns| {
            Value::Pairs(
                columns
                    .iter()
                    .map(|(name, word)| (Value::Columns(vec![(*name).to_owned()]), dtype(word)))
                    .collect(),
            )
        });
        let string = |text: &str| Value::String(text.to_owned());
        let word = |text: &str| Value::Choice(text.to_owned());
        let given = [
            ("source", Some(Value::Path(source.to_owned()))),
            ("n_rows", self.n_rows.map(Value::Integer)),
            ("row_index_name", self.row_index_name.map(string)),
            (
                "row_index_offset",
                self.row_index_offset.map(Value::Integer),
            ),
            ("schema", schema),
            ("missing_columns", self.missing_columns.map(word)),
            ("extra_columns", self.extra_columns.map(word)),
        ];
        Call::from_parts(
            "polars.scan_parquet",
            given
                .into_iter()
                .filter_map(|(name, value)| value.map(|value| NamedArgument::new(name, value)))
                .collect(),
        )
    }
}

/// Each set of arguments that the absolute path is crossed with.
fn arguments() -> Vec<Given> {
    let mut given = Vec::new();
    // `n_rows` at each side of 0 and of the edge of `UInt32`, and at the largest integer that a
    // document holds.
    for n_rows in [-1, 0, 1, 2, i64::from(u32::MAX), 1 << 32, i64::MAX] {
        given.push(Given::rows(n_rows));
    }
    // The name of a row index: a new one, the column of one file, a column of most, and empty.
    for name in ["i", "index", "n", ""] {
        given.push(Given::index(name));
    }
    // The offset beside a name at each side of 0, of the largest offset that three rows take and
    // of the range of `UInt32`.
    for offset in [
        -1,
        0,
        1,
        LAST_OFFSET,
        LAST_OFFSET + 1,
        i64::from(u32::MAX),
        1 << 32,
        i64::MAX,
    ] {
        given.push(Given::index("i").offset(offset));
    }
    // The offset without a name, which Polars ignores.
    for offset in [-1, 1 << 32] {
        given.push(Given::NONE.offset(offset));
    }
    // A row index beside `n_rows`: no row at the largest offset, and then, at one offset near the
    // edge, two rows whose index fits and three rows that overflow it.
    for (n_rows, offset) in [
        (0, i64::from(u32::MAX)),
        (2, LAST_OFFSET + 1),
        (3, LAST_OFFSET + 1),
    ] {
        given.push(Given::index("i").offset(offset).with_rows(n_rows));
    }
    // Each policy without a `schema`.
    given.push(Given::NONE.missing("insert"));
    given.push(Given::NONE.extra("ignore"));
    // Each `schema` with each policy, and both policies written at their defaults.
    for columns in [
        EXACT,
        REORDERED,
        WRONG_DTYPE,
        ABSENT_COLUMN,
        FEWER_COLUMNS,
        NO_COLUMNS,
        KEY_TWICE,
    ] {
        let schema = Given::schema(columns);
        given.extend([
            schema,
            schema.missing("insert"),
            schema.extra("ignore"),
            schema.missing("insert").extra("ignore"),
            schema.missing("raise").extra("raise"),
        ]);
    }
    // `n_rows` with a `schema`, under which Polars reads no file for no row.
    for n_rows in [0, 1] {
        given.push(Given::schema(EXACT).with_rows(n_rows));
    }
    // A row index beside a `schema`: a name that it lacks, a name that is one of its keys and a
    // name of a key that the file lacks.
    for (name, columns) in [
        ("i", EXACT),
        ("index", EXACT),
        ("i", NO_COLUMNS),
        ("n", EXACT),
        ("s", EXACT),
        ("y", ABSENT_COLUMN),
    ] {
        let schema = Given {
            row_index_name: Some(name),
            ..Given::schema(columns)
        };
        given.extend([schema, schema.extra("ignore")]);
    }
    given
}

/// The call of a cell: the form of the path, and what it gives beside it.
#[derive(Debug, Clone, Copy)]
struct Asking {
    form: Form,
    given: Given,
}

impl Asking {
    /// The form of the path and each argument, joined by `", "`.
    fn label(self) -> String {
        let mut parts = vec![self.form.label().to_owned()];
        parts.extend(self.given.parts());
        parts.join(", ")
    }
}

/// Every call: each form of a path alone and with a `schema`, and the absolute path with each set
/// of arguments.
fn askings() -> Vec<Asking> {
    let mut askings = Vec::new();
    for given in [Given::NONE, Given::schema(EXACT)] {
        askings.extend(Form::ALL.map(|form| Asking { form, given }));
    }
    for given in arguments() {
        if given != Given::schema(EXACT) {
            askings.push(Asking {
                form: Form::Absolute,
                given,
            });
        }
    }
    askings
}

/// The file of a cell: the text that the reader's `source` holds, and what Python is given to
/// read it.
#[derive(Debug, Clone)]
pub(super) struct Written {
    pub(super) text: String,
    /// The folder of the workspace that a relative `text` is inside.
    workspace: PathBuf,
    pub(super) python: String,
    /// The path on disk that `python` names, which the guard holds to the folder of the run, and
    /// `None` where `python` is empty and names no file.
    pub(super) read: Option<PathBuf>,
}

impl Written {
    /// The words of the refusal of `call`, the call of a reader of this file, by the rules of the
    /// readers, or `None` where they take it.
    pub(super) fn refused_by_the_reader_rules(&self, call: &Call) -> Option<String> {
        reader_file(call, Some(&self.workspace))
            .err()
            .map(|refusal| refusal.to_string())
    }
}

/// Writes the file of the cell of `bytes`, whose name has `extension`, in `form` into a folder
/// of its own. A second file that the name of the form matches as a pattern holds `rows`.
pub(super) fn write_cell(
    folder: &Folder,
    number: usize,
    bytes: &[u8],
    rows: &[u8],
    extension: &str,
    form: Form,
) -> Written {
    let (name, other) = form.names(extension);
    let cell = format!("{number}");
    let written = folder
        .write(&format!("{cell}/{name}"), bytes)
        .expect("a file of the run");
    if let Some(other) = other {
        folder
            .write(&format!("{cell}/{other}"), rows)
            .expect("a file of the run");
    }
    let root = folder.path().to_str().expect("a UTF-8 folder");
    let absolute = written.to_str().expect("a UTF-8 path");
    let text = match form {
        Form::Absolute => absolute.to_owned(),
        Form::Relative | Form::Star | Form::Question | Form::Bracket => format!("{cell}/{name}"),
        Form::DotPart => format!("./{cell}/{name}"),
        Form::ParentPart => format!("{cell}/../{cell}/{name}"),
        Form::AbsoluteParentPart => format!("{root}/{cell}/../{cell}/{name}"),
        Form::EmptyPart => format!("{cell}//{name}"),
        Form::FileUrl => format!("file:{absolute}"),
        Form::Folder => cell.clone(),
        Form::Missing => format!("{cell}/missing.{extension}"),
        // Only a path that begins with these names is one that a rule refuses, so the folder of
        // the cell is the workspace of these forms, and the name alone is the path.
        Form::Tilde | Form::Colon => name,
        Form::EmptyPath => String::new(),
    };
    let workspace = match form {
        Form::Tilde | Form::Colon => folder.path().join(&cell),
        _ => folder.path().to_owned(),
    };
    // Python reads a relative path from the current folder, which the harness stands in as the
    // folder of the workspace, and reads a `file:` URL as the path after its scheme.
    let (python, read) = match text.strip_prefix("file:") {
        Some(path) => (text.clone(), Some(PathBuf::from(path))),
        None if text.is_empty() => (String::new(), None),
        None => {
            let path = workspace.join(&text);
            (path.to_str().expect("a UTF-8 path").to_owned(), Some(path))
        }
    };
    Written {
        text,
        workspace,
        python,
        read,
    }
}

/// The steps after the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum After {
    Nothing,
    Head,
    Tail,
    Len,
    Column,
    Filter,
    /// A slice of one row at this offset. A negative one takes fewer rows than it counts back,
    /// as `tail` does not.
    Slice(i64),
}

impl After {
    /// The steps, whose column is `name`.
    fn steps(self, name: &str) -> Vec<serde_json::Value> {
        let column = || column_then(name, Vec::new());
        match self {
            Self::Nothing => Vec::new(),
            Self::Head => vec![step(
                "s",
                "LazyFrame.head",
                json!({ "n": { "integer": 1 } }),
            )],
            Self::Tail => vec![step(
                "s",
                "LazyFrame.tail",
                json!({ "n": { "integer": 1 } }),
            )],
            Self::Len => vec![step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![expression_from(call("polars.len", json!({})), Vec::new())]) }),
            )],
            Self::Column => vec![step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![column()]) }),
            )],
            Self::Filter => vec![step(
                "s",
                "LazyFrame.filter",
                json!({ "predicates": many(vec![column_then(
                    name,
                    vec![call("Expr.is_not_null", json!({}))],
                )]) }),
            )],
            Self::Slice(offset) => vec![step(
                "s",
                "LazyFrame.slice",
                json!({ "offset": { "integer": offset }, "length": { "integer": 1 } }),
            )],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Asked {
    Schema,
    Rows,
}

/// What a side says of a cell.
#[derive(Debug, Clone)]
pub(super) enum Said {
    Given {
        schema: SchemaRef,
        rows: Option<DataFrame>,
    },
    /// Refused before a row is read: by a rule, at the open of the file, at the build or at
    /// schema resolution.
    BeforeRows(String),
    AtRows(String),
}

/// The words of the collection of `frame` in `engine`, or what it gives.
fn collected(frame: LazyFrame, engine: Engine) -> Result<DataFrame, String> {
    // Each file of a grid has fewer rows.
    frame
        .limit(1_000)
        .collect_with_engine(engine)
        .map(|result| match result {
            QueryResult::Single(frame) => frame,
            QueryResult::Multiple(_) => DataFrame::empty(),
        })
        .map_err(|error| ask::first_line(&error.to_string()))
}

/// What `frame` gives of what is asked.
fn said_of(mut frame: LazyFrame, asked: Asked, engine: Engine) -> Said {
    let schema = match frame.collect_schema() {
        Ok(schema) => schema,
        Err(error) => return Said::BeforeRows(ask::first_line(&error.to_string())),
    };
    let rows = match asked {
        Asked::Schema => None,
        Asked::Rows => match collected(frame, engine) {
            Ok(rows) => Some(rows),
            Err(words) => return Said::AtRows(words),
        },
    };
    Said::Given { schema, rows }
}

/// What dageist says: the path judged, the file read by the engine by `reader`, the call of the
/// cell, and the steps run on it, whose column is `column`.
pub(super) fn dageist_says(
    written: &Written,
    reader: &Call,
    after: After,
    column: &str,
    asked: Asked,
    engine: Engine,
) -> Said {
    let path = match reader_file(reader, Some(&written.workspace)) {
        Ok(path) => path,
        Err(refusal) => return Said::BeforeRows(refusal.to_string()),
    };
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let mut frame = match fixture_engine().read_file(&request, reader, &path) {
        Ok(frame) => frame,
        Err(error) => return Said::BeforeRows(ask::first_line(&error.to_string())),
    };
    if after != After::Nothing {
        let steps = Document::read(&document(after.steps(column)), TimeZonePolicy::Validate)
            .expect("a document of one step");
        let report = with_engine(|context| steps.run_frame(&Inputs::new(), &frame, context));
        let report = match report {
            Ok(report) => report,
            Err(error) => return Said::BeforeRows(error.to_string()),
        };
        frame = match report.output() {
            Some(output) => output,
            None => return Said::BeforeRows("a step is refused".to_owned()),
        };
    }
    let native = fixture_engine()
        .frame_native(&frame)
        .expect("a frame of this engine")
        .clone();
    said_of(native, asked, engine)
}

/// The scan of `path` as Python's `pl.scan_parquet(path, glob=False, ...)` builds it with
/// `given`, which the harness writes apart from the builder of the adapter.
fn python_scan(path: &str, given: Given) -> Result<LazyFrame, String> {
    // The binding converts each integer to its unsigned type, and raises where it cannot.
    let out_of_range = |name: &str| format!("{name} is out of range for its unsigned type");
    let pre_slice = given
        .n_rows
        .map(|n_rows| usize::try_from(n_rows).map(|len| Slice::from((0_i64, len))))
        .transpose()
        .map_err(|_| out_of_range("n_rows"))?;
    // Python's wrapper passes the offset only beside a name.
    let row_index = given
        .row_index_name
        .map(|name| {
            IdxSize::try_from(given.row_index_offset.unwrap_or(0)).map(|offset| RowIndex {
                name: name.into(),
                offset,
            })
        })
        .transpose()
        .map_err(|_| out_of_range("row_index_offset"))?;
    // A Python `dict` keeps the place of a key's first entry and the value of its last.
    let schema = given.schema.map(|columns| {
        let mut schema = Schema::default();
        for (name, word) in columns {
            let dtype = match *word {
                "Int64" => DataType::Int64,
                "String" => DataType::String,
                other => unreachable!("no schema of the grid has the dtype {other}"),
            };
            schema.insert((*name).into(), dtype);
        }
        Arc::new(schema)
    });
    let options = ParquetOptions {
        schema,
        parallel: ParallelStrategy::Auto,
        low_memory: false,
        use_statistics: true,
        decryption: None,
    };
    let scan = UnifiedScanArgs {
        hive_options: HiveOptions {
            enabled: None,
            hive_start_idx: 0,
            schema: None,
            try_parse_dates: true,
        },
        cache: true,
        glob: false,
        pre_slice,
        row_index,
        missing_columns_policy: match given.missing_columns {
            Some("insert") => MissingColumnsPolicy::Insert,
            _ => MissingColumnsPolicy::Raise,
        },
        extra_columns_policy: match given.extra_columns {
            Some("ignore") => ExtraColumnsPolicy::Ignore,
            _ => ExtraColumnsPolicy::Raise,
        },
        ..UnifiedScanArgs::default()
    };
    let sources = ScanSources::Paths(vec![PlRefPath::new(path)].into());
    DslBuilder::scan_parquet(sources, options, scan)
        .map(|plan| plan.build().into())
        .map_err(|error| ask::first_line(&error.to_string()))
}

/// What Polars says of the same cell, by `scan`, the scan of the harness of its path.
pub(super) fn polars_says(
    scan: Result<LazyFrame, String>,
    after: After,
    column: &str,
    asked: Asked,
    engine: Engine,
) -> Said {
    let scan = match scan {
        Ok(scan) => scan,
        Err(words) => return Said::BeforeRows(words),
    };
    let steps = Document::read(&document(after.steps(column)), TimeZonePolicy::Validate)
        .expect("a document");
    let tables = |_: &str| None;
    match ask::plan_of(steps.steps(), scan, Connected::tables(&tables)) {
        Ok(frame) => said_of(frame, asked, engine),
        Err(words) => Said::BeforeRows(words),
    }
}

/// What became of a cell.
#[derive(Debug, Clone)]
pub(super) enum Read {
    BothAllow,
    BothRefuse,
    DageistRefusesOnly(String),
    PolarsRefusesOnly(String),
    /// Both answer, and not alike: another schema or rows, or a refusal at another stage.
    Differ(String),
    PolarsPanicked(String),
    Unbuildable(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    BothAllow,
    BothRefuse,
    DageistRefusesOnly,
    PolarsRefusesOnly,
    Differ,
    PolarsPanicked,
    Unbuildable,
}

impl grid::Kind for Kind {
    const ALL: &'static [Self] = &[
        Self::BothAllow,
        Self::BothRefuse,
        Self::DageistRefusesOnly,
        Self::PolarsRefusesOnly,
        Self::Differ,
        Self::PolarsPanicked,
        Self::Unbuildable,
    ];

    fn words(self) -> &'static str {
        match self {
            Self::BothAllow => "both allow",
            Self::BothRefuse => "both refuse",
            Self::DageistRefusesOnly => "dageist refuses only",
            Self::PolarsRefusesOnly => "Polars refuses only",
            Self::Differ => "the answers differ",
            Self::PolarsPanicked => "Polars panicked",
            Self::Unbuildable => "unbuildable",
        }
    }

    fn is_agreed(self) -> bool {
        matches!(self, Self::BothAllow | Self::BothRefuse)
    }

    fn is_judged(self) -> bool {
        self != Self::Unbuildable
    }
}

impl grid::Outcome for Read {
    type Kind = Kind;

    fn kind(&self) -> Kind {
        match self {
            Self::BothAllow => Kind::BothAllow,
            Self::BothRefuse => Kind::BothRefuse,
            Self::DageistRefusesOnly(_) => Kind::DageistRefusesOnly,
            Self::PolarsRefusesOnly(_) => Kind::PolarsRefusesOnly,
            Self::Differ(_) => Kind::Differ,
            Self::PolarsPanicked(_) => Kind::PolarsPanicked,
            Self::Unbuildable(_) => Kind::Unbuildable,
        }
    }

    fn said(&self) -> String {
        match self {
            Self::BothAllow | Self::BothRefuse => String::new(),
            Self::DageistRefusesOnly(words) => format!("dageist: {words}; Polars allows it"),
            Self::PolarsRefusesOnly(words) => format!("Polars: {words}; dageist allows it"),
            Self::Differ(words) | Self::Unbuildable(words) => words.clone(),
            Self::PolarsPanicked(words) => format!("Polars panicked: {words}"),
        }
    }
}

pub(super) fn compared(dageist: Said, polars: Said) -> Read {
    match (dageist, polars) {
        (
            Said::Given {
                schema: ours,
                rows: our_rows,
            },
            Said::Given {
                schema: theirs,
                rows: their_rows,
            },
        ) => {
            if ours != theirs {
                Read::Differ(format!("the schema {ours:?}, and Polars gives {theirs:?}"))
            } else {
                match (our_rows, their_rows) {
                    (Some(ours), Some(theirs)) if !ours.equals_missing(&theirs) => {
                        Read::Differ(format!("the rows {ours}, and Polars gives {theirs}"))
                    }
                    _ => Read::BothAllow,
                }
            }
        }
        (Said::BeforeRows(_), Said::BeforeRows(_)) | (Said::AtRows(_), Said::AtRows(_)) => {
            Read::BothRefuse
        }
        (Said::BeforeRows(ours), Said::AtRows(theirs))
        | (Said::AtRows(ours), Said::BeforeRows(theirs)) => Read::Differ(format!(
            "dageist refuses at one stage: {ours}; Polars at another: {theirs}"
        )),
        (Said::BeforeRows(words) | Said::AtRows(words), Said::Given { .. }) => {
            Read::DageistRefusesOnly(words)
        }
        (Said::Given { .. }, Said::BeforeRows(words) | Said::AtRows(words)) => {
            Read::PolarsRefusesOnly(words)
        }
    }
}

#[derive(Default)]
struct Point {
    contents: Option<Contents>,
    asking: Option<Asking>,
    after: Option<After>,
    asked: Option<Asked>,
    engine: Option<Engine>,
}

fn files() -> Choices<Contents> {
    Choices::of(
        "file",
        Contents::ALL.map(|contents| (contents.label(), contents)),
    )
}

fn calls() -> Choices<Asking> {
    leaving_paths_out(Choices::of(
        "call",
        askings().into_iter().map(|asking| (asking.label(), asking)),
    ))
}

/// The axis of the calls `calls`, with the forms of a path that no grid of a reader crosses.
pub(super) fn leaving_paths_out<V>(calls: Choices<V>) -> Choices<V> {
    calls
        .leave_out(
            "`~/...`, `~user/...` and a URL of cloud storage",
            "Python reads a first part `~` or `~user` in a home folder, outside the folder of the \
             run, and a URL of cloud storage names no file of the run; the catalogue's path table \
             and the editor's tests hold the rule that refuses each",
        )
        .leave_out(
            "a relative path without a workspace",
            "Polars has no folder of a workspace, so the cell has no side of Polars; the editor's \
             tests hold the rule that refuses it",
        )
        .leave_out(
            "a FIFO, a device or a socket",
            "a scan of Polars by its path may not end on one; the adapter's tests hold that the \
             engine refuses each before Polars is asked",
        )
}

pub(super) fn afters() -> Choices<After> {
    Choices::of(
        "step",
        [
            ("none", After::Nothing),
            ("head", After::Head),
            ("tail", After::Tail),
            ("len()", After::Len),
            ("a column", After::Column),
            ("filter", After::Filter),
        ],
    )
}

pub(super) fn asks() -> Choices<Asked> {
    Choices::of(
        "asked",
        [("the schema", Asked::Schema), ("the rows", Asked::Rows)],
    )
}

/// The forms of a path that dageist refuses and Polars reads, each with the words of the rule
/// that refuses it and why dageist and Polars differ.
pub(super) const REFUSED_PATHS: [(&[&str], &str, &str); 6] = [
    (
        &["a `.` part", "an empty part"],
        "A relative path must be names joined by `/`",
        "dageist takes a relative path written one way, and Polars reads the file that a `.` or an \
         empty part leads to",
    ),
    (
        &["a `..` part", "an absolute path with a `..` part"],
        "A path must have no `..` part",
        "dageist refuses a `..` part, whose file the text does not say after a link, and Polars \
         reads it",
    ),
    (
        &["a `file:` URL"],
        "A path must name a local file",
        "dageist takes no URL, and Polars reads the file that a `file:` URL names",
    ),
    (
        &["a name that begins with `~`"],
        "A path must not begin with `~`",
        "dageist takes no path that begins with `~`, and Polars, asked for the file by its \
         absolute path, reads a name that begins with `~` as the file of that name",
    ),
    (
        &["a name with `:`"],
        "A path must name a local file",
        "dageist takes `ab:` for a scheme of a URL, and Polars, asked for the file by its \
         absolute path, reads the local file of that name",
    ),
    (
        &["the folder of the file"],
        "a reader reads one regular file",
        "a reader reads one file, and Polars reads each file of a folder",
    ),
];

/// The lines of the forms of a path that dageist refuses where Polars answers, on the files
/// `readable`.
pub(super) fn known_of_a_path(readable: &[&'static str]) -> Vec<Known<Kind>> {
    REFUSED_PATHS
        .iter()
        .map(|&(forms, rule, reason)| {
            Known::new(
                Kind::DageistRefusesOnly,
                Pattern::new()
                    .has_one_of("call", forms.iter().copied())
                    .one_of("file", readable.iter().copied()),
                reason,
            )
            .saying(rule)
        })
        .collect()
}

/// The lines of the forms of a path that dageist refuses before the rows where Polars refuses
/// only the rows of one of `files`, which it cannot decode.
pub(super) fn known_of_a_path_refused_at_the_rows(files: &[&'static str]) -> Vec<Known<Kind>> {
    REFUSED_PATHS
        .iter()
        .map(|&(forms, rule, _)| {
            Known::new(
                Kind::Differ,
                Pattern::new()
                    .has_one_of("call", forms.iter().copied())
                    .one_of("file", files.iter().copied())
                    .one_of("asked", ["the rows"]),
                "dageist refuses the path before the rows, and Polars refuses only the rows, of a \
                 file that it cannot decode",
            )
            .saying(rule)
        })
        .collect()
}

/// The label part of the call that gives [`EXACT`] as its `schema`, which each form of a path is
/// crossed with.
const EXACT_PART: &str = "schema={n: Int64; s: String}";

/// The files that Polars cannot read, and whose schema it gives from a `schema` alone.
const BROKEN: [&str; 3] = ["an empty file", "another format", "a cut file"];

/// The files whose rows Polars refuses by [`EXACT`]: the [`BROKEN`] ones, and the one with a
/// column that the schema lacks. A file with no row gives no row, whatever its columns are.
const ROWS_REFUSED_BY_EXACT: [&str; 4] = [
    "an empty file",
    "another format",
    "a cut file",
    "a column named `index`",
];

/// The lines of the forms of a path that are crossed with a `schema`, where Polars answers from
/// the schema what dageist refuses.
fn known_of_a_path_with_a_schema() -> Vec<Known<Kind>> {
    let refused_forms: [(&[&str], &str); 7] = [
        (
            &["a `.` part", "an empty part"],
            "A relative path must be names joined by `/`",
        ),
        (
            &["a `..` part", "an absolute path with a `..` part"],
            "A path must have no `..` part",
        ),
        (&["a `file:` URL"], "A path must name a local file"),
        (
            &["a name that begins with `~`"],
            "A path must not begin with `~`",
        ),
        (&["a name with `:`"], "A path must name a local file"),
        (
            &["the folder of the file"],
            "a reader reads one regular file",
        ),
        (&["an empty path"], "A path must not be empty"),
    ];
    let mut lines = Vec::new();
    for (forms, rule) in refused_forms {
        let pattern = |files: &[&str]| {
            Pattern::new()
                .has_one_of("call", forms.iter().copied())
                .has_one_of("call", [EXACT_PART])
                .one_of("file", files.iter().copied())
        };
        // An empty path names no file of the cell, so each file is the same there.
        let (given, refused): (&[&str], &[&str]) = if forms == ["an empty path"] {
            (&[], &[])
        } else {
            (&BROKEN, &ROWS_REFUSED_BY_EXACT)
        };
        let of = |kind, files: &[&str], reason| {
            let pattern = if files.is_empty() {
                Pattern::new()
                    .has_one_of("call", forms.iter().copied())
                    .has_one_of("call", [EXACT_PART])
            } else {
                pattern(files)
            };
            Known::new(kind, pattern, reason).saying(rule)
        };
        // In a folder, Polars answers for the rows of an empty file too: it skips that file.
        let answered = if forms == ["the folder of the file"] {
            "dageist refuses the path, and with `schema` Polars gives the schema of the folder \
             without reading a file; it skips an empty file there and gives no row"
        } else {
            "dageist refuses the path, and with `schema` Polars gives the schema of it without \
             reading a file"
        };
        lines.push(of(Kind::DageistRefusesOnly, given, answered));
        lines.push(of(
            Kind::Differ,
            refused,
            "dageist refuses the path before the rows, and with `schema` Polars refuses only the \
             rows of what it cannot read by the schema",
        ));
    }
    let missing = || {
        Pattern::new()
            .has_one_of("call", ["no file"])
            .has_one_of("call", [EXACT_PART])
    };
    lines.push(
        Known::new(
            Kind::DageistRefusesOnly,
            missing(),
            "a missing file is a problem of the node, since dageist opens the file before it asks \
             for a schema, and with `schema` Polars gives the schema without opening it",
        )
        .saying("No such file"),
    );
    lines.push(
        Known::new(
            Kind::Differ,
            missing(),
            "dageist refuses a missing file when it opens it, and with `schema` Polars refuses it \
             only at the rows",
        )
        .saying("No such file"),
    );
    lines
}

/// The lines of the rules on the arguments of a reader that Polars does not check.
fn known_of_the_arguments() -> Vec<Known<Kind>> {
    let twice = || Pattern::new().has_one_of("call", ["schema={n: Int64; s: String; n: Int64}"]);
    let index_of_schema = || {
        Pattern::new()
            .has_one_of(
                "call",
                [
                    "row_index_name=\"n\"",
                    "row_index_name=\"s\"",
                    "row_index_name=\"y\"",
                ],
            )
            .contains_one_of("call", ["schema="])
    };
    vec![
        Known::new(
            Kind::DageistRefusesOnly,
            twice(),
            "a Python `dict` holds a key once, so Python cannot pass a `schema` that names a column \
             twice; Polars, asked of the `dict` that keeps the last dtype, answers",
        )
        .saying("must name each column once, as a Python `dict` holds a key once"),
        Known::new(
            Kind::Differ,
            twice(),
            "dageist refuses a column that `schema` names twice before the rows, and Polars, asked \
             of the `dict` that keeps the last dtype, refuses the rows of a file that it cannot \
             read by it",
        )
        .saying("must name each column once, as a Python `dict` holds a key once"),
        Known::new(
            Kind::DageistRefusesOnly,
            index_of_schema(),
            "Polars does not check a row index named as a column of `schema`: it puts the row index \
             in the place of that column and gives the schema, and it gives the rows where no column \
             of the file is then left over, as with `extra_columns` at `ignore`, a file with no row \
             or a key that the file lacks; a Polars bug candidate (#292)",
        )
        .saying("must not be a column of `schema`"),
        Known::new(
            Kind::Differ,
            index_of_schema(),
            "dageist refuses a row index named as a column of `schema` before the rows, and Polars \
             refuses only the rows: the column of the file is then an extra one, or the file cannot \
             be read",
        )
        .saying("must not be a column of `schema`"),
    ]
}

fn known() -> Vec<Known<Kind>> {
    let mut lines = known_of_a_path(&[
        "rows",
        "a header alone",
        "no column",
        "nulls",
        "a column named `index`",
    ]);
    lines.extend(known_of_a_path_with_a_schema());
    lines.extend(known_of_the_arguments());
    lines
}

/// The path that a cell's reader reads, and what Python reads it as, written once for each file
/// and form before a cell is judged.
fn fixtures(folder: &Folder) -> HashMap<(&'static str, &'static str), Arc<Written>> {
    let mut written = HashMap::new();
    let rows = Contents::Rows.parquet();
    for (number, (contents, form)) in Contents::ALL
        .into_iter()
        .flat_map(|contents| Form::ALL.map(|form| (contents, form)))
        .enumerate()
    {
        written.insert(
            (contents.label(), form.label()),
            Arc::new(write_cell(
                folder,
                number,
                &contents.parquet(),
                &rows,
                "parquet",
                form,
            )),
        );
    }
    written
}

#[test]
fn every_parquet_file_a_reader_reads_is_what_polars_reads() {
    let folder = Folder::new(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "reader-scan-parquet",
    )
    .expect("a folder of this run");
    let written = fixtures(&folder);
    let verdicts = Grid::<Point>::new("reader-scan-parquet")
        .axis(files(), |point, contents| point.contents = Some(*contents))
        .axis(calls(), |point, asking| point.asking = Some(*asking))
        .axis(afters(), |point, after| point.after = Some(*after))
        .axis(asks(), |point, asked| point.asked = Some(*asked))
        .axis(axes::engines(), |point, engine| {
            point.engine = Some(*engine);
        })
        .judge(|point| {
            let contents = point.contents.expect("a file");
            let Asking { form, given } = point.asking.expect("a call");
            let after = point.after.expect("a step");
            let asked = point.asked.expect("what is asked");
            let engine = point.engine.expect("an engine");
            let cell = &written[&(contents.label(), form.label())];
            if cell.read.as_deref().is_some_and(|read| !folder.holds(read)) {
                return Judged::new(Read::Unbuildable(OUTSIDE.to_owned()))
                    .second_judge(parity::unwired());
            }
            let outcome = panics::watch(|| {
                compared(
                    dageist_says(cell, &given.call(&cell.text), after, "n", asked, engine),
                    polars_says(python_scan(&cell.python, given), after, "n", asked, engine),
                )
            })
            .unwrap_or_else(|panic| Read::PolarsPanicked(panic.message().to_owned()));
            Judged::new(outcome).second_judge(parity::unwired())
        });
    verdicts.assert_agree(&known(), 20_000);
}
