//! Requests and results for the portable engine operations.
//!
//! The list in `define_operations!` names each operation once, and the macro writes the enums and
//! the lookups from it. `OperationKind::ALL` lists the payload-free kinds. The client, the worker
//! and the tests take their operations from these definitions. A worker is asked only what
//! it advertised.
//!
//! A question answers a missed deadline in the role of the question it asked, so its entry builds
//! the answer from the question. The memory has no deadline to miss, and its entry says so. For
//! both operations `OperationKind::deadline_reply` is `None`.
//!
//! `Ask` is one operation with one question and one answer. The cache of pure answers uses the
//! question as its key, so a pure answer is cached whether a document or a caller asked it. The
//! group of questions is the capability `Questions`. Every worker advertises it, and the client
//! requires it at negotiation.
//!
//! The questions stay in this list because the same worker serves them, the same queue admits them
//! and the same deadline answers them. A second list would repeat the lookups that this list writes
//! once. `DocumentGate` and `QuestionContext` stay in the engine traits of the contract. The gate
//! belongs to the engine trait `DocumentRuns`, which runs a document. A question that a turn asks
//! has a meaning with its turn.
//!
//! # Add an operation
//!
//! A new operation takes one entry in the list, its implementation and one line in the contract
//! test table in `tests/wire_operations.rs`. Each other place that decides what the operation means
//! is a `match` with no wildcard arm. The compiler names each place that the change missed:
//!
//! - `WireOperation::validate` and `WireReply::validate` in this file.
//! - In the client, `stale_binding` in `supervisor/admission.rs` and `decode_reply` in `frames.rs`.
//!   The first tests whether a request binds handles of an old epoch.
//! - In the worker, the variants of `Operation` in `engine_worker/operations.rs` and its methods
//!   `admit`, `kind`, `execute`, `requires_native`, `inline_reply`, `stop` and
//!   `schema_resolution_stop`, and `Refusal::of`. These say whether the operation needs a native
//!   session, which reply it answers on its own, and how a stop and a refusal reach it.
//! - The test table of the contract. It holds one sample and one expected capability for each kind,
//!   written apart from the macro, so another source checks the macro. A kind that the capability
//!   table omits stops the build. A kind that the samples omit fails the test that compares them to
//!   the list of kinds.
//!
//! `WireOperation::stoppable_call` names the operations that a worker can stop and whose reply the
//! client settles. It matches with a wildcard arm, so a new stoppable operation needs a line there.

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
    Capability, HandleKind, ModelError, StoppableCall, WireBlockStream, WireCall,
    WireDocumentExecution, WireDocumentMode, WireDocumentRequest, WireDtype, WireEngineError,
    WireHandle, WireInputError, WireQuery, WireQueryAnswer, WireResult, WireScalar, WireSchema,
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
    /// Comma-separated values with a header.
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
    WorkingWindow(WireHandle),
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
            Self::WorkingWindow(table) => table.require_kind(HandleKind::Table),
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
#[derive(Debug, Clone, Serialize, Deserialize)]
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
#[derive(Debug, Clone, Serialize, Deserialize)]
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
    pub dtype: String,
    /// Whether the renderer aligns cells as numeric.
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
                dtype: column.dtype.clone(),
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
                    dtype: column.dtype,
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

/// The pattern of the operation a failure answers, by how it answers.
macro_rules! failure_pattern {
    ($variant:ident, engine) => {
        Self::$variant { .. }
    };
    ($variant:ident, { $pattern:pat, $failure:ident => $reply:expr }) => {
        $pattern
    };
}

/// The reply a failure of the engine gives, by how the operation answers it. A question answers in
/// the role of its own, and the memory has no failure to answer.
macro_rules! failure_reply {
    ($variant:ident, engine, $error:ident) => {
        Some(WireReply::$variant(WireResult::Engine($error)))
    };
    ($variant:ident, { $pattern:pat, $failure:ident => $reply:expr }, $error:ident) => {{
        let $failure = $error;
        $reply
    }};
}

/// The reply a failure gives that the kind of operation alone settles.
macro_rules! kind_failure_reply {
    ($variant:ident, engine, $error:ident) => {
        Some(WireReply::$variant(WireResult::Engine($error)))
    };
    ($variant:ident, { $pattern:pat, $failure:ident => $reply:expr }, $error:ident) => {
        None
    };
}

/// The capability an operation needs, or none.
macro_rules! capability_of {
    (none) => {
        None
    };
    ($capability:ident) => {
        Some(Capability::$capability)
    };
}

/// The one definition of the engine's operations.
///
/// Each entry names an operation, its request payload, its reply, the capability a worker must
/// advertise to serve it and how it answers when its request has run out of time. The macro
/// derives the request and reply enums, which reply answers which request, the capability and the
/// deadline reply, so a new operation is one entry here and its implementation where the engine
/// runs it: every other `match` on an operation is exhaustive and the compiler names it.
///
/// `deadline: engine` answers a failure of the engine, a deadline or a panic of Polars, in the
/// operation's own result. An operation that answers otherwise gives its arm:
/// `{ pattern, failure => reply }`, where `failure` names the engine failure the reply holds, and
/// the reply is an `Option` whose `None` says the operation cannot fail.
macro_rules! define_operations {
    (
        $(
            $(#[$request_meta:meta])*
            $variant:ident $( ( $($tuple:tt)* ) )? $( { $($fields:tt)* } )?
            => $(#[$reply_meta:meta])* $reply:ty,
            capability: $capability:ident,
            deadline: $deadline:tt;
        )*
    ) => {
        /// A request to the engine. Request and parent correlation live in the envelope.
        #[derive(Debug, Clone, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case", deny_unknown_fields)]
        pub enum WireOperation {
            $(
                $(#[$request_meta])*
                $variant $( ( $($tuple)* ) )? $( { $($fields)* } )?,
            )*
        }

        /// A reply with the operation and result type kept together.
        #[derive(Debug, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case", deny_unknown_fields)]
        pub enum WireReply {
            $(
                $(#[$reply_meta])*
                $variant($reply),
            )*
        }

        /// What an operation is, without its payload.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum OperationKind {
            $(
                #[doc = concat!("The `", stringify!($variant), "` operation.")]
                $variant,
            )*
        }

        impl OperationKind {
            /// Every kind of operation, in definition order.
            pub const ALL: &'static [Self] = &[$( Self::$variant ),*];

            /// The capability a worker must advertise to serve the operation, or none.
            #[must_use]
            pub const fn capability(self) -> Option<Capability> {
                match self {
                    $( Self::$variant => capability_of!($capability), )*
                }
            }

            /// The reply that answers an operation of this kind when its request has run out of
            /// time, when the kind settles it.
            ///
            /// It is absent for an operation whose reply depends on its payload, such as a
            /// question, and for one with no deadline to miss, such as the worker's memory:
            /// [`WireOperation::deadline_reply`] gives the reply of an operation at hand.
            #[must_use]
            pub fn deadline_reply(self) -> Option<WireReply> {
                self.failure_reply(WireEngineError::deadline())
            }

            /// The reply that answers an operation of this kind with `error`, an engine failure,
            /// when the kind settles it, in the result the operation's own reply holds.
            ///
            /// It is absent where the reply depends on the payload, as a question's does, and for
            /// the worker's memory, which cannot fail.
            /// [`WireOperation::failure_reply`] gives the reply of an operation at hand.
            #[must_use]
            pub fn failure_reply(self, error: WireEngineError) -> Option<WireReply> {
                match self {
                    $( Self::$variant => kind_failure_reply!($variant, $deadline, error), )*
                }
            }
        }

        impl WireOperation {
            /// What the operation is, without its payload.
            #[must_use]
            pub const fn kind(&self) -> OperationKind {
                match self {
                    $( Self::$variant { .. } => OperationKind::$variant, )*
                }
            }

            /// The capability a worker must advertise to serve the operation, or none.
            #[must_use]
            pub const fn capability(&self) -> Option<Capability> {
                self.kind().capability()
            }

            /// The reply that answers the operation when its request has run out of time.
            ///
            /// It is absent for an operation with no deadline to miss, which the worker answers
            /// at once.
            #[must_use]
            pub fn deadline_reply(&self) -> Option<WireReply> {
                self.failure_reply(WireEngineError::deadline())
            }

            /// The reply that answers the operation with `error`, an engine failure, in the
            /// result its own reply holds.
            ///
            /// It is absent for an operation that cannot fail, which the worker answers at once.
            #[must_use]
            pub fn failure_reply(&self, error: WireEngineError) -> Option<WireReply> {
                match self {
                    $( failure_pattern!($variant, $deadline) => {
                        failure_reply!($variant, $deadline, error)
                    } )*
                }
            }
        }

        impl WireReply {
            /// Whether the reply is of the type the operation asks for.
            fn answers(&self, operation: &WireOperation) -> bool {
                matches!(
                    (operation, self),
                    $( (WireOperation::$variant { .. }, Self::$variant(_)) )|*
                )
            }
        }
    };
}

define_operations! {
    /// Open a lazy source plan.
    Scan {
        /// The source path in native units.
        path: NativePath,
        /// The file's format.
        format: WireFileFormat,
    }
    => /// The lazy frame issued by a successful scan.
        WireResult<WireHandle, WireEngineError>,
    capability: Frames,
    deadline: engine;

    /// Plan the scan of one file by the call of a reader.
    ReadFile {
        /// The reader's call, which the worker admits before it reads.
        reader: WireCall,
        /// The file's path in native units.
        path: NativePath,
    }
    => /// The lazy frame issued by a successful scan.
        WireResult<WireHandle, WireEngineError>,
    capability: Frames,
    deadline: engine;

    /// Plan an empty table, of zero columns and zero rows.
    EmptyFrame
    => /// The lazy frame issued for the empty table.
        WireResult<WireHandle, WireEngineError>,
    capability: Frames,
    deadline: engine;

    /// Resolve the exact ordered schema.
    Schema {
        /// The frame whose schema is requested.
        frame: WireHandle,
    }
    => /// The resolved schema.
        WireResult<WireSchema, WireEngineError>,
    capability: Frames,
    deadline: engine;

    /// Resolve the columns for display.
    Columns {
        /// The frame whose columns are requested.
        frame: WireHandle,
    }
    => /// Column descriptions in schema order.
        WireResult<Vec<WireColumnDescription>, WireEngineError>,
    capability: Frames,
    deadline: engine;

    /// Materialize the bounded editor window.
    WorkingRows {
        /// The frame to collect.
        frame: WireHandle,
        /// The requested maximum row count.
        rows: u64,
    }
    => /// Collected rows, or `None` when the collection was cooperatively stopped.
        WireResult<Option<WireWorkingRows>, WireEngineError>,
    capability: Frames,
    deadline: engine;

    /// Start a whole document transaction.
    Document(WireDocumentRequest)
    => /// Document completion, or `None` when the transaction was cooperatively stopped.
        WireResult<Option<WireDocumentExecution>, WireEngineError>,
    capability: Documents,
    deadline: engine;

    /// Render previously collected rows.
    RenderPreview {
        /// The rows to display.
        rows: WireHandle,
    }
    => /// Rendered columns and rows.
        WireResult<WirePreview, WireEngineError>,
    capability: Frames,
    deadline: engine;

    /// Read a bound frame's column.
    ReadColumn {
        /// The frame supplying the column.
        frame: WireHandle,
        /// The exact column name.
        column: String,
    }
    => /// Connected column token and dtype.
        WireResult<WireConnectedColumn, WireInputError>,
    capability: Frames,
    deadline: engine;

    /// Read the string of a graph parameter.
    ParseParameter {
        /// The parameter's authored dtype spelling.
        dtype: String,
        /// The authored value.
        text: String,
    }
    => /// The checked parameter scalar.
        WireResult<WireScalar, WireInputError>,
    capability: Frames,
    deadline: engine;

    /// Resolve display descriptions for input bindings.
    DescribeInputs(WireInputs)
    => /// The displayed inputs in their name order.
        WireResult<Vec<WireInputDescription>, WireInputError>,
    capability: Frames,
    deadline: engine;

    /// Write the generated sample.
    GenerateSample {
        /// The target directory.
        directory: NativePath,
        /// The data to generate.
        spec: WireSampleSpec,
    }
    => /// The paths written by sample generation.
        WireResult<Vec<NativePath>, WireEngineError>,
    capability: Tables,
    deadline: engine;

    /// Load a window containing the first distinct keys.
    LoadKeys {
        /// The sample directory.
        directory: NativePath,
        /// The name of the key column.
        key_column: String,
        /// The number of distinct keys requested.
        keys: u32,
    }
    => /// The issued in-memory table token.
        WireResult<WireHandle, WireEngineError>,
    capability: Tables,
    deadline: engine;

    /// Open a stored Parquet table.
    OpenParquet {
        /// The table's directory.
        directory: NativePath,
    }
    => /// The issued stored-table token.
        WireResult<WireHandle, WireEngineError>,
    capability: Tables,
    deadline: engine;

    /// Resolve the table's renderer metadata.
    TableMetadata {
        /// The open table.
        table: WireTableRef,
    }
    => /// The table's dimensions and display metadata.
        WireResult<WireTableMetadata, WireEngineError>,
    capability: Tables,
    deadline: engine;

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
    }
    => /// The stream metadata for the block. Chunks carry the Arrow bytes separately.
        WireResult<WireBlockStream, WireEngineError>,
    capability: Tables,
    deadline: engine;

    /// Ask the engine one pure question.
    Ask(WireQuery)
    => /// The question's answer.
        WireQueryAnswer,
    capability: Questions,
    deadline: { Self::Ask(question), error => Some(WireReply::Ask(question.failure_answer(error))) };

    /// Ask the worker how much memory it counts as its own.
    ///
    /// The worker answers at once, whatever its native work is doing, and the client asks it
    /// only of a worker it knows is running.
    Memory
    => /// What the worker says of its own memory.
        WireMemory,
    capability: none,
    deadline: { Self::Memory, _error => None };
}

impl WireOperation {
    /// The kind of call the operation is, when its worker can be asked to stop it and must have
    /// its reply settled.
    #[must_use]
    pub const fn stoppable_call(&self) -> Option<StoppableCall> {
        match self {
            Self::WorkingRows { .. } => Some(StoppableCall::WorkingRows),
            Self::Document(document)
                if matches!(document.mode, WireDocumentMode::SchemaResolution { .. }) =>
            {
                Some(StoppableCall::SchemaResolution)
            }
            _ => None,
        }
    }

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
            | Self::ReadFile { .. }
            | Self::EmptyFrame
            | Self::ParseParameter { .. }
            | Self::GenerateSample { .. }
            | Self::LoadKeys { .. }
            | Self::OpenParquet { .. }
            | Self::Ask(_)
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
            Self::Scan(WireResult::Value(frame))
            | Self::ReadFile(WireResult::Value(frame))
            | Self::EmptyFrame(WireResult::Value(frame)) => {
                frame.require_kind(HandleKind::Frame)?;
            }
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
            Self::Scan(_)
            | Self::ReadFile(_)
            | Self::EmptyFrame(_)
            | Self::Schema(_)
            | Self::Columns(_)
            | Self::WorkingRows(_)
            | Self::Document(_)
            | Self::RenderPreview(_)
            | Self::ReadColumn(_)
            | Self::ParseParameter(_)
            | Self::DescribeInputs(_)
            | Self::GenerateSample(_)
            | Self::LoadKeys(_)
            | Self::OpenParquet(_)
            | Self::TableMetadata(_)
            | Self::Block(_)
            | Self::Ask(_)
            | Self::Memory(_) => {}
        }
        Ok(())
    }

    /// Checks that a reply carries the requested operation's result type.
    ///
    /// Check the successful result's model when converting it for the caller.
    ///
    /// # Errors
    ///
    /// When the operation differs or an answer is not of the question's type.
    pub fn validate_for(&self, operation: &WireOperation) -> Result<(), ModelError> {
        if !self.answers(operation) {
            return Err(ModelError::shape("engine reply", "the requested operation"));
        }
        match (operation, self) {
            (WireOperation::DescribeInputs(inputs), Self::DescribeInputs(result)) => {
                if let WireResult::Value(descriptions) = result {
                    inputs.validate_descriptions(descriptions)?;
                }
                Ok(())
            }
            (WireOperation::Ask(question), Self::Ask(answer)) => answer.validate_for(question),
            _ => Ok(()),
        }
    }
}
