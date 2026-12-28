//! Runtime models and editor questions shared by dageist and its execution engines.

#![forbid(unsafe_code)]
#![deny(clippy::dbg_macro, clippy::print_stderr, clippy::print_stdout)]

mod build_error;
mod call;
mod categories;
mod dtype;
mod engine;
mod environment;
mod error;
mod execution;
mod handles;
mod inputs;
pub mod limits;
mod location;
mod memory;
mod number;
mod observations;
mod operation;
pub mod polars;
mod refusal;
mod request;
pub mod sample;
mod scalar;
mod settings;
mod timezone;
mod types;
mod values;
pub mod wire;

pub use build_error::BuildError;
pub use call::{Call, Expression, NamedArgument, Root, Value};
pub use categories::{CategoricalPhysical, Categories, EnumCategories};
pub use dtype::{DocumentDtype, DtypeError, TimeZoneDiagnostic};
pub use engine::{
    DocumentRuns, Engine, FrameCache, FrameCaching, FrameColumns, FrameRows, FrameScans,
    FrameSchemas, GraphEngine, InputReads, OperationResult, Previews, SampleTables, StoredTables,
};
pub use environment::EnvironmentChange;
pub use error::{EngineError, PolarsPanic, StaleHandle};
pub use execution::{
    AllowedStep, DocumentExecution, DocumentGate, DocumentMode, EngineContext, NativeOutcome,
    NativeStep, StepDecision, WalkTurn,
};
pub use handles::{
    ConnectedColumn, Frame, FrameCacheGeneration, HandleError, HandleOwner, ParkedFrame,
    ParquetTable, Table, TableRef, WorkingRows,
};
pub use inputs::{
    DuplicateInput, InputBinding, InputDescription, InputError, InputFacts, InputKind,
    InputLiteral, Inputs, ListOrigin, Origin, PARAMETER_DTYPES,
};
pub use location::{EmptyStepId, Location, Segment, StepId};
pub use memory::{Bytes, EngineMemory};
pub use number::format_float;
pub use observations::{
    Change, ColumnChange, ColumnValues, Counted, ExpressionDtypes, Resolution, RunCause,
    StepRefusal, StepRows,
};
pub use operation::{
    Block, ColumnDescription, ColumnInfo, FileFormat, Preview, SampleSpec, TableMetadata,
};
pub use refusal::{Refusal, RefusalSource, Rule, Stage};
pub use request::{CancelHook, CancellationObserver, RequestContext};
pub use scalar::{FiniteFloat, LiteralValue, NonFiniteFloat, Scalar, ScalarError, ScalarValue};
pub use settings::{
    EngineSettings, MachinePercent, Megabytes, MemoryAmount, SettingError, ThreadCount,
};
pub use timezone::{
    ResolvedTimeZone, TimeZoneError, TimeZonePolicy, resolve_time_zone, time_zone_policy,
};
pub use types::{Dtype, DuplicateColumn, Field, Schema, TimeUnit};
pub use values::{FIRST_VALUES, FirstValues};
