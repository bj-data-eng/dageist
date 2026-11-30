//! The dispatcher-owned resources issued through one connection.

use std::collections::BTreeMap;
use std::num::NonZeroU64;

use dageist_engine_contract::wire::{
    Epoch, HandleKind, WireConnectedColumn, WireHandle, WireTableRef, WireWorkingRows,
};
use dageist_engine_contract::{
    ConnectedColumn, EngineError, Frame, ParquetTable, Table, TableRef, WorkingRows,
};

use super::WorkerError;

enum Resource {
    Frame(Frame),
    WorkingRows(WorkingRows),
    ConnectedColumn(ConnectedColumn),
    Table(PinnedTable),
}

impl Resource {
    fn kind(&self) -> HandleKind {
        match self {
            Self::Frame(_) => HandleKind::Frame,
            Self::WorkingRows(_) => HandleKind::WorkingRows,
            Self::ConnectedColumn(_) => HandleKind::ConnectedColumn,
            Self::Table(table) => table.kind(),
        }
    }
}

#[derive(Clone)]
pub(super) enum PinnedTable {
    Window(Table),
    Stored(ParquetTable),
}

impl PinnedTable {
    fn kind(&self) -> HandleKind {
        match self {
            Self::Window(_) => HandleKind::Table,
            Self::Stored(_) => HandleKind::ParquetTable,
        }
    }

    pub(super) fn as_ref(&self) -> TableRef<'_> {
        match self {
            Self::Window(table) => TableRef::Window(table),
            Self::Stored(table) => TableRef::Stored(table),
        }
    }
}

pub(super) struct Resources {
    epoch: Epoch,
    last: u64,
    live: BTreeMap<NonZeroU64, Resource>,
}

impl Resources {
    pub(super) fn new(epoch: Epoch) -> Self {
        Self {
            epoch,
            last: 0,
            live: BTreeMap::new(),
        }
    }

    pub(super) fn issue_frame(&mut self, frame: Frame) -> Result<WireHandle, WorkerError> {
        let handle = self.next_handle(HandleKind::Frame)?;
        self.insert(handle, Resource::Frame(frame));
        Ok(handle)
    }

    pub(super) fn issue_rows(&mut self, rows: WorkingRows) -> Result<WireWorkingRows, WorkerError> {
        let handle = self.next_handle(HandleKind::WorkingRows)?;
        let wire = WireWorkingRows::from_model(handle, &rows).map_err(WorkerError::Model)?;
        self.insert(handle, Resource::WorkingRows(rows));
        Ok(wire)
    }

    pub(super) fn issue_column(
        &mut self,
        column: ConnectedColumn,
    ) -> Result<WireConnectedColumn, WorkerError> {
        let handle = self.next_handle(HandleKind::ConnectedColumn)?;
        let wire = WireConnectedColumn::from_model(handle, &column).map_err(WorkerError::Model)?;
        self.insert(handle, Resource::ConnectedColumn(column));
        Ok(wire)
    }

    pub(super) fn issue_table(&mut self, table: PinnedTable) -> Result<WireHandle, WorkerError> {
        let handle = self.next_handle(table.kind())?;
        self.insert(handle, Resource::Table(table));
        Ok(handle)
    }

    pub(super) fn table(
        &self,
        table: WireTableRef,
    ) -> Result<Result<PinnedTable, EngineError>, WorkerError> {
        let (handle, kind) = match table {
            WireTableRef::Window(handle) => (handle, HandleKind::Table),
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
            self.live.remove(&handle.token());
        }
        Ok(())
    }

    fn next_handle(&self, kind: HandleKind) -> Result<WireHandle, WorkerError> {
        let token = self
            .last
            .checked_add(1)
            .and_then(NonZeroU64::new)
            .ok_or(WorkerError::Protocol("resource tokens are exhausted"))?;
        Ok(WireHandle::new(self.epoch, token, kind))
    }

    fn insert(&mut self, handle: WireHandle, resource: Resource) {
        self.last = handle.token().get();
        self.live.insert(handle.token(), resource);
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

    use super::*;

    #[test]
    fn release_validates_the_whole_batch_before_dropping_live_frames() {
        let epoch = Epoch::new(1).expect("an epoch");
        let other = Epoch::new(2).expect("another epoch");
        let owner = HandleOwner::new();
        let mut resources = Resources::new(epoch);
        let issued = resources
            .issue_frame(Frame::with_payload(&owner, ()))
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
            .issue_frame(Frame::with_payload(&owner, ()))
            .expect("another handle");
        assert!(next.token() > issued.token());
    }

    #[test]
    fn rows_and_frames_share_tokens_and_live_tokens_require_their_type() {
        let epoch = Epoch::new(1).expect("an epoch");
        let owner = HandleOwner::new();
        let mut resources = Resources::new(epoch);
        let frame = resources
            .issue_frame(Frame::with_payload(&owner, ()))
            .expect("a frame handle");
        let rows = resources
            .issue_rows(WorkingRows::with_payload(&owner, (), 29))
            .expect("a working rows handle");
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
        let window = resources
            .issue_table(PinnedTable::Window(Table::with_payload(&owner, "window")))
            .expect("a window token");
        let stored = resources
            .issue_table(PinnedTable::Stored(ParquetTable::with_payload(
                &owner, "stored",
            )))
            .expect("a stored token");
        assert_eq!(stored.token().get(), window.token().get() + 1);
        assert_eq!(window.kind(), HandleKind::Table);
        assert_eq!(stored.kind(), HandleKind::ParquetTable);
        assert!(resources.table(WireTableRef::Window(stored)).is_err());
        let crossed = WireHandle::new(epoch, stored.token(), HandleKind::Table);
        assert!(resources.table(WireTableRef::Window(crossed)).is_err());
        let other_epoch = WireHandle::new(foreign, stored.token(), HandleKind::ParquetTable);
        assert!(resources.table(WireTableRef::Stored(other_epoch)).is_err());

        let window_pin = resources
            .table(WireTableRef::Window(window))
            .unwrap()
            .expect("a native pin");
        let stored_pin = resources
            .table(WireTableRef::Stored(stored))
            .unwrap()
            .expect("a native pin");
        resources
            .release(&[stored, window])
            .expect("a mixed release");
        assert!(
            resources
                .table(WireTableRef::Window(window))
                .unwrap()
                .is_err()
        );
        assert!(
            resources
                .table(WireTableRef::Stored(stored))
                .unwrap()
                .is_err()
        );
        let TableRef::Window(window) = window_pin.as_ref() else {
            panic!("the window pin must keep its role");
        };
        let TableRef::Stored(stored) = stored_pin.as_ref() else {
            panic!("the stored pin must keep its role");
        };
        assert_eq!(window.payload::<&str>(&owner), Ok(&"window"));
        assert_eq!(stored.payload::<&str>(&owner), Ok(&"stored"));
    }
}
