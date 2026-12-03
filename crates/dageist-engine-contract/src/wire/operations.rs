//! Requests and results for the portable engine operations.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{
    Bytes, ColumnDescription, ColumnInfo, ConnectedColumn, EngineMemory, FileFormat, FirstValues,
    InputDescription, InputKind, ListOrigin, Origin, Preview, SampleSpec, TableMetadata,
    WorkingRows,
};

use super::model::required_option;
use super::{
    HandleKind, ModelError, WireBlockStream, WireDocumentExecution, WireDocumentRequest, WireDtype,
    WireEngineError, WireHandle, WireInputError, WireQuery, WireQueryAnswer, WireResult,
    WireScalar, WireSchema,
};

fn native_count(field: &'static str, value: u64) -> Result<usize, ModelError> {
    usize::try_from(value).map_err(|_| ModelError::invalid(field, "does not fit a native size"))
}

fn wire_count(field: &'static str, value: usize) -> Result<u64, ModelError> {
    u64::try_from(value).map_err(|_| ModelError::invalid(field, "does not fit a 64-bit size"))
}

/// A local path in the exact units used by its host platform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum NativePath {
    /// Unix bytes, including non-UTF-8 and NUL.
    Unix(Vec<u8>),
    /// Windows UTF-16 code units, including isolated surrogate units and NUL.
    Windows(Vec<u16>),
}

impl NativePath {
    /// Captures the native units without interpreting or normalizing the path.
    ///
    /// # Errors
    ///
    /// When the current platform does not use one of the supported encodings.
    #[allow(clippy::unnecessary_wraps)] // Other platform branches return an error.
    pub fn from_path(path: &Path) -> Result<Self, ModelError> {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            Ok(Self::Unix(path.as_os_str().as_bytes().to_vec()))
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            Ok(Self::Windows(path.as_os_str().encode_wide().collect()))
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = path;
            Err(ModelError::invalid("native path", "unsupported platform"))
        }
    }

    /// Reconstructs a local path from matching native units.
    ///
    /// # Errors
    ///
    /// When the path encoding is for another platform.
    pub fn into_path(self) -> Result<PathBuf, ModelError> {
        match self {
            #[cfg(unix)]
            Self::Unix(units) => {
                use std::ffi::OsString;
                use std::os::unix::ffi::OsStringExt;
                Ok(PathBuf::from(OsString::from_vec(units)))
            }
            #[cfg(windows)]
            Self::Windows(units) => {
                use std::ffi::OsString;
                use std::os::windows::ffi::OsStringExt;
                Ok(PathBuf::from(OsString::from_wide(&units)))
            }
            _ => Err(ModelError::invalid(
                "native path",
                "the path units do not match the current platform",
            )),
        }
    }
}

/// The format with which the engine should open a source path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireFileFormat {
    /// Apache Parquet.
    Parquet,
    /// Comma-separated text with a header.
    Csv,
}

impl From<FileFormat> for WireFileFormat {
    fn from(format: FileFormat) -> Self {
        match format {
            FileFormat::Parquet => Self::Parquet,
            FileFormat::Csv => Self::Csv,
        }
    }
}

impl From<WireFileFormat> for FileFormat {
    fn from(format: WireFileFormat) -> Self {
        match format {
            WireFileFormat::Parquet => Self::Parquet,
            WireFileFormat::Csv => Self::Csv,
        }
    }
}

/// A window or stored table reference, with its role explicit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WireTableRef {
    /// An in-memory table of whole keys.
    Window(WireHandle),
    /// A stored table read in blocks.
    Stored(WireHandle),
}

impl WireTableRef {
    /// Checks that the token names the specified kind of table.
    ///
    /// # Errors
    ///
    /// When the token's kind disagrees with the table role.
    pub fn validate(self) -> Result<(), ModelError> {
        match self {
            Self::Window(table) => table.require_kind(HandleKind::Table),
            Self::Stored(table) => table.require_kind(HandleKind::ParquetTable),
        }
    }
}

/// A working window reference and its immutable size estimate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireWorkingRows {
    /// The issued working-window token.
    pub handle: WireHandle,
    /// Estimated bytes of its visible row buffers.
    pub estimated_bytes: u64,
}

impl WireWorkingRows {
    /// Captures the size estimate with an already issued token.
    ///
    /// # Errors
    ///
    /// When the token does not name working rows or the estimate exceeds the wire width.
    pub fn from_model(handle: WireHandle, rows: &WorkingRows) -> Result<Self, ModelError> {
        handle.require_kind(HandleKind::WorkingRows)?;
        Ok(Self {
            handle,
            estimated_bytes: wire_count("working rows estimated bytes", rows.estimated_bytes())?,
        })
    }

    /// Returns the estimate at the receiver's native size.
    ///
    /// # Errors
    ///
    /// When the estimate exceeds the receiver's native width.
    pub fn bytes_usize(&self) -> Result<usize, ModelError> {
        native_count("working rows estimated bytes", self.estimated_bytes)
    }

    /// Checks the handle kind and size estimate.
    ///
    /// # Errors
    ///
    /// When the token does not name working rows or its estimate cannot be represented.
    pub fn validate(&self) -> Result<(), ModelError> {
        self.handle.require_kind(HandleKind::WorkingRows)?;
        self.bytes_usize()?;
        Ok(())
    }
}

/// A connected column reference and its immutable value dtype.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireConnectedColumn {
    /// The issued column token.
    pub handle: WireHandle,
    /// The dtype of the values the column contains.
    pub dtype: WireDtype,
}

impl WireConnectedColumn {
    /// Encodes the value dtype with an already issued token.
    ///
    /// # Errors
    ///
    /// When the token does not name a connected column or the dtype exceeds wire limits.
    pub fn from_model(handle: WireHandle, column: &ConnectedColumn) -> Result<Self, ModelError> {
        handle.require_kind(HandleKind::ConnectedColumn)?;
        Ok(Self {
            handle,
            dtype: WireDtype::from_model(column.dtype())?,
        })
    }

    /// Checks that the token names a connected column.
    ///
    /// # Errors
    ///
    /// When the token has the wrong kind.
    pub fn validate(&self) -> Result<(), ModelError> {
        self.handle.require_kind(HandleKind::ConnectedColumn)
    }
}

/// The graph origin of a connected list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WireListOrigin {
    /// The named column of a node.
    Column {
        /// The node's name.
        node: String,
        /// The column's name.
        column: String,
    },
    /// A list supplied as a graph parameter.
    Parameter,
}

impl From<&ListOrigin> for WireListOrigin {
    fn from(origin: &ListOrigin) -> Self {
        match origin {
            ListOrigin::Column { node, column } => Self::Column {
                node: node.clone(),
                column: column.clone(),
            },
            ListOrigin::Parameter => Self::Parameter,
        }
    }
}

impl From<WireListOrigin> for ListOrigin {
    fn from(origin: WireListOrigin) -> Self {
        match origin {
            WireListOrigin::Column { node, column } => Self::Column { node, column },
            WireListOrigin::Parameter => Self::Parameter,
        }
    }
}

/// The exact data of one named input, with its possible origin in the variant.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WireInput {
    /// A lazy frame supplied by another node.
    Table {
        /// The name used in a document.
        name: String,
        /// The name of the connected node.
        node: String,
        /// The connected frame token.
        frame: WireHandle,
    },
    /// A scalar supplied as a graph parameter.
    Value {
        /// The name used in a document.
        name: String,
        /// The exact typed value.
        value: WireScalar,
    },
    /// A column of another node or a list supplied as a graph parameter.
    List {
        /// The name used in a document.
        name: String,
        /// What supplies the values.
        origin: WireListOrigin,
        /// The connected column token.
        column: WireHandle,
    },
}

/// Named input bindings in wire order.
#[derive(Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WireInputs(pub Vec<WireInput>);

impl WireInput {
    fn name(&self) -> &str {
        match self {
            Self::Table { name, .. } | Self::Value { name, .. } | Self::List { name, .. } => name,
        }
    }

    fn matches_description(&self, description: &WireInputDescription) -> bool {
        if self.name() != description.name {
            return false;
        }
        match (self, &description.origin, &description.kind) {
            (Self::Table { node, .. }, WireOrigin::Node(actual), WireInputKind::Table(_)) => {
                node == actual
            }
            (Self::Value { .. }, WireOrigin::Parameter, WireInputKind::Value { .. })
            | (
                Self::List {
                    origin: WireListOrigin::Parameter,
                    ..
                },
                WireOrigin::Parameter,
                WireInputKind::List { .. },
            ) => true,
            (
                Self::List {
                    origin: WireListOrigin::Column { node, column },
                    ..
                },
                WireOrigin::Column {
                    node: actual_node,
                    column: actual_column,
                },
                WireInputKind::List { .. },
            ) => node == actual_node && column == actual_column,
            _ => false,
        }
    }
}

impl WireInputs {
    /// Checks unique names and the expected handle kinds without reading any backend data.
    ///
    /// # Errors
    ///
    /// When an input name is repeated or a token has the wrong kind.
    pub fn validate(&self) -> Result<(), ModelError> {
        let mut seen = HashSet::new();
        for input in &self.0 {
            let name = match input {
                WireInput::Table { name, frame, .. } => {
                    frame.require_kind(HandleKind::Frame)?;
                    name
                }
                WireInput::List { name, column, .. } => {
                    column.require_kind(HandleKind::ConnectedColumn)?;
                    name
                }
                WireInput::Value { name, .. } => name,
            };
            if !seen.insert(name) {
                return Err(ModelError::invalid(
                    "input name",
                    format!("repeated {name:?}"),
                ));
            }
        }
        Ok(())
    }

    fn validate_descriptions(
        &self,
        descriptions: &[WireInputDescription],
    ) -> Result<(), ModelError> {
        let mut bindings: Vec<_> = self.0.iter().collect();
        bindings.sort_unstable_by(|left, right| left.name().cmp(right.name()));
        if bindings.len() == descriptions.len()
            && bindings
                .iter()
                .zip(descriptions)
                .all(|(binding, description)| binding.matches_description(description))
        {
            Ok(())
        } else {
            Err(ModelError::shape(
                "input descriptions",
                "one description per binding in name order with matching origin and role",
            ))
        }
    }
}

/// A displayed column name and dtype, in the order the engine reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireColumnDescription {
    /// The column's exact name.
    pub name: String,
    /// The dtype spelling supplied for display.
    pub dtype: String,
}

impl From<&ColumnDescription> for WireColumnDescription {
    fn from(column: &ColumnDescription) -> Self {
        Self {
            name: column.name().to_owned(),
            dtype: column.dtype().to_owned(),
        }
    }
}

impl From<WireColumnDescription> for ColumnDescription {
    fn from(column: WireColumnDescription) -> Self {
        Self::new(column.name, column.dtype)
    }
}

/// Ordered preview rows and their displayed columns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WirePreview {
    /// The columns in output order.
    pub columns: Vec<WireColumnDescription>,
    /// The cells in row and column order. A null cell is absent.
    pub rows: Vec<Vec<Option<String>>>,
}

impl WirePreview {
    /// Copies the engine's rendered cells and metadata.
    #[must_use]
    pub fn from_model(preview: &Preview) -> Self {
        Self {
            columns: preview
                .columns()
                .iter()
                .map(WireColumnDescription::from)
                .collect(),
            rows: preview.rows().to_vec(),
        }
    }

    /// Checks that every row has one cell per column.
    ///
    /// # Errors
    ///
    /// When a row's width differs from the displayed columns.
    pub fn validate(&self) -> Result<(), ModelError> {
        if self.rows.iter().any(|row| row.len() != self.columns.len()) {
            return Err(ModelError::shape(
                "preview",
                "one cell per displayed column",
            ));
        }
        Ok(())
    }

    /// Restores the ordered preview without rendering its values again.
    ///
    /// # Errors
    ///
    /// When a row's width differs from the displayed columns.
    pub fn into_model(self) -> Result<Preview, ModelError> {
        self.validate()?;
        Ok(Preview::new(
            self.columns
                .into_iter()
                .map(ColumnDescription::from)
                .collect(),
            self.rows,
        ))
    }
}

/// The first rendered values and the number that follow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireFirstValues {
    /// Values in the order the engine rendered them.
    pub shown: Vec<Option<String>>,
    /// The number of values after the shown prefix.
    pub more: u64,
}

impl WireFirstValues {
    /// Encodes the existing presentation without reading the values again.
    ///
    /// # Errors
    ///
    /// When the number of remaining values exceeds the wire width.
    pub fn from_model(values: &FirstValues) -> Result<Self, ModelError> {
        Ok(Self {
            shown: values.shown().to_vec(),
            more: wire_count("more values", values.more())?,
        })
    }

    /// Checks the width of the number of remaining values.
    ///
    /// # Errors
    ///
    /// When the number exceeds a native size.
    pub fn validate(&self) -> Result<(), ModelError> {
        native_count("more values", self.more)?;
        Ok(())
    }

    /// Restores the ordered displayed values.
    ///
    /// # Errors
    ///
    /// When the number of remaining values exceeds a native size.
    pub fn into_model(self) -> Result<FirstValues, ModelError> {
        Ok(FirstValues::new(
            self.shown,
            native_count("more values", self.more)?,
        ))
    }
}

/// What supplies the graph input described by the engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WireOrigin {
    /// A node supplying its table.
    Node(String),
    /// A node supplying a specific column.
    Column {
        /// The node's name.
        node: String,
        /// The column's name.
        column: String,
    },
    /// A value or list supplied as a graph parameter.
    Parameter,
}

impl From<&Origin> for WireOrigin {
    fn from(origin: &Origin) -> Self {
        match origin {
            Origin::Node(name) => Self::Node(name.clone()),
            Origin::Column { node, column } => Self::Column {
                node: node.clone(),
                column: column.clone(),
            },
            Origin::Parameter => Self::Parameter,
        }
    }
}

impl From<WireOrigin> for Origin {
    fn from(origin: WireOrigin) -> Self {
        match origin {
            WireOrigin::Node(name) => Self::Node(name),
            WireOrigin::Column { node, column } => Self::Column { node, column },
            WireOrigin::Parameter => Self::Parameter,
        }
    }
}

/// Displayed input data without its underlying handle or scalar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WireInputKind {
    /// A table's columns in order.
    Table(Vec<WireColumnDescription>),
    /// A scalar with its displayed dtype and value.
    Value {
        /// The dtype spelling supplied for display.
        dtype: String,
        /// The displayed value, including an explicit null when absent.
        #[serde(deserialize_with = "required_option")]
        value: Option<String>,
    },
    /// A list with its displayed dtype and first values.
    List {
        /// The dtype spelling supplied for display.
        dtype: String,
        /// The first values and remaining count.
        values: WireFirstValues,
    },
}

/// The name, origin and displayed data of one input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireInputDescription {
    /// The name used in a document.
    pub name: String,
    /// What supplies the input.
    pub origin: WireOrigin,
    /// The data the engine displays for this input.
    pub kind: WireInputKind,
}

impl WireInputDescription {
    /// Encodes the name, origin and already displayed data.
    ///
    /// # Errors
    ///
    /// When a remaining value count exceeds the wire width.
    pub fn from_model(description: &InputDescription) -> Result<Self, ModelError> {
        let kind = match description.kind() {
            InputKind::Table(columns) => {
                WireInputKind::Table(columns.iter().map(WireColumnDescription::from).collect())
            }
            InputKind::Value { dtype, value } => WireInputKind::Value {
                dtype: dtype.clone(),
                value: value.clone(),
            },
            InputKind::List { dtype, values } => WireInputKind::List {
                dtype: dtype.clone(),
                values: WireFirstValues::from_model(values)?,
            },
        };
        Ok(Self {
            name: description.name().to_owned(),
            origin: description.origin().into(),
            kind,
        })
    }

    fn validate(&self) -> Result<(), ModelError> {
        if let WireInputKind::List { values, .. } = &self.kind {
            values.validate()?;
        }
        Ok(())
    }

    /// Restores the rendered input description.
    ///
    /// # Errors
    ///
    /// When a remaining value count exceeds a native size.
    pub fn into_model(self) -> Result<InputDescription, ModelError> {
        let kind = match self.kind {
            WireInputKind::Table(columns) => {
                InputKind::Table(columns.into_iter().map(ColumnDescription::from).collect())
            }
            WireInputKind::Value { dtype, value } => InputKind::Value { dtype, value },
            WireInputKind::List { dtype, values } => InputKind::List {
                dtype,
                values: values.into_model()?,
            },
        };
        Ok(InputDescription::new(self.name, self.origin.into(), kind))
    }
}

/// The parameters of the generated sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireSampleSpec {
    /// The number of distinct document keys to generate.
    pub keys: u32,
    /// Numeric filler columns after the document columns.
    pub filler_columns: u16,
}

impl From<SampleSpec> for WireSampleSpec {
    fn from(spec: SampleSpec) -> Self {
        Self {
            keys: spec.keys,
            filler_columns: spec.filler_columns,
        }
    }
}

impl From<WireSampleSpec> for SampleSpec {
    fn from(spec: WireSampleSpec) -> Self {
        Self {
            keys: spec.keys,
            filler_columns: spec.filler_columns,
        }
    }
}

/// Table dimensions and displayed columns in table order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireTableMetadata {
    /// The number of rows in the table.
    pub height: u64,
    /// Renderer metadata in table order.
    pub columns: Vec<WireColumnInfo>,
}

/// One column's display information and alignment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireColumnInfo {
    /// The name of the column.
    pub name: String,
    /// The engine's displayed dtype.
    pub data_type: String,
    /// Whether the renderer aligns cells as numbers.
    pub numeric: bool,
}

impl WireTableMetadata {
    /// Encodes table dimensions and already rendered column metadata.
    ///
    /// # Errors
    ///
    /// When the row count exceeds the wire width.
    pub fn from_model(metadata: &TableMetadata) -> Result<Self, ModelError> {
        let columns = metadata
            .columns
            .iter()
            .map(|column| WireColumnInfo {
                name: column.name.clone(),
                data_type: column.data_type.clone(),
                numeric: column.numeric,
            })
            .collect();
        Ok(Self {
            height: wire_count("table height", metadata.height)?,
            columns,
        })
    }

    fn validate(&self) -> Result<(), ModelError> {
        native_count("table height", self.height)?;
        Ok(())
    }

    /// Restores table dimensions and ordered renderer metadata.
    ///
    /// # Errors
    ///
    /// When the row count exceeds a native size.
    pub fn into_model(self) -> Result<TableMetadata, ModelError> {
        Ok(TableMetadata {
            height: native_count("table height", self.height)?,
            columns: self
                .columns
                .into_iter()
                .map(|column| ColumnInfo {
                    name: column.name,
                    data_type: column.data_type,
                    numeric: column.numeric,
                })
                .collect(),
        })
    }
}

/// What the worker says of its own memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireMemory {
    /// The bytes the worker's allocator counts as allocated.
    pub allocated: u64,
    /// The bytes past which the worker ends, or null when it has no such limit.
    #[serde(deserialize_with = "required_option")]
    pub stop_at: Option<u64>,
}

impl From<EngineMemory> for WireMemory {
    fn from(memory: EngineMemory) -> Self {
        Self {
            allocated: memory.allocated().get(),
            stop_at: memory.stop_at().map(Bytes::get),
        }
    }
}

impl From<WireMemory> for EngineMemory {
    fn from(memory: WireMemory) -> Self {
        Self::new(Bytes::new(memory.allocated), memory.stop_at.map(Bytes::new))
    }
}

/// A request to the engine. Request and parent correlation live in the envelope.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WireOperation {
    /// Open a lazy source plan.
    Scan {
        /// The source path in native units.
        path: NativePath,
        /// The file's format.
        format: WireFileFormat,
    },
    /// Resolve the exact ordered schema.
    Schema {
        /// The frame whose schema is requested.
        frame: WireHandle,
    },
    /// Resolve the columns for display.
    Columns {
        /// The frame whose columns are requested.
        frame: WireHandle,
    },
    /// Materialize the bounded editor window.
    WorkingRows {
        /// The frame to collect.
        frame: WireHandle,
        /// The requested maximum row count.
        rows: u64,
    },
    /// Start a whole document transaction.
    Document(WireDocumentRequest),
    /// Render previously collected rows.
    RenderPreview {
        /// The rows to display.
        rows: WireHandle,
    },
    /// Read a bound frame's column.
    ReadColumn {
        /// The frame supplying the column.
        frame: WireHandle,
        /// The exact column name.
        column: String,
    },
    /// Read the text of a graph parameter.
    ReadParameter {
        /// The parameter's authored dtype spelling.
        dtype: String,
        /// The authored value.
        text: String,
    },
    /// Resolve display descriptions for input bindings.
    DescribeInputs(WireInputs),
    /// Write the generated sample.
    GenerateSample {
        /// The target directory.
        directory: NativePath,
        /// The data to generate.
        spec: WireSampleSpec,
    },
    /// Load a window containing the first distinct keys.
    LoadKeys {
        /// The sample directory.
        directory: NativePath,
        /// The name of the key column.
        key_column: String,
        /// The number of distinct keys requested.
        keys: u32,
    },
    /// Open a stored Parquet table.
    OpenParquet {
        /// The table's directory.
        directory: NativePath,
    },
    /// Resolve the table's renderer metadata.
    TableMetadata {
        /// The open table.
        table: WireTableRef,
    },
    /// Read an ordered block of a table for display.
    Block {
        /// The open table.
        table: WireTableRef,
        /// The starting row.
        offset: u64,
        /// The requested maximum number of rows.
        length: u64,
        /// The names of the requested columns in output order.
        columns: Vec<String>,
    },
    /// Ask the engine pure questions in order.
    AskBatch(Vec<WireQuery>),
    /// Ask the worker how much memory it counts as its own.
    ///
    /// The worker answers at once, whatever its native work is doing, and the client asks it
    /// only of a worker it knows is running.
    Memory,
}

/// A reply with the operation and result type kept together.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WireReply {
    /// The lazy frame issued by a successful scan.
    Scan(WireResult<WireHandle, WireEngineError>),
    /// The resolved schema.
    Schema(WireResult<WireSchema, WireEngineError>),
    /// Column descriptions in schema order.
    Columns(WireResult<Vec<WireColumnDescription>, WireEngineError>),
    /// Collected rows, or none when the collection was cooperatively stopped.
    WorkingRows(WireResult<Option<WireWorkingRows>, WireEngineError>),
    /// Document completion, or none when the transaction was cooperatively stopped.
    Document(WireResult<Option<WireDocumentExecution>, WireEngineError>),
    /// Rendered columns and rows.
    RenderPreview(WireResult<WirePreview, WireEngineError>),
    /// Connected column token and dtype.
    ReadColumn(WireResult<WireConnectedColumn, WireInputError>),
    /// The checked parameter scalar.
    ReadParameter(WireResult<WireScalar, WireInputError>),
    /// The displayed inputs in their name order.
    DescribeInputs(WireResult<Vec<WireInputDescription>, WireInputError>),
    /// The paths written by sample generation.
    GenerateSample(WireResult<Vec<NativePath>, WireEngineError>),
    /// The issued in-memory table token.
    LoadKeys(WireResult<WireHandle, WireEngineError>),
    /// The issued stored-table token.
    OpenParquet(WireResult<WireHandle, WireEngineError>),
    /// The table's dimensions and display metadata.
    TableMetadata(WireResult<WireTableMetadata, WireEngineError>),
    /// The stream metadata for the block. Chunks carry the Arrow bytes separately.
    Block(WireResult<WireBlockStream, WireEngineError>),
    /// Each question's result in order.
    AskBatch(Vec<WireQueryAnswer>),
    /// What the worker says of its own memory.
    Memory(WireMemory),
}

impl WireOperation {
    /// Checks handle kinds and fixed width sizes where they enter the operation.
    ///
    /// # Errors
    ///
    /// When a handle has the wrong kind, a size exceeds the receiver's width, or a
    /// request has invalid document or input bindings.
    pub fn validate(&self) -> Result<(), ModelError> {
        match self {
            Self::Schema { frame } | Self::Columns { frame } | Self::ReadColumn { frame, .. } => {
                frame.require_kind(HandleKind::Frame)?;
            }
            Self::WorkingRows { frame, rows } => {
                frame.require_kind(HandleKind::Frame)?;
                native_count("working row count", *rows)?;
            }
            Self::RenderPreview { rows } => rows.require_kind(HandleKind::WorkingRows)?,
            Self::Document(document) => document.validate()?,
            Self::DescribeInputs(inputs) => inputs.validate()?,
            Self::TableMetadata { table } => table.validate()?,
            Self::Block {
                table,
                offset,
                length,
                ..
            } => {
                table.validate()?;
                native_count("block offset", *offset)?;
                native_count("block length", *length)?;
            }
            Self::Scan { .. }
            | Self::ReadParameter { .. }
            | Self::GenerateSample { .. }
            | Self::LoadKeys { .. }
            | Self::OpenParquet { .. }
            | Self::AskBatch(_)
            | Self::Memory => {}
        }
        Ok(())
    }
}

impl WireReply {
    /// Checks reply handle roles, native sizes and structural result metadata.
    ///
    /// # Errors
    ///
    /// When a successful result carries malformed metadata or an unexpected handle kind.
    pub fn validate(&self) -> Result<(), ModelError> {
        match self {
            Self::Block(WireResult::Value(block)) => {
                block.checked_length()?;
            }
            Self::Scan(WireResult::Value(frame)) => frame.require_kind(HandleKind::Frame)?,
            Self::WorkingRows(WireResult::Value(Some(rows))) => rows.validate()?,
            Self::Document(WireResult::Value(Some(document))) => document.validate()?,
            Self::RenderPreview(WireResult::Value(preview)) => preview.validate()?,
            Self::ReadColumn(WireResult::Value(column)) => column.validate()?,
            Self::DescribeInputs(WireResult::Value(inputs)) => {
                for input in inputs {
                    input.validate()?;
                }
            }
            Self::LoadKeys(WireResult::Value(table)) => table.require_kind(HandleKind::Table)?,
            Self::OpenParquet(WireResult::Value(table)) => {
                table.require_kind(HandleKind::ParquetTable)?
            }
            Self::TableMetadata(WireResult::Value(metadata)) => metadata.validate()?,
            _ => {}
        }
        Ok(())
    }

    /// Checks that a reply carries the requested operation's result type.
    ///
    /// Check the successful result's model when converting it for the caller.
    ///
    /// # Errors
    ///
    /// When the operation differs or a batch has a different count or type of answers.
    pub fn validate_for(&self, operation: &WireOperation) -> Result<(), ModelError> {
        match (operation, self) {
            (WireOperation::DescribeInputs(inputs), Self::DescribeInputs(result)) => {
                if let WireResult::Value(descriptions) = result {
                    inputs.validate_descriptions(descriptions)?;
                }
                Ok(())
            }
            (WireOperation::Scan { .. }, Self::Scan(_))
            | (WireOperation::Schema { .. }, Self::Schema(_))
            | (WireOperation::Columns { .. }, Self::Columns(_))
            | (WireOperation::WorkingRows { .. }, Self::WorkingRows(_))
            | (WireOperation::Document(_), Self::Document(_))
            | (WireOperation::RenderPreview { .. }, Self::RenderPreview(_))
            | (WireOperation::ReadColumn { .. }, Self::ReadColumn(_))
            | (WireOperation::ReadParameter { .. }, Self::ReadParameter(_))
            | (WireOperation::GenerateSample { .. }, Self::GenerateSample(_))
            | (WireOperation::LoadKeys { .. }, Self::LoadKeys(_))
            | (WireOperation::OpenParquet { .. }, Self::OpenParquet(_))
            | (WireOperation::TableMetadata { .. }, Self::TableMetadata(_))
            | (WireOperation::Block { .. }, Self::Block(_))
            | (WireOperation::Memory, Self::Memory(_)) => Ok(()),
            (WireOperation::AskBatch(questions), Self::AskBatch(answers)) => {
                if questions.len() != answers.len() {
                    return Err(ModelError::shape(
                        "question batch",
                        "one answer per question",
                    ));
                }
                for (question, answer) in questions.iter().zip(answers) {
                    answer.validate_for(question)?;
                }
                Ok(())
            }
            _ => Err(ModelError::shape("engine reply", "the requested operation")),
        }
    }
}
