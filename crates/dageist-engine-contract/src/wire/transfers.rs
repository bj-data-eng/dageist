//! Bounded control packets and a single addressed reassembly.

use std::{error::Error, fmt};

use super::control::reserve_payload;
use super::{
    ChunkAddress, ChunkError, ControlBody, ControlError, ControlStream, Epoch, FrameKind,
    RequestId, StreamId, WireChunk, WireControl, WireFrame,
};

const TRANSFER_LIMIT: usize = 64 * 1024 * 1024;

/// The inner control role authorized by the receiving endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferRole {
    /// A top-level operation, carrying its remaining worker budget.
    Request,
    /// A reply to an already admitted operation.
    Reply,
}

/// A control payload ready to send as one frame or a declaration followed by binary chunks.
///
/// The sender retains one encoded payload and produces at most one new chunk per call.
#[derive(Debug)]
pub struct ControlPacket {
    first: Option<WireFrame>,
    outgoing: Option<OutgoingTransfer>,
}

#[derive(Debug)]
struct OutgoingTransfer {
    epoch: Epoch,
    request: RequestId,
    stream: StreamId,
    bytes: Vec<u8>,
    offset: usize,
}

impl ControlPacket {
    /// Encodes a control using its existing budget when one is present.
    ///
    /// # Errors
    ///
    /// Refuses invalid encoding, a payload beyond its carrying limit, or an oversized
    /// body whose role requires direct framing.
    pub fn encode(control: &WireControl, stream: StreamId) -> Result<Self, TransferError> {
        let (limit, remaining_ms) = match control.body() {
            ControlBody::Request(request) => (TRANSFER_LIMIT, Some(request.remaining_ms)),
            ControlBody::Reply(_) => (TRANSFER_LIMIT, None),
            _ => (FrameKind::Control.payload_limit(), None),
        };
        let bytes = control
            .encode_payload(limit)
            .map_err(TransferError::Control)?;
        Self::from_encoded(control, stream, bytes, remaining_ms)
    }

    /// Encodes a request, sampling its live budget once after bounded operation serialization.
    ///
    /// The sampled value appears in both the inner request and any stream declaration.
    ///
    /// # Errors
    ///
    /// Refuses a body other than a request, an invalid encoding, or a payload beyond
    /// the aggregate limit including the sampled budget digits.
    pub fn encode_request(
        control: &WireControl,
        stream: StreamId,
        remaining_ms: impl FnOnce() -> u64,
    ) -> Result<Self, TransferError> {
        if !matches!(control.body(), ControlBody::Request(_)) {
            return Err(TransferError::WrongRole(TransferRole::Request));
        }
        let (bytes, budget) = control
            .encode_payload_with_budget(TRANSFER_LIMIT, remaining_ms)
            .map_err(TransferError::Control)?;
        Self::from_encoded(control, stream, bytes, budget)
    }

    fn from_encoded(
        control: &WireControl,
        stream: StreamId,
        bytes: Vec<u8>,
        remaining_ms: Option<u64>,
    ) -> Result<Self, TransferError> {
        if bytes.len() <= FrameKind::Control.payload_limit() {
            let frame = WireFrame::new(FrameKind::Control, bytes)
                .map_err(ControlError::Frame)
                .map_err(TransferError::Control)?;
            return Ok(Self {
                first: Some(frame),
                outgoing: None,
            });
        }
        if matches!(control.body(), ControlBody::Request(request) if request.parent_document.is_some())
        {
            return Err(TransferError::NestedRequest);
        }
        let epoch = control.epoch();
        let request =
            control
                .request_id()
                .ok_or(TransferError::Control(ControlError::Correlation {
                    expects_id: true,
                }))?;
        let length = u64::try_from(bytes.len()).map_err(|_| TransferError::LengthOverflow)?;
        let first = WireControl::new(
            epoch,
            Some(request),
            ControlBody::Transfer(ControlStream {
                stream,
                length,
                remaining_ms,
            }),
        )
        .and_then(|declaration| declaration.encode())
        .map_err(TransferError::Control)?;
        Ok(Self {
            first: Some(first),
            outgoing: Some(OutgoingTransfer {
                epoch,
                request,
                stream,
                bytes,
                offset: 0,
            }),
        })
    }

    /// Identifies the announced stream, if this packet uses chunks.
    #[must_use]
    pub fn stream_id(&self) -> Option<StreamId> {
        self.outgoing.as_ref().map(|outgoing| outgoing.stream)
    }

    /// Takes the next encoded frame in wire order.
    ///
    /// # Errors
    ///
    /// Returns a framing or ordinal error if the next addressed chunk cannot be formed.
    pub fn next_frame(&mut self) -> Result<Option<WireFrame>, TransferError> {
        if let Some(first) = self.first.take() {
            return Ok(Some(first));
        }
        let Some(outgoing) = &mut self.outgoing else {
            return Ok(None);
        };
        let remaining = &outgoing.bytes[outgoing.offset..];
        if remaining.is_empty() {
            return Ok(None);
        }
        let limit = WireChunk::data_limit();
        let ordinal =
            u32::try_from(outgoing.offset / limit).map_err(|_| TransferError::OrdinalOverflow)?;
        let data = &remaining[..remaining.len().min(limit)];
        let address = ChunkAddress::new(outgoing.epoch, outgoing.request, outgoing.stream, ordinal);
        let frame = WireChunk::encode(address, data).map_err(TransferError::Chunk)?;
        outgoing.offset += data.len();
        Ok(Some(frame))
    }
}

/// An authorized, bounded receiver for one encoded control.
#[derive(Debug)]
pub struct ControlTransfer {
    epoch: Epoch,
    request: RequestId,
    metadata: ControlStream,
    role: TransferRole,
    length: usize,
    ordinal: u32,
    bytes: Option<Vec<u8>>,
}

impl ControlTransfer {
    /// Checks an endpoint-authorized declaration without reserving its announced size.
    ///
    /// The endpoint admits the epoch and request correlation before calling this method.
    ///
    /// # Errors
    ///
    /// Refuses a zero or oversized total, or a worker budget inconsistent with the role.
    pub fn new(
        epoch: Epoch,
        id: RequestId,
        metadata: ControlStream,
        role: TransferRole,
    ) -> Result<Self, TransferError> {
        let length = usize::try_from(metadata.length)
            .ok()
            .filter(|length| (1..=TRANSFER_LIMIT).contains(length))
            .ok_or(TransferError::InvalidLength(metadata.length))?;
        if metadata.remaining_ms.is_some() != (role == TransferRole::Request) {
            return Err(TransferError::BudgetRole(role));
        }
        Ok(Self {
            epoch,
            request: id,
            metadata,
            role,
            length,
            ordinal: 0,
            bytes: Some(Vec::new()),
        })
    }

    /// Accepts the next verified binary frame and yields a control only on exact completion.
    ///
    /// # Errors
    ///
    /// Refuses invalid chunk framing, address or order, extra bytes, and completed payloads
    /// whose inner scope, role, or request budget differs from the declaration.
    pub fn push(&mut self, frame: &WireFrame) -> Result<Option<WireControl>, TransferError> {
        let bytes = self.bytes.as_mut().ok_or(TransferError::AlreadyComplete)?;
        let chunk = WireChunk::decode(frame).map_err(TransferError::Chunk)?;
        let expected =
            ChunkAddress::new(self.epoch, self.request, self.metadata.stream, self.ordinal);
        let actual = chunk.address();
        if actual != expected {
            return Err(TransferError::ChunkAddress { expected, actual });
        }
        let attempted = bytes.len() + chunk.bytes().len();
        if attempted > self.length {
            return Err(TransferError::ExtraBytes {
                expected: self.length,
                attempted,
            });
        }
        let complete = attempted == self.length;
        if !complete {
            self.ordinal = self
                .ordinal
                .checked_add(1)
                .ok_or(TransferError::OrdinalOverflow)?;
        }
        reserve_payload(bytes, attempted, self.length);
        bytes.extend_from_slice(chunk.bytes());
        if !complete {
            return Ok(None);
        }

        let control =
            WireControl::decode_payload(bytes, TRANSFER_LIMIT).map_err(TransferError::Control)?;
        self.check_inner(&control)?;
        self.bytes = None;
        Ok(Some(control))
    }

    fn check_inner(&self, control: &WireControl) -> Result<(), TransferError> {
        if control.epoch() != self.epoch || control.request_id() != Some(self.request) {
            return Err(TransferError::InnerAddress);
        }
        match (self.role, control.body()) {
            (TransferRole::Request, ControlBody::Request(request)) => {
                if request.parent_document.is_some() {
                    return Err(TransferError::NestedRequest);
                }
                if self.metadata.remaining_ms != Some(request.remaining_ms) {
                    return Err(TransferError::BudgetMismatch);
                }
                Ok(())
            }
            (TransferRole::Reply, ControlBody::Reply(_)) => Ok(()),
            _ => Err(TransferError::WrongRole(self.role)),
        }
    }

    /// Checks the outcome when no more chunks are available.
    ///
    /// # Errors
    ///
    /// Reports an incomplete transfer when its control was never yielded.
    pub fn finish(self) -> Result<(), TransferError> {
        match self.bytes {
            Some(bytes) => Err(TransferError::Incomplete {
                expected: self.length,
                received: bytes.len(),
            }),
            None => Ok(()),
        }
    }
}

/// A control transfer cannot be encoded or admitted.
#[derive(Debug)]
pub enum TransferError {
    /// Control encoding, framing, or decoding failed.
    Control(ControlError),
    /// Chunk encoding or decoding failed.
    Chunk(ChunkError),
    /// The declared total is zero or exceeds the supported aggregate limit.
    InvalidLength(u64),
    /// The encoded total cannot be represented on the wire.
    LengthOverflow,
    /// The next ordinal cannot be represented on the wire.
    OrdinalOverflow,
    /// The declaration's budget is inconsistent with the authorized role.
    BudgetRole(TransferRole),
    /// The completed request budget differs from the declaration.
    BudgetMismatch,
    /// The control body does not have the admitted role.
    WrongRole(TransferRole),
    /// A transferred request must be top-level in this protocol stage.
    NestedRequest,
    /// The completed control has another epoch or request ID.
    InnerAddress,
    /// The next chunk has another address or ordinal.
    ChunkAddress {
        /// The expected address.
        expected: ChunkAddress,
        /// The actual address.
        actual: ChunkAddress,
    },
    /// A chunk would make the encoded control exceed its declaration.
    ExtraBytes {
        /// The declared total.
        expected: usize,
        /// The resulting total if admitted.
        attempted: usize,
    },
    /// The input ended before an exact control completed.
    Incomplete {
        /// The declared total.
        expected: usize,
        /// The number of accepted bytes.
        received: usize,
    },
    /// A completed transfer cannot accept another frame.
    AlreadyComplete,
}

impl fmt::Display for TransferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Control(error) => error.fmt(f),
            Self::Chunk(error) => error.fmt(f),
            Self::InvalidLength(length) => {
                write!(
                    f,
                    "control transfer length {length} must be within 1..={TRANSFER_LIMIT}"
                )
            }
            Self::LengthOverflow => f.write_str("control transfer length cannot be represented"),
            Self::OrdinalOverflow => f.write_str("control transfer ordinal cannot be represented"),
            Self::BudgetRole(TransferRole::Request) => {
                f.write_str("request transfer requires a remaining budget")
            }
            Self::BudgetRole(TransferRole::Reply) => {
                f.write_str("reply transfer requires a null remaining budget")
            }
            Self::BudgetMismatch => {
                f.write_str("the request budget differs from the transfer declaration")
            }
            Self::WrongRole(role) => write!(f, "control transfer requires a {role:?} body"),
            Self::NestedRequest => f.write_str("control transfer requires a top-level request"),
            Self::InnerAddress => {
                f.write_str("the completed control differs from the transfer address")
            }
            Self::ChunkAddress { expected, actual } => {
                write!(f, "expected control chunk {expected:?}, got {actual:?}")
            }
            Self::ExtraBytes {
                expected,
                attempted,
            } => {
                write!(
                    f,
                    "control transfer declares {expected} bytes, got {attempted}"
                )
            }
            Self::Incomplete { expected, received } => {
                write!(
                    f,
                    "control transfer ended at {received} of {expected} bytes"
                )
            }
            Self::AlreadyComplete => f.write_str("the control transfer already completed"),
        }
    }
}

impl Error for TransferError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Control(error) => Some(error),
            Self::Chunk(error) => Some(error),
            _ => None,
        }
    }
}
