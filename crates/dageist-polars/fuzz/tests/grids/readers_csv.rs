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
//!   comment lines, bytes that are not UTF-8, compressed bytes, other formats and a column named as
//!   the row index;
//! - the call of the reader. Its path has each form of the grid of `polars.scan_parquet`. The
//!   absolute path is crossed with each parameter at its edges, and with the pairs of parameters
//!   that Polars reads together: the two counts of lines, a count of lines beside `comment_prefix`,
//!   `has_header` or `raise_if_empty`, `raise_if_empty` beside `has_header` or an empty
//!   `comment_prefix`, `n_rows` beside a row index and `comment_prefix`, the bytes beside each
//!   other, and `ignore_errors` beside `encoding`, `truncate_ragged_lines` or an empty
//!   `quote_char`;
//! - no step, or a step after the reader: `head`, `tail`, a `select` of `len()`, which counts the
//!   lines and parses no field, a `select` of a column and a `filter`;
//! - what is asked: the schema or the rows.
//!
//! The harness writes what Python's wrapper and binding make of each argument apart from the
//! builder of the adapter, into the options that Polars' reader of CSV holds.
//!
//! What the axes leave out, and why, each on its axis and named in the tally: the forms of a path
//! that the grid of `polars.scan_parquet` leaves out, and the parameters that `scan_csv` holds at
//! their defaults, each refused for any argument.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use dageist_engine_contract::{Call, NamedArgument, Value};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::axes;
use dageist_polars_fuzz::files::{CsvContents, Folder, OUTSIDE};
use dageist_polars_fuzz::{panics, parity};
use polars::prelude::{
    CastColumnsPolicy, CommentPrefix, CsvEncoding, CsvParseOptions, CsvReadOptions, DslBuilder,
    Engine, ExtraColumnsPolicy, HiveOptions, IdxSize, LazyFrame, MissingColumnsPolicy, PlRefPath,
    RowIndex, ScanSources, Slice, UnifiedScanArgs,
};

use super::readers::{
    After, Asked, Form, Kind, REFUSED_PATHS, Read, Written, afters, asks, compared, dageist_says,
    known_of_a_path, leaving_paths_out, polars_says, write_cell,
};

/// The argument that a cell gives a parameter beside `source`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arg {
    /// A Boolean, or Python's `None`.
    Boolean(Option<bool>),
    String(&'static str),
    Integer(i64),
    /// A word of a choice.
    Choice(&'static str),
}

impl Arg {
    fn value(self) -> Value {
        match self {
            Self::Boolean(flag) => Value::Boolean(flag),
            Self::String(string) => Value::String(string.to_owned()),
            Self::Integer(integer) => Value::Integer(integer),
            Self::Choice(word) => Value::Choice(word.to_owned()),
        }
    }

    /// The part of the label of a cell that names the argument of `parameter`.
    fn part(self, parameter: &str) -> String {
        match self {
            Self::Boolean(Some(true)) => format!("{parameter}=True"),
            Self::Boolean(Some(false)) => format!("{parameter}=False"),
            Self::Boolean(None) => format!("{parameter}=None"),
            Self::String(string) => format!("{parameter}={string:?}"),
            Self::Integer(integer) => format!("{parameter}={integer}"),
            Self::Choice(word) => format!("{parameter}={word}"),
        }
    }
}

/// What a cell gives its reader beside `source`.
type Given = Vec<(&'static str, Arg)>;

/// The largest offset at which the three rows of a file have a row index each: their offset and
/// their count of rows fit a `UInt32`.
const LAST_OFFSET: i64 = 4_294_967_292;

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
    given.extend(pairs());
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
fn python_scan(path: &str, given: &Given) -> Result<LazyFrame, String> {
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
    let quote_char = string("quote_char").unwrap_or("\"");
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
    let count = |parameter: &str| match argument(parameter) {
        Some(Arg::Integer(count)) => usize::try_from(count)
            .map(Some)
            .map_err(|_| format!("{parameter} is out of range for its unsigned type")),
        _ => Ok(None),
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
        null_values: None,
        missing_is_null: true,
        // `extra_columns` stays at `raise`.
        truncate_ragged_lines: or_computed("truncate_ragged_lines", false),
        comment_prefix,
        try_parse_dates: false,
        decimal_comma: false,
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
        infer_schema_length: Some(100),
        // `schema` stays at `None`.
        raise_if_empty: or_computed("raise_if_empty", true),
        ignore_errors: boolean("ignore_errors", false)?,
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
        missing_columns_policy: MissingColumnsPolicy::Raise,
        extra_columns_policy: ExtraColumnsPolicy::Raise,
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
        "the parameters that name, type and fill the columns, and each parameter that the entry \
         holds",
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
const REFUSED_AT_THE_ROWS: [CsvContents; 12] = [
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

fn known() -> Vec<Known<Kind>> {
    let mut lines = known_of_the_paths();
    lines.extend(known_of_the_arguments());
    lines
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
            let outcome = panics::watch(|| {
                compared(
                    dageist_says(cell, &asking.call(&cell.text), after, asked, engine),
                    polars_says(
                        python_scan(&cell.python, &asking.given),
                        after,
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
