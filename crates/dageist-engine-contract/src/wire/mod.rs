//! Checked engine wire framing and the shared compatibility digest.
//!
//! A header establishes a bounded payload length. A frame pairs that header
//! with bytes that match its declared length and checksum. Pipe endpoints own
//! reading and writing the bytes.

mod calls;
mod chunks;
mod compatibility;
mod control;
mod diagnostics;
mod document;
mod dtypes;
mod frame;
mod identifiers;
mod locations;
mod manifest;
mod model;
mod numbers;
mod operations;
mod queries;
mod results;
mod scalars;
mod transfers;

pub use calls::WireCall;
pub use chunks::{ChunkAddress, ChunkError, MAX_BLOCK_BYTES, WireBlockStream, WireChunk};
pub use compatibility::{
    CompatibilityDigest, CompatibilityDomain, CompatibilityEntry, ManifestError,
};
pub use control::{
    BuildIdentity, Capability, ControlBody, ControlError, ControlStream, Hello, PROTOCOL_VERSION,
    StoppableCall, Welcome, WireContinuation, WireControl, WireDocumentTurn, WireRequest,
};
pub use diagnostics::{
    WireBuildError, WireCalendarUnit, WireDateParseError, WireDurationError, WireEngineError,
    WireInputError, WireIoKind, WireLiteralError, WirePatternError, WireRangeEndpoint,
    WireRangeError, WireRefusal, WireRunCause, WireTimeZoneError,
};
pub use document::{
    WireColumnChange, WireColumnValues, WireDecision, WireDocumentExecution, WireDocumentMode,
    WireDocumentRequest, WireExpressionDtypes, WireNativeOutcome, WireNativeStep, WireStepRefusal,
    WireStepRows, WireWalkTurn,
};
pub use dtypes::{WireDocumentDtype, WireDtype, WireSchema, WireTimeUnit};
pub use frame::{
    FRAME_HEADER_LEN, FrameError, FrameHeader, FrameKind, FrameProgress, FrameReader, WireFrame,
};
pub use identifiers::{Epoch, HandleKind, RequestId, StreamId, WireHandle};
pub use locations::{WireLocation, WireStepId};
pub use manifest::compatibility_entries;
pub use model::ModelError;
pub use operations::{
    NativePath, OperationKind, WireColumnDescription, WireColumnInfo, WireConnectedColumn,
    WireFileFormat, WireFirstValues, WireInput, WireInputDescription, WireInputKind, WireInputs,
    WireListOrigin, WireMemory, WireOperation, WireOrigin, WirePreview, WireReply, WireSampleSpec,
    WireTableMetadata, WireTableRef, WireWorkingRows,
};
pub use queries::{
    WireDurationUse, WireQuery, WireQueryAnswer, WireRangeBound, WireRangeCount, WireRangeRequest,
    WireTemporalDtype, WireTemporalRange,
};
pub use results::WireResult;
pub use scalars::{WireLiteralValue, WireScalar};
pub use transfers::{ControlPacket, ControlTransfer, TransferError, TransferRole};

/// Maximum number of outstanding top-level requests for a worker generation.
///
/// The request for the worker's memory is not counted: a worker accepts one beside these, while
/// none is open, and answers it without a lane, so that its memory can be read whatever they hold.
pub const MAX_OUTSTANDING_REQUESTS: usize = 8;
