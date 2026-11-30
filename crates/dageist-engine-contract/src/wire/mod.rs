//! Checked engine wire framing and the shared compatibility digest.
//!
//! A header establishes a bounded payload length. A frame pairs that header
//! with bytes that match its declared length and checksum. Pipe endpoints own
//! reading and writing the bytes.

mod compatibility;
mod frame;

pub use compatibility::{
    CompatibilityDigest, CompatibilityDomain, CompatibilityEntry, ManifestError,
};
pub use frame::{FRAME_HEADER_LEN, FrameError, FrameHeader, FrameKind, WireFrame};
