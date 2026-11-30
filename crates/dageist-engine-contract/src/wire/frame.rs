//! The checked binary envelope shared by the engine endpoints.

use std::fmt;

use crc::{CRC_32_ISCSI, Crc};

/// The number of bytes in a frame header.
pub const FRAME_HEADER_LEN: usize = 20;

const MARKER: &[u8; 8] = b"DAGEIST\0";
const VERSION: u16 = 1;
const CHECKSUM: Crc<u32> = Crc::<u32>::new(&CRC_32_ISCSI);

/// The payload kind and its allocation limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
    /// A control message.
    Control,
    /// A binary chunk, including any metadata carried in its payload.
    BinaryChunk,
}

impl FrameKind {
    /// The maximum size of the entire payload in bytes.
    #[must_use]
    pub const fn payload_limit(self) -> usize {
        match self {
            Self::Control => 8 * 1024 * 1024,
            Self::BinaryChunk => 1024 * 1024,
        }
    }

    const fn code(self) -> u8 {
        match self {
            Self::Control => 1,
            Self::BinaryChunk => 2,
        }
    }

    fn check_length(self, length: usize) -> Result<(), FrameError> {
        let limit = self.payload_limit();
        if length > limit {
            return Err(FrameError::Oversized {
                kind: self,
                length,
                limit,
            });
        }
        Ok(())
    }
}

/// A validated frame header, before its payload has been checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    kind: FrameKind,
    payload_len: u32,
    checksum: u32,
}

impl FrameHeader {
    /// Parses one complete header without accessing or allocating the payload.
    ///
    /// # Errors
    ///
    /// Checks the marker, kind, reserved byte, version, and payload limit in that order.
    pub fn decode(bytes: [u8; FRAME_HEADER_LEN]) -> Result<Self, FrameError> {
        if bytes[..MARKER.len()] != *MARKER {
            return Err(FrameError::BadMarker);
        }
        let kind = match bytes[8] {
            1 => FrameKind::Control,
            2 => FrameKind::BinaryChunk,
            code => return Err(FrameError::UnknownKind(code)),
        };
        if bytes[9] != 0 {
            return Err(FrameError::NonzeroReserved(bytes[9]));
        }
        let version = u16::from_be_bytes([bytes[10], bytes[11]]);
        if version != VERSION {
            return Err(FrameError::UnsupportedVersion(version));
        }
        let payload_len = u32::from_be_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
        kind.check_length(payload_len as usize)?;
        let checksum = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        Ok(Self {
            kind,
            payload_len,
            checksum,
        })
    }

    /// Encodes this header in wire order.
    #[must_use]
    pub fn encode(self) -> [u8; FRAME_HEADER_LEN] {
        let mut bytes = [0; FRAME_HEADER_LEN];
        bytes[..MARKER.len()].copy_from_slice(MARKER);
        bytes[8] = self.kind.code();
        bytes[10..12].copy_from_slice(&VERSION.to_be_bytes());
        bytes[12..16].copy_from_slice(&self.payload_len.to_be_bytes());
        bytes[16..20].copy_from_slice(&self.checksum.to_be_bytes());
        bytes
    }

    /// The kind of its payload.
    #[must_use]
    pub const fn kind(self) -> FrameKind {
        self.kind
    }

    /// The validated payload length in bytes.
    #[must_use]
    pub const fn payload_len(self) -> usize {
        self.payload_len as usize
    }

    /// Completes a frame by checking the actual bytes against the header.
    ///
    /// # Errors
    ///
    /// When the actual length differs from the declared length or the checksum differs.
    pub fn finish(self, payload: Vec<u8>) -> Result<WireFrame, FrameError> {
        let expected = self.payload_len();
        let actual = payload.len();
        if actual != expected {
            return Err(FrameError::LengthMismatch { expected, actual });
        }
        let actual = CHECKSUM.checksum(&payload);
        if actual != self.checksum {
            return Err(FrameError::ChecksumMismatch {
                expected: self.checksum,
                actual,
            });
        }
        Ok(WireFrame {
            header: self,
            payload,
        })
    }
}

/// A frame whose header and payload agree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireFrame {
    header: FrameHeader,
    payload: Vec<u8>,
}

impl WireFrame {
    /// Constructs a frame from an owned payload.
    ///
    /// # Errors
    ///
    /// When the payload exceeds the limit for its kind.
    pub fn new(kind: FrameKind, payload: Vec<u8>) -> Result<Self, FrameError> {
        kind.check_length(payload.len())?;
        let header = FrameHeader {
            kind,
            // Both kind limits fit in the wire length field.
            payload_len: payload.len() as u32,
            checksum: CHECKSUM.checksum(&payload),
        };
        Ok(Self { header, payload })
    }

    /// The checked header.
    #[must_use]
    pub const fn header(&self) -> FrameHeader {
        self.header
    }

    /// The checked payload bytes.
    #[must_use]
    pub fn payload(&self) -> &[u8] {
        &self.payload
    }

    /// Takes the checked payload bytes.
    #[must_use]
    pub fn into_payload(self) -> Vec<u8> {
        self.payload
    }
}

/// Why a header or payload could not form a valid wire frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    /// The header starts with a different marker.
    BadMarker,
    /// The wire kind code is unrecognized.
    UnknownKind(u8),
    /// The reserved byte was nonzero.
    NonzeroReserved(u8),
    /// The frame uses an unsupported framing version.
    UnsupportedVersion(u16),
    /// The declared or constructed payload exceeds its kind's limit.
    Oversized {
        /// The frame's kind.
        kind: FrameKind,
        /// The declared or constructed length in bytes.
        length: usize,
        /// The limit in bytes for this kind.
        limit: usize,
    },
    /// The actual payload length differs from the header.
    LengthMismatch {
        /// The length declared in the header.
        expected: usize,
        /// The length of the supplied payload.
        actual: usize,
    },
    /// The checksum of the actual payload differs from the header.
    ChecksumMismatch {
        /// The CRC-32C declared in the header.
        expected: u32,
        /// The CRC-32C of the supplied payload.
        actual: u32,
    },
}

impl fmt::Display for FrameError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::BadMarker => formatter.write_str("invalid engine frame marker"),
            Self::UnknownKind(code) => write!(formatter, "unknown engine frame kind {code}"),
            Self::NonzeroReserved(value) => {
                write!(formatter, "nonzero engine frame reserved byte {value}")
            }
            Self::UnsupportedVersion(version) => {
                write!(formatter, "unsupported engine frame version {version}")
            }
            Self::Oversized {
                kind,
                length,
                limit,
            } => write!(
                formatter,
                "engine frame {kind:?} payload of {length} bytes exceeds the {limit}-byte limit"
            ),
            Self::LengthMismatch { expected, actual } => write!(
                formatter,
                "engine frame declares {expected} payload bytes and contains {actual}"
            ),
            Self::ChecksumMismatch { expected, actual } => write!(
                formatter,
                "engine frame declares checksum {expected:08x} and payload has {actual:08x}"
            ),
        }
    }
}

impl std::error::Error for FrameError {}
