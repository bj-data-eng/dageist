//! The builders of the reader entries: each scans one opened file, with each option as Python's
//! wrapper and binding pass it.

use std::fs::File;
use std::sync::Arc;

use dageist_catalog::KindName;
use dageist_catalog::choices::{EXTRA_COLUMNS, MISSING_COLUMNS};
use polars::prelude::{
    CastColumnsPolicy, DslBuilder, ExtraColumnsPolicy, HiveOptions, LazyFrame,
    MissingColumnsPolicy, ParallelStrategy, ParquetOptions, RowIndex, ScanSources, Schema, Slice,
    UnifiedScanArgs,
};

use super::super::{Argument, Arguments, BuildError, backend_error};
use super::reading::{name_of, unsigned};

/// `pl.scan_parquet` of a file, which Python scans as the opened file of a Python file object is
/// scanned, so that the path is no pattern and names no Hive partition.
pub(super) fn scan_parquet(file: File, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    // The caller opens the file that the path names, so the path itself is not read here.
    if arguments.get("source").is_none() {
        return Err(BuildError::Missing {
            parameter: "source".into(),
        });
    }
    let options = ParquetOptions {
        schema: schema(arguments)?,
        parallel: ParallelStrategy::Auto,
        low_memory: false,
        use_statistics: true,
        decryption: None,
    };
    let scan = UnifiedScanArgs {
        hive_options: HiveOptions {
            enabled: None,
            hive_start_idx: 0,
            schema: None,
            try_parse_dates: true,
        },
        rechunk: false,
        cache: true,
        glob: true,
        expand_paths: true,
        cast_columns_policy: CastColumnsPolicy::ERROR_ON_MISMATCH,
        pre_slice: pre_slice(arguments)?,
        row_index: row_index(arguments)?,
        missing_columns_policy: missing_columns(arguments)?,
        extra_columns_policy: extra_columns(arguments)?,
        ..UnifiedScanArgs::default()
    };
    let plan = DslBuilder::scan_parquet(ScanSources::Files([file].into()), options, scan)
        .map_err(backend_error)?
        .build();
    Ok(plan.into())
}

/// The first `n_rows` rows of the file, where `n_rows` is given. Python takes it as an unsigned
/// integer.
fn pre_slice(arguments: &Arguments) -> Result<Option<Slice>, BuildError> {
    match arguments.get("n_rows") {
        None => Ok(None),
        Some(Argument::Integer(n_rows)) => usize::try_from(*n_rows)
            .map(|len| Some(Slice::from((0_i64, len))))
            .map_err(|_| BuildError::OutOfRange {
                parameter: "n_rows".into(),
                expected: format!("{} `0 <= n <= 2^64 - 1`", KindName::Integer).into(),
            }),
        Some(other) => Err(Arguments::wrong("n_rows", KindName::Integer.name(), other)),
    }
}

/// The row index that `row_index_name` and `row_index_offset` give. Python passes the offset only
/// beside a name, so without one it is not converted, whatever it is.
fn row_index(arguments: &Arguments) -> Result<Option<RowIndex>, BuildError> {
    let Some(name) = arguments.string("row_index_name")? else {
        return Ok(None);
    };
    let offset = unsigned(arguments, "row_index_offset", 0)?;
    Ok(Some(RowIndex {
        name: name.into(),
        offset,
    }))
}

/// The columns and dtypes that `schema` gives, as the `dict` that Python takes: a key that is
/// given twice keeps its first position and its last dtype.
fn schema(arguments: &Arguments) -> Result<Option<Arc<Schema>>, BuildError> {
    if arguments.get("schema").is_none() {
        return Ok(None);
    }
    let mut schema = Schema::default();
    for (key, value) in arguments.pairs("schema")? {
        let Argument::Dtype(dtype) = value else {
            return Err(Arguments::wrong("schema", KindName::Dtype.name(), &value));
        };
        schema.insert(name_of("schema", &key)?.into(), dtype);
    }
    Ok(Some(Arc::new(schema)))
}

fn missing_columns(arguments: &Arguments) -> Result<MissingColumnsPolicy, BuildError> {
    Ok(
        match arguments.choice("missing_columns", MISSING_COLUMNS, "raise")? {
            "insert" => MissingColumnsPolicy::Insert,
            _ => MissingColumnsPolicy::Raise,
        },
    )
}

fn extra_columns(arguments: &Arguments) -> Result<ExtraColumnsPolicy, BuildError> {
    Ok(
        match arguments.choice("extra_columns", EXTRA_COLUMNS, "raise")? {
            "ignore" => ExtraColumnsPolicy::Ignore,
            _ => ExtraColumnsPolicy::Raise,
        },
    )
}
