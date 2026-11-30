//! Bounded control packets and a single addressed reassembly.

use std::{error::Error, fmt};

use serde::{Deserialize, Serialize};

use super::control::{check_parent, reserve_payload};
use super::{
    ChunkAddress, ChunkError, ControlBody, ControlError, ControlStream, Epoch, FrameKind,
    RequestId, StreamId, WireChunk, WireControl, WireDocumentTurn, WireFrame,
};

const TRANSFER_LIMIT: usize = 64 * 1024 * 1024;

/// The exact message role expected by a control transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TransferRole {
    /// An unrelated top-level request.
    Request,
    /// A terminal reply to a top-level request.
    Reply,
    /// A request borrowed by an active document turn.
    ChildRequest {
        /// Exact parent document turn of the child request.
        parent: WireDocumentTurn,
    },
    /// The terminal reply to an exact child request.
    ChildReply {
        /// Exact parent document turn recorded for the child.
        parent: WireDocumentTurn,
    },
    /// The worker's observation of one step in the parent document.
    Walk {
        /// Turn ordinal in the document named by the envelope.
        ordinal: u64,
    },
    /// The editor's continuation for a specific turn in the parent document.
    Decide {
        /// Turn ordinal in the document named by the envelope.
        ordinal: u64,
    },
}

impl TransferRole {
    fn request(parent: Option<WireDocumentTurn>) -> Self {
        parent.map_or(Self::Request, |parent| Self::ChildRequest { parent })
    }

    pub(super) const fn parent(self) -> Option<WireDocumentTurn> {
        match self {
            Self::ChildRequest { parent } | Self::ChildReply { parent } => Some(parent),
            _ => None,
        }
    }

    const fn needs_budget(self) -> bool {
        matches!(
            self,
            Self::Request | Self::ChildRequest { .. } | Self::Decide { .. }
        )
    }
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
        let scope = match control.body() {
            ControlBody::Request(request) => Some((
                TransferRole::request(request.parent_document),
                Some(request.remaining_ms),
            )),
            ControlBody::Reply(_) => Some((TransferRole::Reply, None)),
            ControlBody::Walk(turn) => Some((
                TransferRole::Walk {
                    ordinal: turn.ordinal,
                },
                None,
            )),
            ControlBody::Decide(continuation) => Some((
                TransferRole::Decide {
                    ordinal: continuation.ordinal,
                },
                Some(continuation.remaining_ms),
            )),
            _ => None,
        };
        Self::encode_scoped(control, stream, scope)
    }

    /// Encodes a reply for a child whose parent turn is known to the caller.
    ///
    /// Direct replies keep their normal child request address. Streamed replies
    /// also declare the parent turn before bytes follow.
    ///
    /// # Errors
    /// Returns an error for a non-reply control, a self-parenting address, or an
    /// unrepresentable packet.
    pub fn encode_child_reply(
        control: &WireControl,
        stream: StreamId,
        parent: WireDocumentTurn,
    ) -> Result<Self, TransferError> {
        let role = TransferRole::ChildReply { parent };
        if !matches!(control.body(), ControlBody::Reply(_)) {
            return Err(TransferError::WrongRole(role));
        }
        check_parent(Some(parent), control.request_id()).map_err(TransferError::Control)?;
        Self::encode_scoped(control, stream, Some((role, None)))
    }

    fn encode_scoped(
        control: &WireControl,
        stream: StreamId,
        scope: Option<(TransferRole, Option<u64>)>,
    ) -> Result<Self, TransferError> {
        let limit = scope.map_or(FrameKind::Control.payload_limit(), |_| TRANSFER_LIMIT);
        let bytes = control
            .encode_payload(limit)
            .map_err(TransferError::Control)?;
        Self::from_encoded(control, stream, bytes, scope)
    }

    /// Encodes a request, sampling its remaining budget after encoding its operation.
    ///
    /// The same sampled budget appears in the request and in a possible
    /// transfer declaration.
    ///
    /// # Errors
    /// Returns an error if the control is not a request or cannot be encoded.
    pub fn encode_request(
        control: &WireControl,
        stream: StreamId,
        remaining_ms: impl FnOnce() -> u64,
    ) -> Result<Self, TransferError> {
        let ControlBody::Request(request) = control.body() else {
            return Err(TransferError::WrongRole(TransferRole::Request));
        };
        let role = TransferRole::request(request.parent_document);
        Self::encode_budgeted(control, stream, role, remaining_ms)
    }

    /// Encodes a document decision, sampling its remaining budget after encoding the decision.
    ///
    /// The same sampled budget appears in the decision and in a possible
    /// transfer declaration.
    ///
    /// # Errors
    /// Returns an error if the control is not a decision or cannot be encoded.
    pub fn encode_decide(
        control: &WireControl,
        stream: StreamId,
        remaining_ms: impl FnOnce() -> u64,
    ) -> Result<Self, TransferError> {
        let ControlBody::Decide(continuation) = control.body() else {
            return Err(TransferError::ExpectedDecision);
        };
        let role = TransferRole::Decide {
            ordinal: continuation.ordinal,
        };
        Self::encode_budgeted(control, stream, role, remaining_ms)
    }

    fn encode_budgeted(
        control: &WireControl,
        stream: StreamId,
        role: TransferRole,
        remaining_ms: impl FnOnce() -> u64,
    ) -> Result<Self, TransferError> {
        let (bytes, budget) = control
            .encode_payload_with_budget(TRANSFER_LIMIT, remaining_ms)
            .map_err(TransferError::Control)?;
        Self::from_encoded(control, stream, bytes, Some((role, budget)))
    }

    fn from_encoded(
        control: &WireControl,
        stream: StreamId,
        bytes: Vec<u8>,
        scope: Option<(TransferRole, Option<u64>)>,
    ) -> Result<Self, TransferError> {
        let limit = FrameKind::Control.payload_limit();
        if bytes.len() <= limit {
            let frame = WireFrame::new(FrameKind::Control, bytes)
                .map_err(ControlError::Frame)
                .map_err(TransferError::Control)?;
            return Ok(Self {
                first: Some(frame),
                outgoing: None,
            });
        }
        let (role, remaining_ms) =
            scope.ok_or(TransferError::Control(ControlError::PayloadLimit {
                limit,
                attempted: bytes.len(),
            }))?;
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
                role,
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
        if metadata.role != role {
            return Err(TransferError::DeclarationRole {
                expected: role,
                actual: metadata.role,
            });
        }
        check_parent(role.parent(), Some(id)).map_err(TransferError::Control)?;
        if metadata.remaining_ms.is_some() != role.needs_budget() {
            return Err(TransferError::BudgetRole(role));
        }
        Ok(Self {
            epoch,
            request: id,
            metadata,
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
        let role = self.metadata.role;
        let budget = match (role, control.body()) {
            (
                TransferRole::Request | TransferRole::ChildRequest { .. },
                ControlBody::Request(request),
            ) => {
                if TransferRole::request(request.parent_document) != role {
                    return Err(TransferError::InnerScope);
                }
                Some(request.remaining_ms)
            }
            (TransferRole::Reply | TransferRole::ChildReply { .. }, ControlBody::Reply(_)) => None,
            (TransferRole::Walk { ordinal }, ControlBody::Walk(turn)) => {
                if turn.ordinal != ordinal {
                    return Err(TransferError::InnerScope);
                }
                None
            }
            (TransferRole::Decide { ordinal }, ControlBody::Decide(continuation)) => {
                if continuation.ordinal != ordinal {
                    return Err(TransferError::InnerScope);
                }
                Some(continuation.remaining_ms)
            }
            _ => return Err(TransferError::WrongRole(role)),
        };
        if budget != self.metadata.remaining_ms {
            return Err(TransferError::BudgetMismatch);
        }
        Ok(())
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
    /// A decision encoder was given a different kind of control.
    ExpectedDecision,
    /// The declared role differs from the one expected by the receiver.
    DeclarationRole {
        /// The receiver's exact expected role and scope.
        expected: TransferRole,
        /// The role named by the declaration.
        actual: TransferRole,
    },
    /// The encoded inner control names a different parent or turn.
    InnerScope,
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
            Self::BudgetRole(TransferRole::Reply | TransferRole::ChildReply { .. }) => {
                f.write_str("reply transfer requires a null remaining budget")
            }
            Self::BudgetRole(role) => {
                let expected = if role.needs_budget() { "a" } else { "a null" };
                write!(f, "{role:?} transfer requires {expected} remaining budget")
            }
            Self::BudgetMismatch => {
                f.write_str("the control budget differs from the transfer declaration")
            }
            Self::WrongRole(role) => write!(f, "control transfer requires a {role:?} body"),
            Self::ExpectedDecision => f.write_str("expected a document decision control"),
            Self::DeclarationRole { expected, actual } => {
                write!(f, "expected transfer role {expected:?}, got {actual:?}")
            }
            Self::InnerScope => {
                f.write_str("the completed control differs from the transfer parent or turn")
            }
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
