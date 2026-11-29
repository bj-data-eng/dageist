//! Neutral payloads for table and scan operations.

/// How a file a source reads is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFormat {
    /// Apache Parquet.
    Parquet,
    /// Comma-separated text with a header row.
    Csv,
}

/// The name and type of one column, for display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnInfo {
    /// The column's name.
    pub name: String,
    /// The column's Polars type, as Polars prints it.
    pub data_type: String,
    /// Whether the column holds numbers, which a table draws against the
    /// right of the cell.
    pub numeric: bool,
}

/// A table's dimensions and renderer metadata in table column order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableMetadata {
    /// The number of rows in the table.
    pub height: usize,
    /// The names, displayed dtypes and numeric alignment of its columns.
    pub columns: Vec<ColumnInfo>,
}

/// A block of a table: the rows asked for, limited to the columns asked for, as an
/// Arrow IPC stream whose cells are all text.
///
/// It knows how many rows and columns it holds, which can be fewer rows than were
/// asked for where the table ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    ipc: Vec<u8>,
    rows: usize,
    columns: usize,
}

impl Block {
    /// Holds IPC bytes supplied by an engine with their actual table dimensions.
    #[must_use]
    pub const fn from_ipc(rows: usize, columns: usize, ipc: Vec<u8>) -> Self {
        Self { ipc, rows, columns }
    }

    /// Returns the number of rows in the block.
    #[must_use]
    pub const fn rows(&self) -> usize {
        self.rows
    }

    /// Returns the number of columns in the block.
    #[must_use]
    pub const fn columns(&self) -> usize {
        self.columns
    }

    /// Returns the block as the bytes of an Arrow IPC stream. Every column is
    /// text: each cell is written as Polars writes the value, as in a preview,
    /// and a null is a missing cell.
    #[must_use]
    pub fn ipc(&self) -> &[u8] {
        &self.ipc
    }

    /// Returns the bytes of the Arrow IPC stream, which [`Block::ipc`] describes.
    #[must_use]
    pub fn into_ipc(self) -> Vec<u8> {
        self.ipc
    }
}
