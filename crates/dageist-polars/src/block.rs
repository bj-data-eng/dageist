//! What every kind of table shares when it serves a block: column
//! descriptions, row ranges and the Arrow IPC encoding.
//!
//! A block carries every cell as a string, written as the step editor's previews
//! write it, so that a host passes the block on and the view draws it without
//! formatting a value.

use polars::prelude::*;

use crate::strings::str_value;
use dageist_engine_contract::{Block, ColumnInfo, EngineError};

pub(crate) fn column_infos(schema: &Schema) -> Vec<ColumnInfo> {
    schema
        .iter()
        .map(|(name, data_type)| ColumnInfo {
            name: name.to_string(),
            data_type: data_type.to_string(),
            numeric: data_type.is_numeric(),
        })
        .collect()
}

/// Checks that every requested column exists and is asked for once.
pub(crate) fn check_columns(
    requested: &[String],
    available: &[ColumnInfo],
) -> Result<(), EngineError> {
    for (position, name) in requested.iter().enumerate() {
        if !available.iter().any(|column| &column.name == name) {
            return Err(EngineError::request(
                "selecting block columns",
                format!("there is no column named {name}"),
            ));
        }
        if requested[..position].contains(name) {
            return Err(EngineError::request(
                "selecting block columns",
                format!("the column {name} is asked for more than once"),
            ));
        }
    }
    Ok(())
}

/// Converts a requested row range into the offset and length Polars slices
/// by. A length beyond the last row means "to the end".
pub(crate) fn slice_bounds(offset: usize, length: usize) -> Result<(i64, usize), EngineError> {
    let offset = i64::try_from(offset)
        .map_err(|_| EngineError::request("slicing the block", "the offset is too large"))?;
    Ok((offset, length))
}

/// A column of `frame` written as strings: a `String` column as it is, an
/// integer or `Boolean` column by Polars' cast, which writes the same string as
/// for a preview, and any other cell by Polars' own string for the value. A
/// null stays null.
///
/// The cast is used only for the dtypes whose cast and display string are the
/// same by construction, decimal digits and the words `true` and `false`. A float
/// is written differently by the two for a value with an exponent, and a
/// `Datetime`, a `Time` and a `Duration` by their fractional seconds and time
/// zone, so those are written cell by cell, and so is anything the cast cannot
/// write.
fn string_column(column: &Column) -> PolarsResult<Column> {
    let dtype = column.dtype();
    if dtype == &DataType::String {
        return Ok(column.clone());
    }
    if dtype.is_integer() || dtype == &DataType::Boolean {
        return column.cast(&DataType::String);
    }
    let cells: Vec<Option<String>> = column
        .as_materialized_series()
        .iter()
        .map(|value| str_value(&value))
        .collect();
    Ok(Column::new(column.name().clone(), cells))
}

/// Encodes `frame` as a block: an Arrow IPC stream of `String` columns.
pub(crate) fn write_block(frame: &DataFrame) -> Result<Block, EngineError> {
    let writing = |source| EngineError::with_backend("writing the block", source);
    let mut string_frame = DataFrame::new(
        frame.height(),
        frame
            .columns()
            .iter()
            .map(string_column)
            .collect::<PolarsResult<_>>()
            .map_err(writing)?,
    )
    .map_err(writing)?;
    let mut bytes = Vec::new();
    IpcStreamWriter::new(&mut bytes)
        .finish(&mut string_frame)
        .map_err(writing)?;
    Ok(Block::from_ipc(
        string_frame.height(),
        string_frame.width(),
        bytes,
    ))
}
