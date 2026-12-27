//! Native planning, schema resolution, working-row collection, and graph parameter parsing.

use std::error::Error;
use std::fmt;
use std::fs::{self, File, Metadata};
use std::path::{Path, PathBuf};

use dageist_engine_contract::{Call, EngineError, FileFormat, PARAMETER_DTYPES, Schema, Value};
use polars::prelude::{
    AnyValue, DataFrame, DataType, IdxSize, IntoLazy, LazyCsvReader, LazyFileListReader, LazyFrame,
    PlRefPath, PolarsError, Scalar, ScanArgsParquet, StrptimeOptions, col, df,
};

use crate::catalog::{Argument, Arguments, Build, builder};
use crate::execution::admit_reader;
#[cfg(feature = "test-util")]
use crate::execution::admit_writer;
use crate::polars_types::{from_polars_schema, try_to_polars_dtype};

/// The empty table, of zero columns and zero rows, as `pl.LazyFrame()` gives.
pub(crate) fn empty() -> LazyFrame {
    crate::startup::ensure();
    LazyFrame::default()
}

/// Plans the scan of the one file at `path` by `reader`, a call of a reader entry of the catalogue,
/// and resolves its schema, without reading its rows. The call's own path is not read.
pub(crate) fn read(reader: &Call, path: &Path) -> Result<LazyFrame, EngineError> {
    crate::startup::ensure();
    let entry = admit_reader(reader).map_err(|error| EngineError::with_backend("", error))?;
    let Some(Build::Reader(build)) = builder(&entry.id()) else {
        return Err(EngineError::request(
            "",
            format!("`{}` has no builder that reads a file", entry.id().as_str()),
        ));
    };
    let arguments = Arguments::for_entry(entry, arguments_of(reader)?)
        .map_err(|error| EngineError::with_backend("", error))?;
    let mut frame = build(open(path)?, &arguments)
        .map_err(|error| EngineError::with_backend("", OfFile::new(path, error)))?;
    // Polars reads the schema here, such as the footer of a Parquet file or the header and the
    // first lines of a CSV file, and knows no name for an opened file.
    frame
        .collect_schema()
        .map_err(|error| EngineError::with_backend("", OfFile::new(path, error)))?;
    Ok(frame)
}

/// Plans the write of `frame` into the opened `file` by `writer`, a call of a writer entry of the
/// catalogue. The call's own path is not read. Collecting the plan writes the file; a plan is
/// collected once.
///
/// # Errors
///
/// When the call is refused as a writer's, or its builder refuses an argument.
#[cfg(feature = "test-util")]
pub fn write_plan(writer: &Call, frame: LazyFrame, file: File) -> Result<LazyFrame, EngineError> {
    crate::startup::ensure();
    let entry = admit_writer(writer).map_err(|error| EngineError::with_backend("", error))?;
    let Some(Build::Writer(build)) = builder(&entry.id()) else {
        return Err(EngineError::request(
            "",
            format!(
                "`{}` has no builder that writes a file",
                entry.id().as_str()
            ),
        ));
    };
    let arguments = Arguments::for_entry(entry, arguments_of(writer)?)
        .map_err(|error| EngineError::with_backend("", error))?;
    build(file, frame, &arguments).map_err(|error| EngineError::with_backend("", error))
}

/// The arguments that the builder of the reader or writer entry of `call` is given: each literal
/// that a parameter of such an entry takes.
///
/// An argument of another value is an error that names its parameter, so that no argument is left
/// out of the scan or the write.
fn arguments_of(call: &Call) -> Result<Vec<(&str, Argument)>, EngineError> {
    call.arguments()
        .iter()
        .map(|given| {
            let argument = literal(given.value())?.ok_or_else(|| {
                EngineError::request(
                    "",
                    format!(
                        "the engine cannot give the argument `{}` to the builder of `{}`",
                        given.parameter(),
                        call.entry_id()
                    ),
                )
            })?;
            Ok((given.parameter(), argument))
        })
        .collect()
}

/// The argument of a literal `value` of a reader or a writer, or `None` for a value that no
/// parameter of such an entry takes.
fn literal(value: &Value) -> Result<Option<Argument>, EngineError> {
    Ok(Some(match value {
        Value::Path(path) => Argument::Path(path.clone()),
        Value::Boolean(flag) => Argument::Boolean(*flag),
        Value::Integer(integer) => Argument::Integer(*integer),
        Value::String(string) => Argument::String(string.clone()),
        Value::Choice(word) => Argument::Choice(word.clone()),
        Value::Columns(names) => Argument::Columns(names.clone()),
        Value::None => Argument::PythonNone,
        Value::List(items) => {
            let mut built = Vec::with_capacity(items.len());
            for item in items {
                let Some(item) = literal(item)? else {
                    return Ok(None);
                };
                built.push(item);
            }
            Argument::Many(built)
        }
        Value::Dtype(dtype) => {
            Argument::Dtype(try_to_polars_dtype(dtype.as_dtype()).map_err(EngineError::backend)?)
        }
        Value::Pairs(pairs) => {
            let mut built = Vec::with_capacity(pairs.len());
            for (key, value) in pairs {
                let (Some(key), Some(value)) = (literal(key)?, literal(value)?) else {
                    return Ok(None);
                };
                built.push((key, value));
            }
            Argument::Pairs(built)
        }
        _ => return Ok(None),
    }))
}

/// Opens the regular file at `path`.
///
/// What is at the path is asked before the open, because an open of a FIFO waits until a writer
/// opens it, and asked again of the opened file, which is the one that Polars reads.
fn open(path: &Path) -> Result<File, EngineError> {
    let of_file = |error: std::io::Error| EngineError::with_backend("", OfFile::new(path, error));
    regular(path, &fs::metadata(path).map_err(of_file)?)?;
    let file = File::open(path).map_err(of_file)?;
    regular(path, &file.metadata().map_err(of_file)?)?;
    Ok(file)
}

/// Refuses what `metadata` says is at `path` where it is no regular file.
fn regular(path: &Path, metadata: &Metadata) -> Result<(), EngineError> {
    let found = if metadata.is_file() {
        return Ok(());
    } else if metadata.is_dir() {
        "a folder"
    } else {
        "a FIFO, a device or a socket"
    };
    Err(EngineError::request(
        "",
        format!(
            "a reader reads one regular file, and `{}` is {found}. Choose a file.",
            path.display()
        ),
    ))
}

/// An error of the file at `path`, which names the file: Polars knows no name for an opened file.
#[derive(Debug)]
struct OfFile {
    path: PathBuf,
    error: Box<dyn Error + Send + Sync>,
}

impl OfFile {
    fn new(path: &Path, error: impl Error + Send + Sync + 'static) -> Self {
        Self {
            path: path.to_owned(),
            error: Box::new(error),
        }
    }
}

impl fmt::Display for OfFile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "`{}`: {}", self.path.display(), self.error)
    }
}

impl Error for OfFile {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.error.as_ref())
    }
}

/// Plans a scan of the one file that `path` names, without reading its rows.
pub(crate) fn scan(path: &Path, format: FileFormat) -> Result<LazyFrame, EngineError> {
    crate::startup::ensure();
    // Polars reads every file under a folder, with path expansion on or off.
    if path.is_dir() {
        // No context, so that the person reads the reason alone.
        return Err(EngineError::request(
            "",
            format!(
                "a source reads one file, and `{}` is a folder. Choose a file.",
                path.display()
            ),
        ));
    }
    let path = PlRefPath::try_from_path(path)
        .map_err(|error| EngineError::with_backend("naming the file", error))?;
    // Path expansion is off, so that `*`, `?` and `[` are characters of the file's name.
    match format {
        FileFormat::Parquet => LazyFrame::scan_parquet(
            path,
            ScanArgsParquet {
                glob: false,
                ..ScanArgsParquet::default()
            },
        ),
        FileFormat::Csv => LazyCsvReader::new(path)
            .with_glob(false)
            .with_has_header(true)
            .finish(),
    }
    .map_err(|error| EngineError::with_backend("planning a scan of the file", error))
}

pub(crate) fn schema(frame: &LazyFrame) -> Result<Schema, EngineError> {
    crate::startup::ensure();
    let schema = frame
        .clone()
        .collect_schema()
        .map_err(|error| crate::catalog::engine_error("working out the columns", error))?;
    Ok(from_polars_schema(&schema))
}

/// Collects the first rows unless a stop is signaled immediately before native collection.
/// `file` is the file of a reader whose rows `frame` gives, where there is one.
pub(crate) fn working_until(
    frame: &LazyFrame,
    file: Option<&Path>,
    rows: usize,
    stop: &dyn Fn() -> bool,
) -> Result<Option<DataFrame>, EngineError> {
    let working = working_plan(frame, rows);
    if stop() {
        return Ok(None);
    }
    collect_working(working, file).map(Some)
}

fn working_plan(frame: &LazyFrame, rows: usize) -> LazyFrame {
    crate::startup::ensure();
    frame
        .clone()
        .limit(IdxSize::try_from(rows).unwrap_or(IdxSize::MAX))
}

fn collect_working(working: LazyFrame, file: Option<&Path>) -> Result<DataFrame, EngineError> {
    working
        .collect()
        .map_err(|error| rows_error("collecting the working rows", file, error))
}

/// The error of `operation`, which collected rows of a frame. It names `file`, the file of a
/// reader whose rows the frame gives: the scan of a reader checks no limit, so its error is
/// Polars' or the file's.
pub(crate) fn rows_error(
    operation: &'static str,
    file: Option<&Path>,
    error: PolarsError,
) -> EngineError {
    match file {
        Some(file) => EngineError::with_backend(
            operation,
            OfFile::new(file, crate::catalog::without_checks(error)),
        ),
        None => crate::catalog::engine_error(operation, error),
    }
}

/// The value `text` is as a value of `dtype`, one of [`PARAMETER_DTYPES`].
pub(crate) fn parameter_value(dtype: &str, text: &str) -> Result<Scalar, String> {
    let trimmed = text.trim();
    match dtype {
        "Int64" => trimmed
            .parse::<i64>()
            .map(|value| Scalar::new(DataType::Int64, AnyValue::Int64(value)))
            .map_err(|_| format!("{text:?} is not an integer")),
        "Float64" => trimmed
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .map(|value| Scalar::new(DataType::Float64, AnyValue::Float64(value)))
            .ok_or_else(|| format!("{text:?} is not a float")),
        "Boolean" => match trimmed {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(format!("{text:?} is neither true nor false")),
        }
        .map(|value| Scalar::new(DataType::Boolean, AnyValue::Boolean(value))),
        "String" => Ok(Scalar::new(
            DataType::String,
            AnyValue::StringOwned(text.into()),
        )),
        "Date" => {
            let unread = |_| format!("{text:?} is not a date");
            let frame = df!("date" => [trimmed])
                .and_then(|frame| {
                    frame
                        .lazy()
                        .with_column(col("date").str().to_date(StrptimeOptions::default()))
                        .collect()
                })
                .map_err(unread)?;
            let value = frame
                .column("date")
                .and_then(|column| column.get(0))
                .map_err(unread)?
                .into_static();
            if matches!(value, AnyValue::Null) {
                return Err(format!("{text:?} is not a date"));
            }
            Ok(Scalar::new(DataType::Date, value))
        }
        _ => Err(format!(
            "{dtype:?} is not a dtype a parameter may have: {}",
            PARAMETER_DTYPES.join(", ")
        )),
    }
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::{Call, NamedArgument, Value};

    use super::{
        PARAMETER_DTYPES, arguments_of, collect_working, parameter_value, working_plan,
        working_until,
    };

    #[test]
    fn an_argument_of_a_reader_that_no_builder_takes_is_an_error_that_names_the_parameter() {
        let call = Call::from_parts(
            "polars.scan_parquet",
            vec![
                NamedArgument::new("source", Value::Path("/data.parquet".to_owned())),
                NamedArgument::new("n_rows", Value::Float(1.0)),
            ],
        );
        let error = arguments_of(&call)
            .err()
            .expect("no parameter of a reader takes a float");
        assert!(
            error.to_string().contains(
                "the engine cannot give the argument `n_rows` to the builder of \
                 `polars.scan_parquet`"
            ),
            "{error}"
        );
    }

    #[test]
    fn working_until_can_stop_before_resolving_the_native_schema_resolution() {
        use polars::prelude::{DataFrame, IntoLazy, col};

        let frame = DataFrame::empty().lazy().select([col("missing")]);
        assert!(working_until(&frame, None, 1, &|| true).unwrap().is_none());

        let ordinary = collect_working(working_plan(&frame, 1), None).unwrap_err();
        let uninterrupted = working_until(&frame, None, 1, &|| false).unwrap_err();
        assert_eq!(ordinary.to_string(), uninterrupted.to_string());
    }

    #[test]
    fn a_parameter_is_parsed_as_its_dtype() {
        let shown =
            |dtype, text| parameter_value(dtype, text).map(|value| value.value().to_string());
        assert_eq!(shown("Int64", " 12 ").as_deref(), Ok("12"));
        assert_eq!(shown("Float64", "1.5").as_deref(), Ok("1.5"));
        assert_eq!(shown("Boolean", "true").as_deref(), Ok("true"));
        assert_eq!(shown("String", " a b ").as_deref(), Ok("\" a b \""));
        assert_eq!(shown("Date", "2026-03-02").as_deref(), Ok("2026-03-02"));
    }

    #[test]
    fn a_parameter_that_is_not_its_dtype_is_refused_with_why() {
        for (dtype, text) in [
            ("Int64", "1.5"),
            ("Float64", "NaN"),
            ("Boolean", "yes"),
            ("Date", "the second"),
            ("Duration", "1d"),
        ] {
            assert!(parameter_value(dtype, text).is_err(), "{dtype} {text}");
        }
        assert!(PARAMETER_DTYPES.contains(&"Date"));
    }
}
