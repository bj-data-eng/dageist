//! The builders of the writer entries: each plans the write of a lazy frame into one opened file,
//! with each option as Python's wrapper and binding pass it.

use std::fs::File;
use std::sync::{Arc, Mutex};

use dageist_catalog::KindName;
use dageist_catalog::choices::PARQUET_COMPRESSION;
use polars::io::parquet::write::{
    KeyValueMetadata, ParquetCompression, ParquetWriteOptions, StatisticsOptions,
};
use polars::io::utils::file::Writable;
use polars::lazy::dsl::{FileWriteFormat, SinkDestination, SinkTarget, SpecialEq, UnifiedSinkArgs};
use polars::polars_utils::compression::{BrotliLevel, GzipLevel, ZstdLevel};
use polars::prelude::LazyFrame;

use super::super::{Argument, Arguments, BuildError, backend_error};
use super::reading::{binding_boolean, count};

/// `LazyFrame.sink_parquet` into an opened file, which Python writes as it writes a file object.
/// The bytes are those that it writes to a path. Polars makes no folder and checks no ending for
/// an opened file, so `mkdir` has no effect on the plan.
///
/// The arguments are taken as Python's binding takes them, except a `compression_level` of `gzip`
/// that is not a `UInt8`, or of `brotli` that is not a `UInt32`: the binding casts it, so that
/// `256` of `gzip` is written as `0`, and this refuses it.
pub(super) fn sink_parquet(
    file: File,
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    // The caller opens the file that the path names, so the path itself is not read here.
    if arguments.get("path").is_none() {
        return Err(BuildError::Missing {
            parameter: "path".into(),
        });
    }
    let level = level(arguments)?;
    let statistics = statistics(arguments)?;
    let row_group_size = count(arguments, "row_group_size")?;
    let data_page_size = count(arguments, "data_page_size")?;
    let key_value_metadata = metadata(arguments)?;
    let options = ParquetWriteOptions {
        compression: compression(arguments, level)?,
        statistics,
        row_group_size,
        data_page_size,
        key_value_metadata,
        arrow_schema: None,
        compat_level: None,
        encryption: None,
    };
    let sink_args = UnifiedSinkArgs {
        mkdir: binding_boolean(arguments, "mkdir", false)?,
        maintain_order: binding_boolean(arguments, "maintain_order", true)?,
        ..UnifiedSinkArgs::default()
    };
    let target = SinkTarget::Dyn(SpecialEq::new(Arc::new(Mutex::new(Some(Writable::Local(
        file,
    ))))));
    frame
        .sink(
            SinkDestination::File { target },
            FileWriteFormat::Parquet(Arc::new(options)),
            sink_args,
        )
        .map_err(backend_error)
}

/// The `compression_level`, which Python's binding takes as an `i32` for each `compression`.
fn level(arguments: &Arguments) -> Result<Option<i32>, BuildError> {
    match arguments.get("compression_level") {
        None => Ok(None),
        Some(Argument::Integer(level)) => i32::try_from(*level)
            .map(Some)
            .map_err(|_| out_of_range("compression_level", "-2^31 <= n <= 2^31 - 1")),
        Some(other) => Err(Arguments::wrong(
            "compression_level",
            KindName::Integer.name(),
            other,
        )),
    }
}

/// The codec and its level, as the binding reads `compression` and `compression_level`. Each
/// codec that takes no level does not read it.
fn compression(
    arguments: &Arguments,
    level: Option<i32>,
) -> Result<ParquetCompression, BuildError> {
    Ok(
        match arguments.choice("compression", PARQUET_COMPRESSION, "zstd")? {
            "uncompressed" => ParquetCompression::Uncompressed,
            "snappy" => ParquetCompression::Snappy,
            "lz4" => ParquetCompression::Lz4Raw,
            "gzip" => ParquetCompression::Gzip(
                level
                    .map(|level| {
                        let level = u8::try_from(level)
                            .map_err(|_| out_of_range("compression_level", "0 <= n <= 9"))?;
                        GzipLevel::try_new(level).map_err(backend_error)
                    })
                    .transpose()?,
            ),
            "brotli" => ParquetCompression::Brotli(
                level
                    .map(|level| {
                        let level = u32::try_from(level)
                            .map_err(|_| out_of_range("compression_level", "0 <= n <= 11"))?;
                        BrotliLevel::try_new(level).map_err(backend_error)
                    })
                    .transpose()?,
            ),
            _ => ParquetCompression::Zstd(
                level
                    .map(|level| ZstdLevel::try_new(level).map_err(backend_error))
                    .transpose()?,
            ),
        },
    )
}

/// The statistics that Python's wrapper gives the binding for a Boolean: each of `min`, `max` and
/// `null_count` for `True`, and none for `False`.
fn statistics(arguments: &Arguments) -> Result<StatisticsOptions, BuildError> {
    let mut statistics = StatisticsOptions::empty();
    if binding_boolean(arguments, "statistics", true)? {
        statistics.min_value = true;
        statistics.max_value = true;
        statistics.null_count = true;
    }
    Ok(statistics)
}

/// The entries of `metadata`, and `None` where it is left out or empty, as Python's wrapper gives
/// an empty `dict`.
fn metadata(arguments: &Arguments) -> Result<Option<KeyValueMetadata>, BuildError> {
    let string = |argument: Argument| match argument {
        Argument::String(string) => Ok(string),
        other => Err(Arguments::wrong(
            "metadata",
            KindName::String.name(),
            &other,
        )),
    };
    let entries = arguments
        .pairs("metadata")?
        .into_iter()
        .map(|(key, value)| Ok((string(key)?, string(value)?)))
        .collect::<Result<Vec<_>, BuildError>>()?;
    Ok((!entries.is_empty()).then(|| KeyValueMetadata::from_static(entries)))
}

fn out_of_range(parameter: &'static str, range: &str) -> BuildError {
    BuildError::OutOfRange {
        parameter: parameter.into(),
        expected: format!("{} `{range}`", KindName::Integer).into(),
    }
}
