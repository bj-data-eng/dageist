//! Checked assembly of the worker's opaque Arrow block bytes.

use std::sync::Arc;

use dageist_engine_contract::Block;
use dageist_engine_contract::wire::{
    ChunkAddress, Epoch, ModelError, RequestId, WireBlockStream, WireChunk, WireFrame,
};

use crate::failure::{ProtocolViolation, WorkerFailure};

pub(crate) struct ReceivedBlock {
    metadata: WireBlockStream,
    bytes: Vec<u8>,
}

impl ReceivedBlock {
    pub(crate) fn into_model(self) -> Block {
        Block::from_ipc(self.metadata.rows(), self.metadata.columns(), self.bytes)
    }
}

pub(crate) struct BlockAssembly {
    metadata: WireBlockStream,
    epoch: Epoch,
    request: RequestId,
    length: usize,
    ordinal: u32,
    bytes: Vec<u8>,
}

impl BlockAssembly {
    pub(crate) fn new(
        epoch: Epoch,
        request: RequestId,
        metadata: WireBlockStream,
        row_limit: u64,
        projection_width: Option<usize>,
    ) -> Result<Self, WorkerFailure> {
        let rows = u64::try_from(metadata.rows());
        if !rows.is_ok_and(|rows| rows <= row_limit)
            || projection_width.is_some_and(|width| metadata.columns() != width)
        {
            return Err(WorkerFailure::Model(ModelError::Shape {
                model: "block dimensions",
                expected: "rows within the request limit and the selected column width",
            }));
        }
        // The announced length bounds every byte `push` accepts, so a block is never assembled
        // from more than the wire allows.
        let length = metadata.checked_length().map_err(WorkerFailure::Model)?;
        Ok(Self {
            metadata,
            epoch,
            request,
            length,
            ordinal: 0,
            bytes: Vec::new(),
        })
    }

    pub(crate) fn length(&self) -> usize {
        self.length
    }

    pub(crate) fn received(&self) -> usize {
        self.bytes.len()
    }

    pub(crate) fn push(&mut self, frame: &WireFrame) -> Result<(), WorkerFailure> {
        let chunk = WireChunk::decode(frame).map_err(WorkerFailure::BlockChunk)?;
        let expected = ChunkAddress::new(
            self.epoch,
            self.request,
            self.metadata.stream(),
            self.ordinal,
        );
        if chunk.address() != expected {
            return Err(WorkerFailure::Protocol(
                ProtocolViolation::BlockChunkOutOfOrder,
            ));
        }
        let attempted = self.bytes.len().saturating_add(chunk.bytes().len());
        if attempted > self.length {
            return Err(WorkerFailure::BlockOverrun {
                expected: self.length,
                attempted,
            });
        }
        let ordinal = if attempted < self.length {
            self.ordinal.checked_add(1).ok_or(WorkerFailure::Protocol(
                ProtocolViolation::BlockChunkOrdinalOverflow,
            ))?
        } else {
            self.ordinal
        };
        if attempted > self.bytes.capacity() {
            let capacity = self
                .bytes
                .capacity()
                .saturating_mul(2)
                .max(attempted)
                .min(self.length);
            self.bytes
                .try_reserve_exact(capacity - self.bytes.len())
                .map_err(WorkerFailure::BlockAllocation)?;
        }
        self.bytes.extend_from_slice(chunk.bytes());
        self.ordinal = ordinal;
        Ok(())
    }

    pub(crate) fn incomplete(&self, cause: Option<Arc<WorkerFailure>>) -> WorkerFailure {
        WorkerFailure::BlockIncomplete {
            expected: self.length,
            received: self.bytes.len(),
            cause,
        }
    }

    pub(crate) fn finish(self) -> Result<ReceivedBlock, WorkerFailure> {
        if self.bytes.len() != self.length {
            return Err(self.incomplete(None));
        }
        Ok(ReceivedBlock {
            metadata: self.metadata,
            bytes: self.bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use dageist_engine_contract::wire::{MAX_BLOCK_BYTES, StreamId};

    use super::*;

    const EPOCH: Epoch = Epoch::new(7).unwrap();
    const ID: RequestId = RequestId::new(9).unwrap();
    const STREAM: StreamId = StreamId::new(4).unwrap();

    fn assembly(length: u64) -> BlockAssembly {
        let metadata = WireBlockStream::new(STREAM, length, 1, 2, Duration::from_millis(3));
        BlockAssembly::new(EPOCH, ID, metadata, 1, Some(2)).unwrap()
    }

    fn chunk(ordinal: u32, bytes: &[u8]) -> WireFrame {
        WireChunk::encode(ChunkAddress::new(EPOCH, ID, STREAM, ordinal), bytes).unwrap()
    }

    #[test]
    fn a_terminal_chunk_can_use_the_last_ordinal() {
        let mut complete = assembly(3);
        complete.ordinal = u32::MAX;
        complete.push(&chunk(u32::MAX, b"abc")).unwrap();
        let received = complete.finish().unwrap();
        assert_eq!(received.metadata.build_duration(), Duration::from_millis(3));
        let block = received.into_model();
        assert_eq!((block.rows(), block.columns()), (1, 2));
        assert_eq!(block.ipc(), b"abc");

        let mut incomplete = assembly(3);
        incomplete.ordinal = u32::MAX;
        assert!(matches!(
            incomplete.push(&chunk(u32::MAX, b"ab")),
            Err(WorkerFailure::Protocol(
                ProtocolViolation::BlockChunkOrdinalOverflow
            ))
        ));
        assert_eq!(incomplete.received(), 0);
    }

    #[test]
    fn a_block_announced_past_the_byte_limit_is_refused_before_any_body_is_read() {
        let announced = MAX_BLOCK_BYTES + 1;
        let metadata = WireBlockStream::new(STREAM, announced, 1, 2, Duration::from_millis(3));
        let refused = BlockAssembly::new(EPOCH, ID, metadata, 1, Some(2));
        assert!(
            matches!(
                refused,
                Err(WorkerFailure::Model(ModelError::BlockTooLarge {
                    length,
                    maximum: MAX_BLOCK_BYTES,
                })) if length == announced
            ),
            "a block of {announced} bytes must be refused"
        );
        let at_limit = WireBlockStream::new(STREAM, MAX_BLOCK_BYTES, 1, 2, Duration::ZERO);
        let mut taken = BlockAssembly::new(EPOCH, ID, at_limit, 1, Some(2)).unwrap();
        assert_eq!(taken.length() as u64, MAX_BLOCK_BYTES);
        // The body is bounded by the announcement, which is bounded by the limit.
        taken.push(&chunk(0, b"abc")).unwrap();
        assert_eq!(taken.received(), 3);
    }

    #[test]
    fn a_large_declaration_reserves_no_body_bytes_and_only_accepts_valid_progress() {
        let mut block = assembly(64 * 1024 * 1024 + 1);
        assert_eq!(block.bytes.capacity(), 0);
        assert!(block.push(&chunk(1, b"wrong ordinal")).is_err());
        assert_eq!(block.bytes.capacity(), 0);
        block.push(&chunk(0, b"abc")).unwrap();
        assert_eq!(block.received(), 3);
        assert!(block.bytes.capacity() < block.length());
        assert!(matches!(
            block.finish(),
            Err(WorkerFailure::BlockIncomplete {
                received: 3,
                cause: None,
                ..
            })
        ));
    }
}
