//! The files that the grids of the reader entries read, made in a folder of their own for each run
//! of a grid.
//!
//! A grid writes each file of a cell into the [`Folder`] of its run and asks Polars to read a path
//! that names a file only where [`Folder::holds`] it. A path outside the folder names a file of the
//! machine that the run did not make, so a cell of such a path is not built, with the words of
//! [`OUTSIDE`].
//!
//! [`Contents`] are the files that a grid of the Parquet reader crosses, [`CsvContents`] those
//! that a grid of the CSV reader crosses, [`IpcContents`] those of the IPC reader,
//! [`LineContents`] those of the reader of lines and [`NdjsonContents`] and [`NdjsonValues`] those
//! of the reader of JSON lines, each of a few rows or of the rows from which Polars infers the
//! dtypes. The caller gives the folder in which a run makes its own: an integration test gives
//! `CARGO_TARGET_TMPDIR`.
//!
//! No file of these lists ends the process of a run. An IPC file that states a length too large to
//! allocate can end the process, so each damaged IPC file is one that Polars refuses or reads
//! without a wrong length. A line of JSON with objects nested a few hundred deep can end it too, so
//! no file of JSON lines of this module nests past [`DEEPEST_NESTING`]. The tests of this module
//! hold both.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use polars::datatypes::extension::get_extension_type_or_generic;
use polars::prelude::{
    Categories, Column, CompatLevel, DataFrame, DataType, IntoSeries, IpcCompression,
    IpcStreamWriter, IpcWriter, ListChunked, NamedFrom, ParquetWriter, SerWriter, Series,
    StructChunked, df,
};

use crate::dtype_samples::dtype_samples;
use crate::world::World;

/// Why a cell whose path is outside the folder of its run is not built.
pub const OUTSIDE: &str = "Polars is not asked to read a path outside the folder of the run";

/// The folder of one run of a grid, with every file that the run makes. The folder is removed when
/// the value is dropped.
#[derive(Debug)]
pub struct Folder {
    path: PathBuf,
}

impl Folder {
    /// Makes the empty folder of the run `run` in `parent`. The folder is named after the run and
    /// the process, so that two runs at one time do not share it, and its path is canonical.
    ///
    /// # Errors
    ///
    /// When the folder cannot be made or emptied.
    pub fn new(parent: &Path, run: &str) -> io::Result<Self> {
        let path = parent.join(format!("{run}-{}", std::process::id()));
        if path.exists() {
            fs::remove_dir_all(&path)?;
        }
        fs::create_dir_all(&path)?;
        Ok(Self {
            path: path.canonicalize()?,
        })
    }

    /// The canonical path of the folder.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Writes `bytes` to the file `name`, a relative path inside the folder, with the folders on
    /// its way, and gives the path of the file.
    ///
    /// # Errors
    ///
    /// When `name` leaves the folder, or the file cannot be written.
    pub fn write(&self, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        let path = self.path.join(name);
        if !self.holds(&path) {
            return Err(io::Error::other(format!("`{name}` leaves the folder")));
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, bytes)?;
        Ok(path)
    }

    /// Whether `path` names the folder or a place inside it: an absolute path that begins with the
    /// path of the folder, and whose `..` parts stay inside it. The folder holds no link, so the
    /// parts of the path say where it leads.
    #[must_use]
    pub fn holds(&self, path: &Path) -> bool {
        let Ok(inside) = path.strip_prefix(&self.path) else {
            return false;
        };
        let mut depth = 0_usize;
        for part in inside.components() {
            match part {
                Component::Normal(_) => depth += 1,
                Component::CurDir => {}
                Component::ParentDir => match depth.checked_sub(1) {
                    Some(left) => depth = left,
                    None => return false,
                },
                Component::Prefix(_) | Component::RootDir => return false,
            }
        }
        true
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // A folder that stays is under the folder of the build, which the next run of the same
        // process empties.
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// What a file of a grid of reader entries holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contents {
    /// Three rows of an `Int64` column `n` and a `String` column `s`.
    Rows,
    /// The columns of [`Rows`](Self::Rows) with no row.
    HeaderAlone,
    /// No column and no row.
    NoColumn,
    /// The columns of [`Rows`](Self::Rows) with nulls in each.
    Nulls,
    /// No byte.
    Empty,
    /// A file of another format: CSV text.
    OtherFormat,
    /// The first half of the bytes of [`Rows`](Self::Rows).
    Cut,
    /// The rows of [`Rows`](Self::Rows) and a third column, `index`, which a row index can name.
    IndexColumn,
}

impl Contents {
    /// Every kind of contents.
    pub const ALL: [Self; 8] = [
        Self::Rows,
        Self::HeaderAlone,
        Self::NoColumn,
        Self::Nulls,
        Self::Empty,
        Self::OtherFormat,
        Self::Cut,
        Self::IndexColumn,
    ];

    /// The label of the contents on an axis.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rows => "rows",
            Self::HeaderAlone => "a header alone",
            Self::NoColumn => "no column",
            Self::Nulls => "nulls",
            Self::Empty => "an empty file",
            Self::OtherFormat => "another format",
            Self::Cut => "a cut file",
            Self::IndexColumn => "a column named `index`",
        }
    }

    /// The bytes of a Parquet file of these contents.
    #[must_use]
    pub fn parquet(self) -> Vec<u8> {
        match self {
            Self::Rows => parquet(rows()),
            Self::HeaderAlone => parquet(rows().clear()),
            Self::NoColumn => parquet(DataFrame::empty()),
            Self::Nulls => parquet(nulls()),
            Self::Empty => Vec::new(),
            Self::OtherFormat => b"n,s\n1,a\n2,b\n".to_vec(),
            Self::Cut => {
                let mut bytes = parquet(rows());
                bytes.truncate(bytes.len() / 2);
                bytes
            }
            Self::IndexColumn => parquet(index_column()),
        }
    }
}

fn rows() -> DataFrame {
    df!("n" => [1_i64, 2, 3], "s" => ["a", "b", "c"]).expect("columns of three rows")
}

fn index_column() -> DataFrame {
    df!("n" => [1_i64, 2, 3], "s" => ["a", "b", "c"], "index" => [10_i64, 20, 30])
        .expect("columns of three rows")
}

fn nulls() -> DataFrame {
    DataFrame::new(
        3,
        vec![
            Column::new("n".into(), [Some(1_i64), None, Some(3)]),
            Column::new("s".into(), [None, Some("b"), None])
                .cast(&DataType::String)
                .expect("a column of strings"),
        ],
    )
    .expect("columns of three rows")
}

/// The bytes of the Parquet file that Polars writes of `table`.
#[must_use]
pub fn parquet(mut table: DataFrame) -> Vec<u8> {
    let mut bytes = Vec::new();
    ParquetWriter::new(&mut bytes)
        .finish(&mut table)
        .expect("Polars writes a table of a few rows to memory");
    bytes
}

/// The rows of [`CsvContents::Rows`].
const CSV_ROWS: &[u8] = b"n,s\n1,a\n2,b\n3,c\n";

/// `gzip.compress` of [`CSV_ROWS`] with `mtime=0`, as Python gives it.
const GZIP: &[u8] = &[
    0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0xff, 0xcb, 0xd3, 0x29, 0xe6, 0x32, 0xd4,
    0x49, 0xe4, 0x32, 0xd2, 0x49, 0xe2, 0x32, 0xd6, 0x49, 0xe6, 0x02, 0x00, 0xb9, 0x5d, 0xad, 0x81,
    0x10, 0x00, 0x00, 0x00,
];

/// Two gzip members, the first of the first two lines of [`CSV_ROWS`] and the second of the last
/// two, as `gzip.compress` with `mtime=0` gives each.
const GZIP_MEMBERS: &[u8] = &[
    0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0xff, 0xcb, 0xd3, 0x29, 0xe6, 0x32, 0xd4,
    0x49, 0xe4, 0x02, 0x00, 0x7e, 0xca, 0xab, 0x8a, 0x08, 0x00, 0x00, 0x00, 0x1f, 0x8b, 0x08, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x02, 0xff, 0x33, 0xd2, 0x49, 0xe2, 0x32, 0xd6, 0x49, 0xe6, 0x02, 0x00,
    0xc0, 0x57, 0x97, 0xd8, 0x08, 0x00, 0x00, 0x00,
];

/// `zlib.compress` of [`CSV_ROWS`], as Python gives it.
const ZLIB: &[u8] = &[
    0x78, 0x9c, 0xcb, 0xd3, 0x29, 0xe6, 0x32, 0xd4, 0x49, 0xe4, 0x32, 0xd2, 0x49, 0xe2, 0x32, 0xd6,
    0x49, 0xe6, 0x02, 0x00, 0x20, 0x06, 0x03, 0x76,
];

/// `compression.zstd.compress` of [`CSV_ROWS`], as Python gives it.
const ZSTD: &[u8] = &[
    0x28, 0xb5, 0x2f, 0xfd, 0x20, 0x10, 0x81, 0x00, 0x00, 0x6e, 0x2c, 0x73, 0x0a, 0x31, 0x2c, 0x61,
    0x0a, 0x32, 0x2c, 0x62, 0x0a, 0x33, 0x2c, 0x63, 0x0a,
];

/// The count of rows from which `scan_csv` infers the dtypes by default.
const INFERRED_ROWS: usize = 100;

/// What a file of a grid of the CSV reader holds. Where a variant names no other columns, its
/// columns are `n` and `s`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CsvContents {
    /// Three rows.
    Rows,
    /// The line of the names with no row.
    HeaderAlone,
    /// The line of the names with no line end.
    HeaderWithoutALineEnd,
    /// No byte.
    Empty,
    /// A byte order mark and no other byte.
    ByteOrderMarkAlone,
    /// Two empty lines.
    BlankLinesAlone,
    /// Two empty lines before the names.
    BlankLinesBeforeTheHeader,
    /// Empty lines between the rows and after them.
    BlankLinesAfterTheHeader,
    /// Nulls in each column, one field a quoted empty string.
    Nulls,
    /// Rows whose last line has no line end.
    NoLastLineEnd,
    /// Lines that end with `\r\n`.
    CrlfLineEnds,
    /// Lines that end with `\r` alone.
    CrLineEnds,
    /// A byte order mark before the rows.
    ByteOrderMark,
    /// A byte order mark after an empty line.
    ByteOrderMarkAfterABlankLine,
    /// A line with fewer fields than the names.
    ShortLine,
    /// A line with more fields than the names.
    LongLine,
    /// A line that ends with a separator.
    TrailingSeparator,
    /// Fields that quote a separator and a line end.
    QuotedFields,
    /// A line before the names that quotes a line end.
    QuotedLineBeforeTheHeader,
    /// A field whose quote does not close.
    OpenQuote,
    /// A name whose quote does not close.
    OpenQuoteInTheHeader,
    /// A quote inside two fields that no quote begins.
    QuoteInsideAField,
    /// Fields quoted by `'`.
    SingleQuotes,
    /// Fields separated by `;`.
    Semicolons,
    /// Fields separated by tabs.
    Tabs,
    /// Lines that end at `;` alone.
    SemicolonLineEnds,
    /// Lines that begin with `#` and `//` among the rows.
    CommentLines,
    /// The column `a` twice.
    RepeatedName,
    /// The column `a` twice and the name that Polars gives the second.
    ClashingName,
    /// Two columns of empty names.
    EmptyNames,
    /// A value that is not UTF-8.
    NotUtf8,
    /// A name that is not UTF-8.
    NotUtf8InTheHeader,
    /// A column named `index`, which a row index can name.
    IndexColumn,
    /// A column of integers past the rows that infer its dtype, with a value that is none.
    LateValue,
    /// A first name that begins with `x^`, which is how a zlib stream can begin.
    BeginsAsZlib,
    /// [`Rows`](Self::Rows) compressed with gzip.
    Gzip,
    /// [`Rows`](Self::Rows) compressed as two gzip members.
    TwoGzipMembers,
    /// [`Rows`](Self::Rows) compressed with zlib.
    Zlib,
    /// [`Rows`](Self::Rows) compressed with zstd.
    Zstd,
    /// The first half of [`Gzip`](Self::Gzip).
    CutGzip,
    /// The two bytes that begin a gzip stream and no other byte.
    GzipMagic,
    /// A file of another format: Parquet.
    Parquet,
    /// A file of another format: an Arrow IPC file.
    Ipc,
    /// The columns `d`, `t` and `z` of a date, a time and a naive datetime.
    Temporal,
    /// Fields separated by `;`, whose floats have a `,` as their decimal separator.
    DecimalCommas,
    /// Fields that are `NA`, and a quoted empty field.
    NaWords,
    /// Fields separated by `;`, whose floats have a `.` as their decimal separator.
    DotFloats,
}

impl CsvContents {
    /// Every kind of contents.
    pub const ALL: [Self; 47] = [
        Self::Rows,
        Self::HeaderAlone,
        Self::HeaderWithoutALineEnd,
        Self::Empty,
        Self::ByteOrderMarkAlone,
        Self::BlankLinesAlone,
        Self::BlankLinesBeforeTheHeader,
        Self::BlankLinesAfterTheHeader,
        Self::Nulls,
        Self::NoLastLineEnd,
        Self::CrlfLineEnds,
        Self::CrLineEnds,
        Self::ByteOrderMark,
        Self::ByteOrderMarkAfterABlankLine,
        Self::ShortLine,
        Self::LongLine,
        Self::TrailingSeparator,
        Self::QuotedFields,
        Self::QuotedLineBeforeTheHeader,
        Self::OpenQuote,
        Self::OpenQuoteInTheHeader,
        Self::QuoteInsideAField,
        Self::SingleQuotes,
        Self::Semicolons,
        Self::Tabs,
        Self::SemicolonLineEnds,
        Self::CommentLines,
        Self::RepeatedName,
        Self::ClashingName,
        Self::EmptyNames,
        Self::NotUtf8,
        Self::NotUtf8InTheHeader,
        Self::IndexColumn,
        Self::LateValue,
        Self::BeginsAsZlib,
        Self::Gzip,
        Self::TwoGzipMembers,
        Self::Zlib,
        Self::Zstd,
        Self::CutGzip,
        Self::GzipMagic,
        Self::Parquet,
        Self::Ipc,
        Self::Temporal,
        Self::DecimalCommas,
        Self::NaWords,
        Self::DotFloats,
    ];

    /// The label of the contents on an axis.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rows => "rows",
            Self::HeaderAlone => "a header alone",
            Self::HeaderWithoutALineEnd => "a header with no line end",
            Self::Empty => "an empty file",
            Self::ByteOrderMarkAlone => "a byte order mark alone",
            Self::BlankLinesAlone => "blank lines alone",
            Self::BlankLinesBeforeTheHeader => "blank lines before the header",
            Self::BlankLinesAfterTheHeader => "blank lines after the header",
            Self::Nulls => "nulls",
            Self::NoLastLineEnd => "no last line end",
            Self::CrlfLineEnds => "CRLF line ends",
            Self::CrLineEnds => "CR line ends",
            Self::ByteOrderMark => "a byte order mark",
            Self::ByteOrderMarkAfterABlankLine => "a byte order mark after a blank line",
            Self::ShortLine => "a short line",
            Self::LongLine => "a long line",
            Self::TrailingSeparator => "a trailing separator",
            Self::QuotedFields => "quoted separator and line end",
            Self::QuotedLineBeforeTheHeader => "a quoted line before the header",
            Self::OpenQuote => "a quote that does not close",
            Self::OpenQuoteInTheHeader => "a quote that does not close in the header",
            Self::QuoteInsideAField => "a quote inside a field",
            Self::SingleQuotes => "single quotes",
            Self::Semicolons => "semicolons",
            Self::Tabs => "tabs",
            Self::SemicolonLineEnds => "lines that end at `;`",
            Self::CommentLines => "comment lines",
            Self::RepeatedName => "a repeated name",
            Self::ClashingName => "a name that clashes with a renamed one",
            Self::EmptyNames => "empty names",
            Self::NotUtf8 => "bytes that are not UTF-8",
            Self::NotUtf8InTheHeader => "bytes that are not UTF-8 in the header",
            Self::IndexColumn => "a column named `index`",
            Self::LateValue => "a value that does not parse after the inferred rows",
            Self::BeginsAsZlib => "text that begins `x^`",
            Self::Gzip => "gzip",
            Self::TwoGzipMembers => "two gzip members",
            Self::Zlib => "zlib",
            Self::Zstd => "zstd",
            Self::CutGzip => "a cut gzip file",
            Self::GzipMagic => "the two bytes of gzip",
            Self::Parquet => "a Parquet file",
            Self::Ipc => "an IPC file",
            Self::Temporal => "dates and times",
            Self::DecimalCommas => "decimal commas",
            Self::NaWords => "`NA` fields",
            Self::DotFloats => "floats with a dot",
        }
    }

    /// The bytes of a file of these contents.
    #[must_use]
    pub fn bytes(self) -> Vec<u8> {
        let text: &[u8] = match self {
            Self::Rows => CSV_ROWS,
            Self::HeaderAlone => b"n,s\n",
            Self::HeaderWithoutALineEnd => b"n,s",
            Self::Empty => b"",
            Self::ByteOrderMarkAlone => b"\xef\xbb\xbf",
            Self::BlankLinesAlone => b"\n\n",
            Self::BlankLinesBeforeTheHeader => b"\n\nn,s\n1,a\n2,b\n",
            Self::BlankLinesAfterTheHeader => b"n,s\n\n1,a\n\n",
            Self::Nulls => b"n,s\n1,\n,b\n3,\"\"\n",
            Self::NoLastLineEnd => b"n,s\n1,a\n2,b",
            Self::CrlfLineEnds => b"n,s\r\n1,a\r\n2,b\r\n",
            Self::CrLineEnds => b"n,s\r1,a\r2,b\r",
            Self::ByteOrderMark => b"\xef\xbb\xbfn,s\n1,a\n2,b\n",
            Self::ByteOrderMarkAfterABlankLine => b"\n\xef\xbb\xbfn,s\n1,a\n",
            Self::ShortLine => b"n,s\n1,a\n2\n3,c\n",
            Self::LongLine => b"n,s\n1,a\n2,b,c\n3,d\n",
            Self::TrailingSeparator => b"n,s\n1,a,\n2,b\n",
            Self::QuotedFields => b"n,s\n1,\"a,b\"\n2,\"c\nd\"\n",
            Self::QuotedLineBeforeTheHeader => b"\"x\ny\"\nn,s\n1,a\n",
            Self::OpenQuote => b"n,s\n1,\"a\n2,b\n",
            Self::OpenQuoteInTheHeader => b"n,\"s\n1,a\n",
            Self::QuoteInsideAField => b"n,s\n1,x\"y\n2,z\"\n3,w\n",
            Self::SingleQuotes => b"n,s\n1,'a,b'\n2,'c'\n",
            Self::Semicolons => b"n;s\n1;a,b\n2;c\n",
            Self::Tabs => b"n\ts\n1\ta\n2\tb\n",
            Self::SemicolonLineEnds => b"n,s;1,a;2,b;",
            Self::CommentLines => b"#c\nn,s\n//d\n1,a\n# e\n2,b\n",
            Self::RepeatedName => b"a,a\n1,2\n",
            Self::ClashingName => b"a,a,a_duplicated_0\n1,2,3\n",
            Self::EmptyNames => b",\n1,2\n",
            Self::NotUtf8 => b"n,s\n1,\xff\n2,b\n",
            Self::NotUtf8InTheHeader => b"n,\xff\n1,a\n",
            Self::IndexColumn => b"n,s,index\n1,a,10\n2,b,20\n3,c,30\n",
            Self::LateValue => return late_value(),
            Self::BeginsAsZlib => b"x^,s\n1,a\n",
            Self::Gzip => GZIP,
            Self::TwoGzipMembers => GZIP_MEMBERS,
            Self::Zlib => ZLIB,
            Self::Zstd => ZSTD,
            Self::CutGzip => &GZIP[..GZIP.len() / 2],
            Self::GzipMagic => &GZIP[..2],
            Self::Parquet => return parquet(rows()),
            Self::Ipc => return ipc(rows()),
            Self::Temporal => {
                b"d,t,z\n2024-03-05,10:11:12,2024-03-05 10:11:12\n2024-12-31,23:59:59,2024-12-31 23:59:59\n"
            }
            Self::DecimalCommas => b"n;s\n1,5;a\n\"2,5\";b\n",
            Self::NaWords => b"n,s\nNA,a\n2,NA\n3,\"\"\n",
            Self::DotFloats => b"n;s\n1.5;a\n2;b\n",
        };
        text.to_vec()
    }
}

/// A column `n` of integers in the rows from which a CSV reader infers its dtype, and then a value
/// that is none.
fn late_value() -> Vec<u8> {
    let mut bytes = b"n\n".to_vec();
    for _ in 0..INFERRED_ROWS {
        bytes.extend_from_slice(b"1\n");
    }
    bytes.extend_from_slice(b"x\n");
    bytes
}

/// The bytes of the Arrow IPC file that Polars writes of `table`.
fn ipc(table: DataFrame) -> Vec<u8> {
    ipc_of(table, None, None)
}

/// The bytes of the Arrow IPC file that Polars writes of `table` with `compression`, in record
/// batches of `batch_rows` rows where it is given.
fn ipc_of(
    mut table: DataFrame,
    compression: Option<IpcCompression>,
    batch_rows: Option<usize>,
) -> Vec<u8> {
    let mut bytes = Vec::new();
    IpcWriter::new(&mut bytes)
        .with_compression(compression)
        .with_record_batch_size(batch_rows)
        .finish(&mut table)
        .expect("Polars writes a table of a few rows to memory");
    bytes
}

/// The columns of every dtype of Python that Polars writes to an IPC file, so of each but
/// `Object`: each column of the world, a column of each dtype of a document that the world lacks,
/// a list of lists, a list of categoricals, a struct of no field, a `Map` and an extension dtype.
#[must_use]
pub fn every_dtype() -> DataFrame {
    let mut table = World::get().frame().clone();
    let held = |table: &DataFrame, dtype: &DataType| {
        table.columns().iter().any(|column| column.dtype() == dtype)
    };
    let integers = |name: &str| Series::new(name.into(), [Some(1_i64), None, Some(3)]);
    let mut more = Vec::new();
    for sample in dtype_samples() {
        if held(&table, &sample.dtype) {
            continue;
        }
        let name = format!("document {}", sample.word);
        let column = match &sample.dtype {
            DataType::List(inner) if matches!(**inner, DataType::List(_)) => {
                let one = ListChunked::from_iter([Some(Series::new("".into(), [1_i64]))]);
                ListChunked::from_iter([
                    Some(one.clone().into_series()),
                    None,
                    Some(one.into_series()),
                ])
                .into_series()
            }
            DataType::String => Series::new(name.as_str().into(), [Some("a"), None, Some("c")]),
            dtype => integers(&name)
                .cast(dtype)
                .expect("a cast of integers to a dtype of a document"),
        };
        more.push(column.with_name(name.into()));
    }
    let categories = DataType::from_categories(Categories::global());
    more.push(
        ListChunked::from_iter([
            Some(Series::new("".into(), ["a", "b"])),
            None,
            Some(Series::new("".into(), ["a"])),
        ])
        .into_series()
        .with_name("list of categoricals".into())
        .cast(&DataType::List(Box::new(categories)))
        .expect("a list of categoricals"),
    );
    more.push(
        StructChunked::from_series("struct of no field".into(), 3, [].iter())
            .expect("a struct of no field")
            .into_series(),
    );
    more.push(map_column());
    let extension = get_extension_type_or_generic("dageist.example", &DataType::Int64, None);
    more.push(integers("extension").into_extension(extension));
    for column in more {
        table
            .with_column(column.into())
            .expect("a column of three rows with a name of its own");
    }
    table
}

/// A `Map` of strings to integers, of one entry, a null and one entry.
fn map_column() -> Series {
    let keys = Series::new("key".into(), ["a"]);
    let values = Series::new("value".into(), [1_i64]);
    let entry = StructChunked::from_series("".into(), 1, [keys, values].iter())
        .expect("a key and a value")
        .into_series();
    ListChunked::from_iter([Some(entry.clone()), None, Some(entry)])
        .into_series()
        .with_name("map".into())
        .cast(&DataType::Map(
            Box::new(DataType::String),
            Box::new(DataType::Int64),
        ))
        .expect("a list of entries as a map")
}

/// An `Array` of width 0, which Polars writes and cannot read.
fn array_of_width_0() -> DataFrame {
    let lists = ListChunked::from_iter([Some(Series::new_empty("".into(), &DataType::Int64))]);
    let column = lists
        .into_series()
        .with_name("a".into())
        .cast(&DataType::Array(Box::new(DataType::Int64), 0))
        .expect("an Array of width 0");
    DataFrame::new(1, vec![column.into()]).expect("one column of one row")
}

/// The byte order mark of UTF-8.
const BYTE_ORDER_MARK: &[u8] = b"\xef\xbb\xbf";

/// The magic that begins and ends an IPC file.
const IPC_MAGIC: &[u8] = b"ARROW1";

/// What a file of a grid of the IPC reader holds. Where a variant names no other columns, its
/// columns are `n` and `s`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpcContents {
    /// Three rows.
    Rows,
    /// The columns with no row.
    HeaderAlone,
    /// No column and no row.
    NoColumn,
    /// No column and three rows.
    NoColumnOfThreeRows,
    /// Nulls in each column.
    Nulls,
    /// A column named `index`, which a row index can name.
    IndexColumn,
    /// Three rows in three record batches.
    RecordBatches,
    /// Three rows compressed with LZ4.
    Lz4,
    /// Three rows compressed with zstd.
    Zstd,
    /// A column of every dtype of Python that Polars writes and reads back.
    EveryDtype,
    /// The columns of [`EveryDtype`](Self::EveryDtype), compressed with zstd in three record
    /// batches.
    EveryDtypeInBatches,
    /// An `Array` of width 0, which Polars writes and cannot read.
    ArrayOfWidth0,
    /// No byte.
    Empty,
    /// A file of another format: CSV text.
    Csv,
    /// A file of another format: Parquet.
    Parquet,
    /// The rows in the IPC stream format, which has no footer.
    Stream,
    /// A file of another format: a gzip file, of the rows of the CSV reader.
    Gzip,
    /// The first half of the bytes of [`Rows`](Self::Rows).
    Cut,
    /// [`Rows`](Self::Rows) without its last byte.
    LastByteCut,
    /// [`Rows`](Self::Rows) with bytes after it.
    TrailingBytes,
    /// [`Rows`](Self::Rows) after a byte order mark.
    ByteOrderMark,
    /// [`Rows`](Self::Rows) with its first magic overwritten.
    DamagedFirstMagic,
}

impl IpcContents {
    /// Every kind of contents.
    pub const ALL: [Self; 22] = [
        Self::Rows,
        Self::HeaderAlone,
        Self::NoColumn,
        Self::NoColumnOfThreeRows,
        Self::Nulls,
        Self::IndexColumn,
        Self::RecordBatches,
        Self::Lz4,
        Self::Zstd,
        Self::EveryDtype,
        Self::EveryDtypeInBatches,
        Self::ArrayOfWidth0,
        Self::Empty,
        Self::Csv,
        Self::Parquet,
        Self::Stream,
        Self::Gzip,
        Self::Cut,
        Self::LastByteCut,
        Self::TrailingBytes,
        Self::ByteOrderMark,
        Self::DamagedFirstMagic,
    ];

    /// The label of the contents on an axis.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rows => "rows",
            Self::HeaderAlone => "a header alone",
            Self::NoColumn => "no column",
            Self::NoColumnOfThreeRows => "no column of three rows",
            Self::Nulls => "nulls",
            Self::IndexColumn => "a column named `index`",
            Self::RecordBatches => "three record batches",
            Self::Lz4 => "lz4",
            Self::Zstd => "zstd",
            Self::EveryDtype => "every dtype",
            Self::EveryDtypeInBatches => "every dtype in record batches",
            Self::ArrayOfWidth0 => "an Array of width 0",
            Self::Empty => "an empty file",
            Self::Csv => "CSV text",
            Self::Parquet => "a Parquet file",
            Self::Stream => "the IPC stream format",
            Self::Gzip => "gzip",
            Self::Cut => "a cut file",
            Self::LastByteCut => "a file without its last byte",
            Self::TrailingBytes => "bytes after the file",
            Self::ByteOrderMark => "a byte order mark before the file",
            Self::DamagedFirstMagic => "a damaged first magic",
        }
    }

    /// The bytes of a file of these contents.
    #[must_use]
    pub fn bytes(self) -> Vec<u8> {
        match self {
            Self::Rows => ipc(rows()),
            Self::HeaderAlone => ipc(rows().clear()),
            Self::NoColumn => ipc(DataFrame::empty()),
            Self::NoColumnOfThreeRows => ipc(DataFrame::empty_with_height(3)),
            Self::Nulls => ipc(nulls()),
            Self::IndexColumn => ipc(index_column()),
            Self::RecordBatches => ipc_of(rows(), None, Some(1)),
            Self::Lz4 => ipc_of(rows(), Some(IpcCompression::LZ4), None),
            Self::Zstd => ipc_of(rows(), Some(IpcCompression::ZSTD(Default::default())), None),
            Self::EveryDtype => ipc(every_dtype()),
            Self::EveryDtypeInBatches => ipc_of(
                every_dtype(),
                Some(IpcCompression::ZSTD(Default::default())),
                Some(1),
            ),
            Self::ArrayOfWidth0 => ipc(array_of_width_0()),
            Self::Empty => Vec::new(),
            Self::Csv => CSV_ROWS.to_vec(),
            Self::Parquet => parquet(rows()),
            Self::Stream => ipc_stream(rows()),
            Self::Gzip => GZIP.to_vec(),
            Self::Cut => {
                let mut bytes = ipc(rows());
                bytes.truncate(bytes.len() / 2);
                bytes
            }
            Self::LastByteCut => {
                let mut bytes = ipc(rows());
                bytes.pop();
                bytes
            }
            Self::TrailingBytes => [ipc(rows()).as_slice(), b"trailing"].concat(),
            Self::ByteOrderMark => [BYTE_ORDER_MARK, ipc(rows()).as_slice()].concat(),
            Self::DamagedFirstMagic => {
                let mut bytes = ipc(rows());
                bytes[..IPC_MAGIC.len()].fill(b'x');
                bytes
            }
        }
    }
}

/// The bytes of the IPC stream that Polars writes of `table`.
fn ipc_stream(mut table: DataFrame) -> Vec<u8> {
    let mut bytes = Vec::new();
    IpcStreamWriter::new(&mut bytes)
        .with_compat_level(CompatLevel::newest())
        .finish(&mut table)
        .expect("Polars writes a table of a few rows to memory");
    bytes
}

/// What a file of a grid of the reader of lines holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineContents {
    /// Three lines.
    Rows,
    /// Lines of which the last has no line end.
    NoLastLineEnd,
    /// Lines that end with `\r\n`.
    CrlfLineEnds,
    /// Lines that end with `\r` alone.
    CrLineEnds,
    /// No byte.
    Empty,
    /// One line end and no other byte.
    OneLineEnd,
    /// Two line ends and no other byte.
    TwoLineEnds,
    /// Empty lines and lines of spaces among lines.
    BlankLines,
    /// A byte order mark before the lines.
    ByteOrderMark,
    /// A byte order mark and no other byte.
    ByteOrderMarkAlone,
    /// Lines of a NUL, a form feed, U+0085 and U+2028.
    ControlCharacters,
    /// A line that is not UTF-8.
    NotUtf8,
    /// A line of Latin-1.
    Latin1,
    /// Lines of UTF-16.
    Utf16,
    /// Lines compressed with gzip.
    Gzip,
    /// Lines compressed as two gzip members.
    TwoGzipMembers,
    /// Lines compressed with zlib.
    Zlib,
    /// Lines compressed with zstd.
    Zstd,
    /// The first half of [`Gzip`](Self::Gzip).
    CutGzip,
    /// The first half of [`Zstd`](Self::Zstd).
    CutZstd,
    /// [`Gzip`](Self::Gzip) with a byte of its compressed data changed.
    DamagedGzip,
    /// [`Zstd`](Self::Zstd) with the header of its block changed.
    DamagedZstd,
    /// The first half of [`Zlib`](Self::Zlib), which reads with no error in the pinned release.
    CutZlib,
    /// Text that begins `x^`, which is how a zlib stream can begin.
    BeginsAsZlib,
    /// Text that begins with the magic of zstd.
    BeginsAsZstd,
    /// Text that begins `x` and the byte 1, which is how a zlib stream can begin.
    ZlibHeader,
    /// A file of another format: Parquet.
    Parquet,
    /// A file of another format: an Arrow IPC file.
    Ipc,
}

impl LineContents {
    /// Every kind of contents.
    pub const ALL: [Self; 28] = [
        Self::Rows,
        Self::NoLastLineEnd,
        Self::CrlfLineEnds,
        Self::CrLineEnds,
        Self::Empty,
        Self::OneLineEnd,
        Self::TwoLineEnds,
        Self::BlankLines,
        Self::ByteOrderMark,
        Self::ByteOrderMarkAlone,
        Self::ControlCharacters,
        Self::NotUtf8,
        Self::Latin1,
        Self::Utf16,
        Self::Gzip,
        Self::TwoGzipMembers,
        Self::Zlib,
        Self::Zstd,
        Self::CutGzip,
        Self::CutZstd,
        Self::DamagedGzip,
        Self::DamagedZstd,
        Self::CutZlib,
        Self::BeginsAsZlib,
        Self::BeginsAsZstd,
        Self::ZlibHeader,
        Self::Parquet,
        Self::Ipc,
    ];

    /// The label of the contents on an axis.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rows => "rows",
            Self::NoLastLineEnd => "no last line end",
            Self::CrlfLineEnds => "CRLF line ends",
            Self::CrLineEnds => "CR line ends",
            Self::Empty => "an empty file",
            Self::OneLineEnd => "one line end",
            Self::TwoLineEnds => "two line ends",
            Self::BlankLines => "blank lines",
            Self::ByteOrderMark => "a byte order mark",
            Self::ByteOrderMarkAlone => "a byte order mark alone",
            Self::ControlCharacters => "control characters",
            Self::NotUtf8 => "bytes that are not UTF-8",
            Self::Latin1 => "Latin-1",
            Self::Utf16 => "UTF-16",
            Self::Gzip => "gzip",
            Self::TwoGzipMembers => "two gzip members",
            Self::Zlib => "zlib",
            Self::Zstd => "zstd",
            Self::CutGzip => "a cut gzip file",
            Self::CutZstd => "a cut zstd file",
            Self::DamagedGzip => "a damaged gzip file",
            Self::DamagedZstd => "a damaged zstd file",
            Self::CutZlib => "a cut zlib file",
            Self::BeginsAsZlib => "text that begins `x^`",
            Self::BeginsAsZstd => "text that begins with the zstd magic",
            Self::ZlibHeader => "text that begins `x` and byte 1",
            Self::Parquet => "a Parquet file",
            Self::Ipc => "an IPC file",
        }
    }

    /// The bytes of a file of these contents. The compressed files hold the rows of the CSV reader.
    #[must_use]
    pub fn bytes(self) -> Vec<u8> {
        let text: &[u8] = match self {
            Self::Rows => b"a\nb\nc\n",
            Self::NoLastLineEnd => b"a\nb",
            Self::CrlfLineEnds => b"a\r\nb\r\n",
            Self::CrLineEnds => b"a\rb\rc\r",
            Self::Empty => b"",
            Self::OneLineEnd => b"\n",
            Self::TwoLineEnds => b"\n\n",
            Self::BlankLines => b"a\n\n \n\t\nb\n\n",
            Self::ByteOrderMark => b"\xef\xbb\xbfa\nb\n",
            Self::ByteOrderMarkAlone => BYTE_ORDER_MARK,
            Self::ControlCharacters => b"a\0b\n\x0c\n\xc2\x85\n\xe2\x80\xa8\n",
            Self::NotUtf8 => b"a\n\xff\nb\n",
            Self::Latin1 => b"caf\xe9\n",
            Self::Utf16 => b"\xff\xfea\0\n\0",
            Self::Gzip => GZIP,
            Self::TwoGzipMembers => GZIP_MEMBERS,
            Self::Zlib => ZLIB,
            Self::Zstd => ZSTD,
            Self::CutGzip => &GZIP[..GZIP.len() / 2],
            Self::CutZstd => &ZSTD[..ZSTD.len() / 2],
            Self::DamagedGzip => {
                let mut bytes = GZIP.to_vec();
                bytes[GZIP.len() / 2] ^= 0xff;
                return bytes;
            }
            // The byte after the header of the frame begins the header of its one block.
            Self::DamagedZstd => {
                let mut bytes = ZSTD.to_vec();
                bytes[6] ^= 0xff;
                return bytes;
            }
            Self::CutZlib => &ZLIB[..ZLIB.len() / 2],
            Self::BeginsAsZlib => b"x^,s\n1,a\n",
            Self::BeginsAsZstd => b"\x28\xb5\x2f\xfdabc\n",
            Self::ZlibHeader => b"x\x01abc\n",
            Self::Parquet => return parquet(rows()),
            Self::Ipc => return ipc(rows()),
        };
        text.to_vec()
    }
}

/// The deepest that a file of JSON lines of this module nests objects and lists, the object of the
/// line counted.
pub const DEEPEST_NESTING: usize = 4;

/// The rows of [`NdjsonContents::Rows`].
const NDJSON_ROWS: &[u8] = b"{\"n\":1,\"s\":\"a\"}\n{\"n\":2,\"s\":\"b\"}\n{\"n\":3,\"s\":\"c\"}\n";

/// `gzip.compress` of [`NDJSON_ROWS`] with `mtime=0`, as Python gives it.
const NDJSON_GZIP: &[u8] = &[
    0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0xff, 0xab, 0x56, 0xca, 0x53, 0xb2, 0x32,
    0xd4, 0x51, 0x2a, 0x56, 0xb2, 0x52, 0x4a, 0x54, 0xaa, 0xe5, 0xaa, 0x06, 0xf1, 0x8d, 0x20, 0xfc,
    0x24, 0x18, 0xdf, 0x18, 0xc2, 0x4f, 0x06, 0xf2, 0x01, 0x2b, 0x1a, 0x52, 0xf7, 0x30, 0x00, 0x00,
    0x00,
];

/// Two gzip members, the first of the first two lines of [`NDJSON_ROWS`] and the second of the
/// last, as `gzip.compress` with `mtime=0` gives each.
const NDJSON_GZIP_MEMBERS: &[u8] = &[
    0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0xff, 0xab, 0x56, 0xca, 0x53, 0xb2, 0x32,
    0xd4, 0x51, 0x2a, 0x56, 0xb2, 0x52, 0x4a, 0x54, 0xaa, 0xe5, 0xaa, 0x06, 0xf1, 0x8d, 0x20, 0xfc,
    0x24, 0x20, 0x1f, 0x00, 0xd6, 0xef, 0x87, 0x6b, 0x20, 0x00, 0x00, 0x00, 0x1f, 0x8b, 0x08, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x02, 0xff, 0xab, 0x56, 0xca, 0x53, 0xb2, 0x32, 0xd6, 0x51, 0x2a, 0x56,
    0xb2, 0x52, 0x4a, 0x56, 0xaa, 0xe5, 0x02, 0x00, 0x45, 0x00, 0xd2, 0x67, 0x10, 0x00, 0x00, 0x00,
];

/// `zlib.compress` of [`NDJSON_ROWS`], as Python gives it.
const NDJSON_ZLIB: &[u8] = &[
    0x78, 0x9c, 0xab, 0x56, 0xca, 0x53, 0xb2, 0x32, 0xd4, 0x51, 0x2a, 0x56, 0xb2, 0x52, 0x4a, 0x54,
    0xaa, 0xe5, 0xaa, 0x06, 0xf1, 0x8d, 0x20, 0xfc, 0x24, 0x18, 0xdf, 0x18, 0xc2, 0x4f, 0x06, 0xf2,
    0x01, 0x22, 0xa5, 0x0b, 0xaa,
];

/// `compression.zstd.compress` of [`NDJSON_ROWS`], as Python gives it.
const NDJSON_ZSTD: &[u8] = &[
    0x28, 0xb5, 0x2f, 0xfd, 0x20, 0x30, 0x1d, 0x01, 0x00, 0xb8, 0x7b, 0x22, 0x6e, 0x22, 0x3a, 0x31,
    0x2c, 0x22, 0x73, 0x22, 0x3a, 0x22, 0x61, 0x22, 0x7d, 0x0a, 0x32, 0x62, 0x33, 0x63, 0x22, 0x7d,
    0x0a, 0x04, 0x00, 0x60, 0x08, 0x20, 0x07, 0x86, 0x99, 0x6b, 0x82, 0x01,
];

/// How the lines and the bytes of a file of a grid of the reader of JSON lines are written. Where
/// a variant names no other keys, each line is an object of the keys `n` and `s`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NdjsonContents {
    /// Three rows.
    Rows,
    /// Rows whose last line has no line end.
    NoLastLineEnd,
    /// Lines that end with `\r\n`.
    CrlfLineEnds,
    /// Lines that end with `\r` alone.
    CrLineEnds,
    /// No byte.
    Empty,
    /// One line end and no other byte.
    OneLineEnd,
    /// Lines of spaces, tabs and `\r` alone.
    BlankLinesAlone,
    /// An empty line before the rows.
    BlankLinesAtTheStart,
    /// An empty line and a line of spaces among the rows.
    BlankLinesInTheMiddle,
    /// Two empty lines after the rows.
    BlankLinesAtTheEnd,
    /// A line of U+00A0.
    NoBreakSpaceLine,
    /// A line of a form feed.
    FormFeedLine,
    /// A byte order mark before the rows.
    ByteOrderMark,
    /// A byte order mark and no other byte.
    ByteOrderMarkAlone,
    /// A byte order mark before the second line.
    ByteOrderMarkOnTheSecondLine,
    /// A last line cut inside its object.
    CutLine,
    /// Two objects on one line.
    TwoObjectsOnALine,
    /// A line that ends with a comma.
    TrailingComma,
    /// The value `NaN`.
    NotANumber,
    /// A string in single quotes.
    SingleQuotes,
    /// A list of objects on one line.
    Array,
    /// Lines of numbers.
    NumberLines,
    /// A line `null` after a row.
    NullLine,
    /// Objects of no key.
    EmptyObjects,
    /// A key twice in a line, and then the other key first.
    RepeatedKey,
    /// Lines each without one of the keys.
    RowsWithoutAKey,
    /// Rows with a third key, `index`, which a row index can name.
    IndexColumn,
    /// A key that is empty.
    EmptyKey,
    /// A tab inside a string.
    RawTab,
    /// The escape of a high surrogate alone.
    LoneSurrogate,
    /// A string that is not UTF-8.
    NotUtf8,
    /// Lines of UTF-16.
    Utf16,
    /// [`Rows`](Self::Rows) compressed with gzip.
    Gzip,
    /// [`Rows`](Self::Rows) compressed as two gzip members.
    TwoGzipMembers,
    /// [`Rows`](Self::Rows) compressed with zlib.
    Zlib,
    /// [`Rows`](Self::Rows) compressed with zstd.
    Zstd,
    /// The first half of [`Gzip`](Self::Gzip).
    CutGzip,
    /// The first half of [`Zstd`](Self::Zstd).
    CutZstd,
    /// [`Gzip`](Self::Gzip) with a byte of its compressed data changed.
    DamagedGzip,
    /// [`Zstd`](Self::Zstd) with the header of its block changed.
    DamagedZstd,
    /// The first half of [`Zlib`](Self::Zlib), which reads with no error in the pinned release.
    CutZlib,
    /// Text that begins `x^`, which is how a zlib stream can begin.
    BeginsAsZlib,
    /// A file of another format: CSV.
    Csv,
    /// A file of another format: Parquet.
    Parquet,
    /// A file of another format: an Arrow IPC file.
    Ipc,
}

impl NdjsonContents {
    /// Every kind of contents.
    pub const ALL: [Self; 45] = [
        Self::Rows,
        Self::NoLastLineEnd,
        Self::CrlfLineEnds,
        Self::CrLineEnds,
        Self::Empty,
        Self::OneLineEnd,
        Self::BlankLinesAlone,
        Self::BlankLinesAtTheStart,
        Self::BlankLinesInTheMiddle,
        Self::BlankLinesAtTheEnd,
        Self::NoBreakSpaceLine,
        Self::FormFeedLine,
        Self::ByteOrderMark,
        Self::ByteOrderMarkAlone,
        Self::ByteOrderMarkOnTheSecondLine,
        Self::CutLine,
        Self::TwoObjectsOnALine,
        Self::TrailingComma,
        Self::NotANumber,
        Self::SingleQuotes,
        Self::Array,
        Self::NumberLines,
        Self::NullLine,
        Self::EmptyObjects,
        Self::RepeatedKey,
        Self::RowsWithoutAKey,
        Self::IndexColumn,
        Self::EmptyKey,
        Self::RawTab,
        Self::LoneSurrogate,
        Self::NotUtf8,
        Self::Utf16,
        Self::Gzip,
        Self::TwoGzipMembers,
        Self::Zlib,
        Self::Zstd,
        Self::CutGzip,
        Self::CutZstd,
        Self::DamagedGzip,
        Self::DamagedZstd,
        Self::CutZlib,
        Self::BeginsAsZlib,
        Self::Csv,
        Self::Parquet,
        Self::Ipc,
    ];

    /// The label of the contents on an axis.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rows => "rows",
            Self::NoLastLineEnd => "no last line end",
            Self::CrlfLineEnds => "CRLF line ends",
            Self::CrLineEnds => "CR line ends",
            Self::Empty => "an empty file",
            Self::OneLineEnd => "one line end",
            Self::BlankLinesAlone => "blank lines alone",
            Self::BlankLinesAtTheStart => "blank lines at the start",
            Self::BlankLinesInTheMiddle => "blank lines in the middle",
            Self::BlankLinesAtTheEnd => "blank lines at the end",
            Self::NoBreakSpaceLine => "a line of a no-break space",
            Self::FormFeedLine => "a line of a form feed",
            Self::ByteOrderMark => "a byte order mark",
            Self::ByteOrderMarkAlone => "a byte order mark alone",
            Self::ByteOrderMarkOnTheSecondLine => "a byte order mark on the second line",
            Self::CutLine => "a cut line",
            Self::TwoObjectsOnALine => "two objects on a line",
            Self::TrailingComma => "a trailing comma",
            Self::NotANumber => "NaN",
            Self::SingleQuotes => "single quotes",
            Self::Array => "a list of objects",
            Self::NumberLines => "lines of numbers",
            Self::NullLine => "a line of null",
            Self::EmptyObjects => "objects of no key",
            Self::RepeatedKey => "a repeated key",
            Self::RowsWithoutAKey => "rows without a key",
            Self::IndexColumn => "a column named `index`",
            Self::EmptyKey => "an empty key",
            Self::RawTab => "a tab inside a string",
            Self::LoneSurrogate => "a lone surrogate",
            Self::NotUtf8 => "bytes that are not UTF-8",
            Self::Utf16 => "UTF-16",
            Self::Gzip => "gzip",
            Self::TwoGzipMembers => "two gzip members",
            Self::Zlib => "zlib",
            Self::Zstd => "zstd",
            Self::CutGzip => "a cut gzip file",
            Self::CutZstd => "a cut zstd file",
            Self::DamagedGzip => "a damaged gzip file",
            Self::DamagedZstd => "a damaged zstd file",
            Self::CutZlib => "a cut zlib file",
            Self::BeginsAsZlib => "text that begins `x^`",
            Self::Csv => "a CSV file",
            Self::Parquet => "a Parquet file",
            Self::Ipc => "an IPC file",
        }
    }

    /// The bytes of a file of these contents.
    #[must_use]
    pub fn bytes(self) -> Vec<u8> {
        let text: &[u8] = match self {
            Self::Rows => NDJSON_ROWS,
            Self::NoLastLineEnd => b"{\"n\":1,\"s\":\"a\"}\n{\"n\":2,\"s\":\"b\"}",
            Self::CrlfLineEnds => b"{\"n\":1,\"s\":\"a\"}\r\n{\"n\":2,\"s\":\"b\"}\r\n",
            Self::CrLineEnds => b"{\"n\":1,\"s\":\"a\"}\r{\"n\":2,\"s\":\"b\"}\r",
            Self::Empty => b"",
            Self::OneLineEnd => b"\n",
            Self::BlankLinesAlone => b"\n \t\r\n\n",
            Self::BlankLinesAtTheStart => {
                b"\n{\"n\":1,\"s\":\"a\"}\n{\"n\":2,\"s\":\"b\"}\n{\"n\":3,\"s\":\"c\"}\n"
            }
            Self::BlankLinesInTheMiddle => {
                b"{\"n\":1,\"s\":\"a\"}\n\n  \n{\"n\":2,\"s\":\"b\"}\n{\"n\":3,\"s\":\"c\"}\n"
            }
            Self::BlankLinesAtTheEnd => {
                b"{\"n\":1,\"s\":\"a\"}\n{\"n\":2,\"s\":\"b\"}\n{\"n\":3,\"s\":\"c\"}\n\n\n"
            }
            Self::NoBreakSpaceLine => b"{\"n\":1,\"s\":\"a\"}\n\xc2\xa0\n",
            Self::FormFeedLine => b"{\"n\":1,\"s\":\"a\"}\n\x0c\n",
            Self::ByteOrderMark => b"\xef\xbb\xbf{\"n\":1,\"s\":\"a\"}\n",
            Self::ByteOrderMarkAlone => BYTE_ORDER_MARK,
            Self::ByteOrderMarkOnTheSecondLine => {
                b"{\"n\":1,\"s\":\"a\"}\n\xef\xbb\xbf{\"n\":2,\"s\":\"b\"}\n"
            }
            Self::CutLine => b"{\"n\":1,\"s\":\"a\"}\n{\"n\":2,\"s\":",
            Self::TwoObjectsOnALine => b"{\"n\":1,\"s\":\"a\"}{\"n\":2,\"s\":\"b\"}\n",
            Self::TrailingComma => b"{\"n\":1,\"s\":\"a\"},\n",
            Self::NotANumber => b"{\"n\":NaN,\"s\":\"a\"}\n",
            Self::SingleQuotes => b"{\"n\":1,\"s\":'a'}\n",
            Self::Array => b"[{\"n\":1,\"s\":\"a\"}]\n",
            Self::NumberLines => b"1\n2\n",
            Self::NullLine => b"{\"n\":1,\"s\":\"a\"}\nnull\n",
            Self::EmptyObjects => b"{}\n{}\n{}\n",
            Self::RepeatedKey => {
                b"{\"n\":1,\"n\":2,\"s\":\"a\"}\n{\"s\":\"b\",\"n\":3,\"s\":\"c\"}\n"
            }
            Self::RowsWithoutAKey => b"{\"n\":1,\"s\":\"a\"}\n{\"n\":2}\n{\"s\":\"c\"}\n",
            Self::IndexColumn => {
                b"{\"n\":1,\"s\":\"a\",\"index\":7}\n{\"n\":2,\"s\":\"b\",\"index\":8}\n"
            }
            Self::EmptyKey => b"{\"n\":1,\"s\":\"a\",\"\":2}\n",
            Self::RawTab => b"{\"n\":1,\"s\":\"a\tb\"}\n",
            Self::LoneSurrogate => b"{\"n\":1,\"s\":\"\\ud800\"}\n",
            Self::NotUtf8 => b"{\"n\":1,\"s\":\"\xff\"}\n",
            Self::Utf16 => b"\xff\xfe{\0}\0\n\0",
            Self::Gzip => NDJSON_GZIP,
            Self::TwoGzipMembers => NDJSON_GZIP_MEMBERS,
            Self::Zlib => NDJSON_ZLIB,
            Self::Zstd => NDJSON_ZSTD,
            Self::CutGzip => &NDJSON_GZIP[..NDJSON_GZIP.len() / 2],
            Self::CutZstd => &NDJSON_ZSTD[..NDJSON_ZSTD.len() / 2],
            Self::DamagedGzip => {
                let mut bytes = NDJSON_GZIP.to_vec();
                bytes[NDJSON_GZIP.len() / 2] ^= 0xff;
                return bytes;
            }
            // The byte after the header of the frame begins the header of its one block.
            Self::DamagedZstd => {
                let mut bytes = NDJSON_ZSTD.to_vec();
                bytes[6] ^= 0xff;
                return bytes;
            }
            Self::CutZlib => &NDJSON_ZLIB[..NDJSON_ZLIB.len() / 2],
            Self::BeginsAsZlib => b"x^{\"n\":1,\"s\":\"a\"}\n",
            Self::Csv => CSV_ROWS,
            Self::Parquet => return parquet(rows()),
            Self::Ipc => return ipc(rows()),
        };
        text.to_vec()
    }
}

/// What the values of a file of JSON lines are, which decide the dtypes that Polars infers. Each
/// line is an object of the keys `n` and `s`, and the values of `n` are those that the name says
/// where it names no other key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NdjsonValues {
    /// A column of each dtype that one value infers: `Boolean`, `Int64`, `Float64`, `String`, a
    /// date in a string, `Null`, `Int128`, lists and a `Struct`.
    OneOfEach,
    /// An integer past `Int128`.
    PastInt128,
    /// An integer past `UInt128`.
    PastUInt128,
    /// A float past `Float64`.
    PastFloat64,
    /// Objects of no key and lists of objects of different keys.
    Objects,
    /// A list of a `Boolean` and an integer.
    ListOfBooleanAndInteger,
    /// A list of an integer and a list.
    ListOfIntegerAndList,
    /// A list of a list of an integer and a list of a float.
    ListOfListsOfTwoDtypes,
    /// A list of two objects whose key holds an integer in one and a string in the other.
    ListOfObjectsOfTwoDtypes,
    /// An integer and then a float.
    IntegerThenFloat,
    /// An integer and then a string.
    IntegerThenString,
    /// A `Boolean` and then a string.
    BooleanThenString,
    /// A list and then a string.
    ListThenString,
    /// `null` and then an integer.
    NullThenInteger,
    /// Objects of different keys.
    ObjectThenObject,
    /// An integer and then a `Boolean`.
    IntegerThenBoolean,
    /// A float and then a `Boolean`.
    FloatThenBoolean,
    /// An integer and then a list.
    IntegerThenList,
    /// An object and then a list.
    ObjectThenList,
    /// An integer and then an object.
    IntegerThenObject,
    /// Integers in the rows that infer their dtype, and then a float past them.
    LateFloat,
    /// Strings in the rows that infer their dtype, and then two numbers and an object past them.
    LateValueIntoString,
    /// Nulls in the rows that infer their dtype, and then an integer past them.
    LateValueIntoNull,
    /// A key that the first line past the rows that infer the dtypes holds.
    LateKey,
    /// A key of a `Struct` that the first line past those rows holds.
    LateStructKey,
}

/// The count of rows from which `scan_ndjson` infers the dtypes by default.
const NDJSON_INFERRED_ROWS: usize = 100;

/// A line of `n` and `s` for each of `values`, each written as JSON writes it.
fn json_lines_of(values: &[&str]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for value in values {
        bytes.extend_from_slice(format!("{{\"n\":{value},\"s\":\"a\"}}\n").as_bytes());
    }
    bytes
}

/// The rows that infer the dtypes of the value `first` of `n`, and then the lines `later`.
fn after_the_inferred_rows(first: &str, later: &[u8]) -> Vec<u8> {
    let mut bytes = json_lines_of(&vec![first; NDJSON_INFERRED_ROWS]);
    bytes.extend_from_slice(later);
    bytes
}

impl NdjsonValues {
    /// Every kind of values.
    pub const ALL: [Self; 25] = [
        Self::OneOfEach,
        Self::PastInt128,
        Self::PastUInt128,
        Self::PastFloat64,
        Self::Objects,
        Self::ListOfBooleanAndInteger,
        Self::ListOfIntegerAndList,
        Self::ListOfListsOfTwoDtypes,
        Self::ListOfObjectsOfTwoDtypes,
        Self::IntegerThenFloat,
        Self::IntegerThenString,
        Self::BooleanThenString,
        Self::ListThenString,
        Self::NullThenInteger,
        Self::ObjectThenObject,
        Self::IntegerThenBoolean,
        Self::FloatThenBoolean,
        Self::IntegerThenList,
        Self::ObjectThenList,
        Self::IntegerThenObject,
        Self::LateFloat,
        Self::LateValueIntoString,
        Self::LateValueIntoNull,
        Self::LateKey,
        Self::LateStructKey,
    ];

    /// The label of the values on an axis.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::OneOfEach => "one value of each dtype",
            Self::PastInt128 => "an integer past Int128",
            Self::PastUInt128 => "an integer past UInt128",
            Self::PastFloat64 => "a float past Float64",
            Self::Objects => "objects of no key and lists of objects",
            Self::ListOfBooleanAndInteger => "a list of a Boolean and an integer",
            Self::ListOfIntegerAndList => "a list of an integer and a list",
            Self::ListOfListsOfTwoDtypes => "a list of lists of two dtypes",
            Self::ListOfObjectsOfTwoDtypes => "a list of objects of two dtypes",
            Self::IntegerThenFloat => "an integer then a float",
            Self::IntegerThenString => "an integer then a string",
            Self::BooleanThenString => "a Boolean then a string",
            Self::ListThenString => "a list then a string",
            Self::NullThenInteger => "null then an integer",
            Self::ObjectThenObject => "objects of different keys",
            Self::IntegerThenBoolean => "an integer then a Boolean",
            Self::FloatThenBoolean => "a float then a Boolean",
            Self::IntegerThenList => "an integer then a list",
            Self::ObjectThenList => "an object then a list",
            Self::IntegerThenObject => "an integer then an object",
            Self::LateFloat => "a late float",
            Self::LateValueIntoString => "a late value into a String",
            Self::LateValueIntoNull => "a late value into Null",
            Self::LateKey => "a late key",
            Self::LateStructKey => "a late key of a Struct",
        }
    }

    /// The bytes of a file of these values.
    #[must_use]
    pub fn bytes(self) -> Vec<u8> {
        match self {
            Self::OneOfEach => b"{\"n\":1,\"s\":\"a\",\"b\":true,\"f\":1.5,\"d\":\"2024-03-05\",\"e\":null,\"big\":9223372036854775808,\"l\":[1,1.5],\"m\":[1,\"x\"],\"z\":[],\"o\":{\"x\":1}}\n".to_vec(),
            Self::PastInt128 => json_lines_of(&["170141183460469231731687303715884105728"]),
            Self::PastUInt128 => json_lines_of(&["340282366920938463463374607431768211456"]),
            Self::PastFloat64 => json_lines_of(&["1e400"]),
            Self::Objects => json_lines_of(&[
                r#"{"e":{},"l":[{"x":1},{"y":2}]}"#,
                r#"{"e":{},"l":[]}"#,
            ]),
            Self::ListOfBooleanAndInteger => json_lines_of(&["[true,1]"]),
            Self::ListOfIntegerAndList => json_lines_of(&["[1,[2]]"]),
            Self::ListOfListsOfTwoDtypes => json_lines_of(&["[[1],[1.5]]"]),
            Self::ListOfObjectsOfTwoDtypes => json_lines_of(&[r#"[{"x":1},{"x":"a"}]"#]),
            Self::IntegerThenFloat => json_lines_of(&["1", "1.5"]),
            Self::IntegerThenString => json_lines_of(&["1", r#""x""#]),
            Self::BooleanThenString => json_lines_of(&["true", r#""x""#]),
            Self::ListThenString => json_lines_of(&["[1]", r#""x""#]),
            Self::NullThenInteger => json_lines_of(&["null", "1"]),
            Self::ObjectThenObject => json_lines_of(&[r#"{"x":1}"#, r#"{"y":2}"#]),
            Self::IntegerThenBoolean => json_lines_of(&["1", "true"]),
            Self::FloatThenBoolean => json_lines_of(&["1.5", "true"]),
            Self::IntegerThenList => json_lines_of(&["1", "[1]"]),
            Self::ObjectThenList => json_lines_of(&[r#"{"x":1}"#, "[1]"]),
            Self::IntegerThenObject => json_lines_of(&["1", r#"{"x":1}"#]),
            Self::LateFloat => after_the_inferred_rows("1", &json_lines_of(&["1.5"])),
            Self::LateValueIntoString => after_the_inferred_rows(
                r#""x""#,
                &json_lines_of(&["1.50", "1e3", r#"{"x":1}"#]),
            ),
            Self::LateValueIntoNull => after_the_inferred_rows("null", &json_lines_of(&["1"])),
            Self::LateKey => after_the_inferred_rows("1", b"{\"n\":2,\"s\":\"b\",\"x\":3}\n"),
            Self::LateStructKey => after_the_inferred_rows(
                r#"{"x":1}"#,
                &json_lines_of(&[r#"{"x":2,"y":3}"#]),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use polars::prelude::{
        DataType, IpcReader, LazyFileListReader, LazyFrame, LazyJsonLineReader, PlRefPath,
        SerReader,
    };

    use super::{
        BYTE_ORDER_MARK, DEEPEST_NESTING, IPC_MAGIC, IpcContents, NDJSON_ROWS, NdjsonContents,
        NdjsonValues, every_dtype,
    };
    use crate::dtype_samples::dtype_samples;

    /// The bytes that mark the start of each message of an IPC file, before its length.
    const CONTINUATION: [u8; 4] = [0xff; 4];

    /// Why each file of [`IpcContents`] does not end the process that reads it. Polars takes the
    /// schema and the place of each record batch from the footer at the end of the file, and
    /// reserves memory for the buffers that a record batch names only after it reads its header.
    /// So a damaged file is safe where Polars refuses the footer, never reads what is damaged, or
    /// reads a header of a negative length.
    #[test]
    fn each_damaged_ipc_file_is_refused_or_read_before_a_wrong_length() {
        let rows = IpcContents::Rows.bytes();
        for contents in IpcContents::ALL {
            let bytes = contents.bytes();
            match contents {
                // Polars writes each, with the lengths of what it writes. An `Array` of width 0
                // is refused where its column is decoded.
                IpcContents::Rows
                | IpcContents::HeaderAlone
                | IpcContents::NoColumn
                | IpcContents::NoColumnOfThreeRows
                | IpcContents::Nulls
                | IpcContents::IndexColumn
                | IpcContents::RecordBatches
                | IpcContents::Lz4
                | IpcContents::Zstd
                | IpcContents::EveryDtype
                | IpcContents::EveryDtypeInBatches
                | IpcContents::ArrayOfWidth0 => {
                    assert!(bytes.ends_with(IPC_MAGIC), "{}", contents.label());
                }
                // No footer: the file does not end with the magic, so Polars refuses it before
                // it reads a record batch.
                IpcContents::Empty
                | IpcContents::Csv
                | IpcContents::Parquet
                | IpcContents::Stream
                | IpcContents::Gzip
                | IpcContents::Cut
                | IpcContents::LastByteCut
                | IpcContents::TrailingBytes => {
                    assert!(!bytes.ends_with(IPC_MAGIC), "{}", contents.label());
                }
                // The footer gives the places of the file without the mark, so each record batch
                // is read three bytes early: three zero bytes of padding and the first byte of
                // its continuation marker, which is a negative length of its header.
                IpcContents::ByteOrderMark => {
                    assert_eq!(bytes, [BYTE_ORDER_MARK, &rows].concat());
                    let batches: Vec<usize> = (8..rows.len() - 8)
                        .filter(|&at| {
                            rows[at..at + 4] == CONTINUATION
                                && rows[at + 4..at + 8] != [0; 4]
                                && at != 8
                        })
                        .collect();
                    assert_eq!(batches.len(), 1, "one record batch of the rows");
                    for at in batches {
                        assert_eq!(rows[at - 3..at], [0; 3]);
                        let read =
                            i32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"));
                        assert!(read < 0, "{read}");
                    }
                }
                // Polars reads the footer and the places it gives, never the first magic.
                IpcContents::DamagedFirstMagic => {
                    assert_eq!(bytes[IPC_MAGIC.len()..], rows[IPC_MAGIC.len()..]);
                }
            }
        }
    }

    #[test]
    fn the_file_of_every_dtype_holds_each_dtype_of_a_document_and_reads_back_as_written() {
        // Polars reads an extension dtype as the engine sets it up to.
        let _session = dageist_polars::PolarsSession::start();
        let written = every_dtype();
        let columns = written.columns();
        assert!(
            columns
                .iter()
                .any(|column| matches!(column.dtype(), DataType::Map(..)))
        );
        assert!(
            columns
                .iter()
                .any(|column| matches!(column.dtype(), DataType::Extension(..)))
        );
        for sample in dtype_samples() {
            assert!(
                written
                    .columns()
                    .iter()
                    .any(|column| column.dtype() == &sample.dtype),
                "no column of {}",
                sample.word
            );
        }
        for contents in [IpcContents::EveryDtype, IpcContents::EveryDtypeInBatches] {
            let read = IpcReader::new(Cursor::new(contents.bytes()))
                .finish()
                .expect("Polars reads what it writes");
            assert_eq!(read.schema(), written.schema());
            assert!(read.equals_missing(&written), "{read}");
        }
    }

    /// The deepest nesting of objects and lists of `bytes`, outside its strings.
    fn depth_of(bytes: &[u8]) -> usize {
        let (mut depth, mut deepest, mut string, mut escaped) = (0_usize, 0, false, false);
        for &byte in bytes {
            match byte {
                _ if escaped => escaped = false,
                b'\\' if string => escaped = true,
                b'"' => string = !string,
                b'{' | b'[' if !string => {
                    depth += 1;
                    deepest = deepest.max(depth);
                }
                b'}' | b']' if !string => depth = depth.saturating_sub(1),
                b'\n' if !string => depth = 0,
                _ => {}
            }
        }
        deepest
    }

    /// A line of JSON with objects nested a few hundred deep ends the process that reads it, so
    /// each file of JSON lines of this module is of the fixed lists, whose greatest depth this
    /// holds. The compressed files are of the rows of the file of rows, whatever bytes they are.
    #[test]
    fn no_file_of_json_lines_nests_past_the_greatest_depth() {
        use NdjsonContents as C;
        let mut deepest = 0;
        for contents in NdjsonContents::ALL {
            let text = match contents {
                C::Gzip
                | C::TwoGzipMembers
                | C::Zlib
                | C::Zstd
                | C::CutGzip
                | C::CutZstd
                | C::DamagedGzip
                | C::DamagedZstd
                | C::CutZlib => NDJSON_ROWS.to_vec(),
                // Not JSON lines: Polars refuses it as broken.
                C::Parquet | C::Ipc => continue,
                _ => contents.bytes(),
            };
            deepest = deepest.max(depth_of(&text));
        }
        for values in NdjsonValues::ALL {
            deepest = deepest.max(depth_of(&values.bytes()));
        }
        assert_eq!(deepest, DEEPEST_NESTING);
    }

    #[test]
    fn each_compressed_file_of_json_lines_holds_the_rows() {
        let _session = dageist_polars::PolarsSession::start();
        let folder = super::Folder::new(&std::env::temp_dir(), "dageist-ndjson-bytes")
            .expect("a folder of this test");
        let rows_of = |contents: NdjsonContents| {
            let path = folder
                .write(contents.label(), &contents.bytes())
                .expect("a file of the test");
            let path = path.to_str().expect("a UTF-8 path");
            LazyJsonLineReader::new(PlRefPath::new(path))
                .finish()
                .and_then(LazyFrame::collect)
                .expect("the rows")
        };
        let rows = rows_of(NdjsonContents::Rows);
        assert_eq!(rows.height(), 3);
        for contents in [
            NdjsonContents::Gzip,
            NdjsonContents::TwoGzipMembers,
            NdjsonContents::Zlib,
            NdjsonContents::Zstd,
        ] {
            assert!(rows_of(contents).equals(&rows), "{}", contents.label());
        }
    }
}
