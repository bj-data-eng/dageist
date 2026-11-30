//! The dispatcher-owned native frames issued through one connection.

use std::collections::BTreeMap;
use std::num::NonZeroU64;

use dageist_engine_contract::wire::{Epoch, HandleKind, WireHandle};
use dageist_engine_contract::{EngineError, Frame};

use super::WorkerError;

pub(super) struct Frames {
    epoch: Epoch,
    last: u64,
    live: BTreeMap<NonZeroU64, Frame>,
}

impl Frames {
    pub(super) fn new(epoch: Epoch) -> Self {
        Self {
            epoch,
            last: 0,
            live: BTreeMap::new(),
        }
    }

    pub(super) fn issue(&mut self, frame: Frame) -> Result<WireHandle, WorkerError> {
        let token = self
            .last
            .checked_add(1)
            .and_then(NonZeroU64::new)
            .ok_or(WorkerError::Protocol("frame tokens are exhausted"))?;
        self.last = token.get();
        self.live.insert(token, frame);
        Ok(WireHandle::new(self.epoch, token, HandleKind::Frame))
    }

    pub(super) fn resolve(
        &self,
        handle: WireHandle,
    ) -> Result<Result<Frame, EngineError>, WorkerError> {
        let token = self.check(handle)?;
        Ok(self.live.get(&token).cloned().ok_or_else(|| {
            EngineError::request(
                "frame handle",
                format!("unknown or released frame token {token}"),
            )
        }))
    }

    pub(super) fn release(&mut self, handles: &[WireHandle]) -> Result<(), WorkerError> {
        for &handle in handles {
            let token = self.check(handle)?;
            if token.get() > self.last {
                return Err(WorkerError::Protocol(
                    "release names a frame token never issued",
                ));
            }
        }
        for handle in handles {
            self.live.remove(&handle.token());
        }
        Ok(())
    }

    fn check(&self, handle: WireHandle) -> Result<NonZeroU64, WorkerError> {
        if handle.epoch() != self.epoch {
            return Err(WorkerError::Protocol("frame handle has the wrong epoch"));
        }
        handle
            .require_kind(HandleKind::Frame)
            .map_err(WorkerError::Model)?;
        Ok(handle.token())
    }
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::HandleOwner;

    use super::*;

    #[test]
    fn release_validates_the_whole_batch_before_dropping_live_frames() {
        let epoch = Epoch::new(1).expect("an epoch");
        let other = Epoch::new(2).expect("another epoch");
        let owner = HandleOwner::new();
        let mut frames = Frames::new(epoch);
        let issued = frames
            .issue(Frame::with_payload(&owner, ()))
            .expect("a handle");
        let wrong_epoch = WireHandle::new(other, issued.token(), HandleKind::Frame);
        let wrong_kind = WireHandle::new(epoch, issued.token(), HandleKind::WorkingRows);
        let unissued = WireHandle::new(
            epoch,
            NonZeroU64::new(issued.token().get() + 1).expect("another token"),
            HandleKind::Frame,
        );
        for bad in [wrong_epoch, wrong_kind, unissued] {
            assert!(frames.release(&[issued, bad]).is_err());
            assert!(frames.resolve(issued).unwrap().is_ok());
        }
        frames
            .release(&[issued, issued])
            .expect("release is idempotent");
        assert!(frames.resolve(issued).unwrap().is_err());
        let next = frames
            .issue(Frame::with_payload(&owner, ()))
            .expect("another handle");
        assert!(next.token() > issued.token());
    }
}
