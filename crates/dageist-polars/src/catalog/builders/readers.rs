//! The builders of the reader entries: each scans one opened file, with each option at its default
//! as Python's wrapper passes it.

use std::fs::File;

use polars::prelude::{
    CastColumnsPolicy, DslBuilder, ExtraColumnsPolicy, HiveOptions, LazyFrame,
    MissingColumnsPolicy, ParallelStrategy, ParquetOptions, ScanSources, UnifiedScanArgs,
};

use super::super::{Arguments, BuildError, backend_error};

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
        schema: None,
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
        missing_columns_policy: MissingColumnsPolicy::Raise,
        extra_columns_policy: ExtraColumnsPolicy::Raise,
        ..UnifiedScanArgs::default()
    };
    let plan = DslBuilder::scan_parquet(ScanSources::Files([file].into()), options, scan)
        .map_err(backend_error)?
        .build();
    Ok(plan.into())
}
