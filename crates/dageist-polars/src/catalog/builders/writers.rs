//! The builders of the writer entries: each plans the write of a lazy frame into one opened file,
//! with each option as Python's wrapper and binding pass it.

use std::fs::File;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

use dageist_catalog::KindName;
use dageist_catalog::choices::{
    CSV_QUOTE_STYLE, EXTERNAL_COMPRESSION, IPC_COMPRESSION, PARQUET_COMPRESSION,
};
use polars::io::ExternalCompression;
use polars::io::csv::write::{CsvWriterOptions, QuoteStyle, SerializeOptions};
use polars::io::ipc::{IpcCompression, IpcWriterOptions};
use polars::io::ndjson::NDJsonWriterOptions;
use polars::io::parquet::write::{
    KeyValueMetadata, ParquetCompression, ParquetWriteOptions, StatisticsOptions,
};
use polars::io::utils::file::Writable;
use polars::lazy::dsl::{FileWriteFormat, SinkDestination, SinkTarget, SpecialEq, UnifiedSinkArgs};
use polars::polars_utils::compression::{BrotliLevel, GzipLevel, ZstdLevel};
use polars::prelude::{CompatLevel, LazyFrame};

use super::super::{Argument, Arguments, BuildError, backend_error};
use super::reading::{binding_boolean, boolean_or_none, count, wrapper_refused};

/// `LazyFrame.sink_csv` into an opened file, which Python writes as it writes a file object. The
/// bytes are those that it writes to a path. Polars makes no folder and checks no ending for an
/// opened file, so `mkdir` and `check_extension` have no effect on the write.
///
/// The arguments are taken as Python's wrapper and binding take them, `batch_size` at its default.
pub(super) fn sink_csv(
    file: File,
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    named(arguments)?;
    // The wrapper counts the bytes of `separator` and `quote_char` in UTF-8, each one.
    let separator = one_byte(arguments, "separator", ",")?;
    let quote_char = one_byte(arguments, "quote_char", "\"")?;
    // The wrapper gives the binding `None` for an empty `null_value`, and the binding's default
    // of it is the empty string.
    let null = arguments.string("null_value")?.unwrap_or_default();
    let quote_style = match arguments.choice("quote_style", CSV_QUOTE_STYLE, "necessary")? {
        "always" => QuoteStyle::Always,
        "non_numeric" => QuoteStyle::NonNumeric,
        "never" => QuoteStyle::Never,
        _ => QuoteStyle::Necessary,
    };
    let format = |parameter| {
        arguments
            .string(parameter)
            .map(|format| format.map(Into::into))
    };
    let line_terminator = arguments.string("line_terminator")?;
    // `float_scientific` is a `bool | None`, whose `None` leaves the notation to each value.
    let float_scientific = match arguments.get("float_scientific") {
        None => None,
        Some(_) => boolean_or_none(arguments, "float_scientific", false)?,
    };
    let serialize_options = SerializeOptions {
        date_format: format("date_format")?,
        time_format: format("time_format")?,
        datetime_format: format("datetime_format")?,
        float_scientific,
        float_precision: count(arguments, "float_precision")?,
        decimal_comma: binding_boolean(arguments, "decimal_comma", false)?,
        separator,
        quote_char,
        null: null.into(),
        line_terminator: line_terminator.as_deref().unwrap_or("\n").into(),
        quote_style,
    };
    let options = CsvWriterOptions {
        include_bom: binding_boolean(arguments, "include_bom", false)?,
        compression: external_compression(arguments)?,
        check_extension: binding_boolean(arguments, "check_extension", true)?,
        include_header: binding_boolean(arguments, "include_header", true)?,
        // Python's default, which the streaming sink does not read.
        batch_size: const { NonZeroUsize::new(1024).expect("a size above zero") },
        serialize_options: Arc::new(serialize_options),
    };
    sink(file, frame, arguments, FileWriteFormat::Csv(options))
}

/// The codec of a whole file and its level, as the binding reads `compression` and
/// `compression_level` of `sink_csv` and `sink_ndjson`, the level as a `UInt32`.
fn external_compression(arguments: &Arguments) -> Result<ExternalCompression, BuildError> {
    let word = arguments.choice("compression", EXTERNAL_COMPRESSION, "uncompressed")?;
    let level = match arguments.get("compression_level") {
        None => None,
        Some(Argument::Integer(level)) => Some(
            u32::try_from(*level)
                .map_err(|_| out_of_range("compression_level", "0 <= n <= 2^32 - 1"))?,
        ),
        Some(other) => {
            return Err(Arguments::wrong(
                "compression_level",
                KindName::Integer.name(),
                other,
            ));
        }
    };
    ExternalCompression::try_from(word, level).map_err(backend_error)
}

/// `LazyFrame.sink_ipc` into an opened file, which Python writes as it writes a file object. The
/// bytes are those that it writes to a path. Polars makes no folder for an opened file, so `mkdir`
/// has no effect on the write.
///
/// The arguments are taken as Python's wrapper and binding take them, `compat_level` and
/// `_record_batch_statistics` at their defaults.
pub(super) fn sink_ipc(
    file: File,
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    named(arguments)?;
    let compression = match arguments.choice("compression", IPC_COMPRESSION, "uncompressed")? {
        "lz4" => Some(IpcCompression::LZ4),
        "zstd" => Some(IpcCompression::ZSTD(ZstdLevel::default())),
        _ => None,
    };
    let options = IpcWriterOptions {
        compression,
        // Python's default, `None`, which its wrapper gives the binding as the newest level.
        compat_level: CompatLevel::newest(),
        record_batch_size: count(arguments, "record_batch_size")?,
        record_batch_statistics: false,
    };
    sink(file, frame, arguments, FileWriteFormat::Ipc(options))
}

/// `LazyFrame.sink_ndjson` into an opened file, which Python writes as it writes a file object.
/// The bytes are those that it writes to a path. Polars makes no folder and checks no ending for
/// an opened file, so `mkdir` and `check_extension` have no effect on the write.
///
/// The arguments are taken as Python's wrapper and binding take them.
pub(super) fn sink_ndjson(
    file: File,
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    named(arguments)?;
    let options = NDJsonWriterOptions {
        compression: external_compression(arguments)?,
        check_extension: binding_boolean(arguments, "check_extension", true)?,
    };
    sink(file, frame, arguments, FileWriteFormat::NDJson(options))
}

/// The one byte of `parameter`, or of `default` where the call does not give it, as Python's
/// wrapper takes it: a string of another number of bytes is refused.
fn one_byte(
    arguments: &Arguments,
    parameter: &'static str,
    default: &str,
) -> Result<u8, BuildError> {
    let given = arguments.string(parameter)?;
    let given = given.as_deref().unwrap_or(default);
    match given.as_bytes() {
        [byte] => Ok(*byte),
        bytes => Err(wrapper_refused(format!(
            "{parameter}={given:?} should be a single byte character, but is {} bytes long",
            bytes.len()
        ))),
    }
}

/// Refuses a call of a writer with no `path`. The caller opens the file that the path names, so
/// the path itself is not read here.
fn named(arguments: &Arguments) -> Result<(), BuildError> {
    if arguments.get("path").is_none() {
        return Err(BuildError::Missing {
            parameter: "path".into(),
        });
    }
    Ok(())
}

/// The plan of the write of `frame` as `format` into `file`, with `mkdir` and `maintain_order` as
/// Python gives them for every writer.
fn sink(
    file: File,
    frame: LazyFrame,
    arguments: &Arguments,
    format: FileWriteFormat,
) -> Result<LazyFrame, BuildError> {
    let sink_args = UnifiedSinkArgs {
        mkdir: binding_boolean(arguments, "mkdir", false)?,
        maintain_order: binding_boolean(arguments, "maintain_order", true)?,
        ..UnifiedSinkArgs::default()
    };
    let target = SinkTarget::Dyn(SpecialEq::new(Arc::new(Mutex::new(Some(Writable::Local(
        file,
    ))))));
    frame
        .sink(SinkDestination::File { target }, format, sink_args)
        .map_err(backend_error)
}

/// `LazyFrame.sink_parquet` into an opened file, which Python writes as it writes a file object.
/// The bytes are those that it writes to a path. Polars makes no folder and checks no ending for
/// an opened file, so `mkdir` has no effect on the write.
///
/// The arguments are taken as Python's binding takes them, except a `compression_level` of `gzip`
/// that is not a `UInt8`, or of `brotli` that is not a `UInt32`: the binding casts it, so that
/// `256` of `gzip` is written as `0`, and this refuses it.
pub(super) fn sink_parquet(
    file: File,
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    named(arguments)?;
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
    sink(
        file,
        frame,
        arguments,
        FileWriteFormat::Parquet(Arc::new(options)),
    )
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
