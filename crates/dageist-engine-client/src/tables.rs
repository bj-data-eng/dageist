use std::path::{Path, PathBuf};
use std::time::Duration;

use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::wire::{ModelError, NativePath, WireOperation, WireTableRef};
use dageist_engine_contract::{
    Block, EngineError, OperationResult, ParquetTable, RequestContext, SampleSpec, Table,
    TableMetadata, TableRef,
};

use crate::EngineClient;
use crate::failure::WorkerFailure;
use crate::request::{DEFAULT_BUDGET, Demand, InputPin, Response, call_with_budget};

const TABLE_READ_BUDGET: Duration = Duration::from_secs(60);
const SAMPLE_GENERATION_BUDGET: Duration = Duration::from_secs(120);

impl EngineClient {
    /// Writes the sample to the directory and returns the generated paths in order.
    ///
    /// Uses a 120-second budget when the request has no explicit deadline.
    ///
    /// # Errors
    ///
    /// Returns the worker's input rejection, caller cancellation or deadline, or a
    /// transport failure.
    pub fn generate_sample(
        &self,
        request: &RequestContext,
        directory: &Path,
        spec: SampleSpec,
    ) -> OperationResult<Vec<PathBuf>> {
        match self.table_operation(request, SAMPLE_GENERATION_BUDGET, None, || {
            Ok(WireOperation::GenerateSample {
                directory: NativePath::from_path(directory)?,
                spec: spec.into(),
            })
        })? {
            Response::GenerateSample(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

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
        match self.table_operation(request, TABLE_READ_BUDGET, None, || {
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
        match self.table_operation(request, TABLE_READ_BUDGET, None, || {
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
        let (pin, table) = self.pin_table(request, table)?;
        match self.table_operation(request, DEFAULT_BUDGET, Some(pin), || {
            Ok(WireOperation::TableMetadata { table })
        })? {
            Response::TableMetadata(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    /// Reads a row range and an ordered column projection as the worker's Arrow IPC bytes.
    ///
    /// An empty projection selects all columns. The result can contain fewer rows than requested.
    ///
    /// # Errors
    ///
    /// Returns a local handle error, the worker's refusal, or a caller or transport failure.
    pub fn block(
        &self,
        request: &RequestContext,
        table: TableRef<'_>,
        offset: usize,
        length: usize,
        columns: &[String],
    ) -> OperationResult<Block> {
        let (pin, table) = self.pin_table(request, table)?;
        match self.table_operation(request, TABLE_READ_BUDGET, Some(pin), || {
            Ok(WireOperation::Block {
                table,
                offset: wire_count("block offset", offset)?,
                length: wire_count("block length", length)?,
                columns: columns.to_vec(),
            })
        })? {
            Response::Block(outcome) => outcome,
            _ => Err(wrong_reply()),
        }
    }

    fn pin_table(
        &self,
        request: &RequestContext,
        table: TableRef<'_>,
    ) -> OperationResult<(InputPin, WireTableRef)> {
        request.check()?;
        let handle = self.frames.table_handle(table);
        request.check()?;
        let handle = handle?;
        let pin = match table {
            TableRef::Window(table) => InputPin::Table {
                _lease: table.clone(),
            },
            TableRef::Stored(table) => InputPin::ParquetTable {
                _lease: table.clone(),
            },
        };
        Ok((pin, handle))
    }

    fn table_operation(
        &self,
        request: &RequestContext,
        fallback_budget: Duration,
        pin: Option<InputPin>,
        operation: impl FnOnce() -> Result<WireOperation, ModelError>,
    ) -> OperationResult<Response> {
        call_with_budget(self, request, fallback_budget, || {
            Ok(Demand::operation(
                operation().map_err(WorkerFailure::Model)?,
                pin.into_iter().collect(),
            ))
        })
        .map_err(QueryError::Engine)
    }
}

fn wrong_reply() -> QueryError<EngineError> {
    QueryError::Engine(WorkerFailure::Unexpected("reply for the table operation").into())
}

fn wire_count(field: &'static str, value: usize) -> Result<u64, ModelError> {
    u64::try_from(value).map_err(|_| ModelError::Invalid {
        field,
        detail: "does not fit a 64-bit size".to_owned(),
    })
}
