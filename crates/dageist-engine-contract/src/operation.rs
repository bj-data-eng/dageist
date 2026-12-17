//! Neutral payloads for table and scan operations.

/// How a file a source reads is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFormat {
    /// Apache Parquet.
    Parquet,
    /// Comma-separated values with a header row.
    Csv,
}

/// The name and type of one column, for display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnInfo {
    /// The column's name.
    pub name: String,
    /// The column's Polars dtype, as Polars prints it.
    pub dtype: String,
    /// Whether the column's dtype is numeric, which a table draws against the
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
/// Arrow IPC stream whose cells are all strings.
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

    /// Returns the block as the bytes of an Arrow IPC stream. Every column holds
    /// strings: each cell is written as Polars writes the value, as in a preview,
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

/// The name and displayed dtype of a column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnDescription {
    name: String,
    dtype: String,
}

impl ColumnDescription {
    /// Holds a column name and the engine's dtype spelling for display.
    #[must_use]
    pub const fn new(name: String, dtype: String) -> Self {
        Self { name, dtype }
    }

    /// The column's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The column's displayed dtype.
    #[must_use]
    pub fn dtype(&self) -> &str {
        &self.dtype
    }
}

/// A limited result with displayed column names and cell values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    columns: Vec<ColumnDescription>,
    rows: Vec<Vec<Option<String>>>,
}

impl Preview {
    /// Holds the displayed columns and already formatted rows of a result.
    #[must_use]
    pub const fn new(columns: Vec<ColumnDescription>, rows: Vec<Vec<Option<String>>>) -> Self {
        Self { columns, rows }
    }

    /// The columns in their result order.
    #[must_use]
    pub fn columns(&self) -> &[ColumnDescription] {
        &self.columns
    }

    /// The rows in order. A null value is a missing cell.
    #[must_use]
    pub fn rows(&self) -> &[Vec<Option<String>>] {
        &self.rows
    }
}

/// The size of a generated documents table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleSpec {
    /// How many keys (`document_id` values) to generate.
    pub keys: u32,
    /// How many numeric columns to add after the document columns.
    pub filler_columns: u16,
}
