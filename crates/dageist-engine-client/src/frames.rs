use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::wire::{
    Epoch, HandleKind, ModelError, NativePath, WireEngineError, WireHandle, WireOperation,
    WireReply, WireResult, WireSchema,
};
use dageist_engine_contract::{
    ColumnDescription, EngineError, FileFormat, Frame, HandleOwner, OperationResult,
    RequestContext, Schema,
};
use tokio::sync::Notify;

use crate::EngineClient;
use crate::failure::{Failure, WorkerFailure};
use crate::request::{Demand, Response, call};

const RELEASE_BATCH: usize = 256;

#[derive(Debug)]
pub(crate) struct FrameLeases {
    owner: HandleOwner,
    current: Mutex<Option<EpochLeases>>,
    wake: Notify,
}

#[derive(Debug)]
struct EpochLeases {
    epoch: Epoch,
    pending: VecDeque<WireHandle>,
}

impl FrameLeases {
    pub(crate) fn new() -> Self {
        Self {
            owner: HandleOwner::new(),
            current: Mutex::new(None),
            wake: Notify::new(),
        }
    }

    fn current(&self) -> MutexGuard<'_, Option<EpochLeases>> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn publish(&self, epoch: Epoch) {
        let mut current = self.current();
        if current.as_ref().is_some_and(|active| active.epoch == epoch) {
            return;
        }
        let previous = current.replace(EpochLeases {
            epoch,
            pending: VecDeque::new(),
        });
        drop(current);
        drop(previous);
    }

    pub(crate) fn retire(&self, epoch: Epoch) {
        let mut current = self.current();
        if current.as_ref().is_some_and(|active| active.epoch == epoch) {
            let retired = current.take();
            drop(current);
            drop(retired);
        }
    }

    pub(crate) fn is_current(&self, epoch: Epoch) -> bool {
        self.current()
            .as_ref()
            .is_some_and(|active| active.epoch == epoch)
    }

    pub(crate) async fn wait_for_releases(&self) {
        loop {
            let notified = self.wake.notified();
            if self
                .current()
                .as_ref()
                .is_some_and(|active| !active.pending.is_empty())
            {
                return;
            }
            notified.await;
        }
    }

    pub(crate) fn take_releases(&self, epoch: Epoch) -> Vec<WireHandle> {
        let mut current = self.current();
        let Some(active) = current.as_mut().filter(|active| active.epoch == epoch) else {
            return Vec::new();
        };
        let count = active.pending.len().min(RELEASE_BATCH);
        active.pending.drain(..count).collect()
    }

    fn enqueue(&self, handle: WireHandle) {
        let mut current = self.current();
        let Some(active) = current
            .as_mut()
            .filter(|active| active.epoch == handle.epoch())
        else {
            return;
        };
        let was_empty = active.pending.is_empty();
        active.pending.push_back(handle);
        drop(current);
        if was_empty {
            self.wake.notify_one();
        }
    }

    fn wire_handle(&self, frame: &Frame) -> OperationResult<WireHandle> {
        let handle = frame
            .payload::<FrameLease>(&self.owner)
            .map_err(|error| QueryError::Rejected(EngineError::backend(error)))?
            .handle;
        if !self.is_current(handle.epoch()) {
            return Err(QueryError::Engine(Failure::StaleFrame.into()));
        }
        Ok(handle)
    }

    pub(crate) fn decode_reply(
        self: &Arc<Self>,
        reply: WireReply,
        epoch: Epoch,
        last_token: &mut u64,
    ) -> Result<(Response, bool), WorkerFailure> {
        match reply {
            WireReply::Scan(outcome) => {
                if let WireResult::Value(handle) = &outcome {
                    handle
                        .require_kind(HandleKind::Frame)
                        .map_err(WorkerFailure::Model)?;
                    if handle.epoch() != epoch {
                        return Err(WorkerFailure::Unexpected(
                            "frame handle from the active epoch",
                        ));
                    }
                    if handle.token().get() <= *last_token {
                        return Err(WorkerFailure::Unexpected("new frame handle token"));
                    }
                    if !self.is_current(epoch) {
                        return Err(WorkerFailure::GenerationRetired);
                    }
                }
                checked(
                    outcome,
                    |handle| {
                        *last_token = handle.token().get();
                        Ok(Frame::with_payload(
                            &self.owner,
                            FrameLease {
                                handle,
                                releases: Arc::downgrade(self),
                            },
                        ))
                    },
                    Response::Frame,
                )
            }
            WireReply::Schema(outcome) => {
                checked(outcome, WireSchema::into_model, Response::Schema)
            }
            WireReply::Columns(outcome) => checked(
                outcome,
                |columns| Ok(columns.into_iter().map(ColumnDescription::from).collect()),
                Response::Columns,
            ),
            _ => Err(WorkerFailure::Unexpected("reply for the frame operation")),
        }
    }
}

fn checked<V, T>(
    outcome: WireResult<V, WireEngineError>,
    decode: impl FnOnce(V) -> Result<T, ModelError>,
    respond: impl FnOnce(OperationResult<T>) -> Response,
) -> Result<(Response, bool), WorkerFailure> {
    let outcome = outcome
        .into_query(decode, |error| Ok(error.into_model()))
        .map_err(WorkerFailure::Model)?;
    let retires_worker = matches!(&outcome, Err(QueryError::Engine(error)) if
        error.is_cancelled() || error.is_deadline_exceeded());
    Ok((respond(outcome), retires_worker))
}

struct FrameLease {
    handle: WireHandle,
    releases: Weak<FrameLeases>,
}

impl Drop for FrameLease {
    fn drop(&mut self) {
        if let Some(releases) = self.releases.upgrade() {
            releases.enqueue(self.handle);
        }
    }
}

impl EngineClient {
    /// Plans a lazy source scan using the worker's native path units.
    ///
    /// # Errors
    ///
    /// Returns a worker rejection, caller cancellation or deadline, or a transport failure.
    pub fn scan(
        &self,
        request: &RequestContext,
        path: &Path,
        format: FileFormat,
    ) -> OperationResult<Frame> {
        match self.frame_operation(request, || {
            Ok(WireOperation::Scan {
                path: NativePath::from_path(path)?,
                format: format.into(),
            })
        })? {
            Response::Frame(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    /// Resolves the frame's ordered schema without collecting rows.
    ///
    /// # Errors
    ///
    /// A foreign frame is rejected locally. A stale worker generation is an engine failure.
    /// Remote resolution preserves the worker's ordinary rejections and engine failures.
    pub fn schema(&self, request: &RequestContext, frame: &Frame) -> OperationResult<Schema> {
        request.check().map_err(QueryError::Engine)?;
        let frame = self.frames.wire_handle(frame)?;
        match self.frame_operation(request, || Ok(WireOperation::Schema { frame }))? {
            Response::Schema(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    /// Resolves the column names and displayed dtype words in output order.
    ///
    /// # Errors
    ///
    /// A foreign frame is rejected locally. A stale worker generation is an engine failure.
    /// Remote resolution preserves the worker's ordinary rejections and engine failures.
    pub fn columns(
        &self,
        request: &RequestContext,
        frame: &Frame,
    ) -> OperationResult<Vec<ColumnDescription>> {
        request.check().map_err(QueryError::Engine)?;
        let frame = self.frames.wire_handle(frame)?;
        match self.frame_operation(request, || Ok(WireOperation::Columns { frame }))? {
            Response::Columns(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    fn frame_operation(
        &self,
        request: &RequestContext,
        operation: impl FnOnce() -> Result<WireOperation, ModelError>,
    ) -> OperationResult<Response> {
        call(self, request, || {
            Ok(Demand::Operation(Box::new(
                operation().map_err(WorkerFailure::Model)?,
            )))
        })
        .map_err(QueryError::Engine)
    }
}

fn wrong_reply() -> QueryError<EngineError> {
    QueryError::Engine(WorkerFailure::Unexpected("reply for the frame operation").into())
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::num::NonZeroU64;
    use std::time::Duration;

    use dageist_engine_contract::HandleError;

    use super::*;

    const FIRST: Epoch = Epoch::new(41).unwrap();
    const NEXT: Epoch = Epoch::new(42).unwrap();

    fn handle(epoch: Epoch, token: u64, kind: HandleKind) -> WireHandle {
        WireHandle::new(epoch, NonZeroU64::new(token).unwrap(), kind)
    }

    fn scan_reply(handle: WireHandle) -> WireReply {
        WireReply::Scan(WireResult::Value(handle))
    }

    fn mint(leases: &Arc<FrameLeases>, epoch: Epoch, last_token: &mut u64, token: u64) -> Frame {
        let (response, retires_worker) = leases
            .decode_reply(
                scan_reply(handle(epoch, token, HandleKind::Frame)),
                epoch,
                last_token,
            )
            .unwrap();
        assert!(!retires_worker);
        let Response::Frame(Ok(frame)) = response else {
            panic!("expected a minted frame");
        };
        frame
    }

    #[tokio::test]
    async fn final_clone_wakes_idle_release_once() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let frame = mint(&leases, FIRST, &mut 0, 1);
        let clone = frame.clone();
        drop(frame);

        tokio::select! {
            biased;
            () = leases.wait_for_releases() => panic!("a live clone released its frame"),
            () = std::future::ready(()) => {}
        }

        drop(clone);
        tokio::time::timeout(Duration::from_secs(1), leases.wait_for_releases())
            .await
            .unwrap();
        assert_eq!(
            leases.take_releases(FIRST),
            [handle(FIRST, 1, HandleKind::Frame)]
        );
        assert!(leases.take_releases(FIRST).is_empty());
    }

    #[test]
    fn abandoned_scan_reply_releases_its_frame_once() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let token = handle(FIRST, 1, HandleKind::Frame);
        let (response, retires_worker) = leases
            .decode_reply(scan_reply(token), FIRST, &mut 0)
            .unwrap();
        assert!(!retires_worker);
        assert!(matches!(
            &response,
            Response::Frame(Ok(frame)) if leases.wire_handle(frame).unwrap() == token
        ));

        let (reply, receiver) = std::sync::mpsc::sync_channel::<Result<Response, Failure>>(1);
        drop(receiver);
        let undelivered = reply
            .send(Ok(response))
            .expect_err("caller abandoned the reply");
        assert!(leases.take_releases(FIRST).is_empty());

        drop(undelivered.0);
        assert_eq!(leases.take_releases(FIRST), [token]);
        assert!(leases.take_releases(FIRST).is_empty());
    }

    #[test]
    fn retirement_disarms_old_queued_and_live_frames() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let mut last_token = 0;
        drop(mint(&leases, FIRST, &mut last_token, 1));
        let stale = mint(&leases, FIRST, &mut last_token, 2);
        let other = FrameLeases::new();
        assert!(matches!(
            other.wire_handle(&stale),
            Err(QueryError::Rejected(error)) if
                error.source().and_then(|source| source.downcast_ref::<HandleError>()) ==
                    Some(&HandleError::ForeignOwner)
        ));

        leases.retire(FIRST);
        assert!(!leases.is_current(FIRST));
        assert!(matches!(
            leases.wire_handle(&stale),
            Err(QueryError::Engine(error)) if
                error.is_invalid_request() &&
                    error.to_string() == "engine handle: the frame belongs to an inactive worker generation"
        ));
        leases.publish(NEXT);
        let frame = mint(&leases, NEXT, &mut 0, 1);
        drop(stale);
        leases.retire(FIRST);
        assert_eq!(
            leases.wire_handle(&frame).unwrap(),
            handle(NEXT, 1, HandleKind::Frame)
        );
        assert!(leases.take_releases(FIRST).is_empty());
        assert!(leases.take_releases(NEXT).is_empty());
        drop(frame);
        assert_eq!(
            leases.take_releases(NEXT),
            [handle(NEXT, 1, HandleKind::Frame)]
        );
    }

    #[test]
    fn one_lease_does_not_keep_its_release_queue_alive() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let frame = mint(&leases, FIRST, &mut 0, 1);
        let observer = Arc::downgrade(&leases);
        drop(leases);
        assert!(observer.upgrade().is_none());
        drop(frame);
    }

    #[tokio::test]
    async fn release_batches_keep_fifo_order_and_wake_while_work_remains() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let mut last_token = 0;
        for token in 1..=257 {
            drop(mint(&leases, FIRST, &mut last_token, token));
        }
        let first = leases.take_releases(FIRST);
        let expected = (1..=256).map(|token| handle(FIRST, token, HandleKind::Frame));
        assert!(first.into_iter().eq(expected));
        tokio::time::timeout(Duration::from_secs(1), leases.wait_for_releases())
            .await
            .unwrap();
        assert_eq!(
            leases.take_releases(FIRST),
            [handle(FIRST, 257, HandleKind::Frame)]
        );
        tokio::select! {
            biased;
            () = leases.wait_for_releases() => panic!("a drained batch still signalled work"),
            () = std::future::ready(()) => {}
        }
    }

    #[test]
    fn scan_validates_kind_epoch_and_token_before_minting() {
        let leases = Arc::new(FrameLeases::new());
        leases.publish(FIRST);
        let mut last_token = 0;
        let frame = mint(&leases, FIRST, &mut last_token, 4);
        for invalid in [
            handle(FIRST, 5, HandleKind::Table),
            handle(NEXT, 5, HandleKind::Frame),
            handle(FIRST, 4, HandleKind::Frame),
            handle(FIRST, 3, HandleKind::Frame),
        ] {
            assert!(
                leases
                    .decode_reply(scan_reply(invalid), FIRST, &mut last_token)
                    .is_err()
            );
            assert_eq!(last_token, 4);
        }
        assert!(leases.take_releases(FIRST).is_empty());
        drop(frame);
        assert_eq!(
            leases.take_releases(FIRST),
            [handle(FIRST, 4, HandleKind::Frame)]
        );
    }

    #[test]
    fn operation_reply_preserves_rejection_and_only_typed_stops_retire() {
        let leases = Arc::new(FrameLeases::new());
        let invalid = WireEngineError::from_model(&EngineError::request("source", "unknown file"));
        let (rejected, retires_worker) = leases
            .decode_reply(
                WireReply::Scan(WireResult::Rejected(invalid)),
                FIRST,
                &mut 0,
            )
            .unwrap();
        assert!(matches!(
            rejected,
            Response::Frame(Err(QueryError::Rejected(error))) if
                error.is_invalid_request() && error.to_string() == "source: unknown file"
        ));
        assert!(!retires_worker);

        for stop in [
            EngineError::cancelled("worker frame operation"),
            EngineError::deadline_exceeded("worker frame operation"),
        ] {
            let (response, retires_worker) = leases
                .decode_reply(
                    WireReply::Schema(WireResult::Engine(WireEngineError::from_model(&stop))),
                    FIRST,
                    &mut 0,
                )
                .unwrap();
            assert!(matches!(
                response,
                Response::Schema(Err(QueryError::Engine(error))) if
                    error.is_cancelled() == stop.is_cancelled() &&
                    error.is_deadline_exceeded() == stop.is_deadline_exceeded()
            ));
            assert!(retires_worker);
        }
    }
}
