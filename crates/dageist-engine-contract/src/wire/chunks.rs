//! Addressed binary chunks and the declarations that precede their streams.

use std::{error::Error, fmt, time::Duration};

use serde::{Deserialize, Serialize};

use super::{Epoch, FrameError, FrameKind, ModelError, RequestId, StreamId, WireFrame};

const PREFIX_LEN: usize = 28;

/// The most bytes of Arrow data one block may carry.
///
/// A block is what is near the screen, so its rows are limited too, but the bytes of a row
/// depend on the table's width and on its strings. A worker refuses a block of more bytes, and a
/// client refuses an announcement of more, before it reads the body.
pub const MAX_BLOCK_BYTES: u64 = 256 * 1024 * 1024;

/// The address and ordinal of one binary chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkAddress {
    epoch: Epoch,
    request: RequestId,
    stream: StreamId,
    ordinal: u32,
}

impl ChunkAddress {
    /// Identifies a chunk within an addressed stream.
    #[must_use]
    pub const fn new(epoch: Epoch, request: RequestId, stream: StreamId, ordinal: u32) -> Self {
        Self {
            epoch,
            request,
            stream,
            ordinal,
        }
    }

    /// The epoch issuing the stream.
    #[must_use]
    pub const fn epoch(self) -> Epoch {
        self.epoch
    }

    /// The request carrying the stream.
    #[must_use]
    pub const fn request(self) -> RequestId {
        self.request
    }

    /// The byte stream within the request.
    #[must_use]
    pub const fn stream(self) -> StreamId {
        self.stream
    }

    /// The zero-based ordinal within the stream.
    #[must_use]
    pub const fn ordinal(self) -> u32 {
        self.ordinal
    }
}

/// A checked chunk borrowed from a verified binary frame.
#[derive(Debug)]
pub struct WireChunk<'a> {
    address: ChunkAddress,
    bytes: &'a [u8],
}

impl<'a> WireChunk<'a> {
    /// Maximum data bytes after accounting for the chunk address.
    pub const fn data_limit() -> usize {
        FrameKind::BinaryChunk.payload_limit() - PREFIX_LEN
    }

    /// Frames one addressed chunk, checking its total payload size before copying data.
    ///
    /// # Errors
    ///
    /// Refuses an empty chunk or a chunk whose address and data exceed the payload cap.
    pub fn encode(address: ChunkAddress, bytes: &[u8]) -> Result<WireFrame, ChunkError> {
        if bytes.is_empty() {
            return Err(ChunkError::EmptyData);
        }
        let length = PREFIX_LEN.saturating_add(bytes.len());
        let kind = FrameKind::BinaryChunk;
        let limit = kind.payload_limit();
        if length > limit {
            return Err(ChunkError::Frame(FrameError::Oversized {
                kind,
                length,
                limit,
            }));
        }
        let mut payload = Vec::with_capacity(length);
        payload.extend_from_slice(&address.epoch.get().to_be_bytes());
        payload.extend_from_slice(&address.request.get().to_be_bytes());
        payload.extend_from_slice(&address.stream.get().to_be_bytes());
        payload.extend_from_slice(&address.ordinal.to_be_bytes());
        payload.extend_from_slice(bytes);
        WireFrame::new(kind, payload).map_err(ChunkError::Frame)
    }

    /// Reads the chunk address and borrows its nonempty body from a binary frame.
    ///
    /// # Errors
    ///
    /// Refuses an incorrect frame kind, a short prefix, zero identifiers or an empty body.
    pub fn decode(frame: &'a WireFrame) -> Result<Self, ChunkError> {
        if frame.header().kind() != FrameKind::BinaryChunk {
            return Err(ChunkError::WrongKind);
        }
        let payload = frame.payload();
        let Some((prefix, bytes)) = payload.split_first_chunk::<PREFIX_LEN>() else {
            return Err(ChunkError::ShortPrefix {
                length: payload.len(),
            });
        };
        let epoch = Epoch::new(u64::from_be_bytes(
            prefix[..8].try_into().expect("an epoch"),
        ))
        .ok_or(ChunkError::ZeroEpoch)?;
        let request = RequestId::new(u64::from_be_bytes(
            prefix[8..16].try_into().expect("a request"),
        ))
        .ok_or(ChunkError::ZeroRequest)?;
        let stream = StreamId::new(u64::from_be_bytes(
            prefix[16..24].try_into().expect("a stream"),
        ))
        .ok_or(ChunkError::ZeroStream)?;
        let ordinal = u32::from_be_bytes(prefix[24..].try_into().expect("an ordinal"));
        if bytes.is_empty() {
            return Err(ChunkError::EmptyData);
        }
        Ok(Self {
            address: ChunkAddress::new(epoch, request, stream, ordinal),
            bytes,
        })
    }

    /// The chunk's address and ordinal.
    #[must_use]
    pub const fn address(&self) -> ChunkAddress {
        self.address
    }

    /// The bytes after the address prefix.
    #[must_use]
    pub const fn bytes(&self) -> &'a [u8] {
        self.bytes
    }
}

/// A checked binary frame cannot supply a chunk.
#[derive(Debug)]
pub enum ChunkError {
    /// A frame violates the framing limits.
    Frame(FrameError),
    /// The frame carries control data.
    WrongKind,
    /// The entire address prefix was missing.
    ShortPrefix {
        /// The received payload length.
        length: usize,
    },
    /// The epoch is zero.
    ZeroEpoch,
    /// The request identifier is zero.
    ZeroRequest,
    /// The stream identifier is zero.
    ZeroStream,
    /// The chunk has no stream data.
    EmptyData,
}

impl fmt::Display for ChunkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Frame(error) => error.fmt(f),
            Self::WrongKind => f.write_str("a chunk requires a binary frame"),
            Self::ShortPrefix { length } => {
                write!(f, "chunk address requires {PREFIX_LEN} bytes, got {length}")
            }
            Self::ZeroEpoch => f.write_str("chunk epoch must be nonzero"),
            Self::ZeroRequest => f.write_str("chunk request ID must be nonzero"),
            Self::ZeroStream => f.write_str("chunk stream ID must be nonzero"),
            Self::EmptyData => f.write_str("chunk data must be nonempty"),
        }
    }
}

impl Error for ChunkError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Frame(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BuildTime {
    seconds: u64,
    nanoseconds: u32,
}

/// The metadata sent before the opaque Arrow bytes of a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawBlockStream")]
pub struct WireBlockStream {
    stream: StreamId,
    length: u64,
    rows: usize,
    columns: usize,
    build_time: BuildTime,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBlockStream {
    stream: StreamId,
    length: u64,
    rows: u64,
    columns: u64,
    build_time: BuildTime,
}

impl TryFrom<RawBlockStream> for WireBlockStream {
    type Error = ModelError;

    fn try_from(raw: RawBlockStream) -> Result<Self, Self::Error> {
        if raw.build_time.nanoseconds >= 1_000_000_000 {
            return Err(ModelError::invalid(
                "build time",
                "nanoseconds must be less than one second",
            ));
        }
        let rows = usize::try_from(raw.rows)
            .map_err(|_| ModelError::invalid("block rows", "count exceeds the native width"))?;
        let columns = usize::try_from(raw.columns)
            .map_err(|_| ModelError::invalid("block columns", "count exceeds the native width"))?;
        let result = Self {
            stream: raw.stream,
            length: raw.length,
            rows,
            columns,
            build_time: raw.build_time,
        };
        result.length_usize()?;
        Ok(result)
    }
}

impl WireBlockStream {
    /// Returns the positive stream length when both a byte vector and the chunk ordinals can
    /// represent it.
    pub fn length_usize(&self) -> Result<usize, ModelError> {
        let chunks = u64::from(u32::MAX) + 1;
        let chunk_span = chunks * WireChunk::data_limit() as u64;
        let maximum = (isize::MAX as u64).min(chunk_span);
        if self.length == 0 || self.length > maximum {
            return Err(ModelError::invalid(
                "block length",
                format!("{} is outside 1..={maximum}", self.length),
            ));
        }
        Ok(self.length as usize)
    }

    /// Returns the stream length when a block may carry that many bytes.
    ///
    /// A receiver checks this before it reads any body, so that a declaration reserves
    /// nothing and no announcement makes it hold more than [`MAX_BLOCK_BYTES`].
    ///
    /// # Errors
    ///
    /// [`ModelError::BlockTooLarge`] when the declaration is more than a block may carry, and the
    /// error of [`WireBlockStream::length_usize`] when it cannot be represented.
    pub fn checked_length(&self) -> Result<usize, ModelError> {
        let length = self.length_usize()?;
        if self.length > MAX_BLOCK_BYTES {
            return Err(ModelError::BlockTooLarge {
                length: self.length,
                maximum: MAX_BLOCK_BYTES,
            });
        }
        Ok(length)
    }

    /// Declares the facts accompanying a block's byte stream.
    #[must_use]
    pub const fn new(
        stream: StreamId,
        length: u64,
        rows: usize,
        columns: usize,
        build_duration: Duration,
    ) -> Self {
        Self {
            stream,
            length,
            rows,
            columns,
            build_time: BuildTime {
                seconds: build_duration.as_secs(),
                nanoseconds: build_duration.subsec_nanos(),
            },
        }
    }

    /// The stream carrying the block's bytes.
    #[must_use]
    pub const fn stream(self) -> StreamId {
        self.stream
    }

    /// The exact number of stream bytes expected.
    #[must_use]
    pub const fn length(self) -> u64 {
        self.length
    }

    /// The block's row count.
    #[must_use]
    pub const fn rows(self) -> usize {
        self.rows
    }

    /// The block's column count.
    #[must_use]
    pub const fn columns(self) -> usize {
        self.columns
    }

    /// The duration of block construction measured in the worker.
    #[must_use]
    pub const fn build_duration(self) -> Duration {
        Duration::new(self.build_time.seconds, self.build_time.nanoseconds)
    }
}
