//! The files that the grids of the reader entries read, made in a folder of their own for each run
//! of a grid.
//!
//! A grid writes each file of a cell into the [`Folder`] of its run and asks Polars to read a path
//! that names a file only where [`Folder::holds`] it. A path outside the folder names a file of the
//! machine that the run did not make, so a cell of such a path is not built, with the words of
//! [`OUTSIDE`].
//!
//! [`Contents`] are the files that a grid of the Parquet reader crosses, and [`CsvContents`] those
//! that a grid of the CSV reader crosses, each of a few rows. The caller gives the folder in which
//! a run makes its own: an integration test gives `CARGO_TARGET_TMPDIR`.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use polars::prelude::{Column, DataFrame, DataType, IpcWriter, ParquetWriter, SerWriter, df};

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
fn ipc(mut table: DataFrame) -> Vec<u8> {
    let mut bytes = Vec::new();
    IpcWriter::new(&mut bytes)
        .finish(&mut table)
        .expect("Polars writes a table of a few rows to memory");
    bytes
}
