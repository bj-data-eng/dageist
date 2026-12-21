//! Checked engine wire framing and the shared compatibility digest.
//!
//! A header establishes a bounded payload length. A frame pairs that header
//! with bytes that match its declared length and checksum. Pipe endpoints own
//! reading and writing the bytes.
//!
//! # Layers
//!
//! - `frame` holds the 20-byte header, its checksum and the limits of the two frame kinds. A
//!   control frame holds 8 MiB at most, and a binary chunk holds 1 MiB at most. `FrameReader` turns
//!   the bytes of a stream into frames for the client and the worker. It performs no input or
//!   output. It says how many bytes it wants next, and it refuses an oversized length before it
//!   reads any payload.
//! - `control` holds the control messages. A message is a JSON envelope with the fields `epoch`,
//!   `id` and `body`. The body has one tag, such as `request`, `reply`, `walk` or `decide`. The
//!   `id` zero marks the messages of the connection: `hello`, `welcome` and `release`. A schema
//!   read or a question of a document has its own request ID and names the document request that it
//!   serves.
//! - `transfers` and `chunks` carry a body that does not fit one control frame. An announcement
//!   names the stream and the exact number of encoded bytes. The chunks follow, each with a 28-byte
//!   prefix that holds the epoch, the request ID, the stream ID and a 32-bit ordinal. One control
//!   transfer carries 64 MiB at most. A block of a table travels as its own stream of chunks, with
//!   [`MAX_BLOCK_BYTES`] of Arrow bytes at most.
//! - `operations` holds the requests and the replies of the engine. `queries` holds the pure
//!   questions. The modules `calls`, `scalars`, `dtypes`, `document` and `diagnostics` hold the
//!   values that these messages carry. Wide integers travel as decimal strings and floats as
//!   hexadecimal bit strings. Nested calls, types and values travel in bounded lists in postorder,
//!   so the JSON nesting stays shallow at every supported document depth.
//!
//! A receiver checks the IDs and the roles of a message before it converts the body into the shared
//! engine types. The conversions keep integer widths, float bits, field order, native path units
//! and typed error reasons. The client retires the worker generation that sends a frame that is
//! incomplete, stray, out of order or invalid.
//!
//! A request carries its remaining time budget in milliseconds. The worker starts a local deadline
//! from the budget when it accepts the first frame, and each continuation can shorten the deadline.
//! A zero budget or an expired local deadline gives the typed deadline failure and discards the
//! unfinished operation. The one frame writer of the worker can interleave bounded block chunks
//! with other replies.
//!
//! # Handshake and digest
//!
//! The client sends the first message, `Hello`, in an envelope with the epoch of the connection.
//! The `Hello` holds the protocol version, the compatibility digest that the client expects and
//! the time zone policy. The worker answers with `Welcome` in the same epoch. The `Welcome` holds
//! the protocol version, the capabilities, the digest, the build identity and the policy of the
//! worker. The client admits work after it validates the `Welcome`.
//!
//! The digest is a SHA-256 over a sorted, domain-tagged and length-delimited manifest. The domains
//! are the wire, the contract, the catalogue, the rules and the four measured tables. The wire and
//! the contract list their source files and the pins of the dependencies that shape the encoding.
//! The module `manifest` says how the digest reads a source file.
//!
//! The catalogue crate adds its own domains and calculates the digest, which both ends of the
//! connection use. The manifest has no entry for the words of the editor or for its walk.
//!
//! The `Welcome` also carries a build identity that the worker composes. Two compatible builds can
//! have different build identities. The cache of pure answers keys on the build identity.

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
