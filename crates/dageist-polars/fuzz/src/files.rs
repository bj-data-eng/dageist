//! The files that the grids of the reader entries read, made in a folder of their own for each run
//! of a grid.
//!
//! A grid writes each file of a cell into the [`Folder`] of its run and asks Polars to read a path
//! that names a file only where [`Folder::holds`] it. A path outside the folder names a file of the
//! machine that the run did not make, so a cell of such a path is not built, with the words of
//! [`OUTSIDE`].
//!
//! [`Contents`] are the files that a grid of reader entries crosses, each of a few rows. The caller
//! gives the folder in which a run makes its own: an integration test gives `CARGO_TARGET_TMPDIR`.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use polars::prelude::{Column, DataFrame, DataType, ParquetWriter, df};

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
