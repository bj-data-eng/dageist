use std::path::Path;
use std::time::Duration;

use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::wire::{ModelError, NativePath, WireOperation};
use dageist_engine_contract::{
    EngineError, OperationResult, ParquetTable, RequestContext, Table, TableMetadata, TableRef,
};

use crate::EngineClient;
use crate::failure::WorkerFailure;
use crate::request::{DEFAULT_BUDGET, Demand, Response, call_with_budget};

const TABLE_OPEN_BUDGET: Duration = Duration::from_secs(60);

impl EngineClient {
    /// Loads every row of the first requested distinct values of the key column.
    ///
    /// # Errors
    ///
    /// Returns the worker's input rejection, caller cancellation or deadline, or a
    /// transport failure.
    pub fn load_keys(
        &self,
        request: &RequestContext,
        directory: &Path,
        key_column: &str,
        keys: u32,
    ) -> OperationResult<Table> {
        match self.table_operation(request, TABLE_OPEN_BUDGET, || {
            Ok(WireOperation::LoadKeys {
                directory: NativePath::from_path(directory)?,
                key_column: key_column.to_owned(),
                keys,
            })
        })? {
            Response::LoadKeys(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    /// Opens a stored Parquet table without materializing its rows.
    ///
    /// # Errors
    ///
    /// Returns the worker's input rejection, caller cancellation or deadline, or a
    /// transport failure.
    pub fn open_parquet(
        &self,
        request: &RequestContext,
        directory: &Path,
    ) -> OperationResult<ParquetTable> {
        match self.table_operation(request, TABLE_OPEN_BUDGET, || {
            Ok(WireOperation::OpenParquet {
                directory: NativePath::from_path(directory)?,
            })
        })? {
            Response::OpenParquet(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    /// Reads a table's dimensions and displayed columns in order.
    ///
    /// # Errors
    ///
    /// A foreign table is rejected locally. A stale worker generation, caller
    /// cancellation, deadline, or transport failure is an engine error.
    pub fn table_metadata(
        &self,
        request: &RequestContext,
        table: TableRef<'_>,
    ) -> OperationResult<TableMetadata> {
        request.check()?;
        let pin = match table {
            TableRef::Window(table) => PinnedTable::Window(table.clone()),
            TableRef::Stored(table) => PinnedTable::Stored(table.clone()),
        };
        let table = self.frames.table_handle(pin.reference());
        request.check()?;
        let table = table?;
        match self.table_operation(request, DEFAULT_BUDGET, || {
            Ok(WireOperation::TableMetadata { table })
        })? {
            Response::TableMetadata(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    fn table_operation(
        &self,
        request: &RequestContext,
        fallback_budget: Duration,
        operation: impl FnOnce() -> Result<WireOperation, ModelError>,
    ) -> OperationResult<Response> {
        call_with_budget(self, request, fallback_budget, || {
            Ok(Demand::Operation(Box::new(
                operation().map_err(WorkerFailure::Model)?,
            )))
        })
        .map_err(QueryError::Engine)
    }
}

// The owned handle preserves the table lease throughout the blocking operation.
enum PinnedTable {
    Window(Table),
    Stored(ParquetTable),
}

impl PinnedTable {
    fn reference(&self) -> TableRef<'_> {
        match self {
            Self::Window(table) => TableRef::Window(table),
            Self::Stored(table) => TableRef::Stored(table),
        }
    }
}

fn wrong_reply() -> QueryError<EngineError> {
    QueryError::Engine(WorkerFailure::Unexpected("reply for the table operation").into())
}
