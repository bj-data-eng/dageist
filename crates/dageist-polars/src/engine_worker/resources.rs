//! The dispatcher-owned resources issued through one connection.

use std::collections::BTreeMap;
use std::num::NonZeroU64;

use dageist_engine_contract::limits::{Limit, MAX_WORKING_ROWS_BYTES};
use dageist_engine_contract::wire::{Epoch, HandleKind, WireHandle, WireTableRef};
use dageist_engine_contract::{
    ConnectedColumn, EngineError, Frame, ParquetTable, Table, TableRef, WorkingRows,
};

use super::WorkerError;

pub(super) enum Resource {
    Frame(Frame),
    WorkingRows(WorkingRows),
    ConnectedColumn(ConnectedColumn),
    Table(PinnedTable),
}

impl Resource {
    pub(super) fn kind(&self) -> HandleKind {
        match self {
            Self::Frame(_) => HandleKind::Frame,
            Self::WorkingRows(_) => HandleKind::WorkingRows,
            Self::ConnectedColumn(_) => HandleKind::ConnectedColumn,
            Self::Table(table) => table.kind(),
        }
    }

    fn is_working_window(&self) -> bool {
        matches!(self, Self::Table(PinnedTable::WorkingWindow(_)))
    }

    /// The estimated bytes of the rows this lease holds, where the engine knows them.
    fn working_bytes(&self) -> usize {
        match self {
            Self::WorkingRows(rows) => rows.estimated_bytes(),
            _ => 0,
        }
    }
}

#[derive(Clone)]
pub(super) enum PinnedTable {
    WorkingWindow(Table),
    Stored(ParquetTable),
}

impl PinnedTable {
    fn kind(&self) -> HandleKind {
        match self {
            Self::WorkingWindow(_) => HandleKind::Table,
            Self::Stored(_) => HandleKind::ParquetTable,
        }
    }

    pub(super) fn as_ref(&self) -> TableRef<'_> {
        match self {
            Self::WorkingWindow(table) => TableRef::WorkingWindow(table),
            Self::Stored(table) => TableRef::Stored(table),
        }
    }
}

/// The leases issued through one connection and the room they take.
///
/// The counts and bytes are kept as leases are published and released, so that admitting a
/// request asks only how much the engine holds now.
pub(super) struct Resources {
    epoch: Epoch,
    last: u64,
    live: BTreeMap<NonZeroU64, Resource>,
    working_windows: usize,
    working_bytes: usize,
}

impl Resources {
    pub(super) fn new(epoch: Epoch) -> Self {
        Self {
            epoch,
            last: 0,
            live: BTreeMap::new(),
            working_windows: 0,
            working_bytes: 0,
        }
    }

    /// Refuses a request that would make one more lease than the engine keeps.
    pub(super) fn admit_lease(&self) -> Result<(), EngineError> {
        Limit::LiveLeases.check(self.live.len() as u64 + 1)
    }

    /// Refuses a request that would make one more working window than the engine keeps.
    pub(super) fn admit_working_window(&self) -> Result<(), EngineError> {
        Limit::LiveWorkingWindows.check(self.working_windows as u64 + 1)
    }

    /// Refuses a request that could make working rows the engine has no room for: one more set
    /// of the most one set may hold, past the working rows already live.
    pub(super) fn admit_working_rows(&self) -> Result<(), EngineError> {
        Limit::LiveWorkingBytes.check(self.working_bytes as u64 + MAX_WORKING_ROWS_BYTES as u64)
    }

    pub(super) fn table(
        &self,
        table: WireTableRef,
    ) -> Result<Result<PinnedTable, EngineError>, WorkerError> {
        let (handle, kind) = match table {
            WireTableRef::WorkingWindow(handle) => (handle, HandleKind::Table),
            WireTableRef::Stored(handle) => (handle, HandleKind::ParquetTable),
        };
        self.resolve(handle, kind, |resource| match resource {
            Resource::Table(table) => Some(table.clone()),
            _ => None,
        })
    }

    pub(super) fn frame(
        &self,
        handle: WireHandle,
    ) -> Result<Result<Frame, EngineError>, WorkerError> {
        self.resolve(handle, HandleKind::Frame, |resource| match resource {
            Resource::Frame(frame) => Some(frame.clone()),
            _ => None,
        })
    }

    pub(super) fn working_rows(
        &self,
        handle: WireHandle,
    ) -> Result<Result<WorkingRows, EngineError>, WorkerError> {
        self.resolve(handle, HandleKind::WorkingRows, |resource| match resource {
            Resource::WorkingRows(rows) => Some(rows.clone()),
            _ => None,
        })
    }

    pub(super) fn column(
        &self,
        handle: WireHandle,
    ) -> Result<Result<ConnectedColumn, EngineError>, WorkerError> {
        self.resolve(
            handle,
            HandleKind::ConnectedColumn,
            |resource| match resource {
                Resource::ConnectedColumn(column) => Some(column.clone()),
                _ => None,
            },
        )
    }

    pub(super) fn release(&mut self, handles: &[WireHandle]) -> Result<(), WorkerError> {
        for &handle in handles {
            self.check(handle)?;
            if !matches!(
                handle.kind(),
                HandleKind::Frame
                    | HandleKind::WorkingRows
                    | HandleKind::ConnectedColumn
                    | HandleKind::Table
                    | HandleKind::ParquetTable
            ) {
                return Err(WorkerError::Protocol(
                    "release names an unsupported resource kind",
                ));
            }
            if handle.token().get() > self.last {
                return Err(WorkerError::Protocol(
                    "release names a resource token never issued",
                ));
            }
        }
        for handle in handles {
            if let Some(resource) = self.live.remove(&handle.token()) {
                self.working_windows -= usize::from(resource.is_working_window());
                self.working_bytes -= resource.working_bytes();
            }
        }
        Ok(())
    }

    pub(super) fn next_handle(&self, kind: HandleKind) -> Result<WireHandle, WorkerError> {
        let token = self
            .last
            .checked_add(1)
            .and_then(NonZeroU64::new)
            .ok_or(WorkerError::Protocol("resource tokens are exhausted"))?;
        Ok(WireHandle::new(self.epoch, token, kind))
    }

    pub(super) fn publish(
        &mut self,
        handle: WireHandle,
        resource: Resource,
    ) -> Result<(), WorkerError> {
        if handle != self.next_handle(resource.kind())? {
            return Err(WorkerError::Protocol("stale prospective resource token"));
        }
        self.last = handle.token().get();
        self.working_windows += usize::from(resource.is_working_window());
        self.working_bytes += resource.working_bytes();
        self.live.insert(handle.token(), resource);
        Ok(())
    }

    fn check(&self, handle: WireHandle) -> Result<Option<&Resource>, WorkerError> {
        if handle.epoch() != self.epoch {
            return Err(WorkerError::Protocol(match handle.kind() {
                HandleKind::Frame => "frame handle has the wrong epoch",
                _ => "resource handle has the wrong epoch",
            }));
        }
        let resource = self.live.get(&handle.token());
        if let Some(resource) = resource {
            handle
                .require_kind(resource.kind())
                .map_err(WorkerError::Model)?;
        }
        Ok(resource)
    }

    fn resolve<T>(
        &self,
        handle: WireHandle,
        kind: HandleKind,
        project: impl FnOnce(&Resource) -> Option<T>,
    ) -> Result<Result<T, EngineError>, WorkerError> {
        handle.require_kind(kind).map_err(WorkerError::Model)?;
        match self.check(handle)? {
            Some(resource) => project(resource)
                .ok_or(WorkerError::Protocol(
                    "the issued resource has the wrong kind",
                ))
                .map(Ok),
            None => {
                let (context, resource) = match kind {
                    HandleKind::Frame => ("frame handle", "frame"),
                    HandleKind::WorkingRows => ("working rows handle", "working rows"),
                    HandleKind::ConnectedColumn => ("connected column handle", "connected column"),
                    HandleKind::Table => ("window table handle", "window table"),
                    HandleKind::ParquetTable => ("stored table handle", "stored table"),
                };
                Ok(Err(EngineError::request(
                    context,
                    format!("unknown or released {resource} token {}", handle.token()),
                )))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::HandleOwner;
    use dageist_engine_contract::wire::WireWorkingRows;

    use super::*;

    impl Resources {
        fn issue(&mut self, resource: Resource) -> Result<WireHandle, WorkerError> {
            let handle = self.next_handle(resource.kind())?;
            self.publish(handle, resource)?;
            Ok(handle)
        }
    }

    #[test]
    fn release_validates_the_whole_batch_before_dropping_live_frames() {
        let epoch = Epoch::new(1).expect("an epoch");
        let other = Epoch::new(2).expect("another epoch");
        let owner = HandleOwner::new();
        let mut resources = Resources::new(epoch);
        let issued = resources
            .issue(Resource::Frame(Frame::with_payload(&owner, ())))
            .expect("a handle");
        let wrong_epoch = WireHandle::new(other, issued.token(), HandleKind::Frame);
        let wrong_kind = WireHandle::new(epoch, issued.token(), HandleKind::WorkingRows);
        let unissued = WireHandle::new(
            epoch,
            NonZeroU64::new(issued.token().get() + 1).expect("another token"),
            HandleKind::Frame,
        );
        for bad in [wrong_epoch, wrong_kind, unissued] {
            assert!(resources.release(&[issued, bad]).is_err());
            assert!(resources.frame(issued).unwrap().is_ok());
        }
        resources
            .release(&[issued, issued])
            .expect("release is idempotent");
        assert!(resources.frame(issued).unwrap().is_err());
        let next = resources
            .issue(Resource::Frame(Frame::with_payload(&owner, ())))
            .expect("another handle");
        assert!(next.token() > issued.token());
    }

    #[test]
    fn rows_and_frames_share_tokens_and_live_tokens_require_their_type() {
        let epoch = Epoch::new(1).expect("an epoch");
        let owner = HandleOwner::new();
        let mut resources = Resources::new(epoch);
        let frame = resources
            .issue(Resource::Frame(Frame::with_payload(&owner, ())))
            .expect("a frame handle");
        let rows = WorkingRows::with_payload(&owner, (), 29);
        let handle = resources
            .issue(Resource::WorkingRows(rows.clone()))
            .unwrap();
        let rows = WireWorkingRows::from_model(handle, &rows).expect("a working rows grant");
        assert_eq!(rows.estimated_bytes, 29);
        assert_eq!(rows.handle.token().get(), frame.token().get() + 1);
        assert_eq!(rows.handle.kind(), HandleKind::WorkingRows);
        let crossed = WireHandle::new(epoch, rows.handle.token(), HandleKind::Frame);
        assert!(resources.frame(crossed).is_err());
        assert!(resources.release(&[crossed]).is_err());
        let pinned = resources.working_rows(rows.handle).unwrap().expect("a pin");
        resources
            .release(&[frame, rows.handle])
            .expect("a mixed release");
        assert_eq!(pinned.estimated_bytes(), 29);
        assert!(resources.working_rows(rows.handle).unwrap().is_err());
        resources
            .release(&[rows.handle, crossed])
            .expect("no live resource at this token");
    }

    #[test]
    fn table_tokens_keep_exact_live_roles_and_allow_released_lookup_rejections() {
        let epoch = Epoch::new(1).expect("an epoch");
        let foreign = Epoch::new(2).expect("another epoch");
        let owner = HandleOwner::new();
        let mut resources = Resources::new(epoch);
        let working_window = resources
            .issue(Resource::Table(PinnedTable::WorkingWindow(
                Table::with_payload(&owner, "window"),
            )))
            .expect("a working window token");
        let stored = resources
            .issue(Resource::Table(PinnedTable::Stored(
                ParquetTable::with_payload(&owner, "stored"),
            )))
            .expect("a stored token");
        assert_eq!(stored.token().get(), working_window.token().get() + 1);
        assert_eq!(working_window.kind(), HandleKind::Table);
        assert_eq!(stored.kind(), HandleKind::ParquetTable);
        assert!(
            resources
                .table(WireTableRef::WorkingWindow(stored))
                .is_err()
        );
        let crossed = WireHandle::new(epoch, stored.token(), HandleKind::Table);
        assert!(
            resources
                .table(WireTableRef::WorkingWindow(crossed))
                .is_err()
        );
        let other_epoch = WireHandle::new(foreign, stored.token(), HandleKind::ParquetTable);
        assert!(resources.table(WireTableRef::Stored(other_epoch)).is_err());

        let working_window_pin = resources
            .table(WireTableRef::WorkingWindow(working_window))
            .unwrap()
            .expect("a native pin");
        let stored_pin = resources
            .table(WireTableRef::Stored(stored))
            .unwrap()
            .expect("a native pin");
        resources
            .release(&[stored, working_window])
            .expect("a mixed release");
        assert!(
            resources
                .table(WireTableRef::WorkingWindow(working_window))
                .unwrap()
                .is_err()
        );
        assert!(
            resources
                .table(WireTableRef::Stored(stored))
                .unwrap()
                .is_err()
        );
        let TableRef::WorkingWindow(working_window) = working_window_pin.as_ref() else {
            panic!("the working window pin must keep its role");
        };
        let TableRef::Stored(stored) = stored_pin.as_ref() else {
            panic!("the stored pin must keep its role");
        };
        assert_eq!(working_window.payload::<&str>(&owner), Ok(&"window"));
        assert_eq!(stored.payload::<&str>(&owner), Ok(&"stored"));
    }
}
