//! Native planning, schema resolution, working-row collection, and graph parameter parsing.

use std::path::Path;

use dageist_engine_contract::{EngineError, FileFormat, PARAMETER_DTYPES, Schema};
use polars::prelude::{
    AnyValue, DataFrame, DataType, IdxSize, IntoLazy, LazyCsvReader, LazyFileListReader, LazyFrame,
    PlRefPath, Scalar, ScanArgsParquet, StrptimeOptions, col, df,
};

use crate::polars_types::from_polars_schema;

/// The empty table, of zero columns and zero rows, as `pl.LazyFrame()` gives.
pub(crate) fn empty() -> LazyFrame {
    crate::startup::ensure();
    LazyFrame::default()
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
        .map_err(|error| EngineError::with_backend("working out the columns", error))?;
    Ok(from_polars_schema(&schema))
}

/// Collects the first rows unless a stop is signaled immediately before native collection.
pub(crate) fn working_until(
    frame: &LazyFrame,
    rows: usize,
    stop: &dyn Fn() -> bool,
) -> Result<Option<DataFrame>, EngineError> {
    let working = working_plan(frame, rows);
    if stop() {
        return Ok(None);
    }
    collect_working(working).map(Some)
}

fn working_plan(frame: &LazyFrame, rows: usize) -> LazyFrame {
    crate::startup::ensure();
    frame
        .clone()
        .limit(IdxSize::try_from(rows).unwrap_or(IdxSize::MAX))
}

fn collect_working(working: LazyFrame) -> Result<DataFrame, EngineError> {
    working
        .collect()
        .map_err(|error| crate::catalog::engine_error("collecting the working rows", error))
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
    use super::{PARAMETER_DTYPES, collect_working, parameter_value, working_plan, working_until};

    #[test]
    fn working_until_can_stop_before_resolving_the_native_schema_resolution() {
        use polars::prelude::{DataFrame, IntoLazy, col};

        let frame = DataFrame::empty().lazy().select([col("missing")]);
        assert!(working_until(&frame, 1, &|| true).unwrap().is_none());

        let ordinary = collect_working(working_plan(&frame, 1)).unwrap_err();
        let uninterrupted = working_until(&frame, 1, &|| false).unwrap_err();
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
