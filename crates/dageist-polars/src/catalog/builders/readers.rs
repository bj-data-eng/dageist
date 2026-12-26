//! The builders of the reader entries: each scans one opened file, with each option as Python's
//! wrapper and binding pass it.

use std::fs::File;
use std::num::NonZeroUsize;
use std::sync::Arc;

use dageist_catalog::KindName;
use dageist_catalog::choices::{CSV_ENCODING, EXTRA_COLUMNS, MISSING_COLUMNS};
use polars::prelude::{
    CastColumnsPolicy, CsvEncoding, DslBuilder, ExtraColumnsPolicy, HiveOptions, IpcScanOptions,
    LazyCsvReader, LazyFileListReader, LazyFrame, LazyJsonLineReader, MissingColumnsPolicy,
    NullValues, ParallelStrategy, ParquetOptions, PolarsError, RowIndex, ScanSources, Schema,
    Slice, UnifiedScanArgs,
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
    // `eol_char`. It takes a `quote_char` of `None` as it takes an empty one.
    let separator = arguments.string("separator")?;
    let separator = separator.as_deref().unwrap_or(",");
    if separator.len() != 1 {
        return Err(wrapper_refused(format!(
            "separator={separator:?} should be a single byte character, but is {} bytes long",
            separator.len()
        )));
    }
    let quote_char = match arguments.get("quote_char") {
        Some(Argument::PythonNone) => String::new(),
        _ => arguments
            .string("quote_char")?
            .unwrap_or_else(|| "\"".to_owned()),
    };
    if quote_char.len() > 1 {
        return Err(wrapper_refused(format!(
            "quote_char={quote_char:?} should be a single byte character or empty, but is {} \
             bytes long",
            quote_char.len()
        )));
    }
    // The wrapper reads an `extra_columns` of `None` as `raise`, and computes
    // `truncate_ragged_lines` where it is `None`.
    let extra_columns = extra_columns(arguments)?;
    let truncate_ragged_lines = match (extra_columns, computed(arguments, "truncate_ragged_lines")?)
    {
        (ExtraColumnsPolicy::Ignore, Some(false)) => {
            return Err(wrapper_refused(
                "cannot set truncate_ragged_lines=False with extra_columns='ignore'".to_owned(),
            ));
        }
        (ExtraColumnsPolicy::Ignore, None) => true,
        (_, truncate) => truncate.unwrap_or(false),
    };
    let has_header = binding_boolean(arguments, "has_header", true)?;
    let ignore_errors = binding_boolean(arguments, "ignore_errors", false)?;
    let skip_rows = count(arguments, "skip_rows")?.unwrap_or(0);
    let skip_lines = count(arguments, "skip_lines")?.unwrap_or(0);
    let n_rows = count(arguments, "n_rows")?;
    let null_values = null_values(arguments)?;
    let empty_string_is_null = binding_boolean(arguments, "empty_string_is_null", true)?;
    let infer_schema_length = infer_schema_length(arguments)?;
    let new_columns = arguments.strings("new_columns")?;
    let skip_rows_after_header = count(arguments, "skip_rows_after_header")?.unwrap_or(0);
    let encoding = match arguments.choice("encoding", CSV_ENCODING, "utf8")? {
        "utf8-lossy" => CsvEncoding::LossyUtf8,
        _ => CsvEncoding::Utf8,
    };
    let row_index = row_index(arguments)?;
    let try_parse_dates = binding_boolean(arguments, "try_parse_dates", false)?;
    // The binding takes the first byte of `eol_char` and refuses an empty one.
    let eol_char = arguments.string("eol_char")?;
    let eol_char = match eol_char.as_deref().unwrap_or("\n").as_bytes().first() {
        Some(byte) => *byte,
        None => return Err(wrapper_refused("`eol_char` cannot be empty".to_owned())),
    };
    let decimal_comma = binding_boolean(arguments, "decimal_comma", false)?;
    let columns = schema(arguments, "schema")?;
    let schema_overrides = schema(arguments, "schema_overrides")?;
    // The wrapper computes `raise_if_empty` where it is `None`.
    let raise_if_empty =
        computed(arguments, "raise_if_empty")?.unwrap_or(columns.is_none() || has_header);
    let missing_columns = missing_columns(arguments)?;
    let comment_prefix = arguments.string("comment_prefix")?;
    let mut reader = LazyCsvReader::new_with_sources(ScanSources::Files([file].into()))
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
        .with_schema(columns)
        .with_dtype_overwrite(schema_overrides)
        .with_null_values(null_values)
        .with_missing_is_null(empty_string_is_null)
        .with_infer_schema_length(infer_schema_length)
        .with_try_parse_dates(try_parse_dates)
        .with_decimal_comma(decimal_comma)
        .with_extra_columns_policy(extra_columns)
        .with_missing_columns_policy(Some(missing_columns))
        .with_rechunk(false);
    if let Some(new_columns) = new_columns {
        reader =
            reader.with_column_names_overwrite(new_columns.into_iter().map(Into::into).collect());
    }
    reader.finish().map_err(backend_error)
}

/// The values that `null_values` gives as null: one string as Python's `str`, and more as a list.
fn null_values(arguments: &Arguments) -> Result<Option<NullValues>, BuildError> {
    Ok(arguments
        .strings("null_values")?
        .map(|values| match <[String; 1]>::try_from(values) {
            Ok([value]) => NullValues::AllColumnsSingle(value.into()),
            Err(values) => NullValues::AllColumns(values.into_iter().map(Into::into).collect()),
        }))
}

/// The count of rows that Polars infers the dtypes from: 0 where `infer_schema` is `False` or
/// `None`, which the wrapper sets whatever `infer_schema_length` is, every row for `None`, and
/// 100 where the call does not give it.
fn infer_schema_length(arguments: &Arguments) -> Result<Option<usize>, BuildError> {
    if !boolean_or_none(arguments, "infer_schema", true)?.unwrap_or(false) {
        return Ok(Some(0));
    }
    Ok(match arguments.get("infer_schema_length") {
        Some(Argument::PythonNone) => None,
        _ => Some(count(arguments, "infer_schema_length")?.unwrap_or(100)),
    })
}

/// The Boolean of a parameter that Python's wrapper computes where it is `None`: `None` where the
/// call does not give it or gives `None`.
fn computed(arguments: &Arguments, parameter: &'static str) -> Result<Option<bool>, BuildError> {
    match arguments.get(parameter) {
        None => Ok(None),
        Some(_) => boolean_or_none(arguments, parameter, false),
    }
}

/// A refusal of an argument of a reader, as Python refuses it.
fn wrapper_refused(message: String) -> BuildError {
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

/// `pl.scan_ndjson` of a file, which Python scans as the opened file of a Python file object is
/// scanned, so that the path is no pattern. Each argument is taken as Python's wrapper and binding
/// take it, and each other option of the reader has Python's default.
pub(super) fn scan_ndjson(file: File, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    // The caller opens the file that the path names, so the path itself is not read here.
    if arguments.get("source").is_none() {
        return Err(BuildError::Missing {
            parameter: "source".into(),
        });
    }
    // The wrapper refuses a length of 0, which the native reader would take as every line, before
    // the binding converts an argument. The binding takes `None` as every line.
    let infer_schema_length = match arguments.get("infer_schema_length") {
        Some(Argument::Integer(0)) => {
            return Err(wrapper_refused(
                "'infer_schema_length' should be positive".to_owned(),
            ));
        }
        Some(Argument::PythonNone) => None,
        _ => NonZeroUsize::new(count(arguments, "infer_schema_length")?.unwrap_or(100)),
    };
    let columns = schema(arguments, "schema")?;
    let schema_overrides = schema(arguments, "schema_overrides")?;
    let n_rows = count(arguments, "n_rows")?;
    let row_index = row_index(arguments)?;
    let ignore_errors = binding_boolean(arguments, "ignore_errors", false)?;
    // Python's wrapper gives `batch_size=1024`, which the native reader stores and never reads.
    LazyJsonLineReader::new_with_sources(ScanSources::Files([file].into()))
        .with_infer_schema_length(infer_schema_length)
        .with_batch_size(NonZeroUsize::new(1024))
        .with_n_rows(n_rows)
        .low_memory(false)
        .with_rechunk(false)
        .with_schema(columns)
        .with_schema_overwrite(schema_overrides)
        .with_row_index(row_index)
        .with_ignore_errors(ignore_errors)
        .finish()
        .map_err(backend_error)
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
        schema: schema(arguments, "schema")?,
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

/// `pl.scan_ipc` of a file, which Python scans as the opened file of a Python file object is
/// scanned, so that the path is no pattern and names no Hive partition.
pub(super) fn scan_ipc(file: File, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    // The caller opens the file that the path names, so the path itself is not read here.
    if arguments.get("source").is_none() {
        return Err(BuildError::Missing {
            parameter: "source".into(),
        });
    }
    // Python's wrapper gives `cache=False`, and every other scan option has Python's default.
    let scan = python_scan_args(arguments, false)?;
    LazyFrame::scan_ipc_sources(
        ScanSources::Files([file].into()),
        IpcScanOptions::default(),
        scan,
    )
    .map_err(backend_error)
}

/// `pl.scan_lines` of a file, which Python scans as the opened file of a Python file object is
/// scanned, so that the path is no pattern.
pub(super) fn scan_lines(file: File, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    // The caller opens the file that the path names, so the path itself is not read here.
    if arguments.get("source").is_none() {
        return Err(BuildError::Missing {
            parameter: "source".into(),
        });
    }
    // Python's wrapper gives no `cache`, so it has the default of its scan options, `True`. In
    // the pinned release the flag only takes part in the comparison of two scans of a plan.
    let scan = python_scan_args(arguments, true)?;
    let name = arguments
        .string("name")?
        .unwrap_or_else(|| "line".to_owned());
    let plan = DslBuilder::scan_lines(ScanSources::Files([file].into()), scan, name.into())
        .map_err(backend_error)?
        .build();
    Ok(plan.into())
}

/// The scan options that Python's wrappers of `scan_ipc` and `scan_lines` give beside `n_rows`
/// and the row index, with `cache`.
fn python_scan_args(arguments: &Arguments, cache: bool) -> Result<UnifiedScanArgs, BuildError> {
    Ok(UnifiedScanArgs {
        hive_options: HiveOptions {
            enabled: None,
            hive_start_idx: 0,
            schema: None,
            try_parse_dates: true,
        },
        rechunk: false,
        cache,
        glob: true,
        expand_paths: true,
        cast_columns_policy: CastColumnsPolicy::ERROR_ON_MISMATCH,
        pre_slice: pre_slice(arguments)?,
        row_index: row_index(arguments)?,
        missing_columns_policy: MissingColumnsPolicy::Raise,
        extra_columns_policy: ExtraColumnsPolicy::Raise,
        ..UnifiedScanArgs::default()
    })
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

/// The columns and dtypes that `parameter`, such as `schema`, gives, as the `dict` that Python
/// takes: a key that is given twice keeps its first position and its last dtype.
fn schema(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Option<Arc<Schema>>, BuildError> {
    if arguments.get(parameter).is_none() {
        return Ok(None);
    }
    let mut schema = Schema::default();
    for (key, value) in arguments.pairs(parameter)? {
        let Argument::Dtype(dtype) = value else {
            return Err(Arguments::wrong(parameter, KindName::Dtype.name(), &value));
        };
        schema.insert(name_of(parameter, &key)?.into(), dtype);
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
