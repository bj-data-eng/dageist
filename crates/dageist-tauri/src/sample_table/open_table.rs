//! The table the view has open, and what keeps it readable across a restart of the engine.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use dageist_engine_client::EngineClient;
use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{Engine, ParquetTable, RequestContext, Table, TableRef};

use super::{KEY_COLUMN, TableView};
use crate::failure::{ErrorKind, ErrorView};

/// The table the view is looking at.
#[derive(Debug)]
pub(super) enum Opened {
    /// Whole keys held in memory.
    WorkingWindow {
        directory: PathBuf,
        keys: u32,
        table: Table,
    },
    /// The stored result, read from its Parquet files on demand.
    Stored {
        directory: PathBuf,
        table: ParquetTable,
    },
}

impl Opened {
    pub(super) fn table_ref(&self) -> TableRef<'_> {
        match self {
            Self::WorkingWindow { table, .. } => TableRef::WorkingWindow(table),
            Self::Stored { table, .. } => TableRef::Stored(table),
        }
    }

    fn reopen(&self, worker: &EngineClient, request: &RequestContext) -> Result<Self, ErrorView> {
        Ok(match self {
            Self::WorkingWindow {
                directory,
                keys,
                table,
            } => Self::WorkingWindow {
                table: worker.reopen_keys(request, table, directory, KEY_COLUMN, *keys)?,
                directory: directory.clone(),
                keys: *keys,
            },
            Self::Stored { directory, table } => Self::Stored {
                table: worker.reopen_parquet(request, table, directory)?,
                directory: directory.clone(),
            },
        })
    }

    /// The table's shape, which it took `opened` to open.
    pub(super) fn view(
        &self,
        engine: &dyn Engine,
        request: &RequestContext,
        opened: Duration,
    ) -> Result<TableView, ErrorView> {
        let metadata = engine
            .table_metadata(request, self.table_ref())
            .map_err(ErrorView::from)?;
        Ok(TableView::new(metadata.height, &metadata.columns, opened))
    }
}

/// One successful selection. Changing its worker lease does not change its identity.
#[derive(Debug)]
pub(super) struct Selection {
    bound: Mutex<Arc<Opened>>,
}

/// What keeps the open table readable across a restart of the engine.
#[derive(Debug)]
enum Lease {
    /// The supervised worker, which the open table is checked against and reopened through when
    /// it was restarted.
    Worker(Arc<EngineClient>),
    /// No worker: an engine that a test supplies, whose table is never lost.
    #[cfg(test)]
    Unsupervised,
}

impl Lease {
    const fn worker(&self) -> Option<&Arc<EngineClient>> {
        match self {
            Self::Worker(worker) => Some(worker),
            #[cfg(test)]
            Self::Unsupervised => None,
        }
    }
}

/// The table the view has open, if any.
#[derive(Debug)]
pub struct OpenTable {
    lease: Lease,
    selection: Mutex<Option<Arc<Selection>>>,
}

#[cfg(test)]
impl Default for OpenTable {
    fn default() -> Self {
        Self {
            lease: Lease::Unsupervised,
            selection: Mutex::default(),
        }
    }
}

impl OpenTable {
    /// No table open, read through `worker`.
    pub(crate) fn new(worker: Arc<EngineClient>) -> Self {
        Self {
            lease: Lease::Worker(worker),
            selection: Mutex::default(),
        }
    }

    pub(super) fn replace(&self, table: Opened) -> Result<(), ErrorView> {
        let prior = {
            let mut selection = self
                .selection
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(worker) = self.lease.worker() {
                worker.check_current_table(table.table_ref())?;
            }
            selection.replace(Arc::new(Selection {
                bound: Mutex::new(Arc::new(table)),
            }))
        };
        drop(prior);
        Ok(())
    }

    pub(super) fn current(&self) -> Option<Arc<Selection>> {
        self.selection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(super) fn grant(
        &self,
        selection: &Arc<Selection>,
        request: &RequestContext,
    ) -> Result<Arc<Opened>, ErrorView> {
        // Only reads of this selection can wait for its reopen. An explicit selection
        // or a block already in flight never waits on this lock.
        let mut table = selection
            .bound
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.check_selection(selection, None)?;
        if let Some(worker) = self.lease.worker() {
            match worker.check_current_table(table.table_ref()) {
                Ok(()) => {}
                Err(QueryError::Engine(_)) => {
                    let fresh = table.reopen(worker, request)?;
                    self.check_selection(selection, Some(&fresh))?;
                    *table = Arc::new(fresh);
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(Arc::clone(&table))
    }

    pub(super) fn check_selection(
        &self,
        selection: &Arc<Selection>,
        table: Option<&Opened>,
    ) -> Result<(), ErrorView> {
        let current = self
            .selection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !current
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, selection))
        {
            return Err(ErrorView::of(
                ErrorKind::Stale,
                "the open table changed while reading its block",
            ));
        }
        if let (Some(worker), Some(table)) = (self.lease.worker(), table) {
            worker.check_current_table(table.table_ref())?;
        }
        Ok(())
    }
}
