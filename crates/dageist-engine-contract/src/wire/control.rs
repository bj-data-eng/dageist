//! Versioned control messages shared by the worker and its client.

use std::{error::Error, fmt, io};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::TimeZonePolicy;

use super::model::required_option;
use super::numbers::{decode_hex, encode_hex};
use super::{
    CompatibilityDigest, Epoch, FrameError, FrameKind, ModelError, RequestId, StreamId,
    TransferRole, WireDecision, WireFrame, WireHandle, WireOperation, WireReply, WireWalkTurn,
};

/// The negotiation protocol version, independent of the frame header version.
pub const PROTOCOL_VERSION: u16 = 1;

mod hex_identity {
    use super::{Deserializer, Serializer, decode_hex, encode_hex};
    use serde::Deserialize;

    pub(super) fn serialize<S: Serializer>(
        bytes: &[u8; 32],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&encode_hex(bytes))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<[u8; 32], D::Error> {
        let string = String::deserialize(deserializer)?;
        decode_hex("identity", &string).map_err(serde::de::Error::custom)
    }
}

mod hex_compatibility {
    use super::{CompatibilityDigest, Deserializer, Serializer, hex_identity};

    pub(super) fn serialize<S: Serializer>(
        digest: &CompatibilityDigest,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        hex_identity::serialize(digest.as_bytes(), serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<CompatibilityDigest, D::Error> {
        hex_identity::deserialize(deserializer).map(CompatibilityDigest::from_bytes)
    }
}

/// The build and effective settings of one worker executable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BuildIdentity(#[serde(with = "hex_identity")] [u8; 32]);

impl BuildIdentity {
    /// Constructs the identity from its digest bytes.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The digest bytes of this build identity.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// A capability advertised by the worker in its welcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// Ordered pure questions.
    Questions,
    /// Document transactions and their turns.
    Documents,
    /// Frame metadata, working rows, previews and connected inputs.
    Frames,
    /// Sample generation, keyed windows, stored Parquet opens, metadata and Arrow blocks.
    Tables,
}

/// The client's first message in a connection.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hello {
    /// The client's negotiation protocol version.
    pub version: u16,
    /// The compatibility digest the client expects the worker to echo.
    #[serde(with = "hex_compatibility")]
    pub compatibility: CompatibilityDigest,
    /// The policy used to validate authored timezones.
    pub time_zone_policy: TimeZonePolicy,
}

/// The worker's first outgoing message in a connection.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Welcome {
    /// The worker's negotiation protocol version.
    pub version: u16,
    /// The compatibility digest computed by the worker.
    #[serde(with = "hex_compatibility")]
    pub compatibility: CompatibilityDigest,
    /// The policy the worker uses to validate authored timezones.
    pub time_zone_policy: TimeZonePolicy,
    /// The operations groups the executable supports.
    pub capabilities: Vec<Capability>,
    /// The build and settings of the answering worker.
    pub build: BuildIdentity,
}

/// The exact parent document turn that owns a child operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireDocumentTurn {
    /// Parent document request ID in the same epoch as the child.
    pub request: RequestId,
    /// Ordinal of the pending turn in that parent.
    pub ordinal: u64,
}

pub(super) fn check_parent(
    parent: Option<WireDocumentTurn>,
    request: Option<RequestId>,
) -> Result<(), ControlError> {
    if parent.is_some_and(|parent| Some(parent.request) == request) {
        return Err(ControlError::ParentIsRequest);
    }
    Ok(())
}

/// The application operation and timing facts of an initial request.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireRequest {
    /// Time still available at the sender, in milliseconds.
    #[serde(with = "budget")]
    pub remaining_ms: u64,
    /// The suspended document for a nested pure question or schema request, if any.
    #[serde(deserialize_with = "required_option")]
    pub parent_document: Option<WireDocumentTurn>,
    /// The requested engine operation.
    pub operation: WireOperation,
}

/// The editor's response to a document walk turn.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireContinuation {
    /// The remaining budget at the sender, in milliseconds.
    #[serde(with = "budget")]
    pub remaining_ms: u64,
    /// Ordinal of the parent document turn being answered.
    pub ordinal: u64,
    /// The decision for the outstanding turn.
    pub decision: WireDecision,
}

/// Announces a streamed encoded control body for the current request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlStream {
    /// The addressed stream within the request.
    pub stream: StreamId,
    /// The total encoded bytes expected.
    pub length: u64,
    /// The request's remaining worker budget, or null for a reply.
    #[serde(deserialize_with = "required_option")]
    pub remaining_ms: Option<u64>,
    /// The control body and document scope declared before any chunks follow.
    pub role: TransferRole,
}

/// The calls that can be stopped cooperatively, and whose reply is settled afterwards.
///
/// A stop and a settlement carry the kind of the call they address, so that a worker refuses
/// one that does not fit the request it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoppableCall {
    /// A read of working rows.
    WorkingRows,
    /// A document whose schema is resolved, which the editor walks.
    SchemaResolution,
}

/// One closed kind of control message.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ControlBody {
    /// Starts negotiation in an epoch.
    Hello(Hello),
    /// Replies to Hello in the same epoch.
    Welcome(Welcome),
    /// Releases connection-scoped resource tokens.
    Release(Vec<WireHandle>),
    /// Starts an operation with an initial time budget.
    Request(WireRequest),
    /// Ends an operation with its typed result.
    Reply(WireReply),
    /// Asks the editor to walk a document step.
    Walk(WireWalkTurn),
    /// Accepts, stops or fails the outstanding turn.
    Decide(WireContinuation),
    /// Cooperatively stops the addressed request, which is a call of this kind, at its native
    /// checkpoint.
    Stop {
        /// The kind of the call the request is.
        call: StoppableCall,
    },
    /// Settles the addressed request's reply, which is a call of this kind, after any stop was
    /// sent, and finishes its cooperative stop scope.
    Settle {
        /// The kind of the call the request is.
        call: StoppableCall,
    },
    /// Announces chunks carrying the encoded control message.
    Transfer(ControlStream),
    /// Ends a request whose declared transfer expired during reception.
    TransferExpired {
        /// The expired request's stream.
        stream: StreamId,
    },
}

/// A control message whose correlation matches its body scope.
///
/// Its typed payload still crosses the operation's model checks before use.
/// The envelope does not reconstruct a document, schema or scalar.
#[derive(Debug, Serialize)]
pub struct WireControl {
    epoch: Epoch,
    id: u64,
    body: ControlBody,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawControl {
    epoch: Epoch,
    id: u64,
    body: ControlBody,
}

impl WireControl {
    /// Wraps a body with a checked epoch and correlation.
    ///
    /// # Errors
    ///
    /// Refuses incorrect connection/request scope, invalid parent requests, repeated
    /// capabilities and an empty encoded control stream.
    pub fn new(
        epoch: Epoch,
        request: Option<RequestId>,
        body: ControlBody,
    ) -> Result<Self, ControlError> {
        let expects_id = !matches!(
            &body,
            ControlBody::Hello(_) | ControlBody::Welcome(_) | ControlBody::Release(_)
        );
        if expects_id != request.is_some() {
            return Err(ControlError::Correlation { expects_id });
        }
        match &body {
            ControlBody::Welcome(welcome) => {
                for (index, capability) in welcome.capabilities.iter().copied().enumerate() {
                    if welcome.capabilities[..index].contains(&capability) {
                        return Err(ControlError::RepeatedCapability(capability));
                    }
                }
            }
            ControlBody::Request(request_body) => {
                if let Some(parent) = request_body.parent_document {
                    check_parent(Some(parent), request)?;
                    if !matches!(
                        &request_body.operation,
                        WireOperation::Ask(_) | WireOperation::Schema { .. }
                    ) {
                        return Err(ControlError::UnexpectedParent);
                    }
                }
            }
            ControlBody::Decide(continuation) => {
                if let WireDecision::Allow { ordinal, .. } = &continuation.decision
                    && *ordinal != continuation.ordinal
                {
                    return Err(ControlError::DecisionOrdinal {
                        continuation: continuation.ordinal,
                        allowed: *ordinal,
                    });
                }
            }
            ControlBody::Transfer(stream) => {
                check_parent(stream.role.parent(), request)?;
                if stream.length == 0 {
                    return Err(ControlError::Model(ModelError::invalid(
                        "control stream length",
                        "an encoded control object is nonempty",
                    )));
                }
            }
            _ => {}
        }
        Ok(Self {
            epoch,
            id: request.map_or(0, RequestId::get),
            body,
        })
    }

    /// The connection epoch of the message.
    #[must_use]
    pub const fn epoch(&self) -> Epoch {
        self.epoch
    }

    /// Its correlation, absent for messages applying to the connection itself.
    #[must_use]
    pub const fn request_id(&self) -> Option<RequestId> {
        RequestId::new(self.id)
    }

    /// The typed message body.
    #[must_use]
    pub const fn body(&self) -> &ControlBody {
        &self.body
    }

    /// Takes ownership of the message body.
    #[must_use]
    pub fn into_body(self) -> ControlBody {
        self.body
    }

    /// Encodes a control frame using its payload limit.
    ///
    /// # Errors
    ///
    /// Returns a typed failure when encoding or framing exceeds the allowed size.
    pub fn encode(&self) -> Result<WireFrame, ControlError> {
        let kind = FrameKind::Control;
        let payload = self.encode_payload(kind.payload_limit())?;
        WireFrame::new(kind, payload).map_err(ControlError::Frame)
    }

    /// Encodes a control frame, sampling a request's remaining budget after its operation is
    /// serialized.
    ///
    /// Other control bodies use their ordinary encoding without sampling the budget.
    ///
    /// # Errors
    ///
    /// Returns a typed failure when encoding or framing exceeds the allowed size. The sampled
    /// budget never changes the size.
    pub fn encode_request_with_budget(
        &self,
        remaining_ms: impl FnOnce() -> u64,
    ) -> Result<WireFrame, ControlError> {
        let kind = FrameKind::Control;
        let payload = if matches!(&self.body, ControlBody::Request(_)) {
            self.encode_payload_with_budget(kind.payload_limit(), remaining_ms)?
                .0
        } else {
            self.encode_payload(kind.payload_limit())?
        };
        WireFrame::new(kind, payload).map_err(ControlError::Frame)
    }

    pub(super) fn encode_payload_with_budget(
        &self,
        limit: usize,
        remaining_ms: impl FnOnce() -> u64,
    ) -> Result<(Vec<u8>, Option<u64>), ControlError> {
        let body = match &self.body {
            ControlBody::Request(request) => BudgetedBody::Request(RequestEncodingFields {
                remaining_ms: 0,
                parent_document: request.parent_document,
                operation: &request.operation,
            }),
            ControlBody::Decide(continuation) => BudgetedBody::Decide(DecisionEncodingFields {
                remaining_ms: 0,
                ordinal: continuation.ordinal,
                decision: &continuation.decision,
            }),
            _ => return self.encode_payload(limit).map(|payload| (payload, None)),
        };
        let mut payload = encode_control_payload(
            &BudgetedEncoding {
                epoch: self.epoch,
                id: self.id,
                body,
            },
            limit,
        )?;
        let offset = payload
            .windows(budget::MARKER.len())
            .position(|bytes| bytes == budget::MARKER)
            .expect("budgeted encoding writes an empty budget")
            + budget::MARKER.len()
            - budget::WIDTH
            - 1;
        let budget = remaining_ms();
        payload[offset..offset + budget::WIDTH].copy_from_slice(&budget::digits(budget));
        Ok((payload, Some(budget)))
    }

    /// Reads the typed message from a verified control frame.
    ///
    /// # Errors
    ///
    /// Refuses a binary frame, malformed JSON or a message with invalid facts.
    pub fn decode(frame: &WireFrame) -> Result<Self, ControlError> {
        if frame.header().kind() != FrameKind::Control {
            return Err(ControlError::WrongKind);
        }
        Self::decode_payload(frame.payload(), FrameKind::Control.payload_limit())
    }

    /// Encodes the JSON bytes within a bound supplied by their carrying stream.
    ///
    /// # Errors
    ///
    /// Fails when serialization fails or would write past the byte limit.
    pub fn encode_payload(&self, limit: usize) -> Result<Vec<u8>, ControlError> {
        encode_control_payload(self, limit)
    }

    /// Decodes bounded JSON bytes from one frame or a completed stream.
    ///
    /// # Errors
    ///
    /// Refuses overlong input, a malformed object or a message with invalid facts.
    pub fn decode_payload(payload: &[u8], limit: usize) -> Result<Self, ControlError> {
        if payload.len() > limit {
            return Err(ControlError::PayloadLimit {
                limit,
                attempted: payload.len(),
            });
        }
        if payload
            .iter()
            .copied()
            .find(|byte| !byte.is_ascii_whitespace())
            != Some(b'{')
        {
            return Err(ControlError::ExpectedObject);
        }
        let raw: RawControl = serde_json::from_slice(payload).map_err(ControlError::Json)?;
        Self::new(raw.epoch, RequestId::new(raw.id), raw.body)
    }
}

#[derive(Serialize)]
struct BudgetedEncoding<'a> {
    epoch: Epoch,
    id: u64,
    body: BudgetedBody<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum BudgetedBody<'a> {
    Request(RequestEncodingFields<'a>),
    Decide(DecisionEncodingFields<'a>),
}

#[derive(Serialize)]
struct RequestEncodingFields<'a> {
    #[serde(with = "budget")]
    remaining_ms: u64,
    parent_document: Option<WireDocumentTurn>,
    operation: &'a WireOperation,
}

#[derive(Serialize)]
struct DecisionEncodingFields<'a> {
    #[serde(with = "budget")]
    remaining_ms: u64,
    ordinal: u64,
    decision: &'a WireDecision,
}

/// The time budget of a request or a decision, as a fixed-width decimal string.
///
/// The sender samples the budget after it has encoded the operation, so that the time the
/// encoding took is not the receiver's to spend. The string has the same width whatever the value,
/// so the sender writes the sample over the placeholder it encoded, without moving a byte or
/// checking the payload's limit again, and the budget never changes whether a body is streamed.
mod budget {
    use std::borrow::Cow;

    use serde::{Deserialize, Deserializer, Serializer, de};

    /// The digits of the largest 64-bit value.
    pub(super) const WIDTH: usize = 20;

    /// The encoded placeholder: the field's name and its string for a budget of zero.
    pub(super) const MARKER: &[u8] = br#""remaining_ms":"00000000000000000000""#;

    pub(super) fn digits(value: u64) -> [u8; WIDTH] {
        let mut string = [b'0'; WIDTH];
        let mut rest = value;
        for digit in string.iter_mut().rev() {
            *digit = b'0' + (rest % 10) as u8;
            rest /= 10;
        }
        string
    }

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde passes the field by reference"
    )]
    pub(super) fn serialize<S: Serializer>(value: &u64, serializer: S) -> Result<S::Ok, S::Error> {
        let string = digits(*value);
        serializer.serialize_str(std::str::from_utf8(&string).expect("ASCII digits"))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
        let string = Cow::<str>::deserialize(deserializer)?;
        if string.len() != WIDTH || !string.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(de::Error::custom(format!(
                "a time budget is {WIDTH} decimal digits"
            )));
        }
        string
            .parse()
            .map_err(|_| de::Error::custom("a time budget is a 64-bit value"))
    }
}

pub(super) fn encode_control_payload(
    value: &impl Serialize,
    limit: usize,
) -> Result<Vec<u8>, ControlError> {
    let mut output = BoundedOutput {
        bytes: Vec::new(),
        limit,
        attempted: None,
    };
    if let Err(error) = serde_json::to_writer(&mut output, value) {
        return Err(match output.attempted {
            Some(attempted) => ControlError::PayloadLimit { limit, attempted },
            None => ControlError::Json(error),
        });
    }
    Ok(output.bytes)
}

struct BoundedOutput {
    bytes: Vec<u8>,
    limit: usize,
    attempted: Option<usize>,
}

// Grow from admitted bytes, with room for subsequent writes within the carrying limit.
pub(super) fn reserve_payload(bytes: &mut Vec<u8>, length: usize, limit: usize) {
    if length > bytes.capacity() {
        let capacity = bytes
            .capacity()
            .saturating_mul(2)
            .max(8)
            .max(length)
            .min(limit);
        bytes.reserve_exact(capacity - bytes.len());
    }
}

impl io::Write for BoundedOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let attempted = self.bytes.len().saturating_add(bytes.len());
        if attempted > self.limit {
            self.attempted = Some(attempted);
            return Err(io::Error::other("control payload exceeds its bound"));
        }
        reserve_payload(&mut self.bytes, attempted, self.limit);
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A frame cannot represent an admitted control message.
#[derive(Debug)]
pub enum ControlError {
    /// The frame violates a framing limit.
    Frame(FrameError),
    /// The contained payload is binary.
    WrongKind,
    /// The envelope does not begin with a JSON object.
    ExpectedObject,
    /// JSON could not be written as or read into the typed vocabulary.
    Json(serde_json::Error),
    /// An operation contains invalid model facts.
    Model(ModelError),
    /// A request ID is absent or present at the wrong message scope.
    Correlation {
        /// Whether this message needs a nonzero ID.
        expects_id: bool,
    },
    /// An operation named itself as a parent document.
    ParentIsRequest,
    /// This operation cannot be nested under a document.
    UnexpectedParent,
    /// An allowed step names a different turn from its continuation.
    DecisionOrdinal {
        /// Turn addressed by the continuation.
        continuation: u64,
        /// Turn addressed by the allowed step.
        allowed: u64,
    },
    /// A capability appears twice in the welcome.
    RepeatedCapability(Capability),
    /// The attempted payload exceeds the selected bound.
    PayloadLimit {
        /// The carrying limit.
        limit: usize,
        /// The observed or attempted number of bytes.
        attempted: usize,
    },
}

impl fmt::Display for ControlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Frame(error) => error.fmt(f),
            Self::WrongKind => f.write_str("a control message requires a control frame"),
            Self::ExpectedObject => f.write_str("a control message requires a JSON object"),
            Self::Json(error) => error.fmt(f),
            Self::Model(error) => error.fmt(f),
            Self::Correlation { expects_id: true } => {
                f.write_str("a request-scoped control needs a nonzero ID")
            }
            Self::Correlation { expects_id: false } => {
                f.write_str("a connection-scoped control needs ID zero")
            }
            Self::ParentIsRequest => {
                f.write_str("a nested request must have a different ID from its parent")
            }
            Self::UnexpectedParent => {
                f.write_str("only a question or a schema request may have a parent document")
            }
            Self::DecisionOrdinal {
                continuation,
                allowed,
            } => write!(
                f,
                "decision for turn {allowed} differs from continuation turn {continuation}"
            ),
            Self::RepeatedCapability(capability) => {
                write!(f, "the welcome repeats capability {capability:?}")
            }
            Self::PayloadLimit { limit, attempted } => {
                write!(f, "control payload of {attempted} bytes exceeds {limit}")
            }
        }
    }
}

impl Error for ControlError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Frame(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::Model(error) => Some(error),
            _ => None,
        }
    }
}
