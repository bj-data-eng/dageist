//! The builders of the reader entries: each scans one opened file, with each option as Python's
//! wrapper and binding pass it.

use std::fs::File;
use std::sync::Arc;

use dageist_catalog::KindName;
use dageist_catalog::choices::{CSV_ENCODING, EXTRA_COLUMNS, MISSING_COLUMNS};
use polars::prelude::{
    CastColumnsPolicy, CsvEncoding, DslBuilder, ExtraColumnsPolicy, HiveOptions, LazyCsvReader,
    LazyFileListReader, LazyFrame, MissingColumnsPolicy, ParallelStrategy, ParquetOptions,
    PolarsError, RowIndex, ScanSources, Schema, Slice, UnifiedScanArgs,
};

use super::super::{Argument, Arguments, BuildError, backend_error};
use super::reading::{boolean_or_none, name_of, unsigned};

/// `pl.scan_csv` of a file, which Python scans as the opened file of a Python file object is
/// scanned, so that the path is no pattern. Each argument is taken as Python's wrapper and binding
/// take it, and each other option of the reader has Python's default.
pub(super) fn scan_csv(file: File, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    // The caller opens the file that the path names, so the path itself is not read here.
    if arguments.get("source").is_none() {
        return Err(BuildError::Missing {
            parameter: "source".into(),
        });
    }
    // The wrapper counts the bytes of `separator` and `quote_char` in UTF-8, and not those of
    // `eol_char`.
    let separator = arguments.string("separator")?;
    let separator = separator.as_deref().unwrap_or(",");
    if separator.len() != 1 {
        return Err(csv_refused(format!(
            "separator={separator:?} should be a single byte character, but is {} bytes long",
            separator.len()
        )));
    }
    let quote_char = arguments.string("quote_char")?;
    let quote_char = quote_char.as_deref().unwrap_or("\"");
    if quote_char.len() > 1 {
        return Err(csv_refused(format!(
            "quote_char={quote_char:?} should be a single byte character or empty, but is {} \
             bytes long",
            quote_char.len()
        )));
    }
    let has_header = binding_boolean(arguments, "has_header", true)?;
    let ignore_errors = binding_boolean(arguments, "ignore_errors", false)?;
    let skip_rows = count(arguments, "skip_rows")?.unwrap_or(0);
    let skip_lines = count(arguments, "skip_lines")?.unwrap_or(0);
    let n_rows = count(arguments, "n_rows")?;
    let skip_rows_after_header = count(arguments, "skip_rows_after_header")?.unwrap_or(0);
    let encoding = match arguments.choice("encoding", CSV_ENCODING, "utf8")? {
        "utf8-lossy" => CsvEncoding::LossyUtf8,
        _ => CsvEncoding::Utf8,
    };
    let row_index = row_index(arguments)?;
    // The wrapper computes these two where they are `None`: `extra_columns` stays at `raise`, so
    // no long line is truncated, and `schema` at `None`, so an empty file is an error.
    let truncate_ragged_lines =
        boolean_or_none(arguments, "truncate_ragged_lines", false)?.unwrap_or(false);
    let raise_if_empty = boolean_or_none(arguments, "raise_if_empty", true)?.unwrap_or(true);
    // The binding takes the first byte of `eol_char` and refuses an empty one.
    let eol_char = arguments.string("eol_char")?;
    let eol_char = match eol_char.as_deref().unwrap_or("\n").as_bytes().first() {
        Some(byte) => *byte,
        None => return Err(csv_refused("`eol_char` cannot be empty".to_owned())),
    };
    let comment_prefix = arguments.string("comment_prefix")?;
    LazyCsvReader::new_with_sources(ScanSources::Files([file].into()))
        .with_separator(separator.as_bytes()[0])
        .with_quote_char(quote_char.as_bytes().first().copied())
        .with_eol_char(eol_char)
        .with_comment_prefix(comment_prefix.map(Into::into))
        .with_encoding(encoding)
        .with_has_header(has_header)
        .with_skip_rows(skip_rows)
        .with_skip_lines(skip_lines)
        .with_skip_rows_after_header(skip_rows_after_header)
        .with_n_rows(n_rows)
        .with_row_index(row_index)
        .with_truncate_ragged_lines(truncate_ragged_lines)
        .with_raise_if_empty(raise_if_empty)
        .with_ignore_errors(ignore_errors)
        .with_rechunk(false)
        .finish()
        .map_err(backend_error)
}

/// A refusal of an argument of `scan_csv`, as Python refuses it.
fn csv_refused(message: String) -> BuildError {
    backend_error(PolarsError::InvalidOperation(message.into()))
}

/// The Boolean of a parameter that Python's binding takes as a `bool`, which refuses `None`, or
/// `default` where the call does not give it.
fn binding_boolean(
    arguments: &Arguments,
    parameter: &'static str,
    default: bool,
) -> Result<bool, BuildError> {
    boolean_or_none(arguments, parameter, default)?.ok_or_else(|| BuildError::WrongKind {
        parameter: parameter.into(),
        expected: format!("{}, `True` or `False`", KindName::Boolean).into(),
        found: "`None`".into(),
    })
}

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

/// The first `n_rows` rows of the file, where `n_rows` is given.
fn pre_slice(arguments: &Arguments) -> Result<Option<Slice>, BuildError> {
    Ok(count(arguments, "n_rows")?.map(|len| Slice::from((0_i64, len))))
}

/// The count of rows or of lines given for `parameter`, which Python takes as an unsigned
/// integer, where it is given.
fn count(arguments: &Arguments, parameter: &'static str) -> Result<Option<usize>, BuildError> {
    match arguments.get(parameter) {
        None => Ok(None),
        Some(Argument::Integer(count)) => {
            usize::try_from(*count)
                .map(Some)
                .map_err(|_| BuildError::OutOfRange {
                    parameter: parameter.into(),
                    expected: format!("{} `0 <= n <= 2^64 - 1`", KindName::Integer).into(),
                })
        }
        Some(other) => Err(Arguments::wrong(parameter, KindName::Integer.name(), other)),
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
