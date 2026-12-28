//! The size of the file that a writer writes, and the memory of its compression level, counted
//! before Polars is asked of a case that writes one.
//!
//! The bytes of a file of Parquet are at most those of its footer, of its columns, of its key and
//! value metadata, of its pages and of its dictionaries: 1,000 bytes, 500 for each column and 6
//! for each byte of the names of the columns, twice the bytes of `metadata`, 600 for each row of
//! each column, and twice the bytes that the table holds. Each row group holds the dictionaries of
//! the table, counted as those of an IPC file. There are as many row groups as `row_group_size`
//! makes, or as the rows where it is not set or 0. A level of `zstd` or of `brotli` reserves at
//! most 32 MiB beside the rows, measured at the greatest level of each on a few rows, and each
//! other codec at most 8 MiB.
//!
//! The bytes of a CSV file are at most those of its header and of its rows before compression.
//! The header holds a byte order mark, each name twice over, since a quote is doubled, and 3 bytes
//! and a `line_terminator` beside them. Each row holds a `line_terminator`, and for each column a
//! separator and 400 bytes, more than the widest numeric or temporal value of the default formats,
//! the `null_value` in quotes and 24 bytes for each byte of the formats. A float holds its
//! `float_precision` beside these. With `decimal_comma` and `float_scientific` and no
//! precision, Polars writes each float after those before it, and a float holds 32 bytes for each
//! row. A string holds at most twice its bytes, and a `Categorical` or an `Enum` value twice those
//! of the longest category that its column holds. A compressed file is at most a 64th larger. A
//! level of `zstd` reserves memory as its window grows: at most 16 MiB to 9, 96 MiB to 15,
//! 128 MiB to 19, 192 MiB at 20, 384 MiB at 21 and 800 MiB from 22 to `2^31 - 1`, which Polars
//! reads as 22. A greater `UInt32` is a fast level.
//!
//! The bytes of an IPC file are at most those of its schema and footer, of its record batches, of
//! its dictionaries and twice the bytes that the table holds: 1,000 bytes, 300 for each column,
//! field and inner dtype and 6 for each byte of their names. Each record batch holds 500 bytes and
//! 300 for each column, field and inner dtype beside its rows. A `record_batch_size` above 0 makes
//! a batch of that many rows. The dictionary of a `Categorical` or an `Enum`, at every depth,
//! counts twice: each category of an `Enum`, and those that a `Categorical` column or inner column
//! holds, each with 8 bytes beside its own. Its levels are the default of each codec: at most
//! 16 MiB of memory.
//!
//! The bytes of a file of JSON lines are at most those of its rows. Each row holds 3 bytes and,
//! for each column, 4 bytes and 6 for each byte of its name. Each value holds 64 bytes at every
//! depth, more than a numeric or temporal value, a null or the brackets of a nested value, with its
//! comma. A `String` or a `Binary` holds 6 bytes for each of its bytes beside them, and a
//! `Categorical` or an `Enum` value 6 for each byte of the longest category that its column, or
//! inner column, holds. Each value of a `Struct` holds the name of each field, with 6 bytes for
//! each of its bytes and 4 beside. A `List`, an `Array`, a `Map` and an extension dtype hold the
//! text of each element or of their storage. A dtype that the count does not read holds the write
//! back. A compressed file is at most a 64th larger, and its level reserves the memory of the same
//! level of a CSV file.
//!
//! The bounds are generous, since no case needs a tight one. The guard holds back a case whose
//! file is past [`MOST_BYTES`] or whose level is past [`MOST_LEVEL_BYTES`], and a case whose
//! bytes it cannot count. Of the cases whose level reserves more than [`MOST_BYTES`], a caller
//! runs one at a time, beside the other cases: see [`runs_one_at_a_time`].

use dageist_engine_contract::{Call, Value};
use polars::prelude::{DataFrame, DataType, Series};

/// The most bytes that the file of a case holds where Polars is asked of it.
pub const MOST_BYTES: u64 = 64 << 20;

/// The most bytes that the compression level of a case reserves where Polars is asked of it.
pub const MOST_LEVEL_BYTES: u64 = 1 << 30;

/// Why a case that the guard holds back is not asked.
pub const HELD_BACK: &str = "Polars is not asked of a write whose file holds more than 64 MiB, \
    whose compression level reserves more than 1 GiB, or which cannot be counted";

/// What a write holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteSize {
    /// The bytes of the file, before compression.
    pub file: u64,
    /// The bytes that the compression level reserves.
    pub level: u64,
}

/// Whether the write of `table` by `writer`, the call of a writer, holds more than the bounds, or
/// cannot be counted.
#[must_use]
pub fn writes_too_much(writer: &Call, table: &DataFrame) -> bool {
    size_of_a_write(writer, table)
        .is_none_or(|size| size.file > MOST_BYTES || size.level > MOST_LEVEL_BYTES)
}

/// Whether the level of `writer` reserves so much memory that a caller runs one such case at a
/// time.
#[must_use]
pub fn runs_one_at_a_time(writer: &Call) -> bool {
    level_of(writer).is_some_and(|level| level > MOST_BYTES)
}

/// What the write of `table` by `writer` holds, or `None` where an argument that says it is not
/// one that the guard reads, or the count is past a `u64`.
#[must_use]
pub fn size_of_a_write(writer: &Call, table: &DataFrame) -> Option<WriteSize> {
    let file = match writer.entry_id() {
        "LazyFrame.sink_parquet" => parquet_file(writer, table)?,
        "LazyFrame.sink_csv" => csv_file(writer, table)?,
        "LazyFrame.sink_ipc" => ipc_file(writer, table)?,
        "LazyFrame.sink_ndjson" => ndjson_file(table)?,
        _ => return None,
    };
    Some(WriteSize {
        file,
        level: level_of(writer)?,
    })
}

/// The bytes that the compression level of `writer` reserves.
fn level_of(writer: &Call) -> Option<u64> {
    const MIB: u64 = 1 << 20;
    let level = match writer.argument("compression_level") {
        None => None,
        Some(Value::Integer(level)) => Some(*level),
        Some(_) => return None,
    };
    let word = match writer.argument("compression") {
        None => None,
        Some(Value::Choice(word)) => Some(word.as_str()),
        Some(_) => return None,
    };
    match writer.entry_id() {
        "LazyFrame.sink_parquet" => Some(match word {
            None | Some("zstd" | "brotli") => 32 * MIB,
            Some(_) => 8 * MIB,
        }),
        "LazyFrame.sink_ipc" => Some(match word {
            None | Some("uncompressed") => 0,
            Some("lz4") => 8 * MIB,
            Some(_) => 16 * MIB,
        }),
        "LazyFrame.sink_csv" | "LazyFrame.sink_ndjson" => Some(match word {
            Some("zstd") => {
                // A level out of a `UInt32` is refused before Polars, and one past `2^31 - 1` is
                // read as a negative level.
                match level.and_then(|level| i32::try_from(level).ok()) {
                    None | Some(..=9) => 16 * MIB,
                    Some(10..=15) => 96 * MIB,
                    Some(16..=19) => 128 * MIB,
                    Some(20) => 192 * MIB,
                    Some(21) => 384 * MIB,
                    Some(_) => 800 * MIB,
                }
            }
            Some("gzip") => 16 * MIB,
            _ => 0,
        }),
        _ => None,
    }
}

/// The bytes of the names of the columns of `table`.
fn names_of(table: &DataFrame) -> Option<u64> {
    u64::try_from(
        table
            .columns()
            .iter()
            .map(|column| column.name().len())
            .sum::<usize>(),
    )
    .ok()
}

/// The bytes of the Parquet file of `table` by `writer`.
fn parquet_file(writer: &Call, table: &DataFrame) -> Option<u64> {
    let metadata = match writer.argument("metadata") {
        None => 0,
        Some(Value::Pairs(pairs)) => {
            pairs
                .iter()
                .try_fold(0_u64, |sum, (key, value)| match (key, value) {
                    (Value::String(key), Value::String(value)) => {
                        sum.checked_add(u64::try_from(key.len() + value.len()).ok()?)
                    }
                    _ => None,
                })?
        }
        Some(_) => return None,
    };
    // A negative size is refused before Polars, and 0 is no size.
    let size = match writer.argument("row_group_size") {
        None => 0,
        Some(Value::Integer(size)) => u64::try_from(*size).unwrap_or(0),
        Some(_) => return None,
    };
    let columns = u64::try_from(table.width()).ok()?;
    let rows = u64::try_from(table.height()).ok()?;
    let groups = match size {
        0 => rows.max(1),
        size => rows.div_ceil(size).max(1),
    };
    let held = u64::try_from(table.estimated_size(true)).ok()?;
    1_000_u64
        .checked_add(columns.checked_mul(500)?)?
        .checked_add(names_of(table)?.checked_mul(6)?)?
        .checked_add(metadata.checked_mul(2)?)?
        .checked_add(rows.checked_mul(columns)?.checked_mul(600)?)?
        .checked_add(groups.checked_mul(dictionaries(table)?.checked_mul(2)?)?)?
        .checked_add(held.checked_mul(2)?)
}

/// The bytes of the categories that the rows of the `Categorical` and `Enum` columns of `table`
/// write, which the table itself holds once: the longest category of each column for each row. A
/// CSV file holds no nested column, so the count reads the columns alone.
fn categories_of(table: &DataFrame) -> Option<u64> {
    table.columns().iter().try_fold(0_u64, |sum, column| {
        if !matches!(
            column.dtype(),
            DataType::Categorical(..) | DataType::Enum(..)
        ) {
            return Some(sum);
        }
        let values = column.as_materialized_series();
        let bytes = longest_category(values)?.checked_mul(u64::try_from(values.len()).ok()?)?;
        sum.checked_add(bytes)
    })
}

/// The categories of `values`, a `Categorical` or an `Enum` series, that its values hold, each
/// once, as strings.
fn held_categories(values: &Series) -> Option<Series> {
    // The distinct values alone, so that the count builds no string of each value.
    values.unique().ok()?.cast(&DataType::String).ok()
}

/// The bytes of the longest category that `values` hold.
fn longest_category(values: &Series) -> Option<u64> {
    let held = held_categories(values)?;
    let longest = held.str().ok()?.iter().flatten().map(str::len).max();
    u64::try_from(longest.unwrap_or(0)).ok()
}

/// The sum of `lengths`.
fn bytes_of(lengths: impl IntoIterator<Item = usize>) -> Option<u64> {
    lengths.into_iter().try_fold(0_u64, |sum, length| {
        sum.checked_add(u64::try_from(length).ok()?)
    })
}

/// The bytes of one dictionary of each `Categorical` and `Enum` of the columns of `table`, at
/// every depth.
fn dictionaries(table: &DataFrame) -> Option<u64> {
    table.columns().iter().try_fold(0_u64, |sum, column| {
        sum.checked_add(dictionaries_of(column.as_materialized_series())?)
    })
}

/// The bytes that a category of `length` bytes holds in a dictionary, with those beside it.
fn category(length: usize) -> usize {
    length.saturating_add(8)
}

/// The bytes of the categories that the dictionaries of `values` hold, at every depth: each
/// category of an `Enum`, and those that a `Categorical` series holds.
fn dictionaries_of(values: &Series) -> Option<u64> {
    match values.dtype() {
        DataType::Enum(categories, _) => bytes_of(
            categories
                .categories()
                .values_iter()
                .map(|held| category(held.len())),
        ),
        DataType::Categorical(..) => {
            let held = held_categories(values)?;
            bytes_of(
                held.str()
                    .ok()?
                    .iter()
                    .flatten()
                    .map(|held| category(held.len())),
            )
        }
        DataType::List(_) => dictionaries_of(&values.list().ok()?.get_inner()),
        DataType::Array(..) => dictionaries_of(&values.array().ok()?.get_inner()),
        DataType::Struct(_) => values
            .struct_()
            .ok()?
            .fields_as_series()
            .iter()
            .try_fold(0_u64, |sum, field| sum.checked_add(dictionaries_of(field)?)),
        DataType::Map(..) => dictionaries_of(values.map().ok()?.storage()),
        DataType::Extension(..) => dictionaries_of(values.to_storage()),
        _ => Some(0),
    }
}

/// The most bytes of JSON text that a value holds beside the text of the values inside it and the
/// names of its fields, with the comma after it.
const VALUE_TEXT: u64 = 64;

/// The bytes of the JSON text of `values`, at every depth, or `None` for a dtype that the count
/// does not read.
fn json_text(values: &Series) -> Option<u64> {
    let count = u64::try_from(values.len()).ok()?;
    let dtype = values.dtype();
    // JSON escapes a byte in at most 6 bytes.
    let inner = match dtype {
        DataType::Null
        | DataType::Boolean
        | DataType::Date
        | DataType::Time
        | DataType::Datetime(..)
        | DataType::Duration(_)
        | DataType::Decimal(..) => 0,
        _ if dtype.is_integer() || dtype.is_float() => 0,
        DataType::String => {
            bytes_of(values.str().ok()?.iter().flatten().map(str::len))?.checked_mul(6)?
        }
        DataType::Binary => {
            bytes_of(values.binary().ok()?.iter().flatten().map(<[u8]>::len))?.checked_mul(6)?
        }
        DataType::Categorical(..) | DataType::Enum(..) => longest_category(values)?
            .checked_mul(count)?
            .checked_mul(6)?,
        DataType::List(_) => json_text(&values.list().ok()?.get_inner())?,
        DataType::Array(..) => json_text(&values.array().ok()?.get_inner())?,
        DataType::Struct(_) => {
            values
                .struct_()
                .ok()?
                .fields_as_series()
                .iter()
                .try_fold(0_u64, |sum, field| {
                    let name = u64::try_from(field.name().len())
                        .ok()?
                        .checked_mul(6)?
                        .checked_add(4)?;
                    sum.checked_add(count.checked_mul(name)?)?
                        .checked_add(json_text(field)?)
                })?
        }
        DataType::Map(..) => json_text(values.map().ok()?.storage())?,
        // The storage holds each value once.
        DataType::Extension(..) => return json_text(values.to_storage()),
        _ => return None,
    };
    count.checked_mul(VALUE_TEXT)?.checked_add(inner)
}

/// The columns, fields and inner dtypes of a dtype, and the bytes of the names of its fields.
fn parts_of(dtype: &DataType) -> Option<(u64, u64)> {
    let inner = match dtype {
        DataType::List(inner) | DataType::Array(inner, _) => parts_of(inner)?,
        DataType::Map(key, value) => {
            let (keys, key_names) = parts_of(key)?;
            let (values, value_names) = parts_of(value)?;
            (
                keys.checked_add(values)?,
                key_names.checked_add(value_names)?,
            )
        }
        DataType::Struct(fields) => fields.iter().try_fold((0_u64, 0_u64), |sum, field| {
            let (parts, names) = parts_of(field.dtype())?;
            let name = u64::try_from(field.name().len()).ok()?;
            Some((
                sum.0.checked_add(parts)?,
                sum.1.checked_add(names)?.checked_add(name)?,
            ))
        })?,
        DataType::Extension(_, storage) => parts_of(storage)?,
        _ => (0, 0),
    };
    Some((inner.0.checked_add(1)?, inner.1))
}

/// The parts of the columns of `table`, as [`parts_of`] counts them.
fn parts_of_the_columns(table: &DataFrame) -> Option<(u64, u64)> {
    table
        .columns()
        .iter()
        .try_fold((0_u64, 0_u64), |sum, column| {
            let (parts, names) = parts_of(column.dtype())?;
            Some((sum.0.checked_add(parts)?, sum.1.checked_add(names)?))
        })
}

/// The bytes of the IPC file of `table` by `writer`.
fn ipc_file(writer: &Call, table: &DataFrame) -> Option<u64> {
    // A negative size is refused before Polars, and 0 is no size.
    let size = match writer.argument("record_batch_size") {
        None => 0,
        Some(Value::Integer(size)) => u64::try_from(*size).unwrap_or(0),
        Some(_) => return None,
    };
    let rows = u64::try_from(table.height()).ok()?;
    let batches = match size {
        0 => 1,
        size => rows.div_ceil(size).checked_add(1)?,
    };
    let (parts, field_names) = parts_of_the_columns(table)?;
    let names = names_of(table)?.checked_add(field_names)?;
    let held = u64::try_from(table.estimated_size(true))
        .ok()?
        .checked_add(dictionaries(table)?)?;
    let batch = 500_u64.checked_add(parts.checked_mul(300)?)?;
    1_000_u64
        .checked_add(parts.checked_mul(300)?)?
        .checked_add(names.checked_mul(6)?)?
        .checked_add(batches.checked_mul(batch)?)?
        .checked_add(held.checked_mul(2)?)
}

/// The bytes of the file of JSON lines of `table`, before compression.
fn ndjson_file(table: &DataFrame) -> Option<u64> {
    let rows = u64::try_from(table.height()).ok()?;
    let columns = u64::try_from(table.width()).ok()?;
    // Each row holds its braces and line end, and each column its name in quotes, a colon and a
    // comma.
    let row = names_of(table)?
        .checked_mul(6)?
        .checked_add(columns.checked_mul(4)?)?
        .checked_add(3)?;
    let raw = table
        .columns()
        .iter()
        .try_fold(rows.checked_mul(row)?, |sum, column| {
            sum.checked_add(json_text(column.as_materialized_series())?)
        })?;
    raw.checked_add(raw / 64)?.checked_add(1_024)
}

/// The bytes of the CSV file of `table` by `writer`, before compression.
fn csv_file(writer: &Call, table: &DataFrame) -> Option<u64> {
    let string = |parameter: &str, default: u64| match writer.argument(parameter) {
        None => Some(default),
        Some(Value::String(string)) => u64::try_from(string.len()).ok(),
        Some(_) => None,
    };
    let flag = |parameter: &str| match writer.argument(parameter) {
        None => Some(false),
        Some(Value::Boolean(flag)) => Some(*flag == Some(true)),
        Some(_) => None,
    };
    let terminator = string("line_terminator", 1)?;
    let null = string("null_value", 0)?;
    let formats = string("datetime_format", 0)?
        .checked_add(string("date_format", 0)?)?
        .checked_add(string("time_format", 0)?)?;
    // A negative precision is refused before Polars.
    let precision = match writer.argument("float_precision") {
        None => None,
        Some(Value::Integer(precision)) => Some(u64::try_from(*precision).unwrap_or(0)),
        Some(_) => return None,
    };
    let repeats = precision.is_none() && flag("decimal_comma")? && flag("float_scientific")?;

    let columns = u64::try_from(table.width()).ok()?;
    let floats = u64::try_from(
        table
            .columns()
            .iter()
            .filter(|column| {
                matches!(
                    column.dtype(),
                    DataType::Float16 | DataType::Float32 | DataType::Float64
                )
            })
            .count(),
    )
    .ok()?;
    let rows = u64::try_from(table.height()).ok()?;
    let held = u64::try_from(table.estimated_size(true))
        .ok()?
        .checked_add(categories_of(table)?)?;

    let value = 400_u64
        .checked_add(null.checked_add(2)?)?
        .checked_add(formats.checked_mul(24)?)?;
    let float =
        precision
            .unwrap_or(0)
            .checked_add(if repeats { rows.checked_mul(32)? } else { 0 })?;
    let row = terminator
        .checked_add(columns.checked_mul(value.checked_add(1)?)?)?
        .checked_add(floats.checked_mul(float)?)?;
    let raw = names_of(table)?
        .checked_mul(2)?
        .checked_add(columns.checked_mul(3)?)?
        .checked_add(terminator.checked_add(3)?)?
        .checked_add(rows.checked_mul(row)?)?
        .checked_add(held.checked_mul(2)?)?;
    raw.checked_add(raw / 64)?.checked_add(1_024)
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::{Call, NamedArgument, Value};
    use polars::datatypes::extension::get_extension_type_or_generic;
    use polars::prelude::{
        Categories, DataFrame, DataType, FrozenCategories, IntoColumn, IntoSeries, NamedFrom,
        Series, StructChunked, df,
    };

    use super::{
        MOST_BYTES, MOST_LEVEL_BYTES, WriteSize, runs_one_at_a_time, size_of_a_write,
        writes_too_much,
    };

    fn call(entry: &'static str, arguments: Vec<(&str, Value)>) -> Call {
        Call::from_parts(
            entry,
            arguments
                .into_iter()
                .map(|(name, value)| NamedArgument::new(name, value))
                .collect(),
        )
    }

    fn parquet(arguments: Vec<(&str, Value)>) -> Call {
        call("LazyFrame.sink_parquet", arguments)
    }

    fn csv(arguments: Vec<(&str, Value)>) -> Call {
        call("LazyFrame.sink_csv", arguments)
    }

    fn ipc(arguments: Vec<(&str, Value)>) -> Call {
        call("LazyFrame.sink_ipc", arguments)
    }

    fn ndjson(arguments: Vec<(&str, Value)>) -> Call {
        call("LazyFrame.sink_ndjson", arguments)
    }

    /// A column of `rows` rows, each the same string of `bytes` bytes.
    fn strings(bytes: usize, rows: usize) -> DataFrame {
        let long = "x".repeat(bytes);
        df!("s" => vec![long.as_str(); rows]).expect("a column of strings")
    }

    fn metadata(bytes: u64) -> (&'static str, Value) {
        let value = "x".repeat(usize::try_from(bytes).expect("a length"));
        (
            "metadata",
            Value::Pairs(vec![(Value::String(String::new()), Value::String(value))]),
        )
    }

    fn one_row() -> DataFrame {
        df!("n" => [1_i64]).expect("a column of one row")
    }

    #[test]
    fn a_write_is_held_back_past_the_bound_and_asked_at_it() {
        let table = one_row();
        let size = |writer: &Call| size_of_a_write(writer, &table).expect("a count");
        let empty = size(&parquet(vec![metadata(0)])).file;
        // Each byte of the metadata counts twice.
        let room = (MOST_BYTES - empty) / 2;
        let at = parquet(vec![metadata(room)]);
        assert_eq!(size(&at).file, empty + 2 * room);
        assert!(!writes_too_much(&at, &table));
        let past = parquet(vec![metadata(room + 1)]);
        assert!(writes_too_much(&past, &table));
    }

    #[test]
    fn a_precision_counts_for_each_float_of_each_row() {
        let table = df!("f" => [1.5_f64, 2.5], "n" => [1_i64, 2]).expect("two columns");
        let file = |arguments| {
            size_of_a_write(&csv(arguments), &table)
                .expect("a count")
                .file
        };
        let none = file(Vec::new());
        let precision = 1_000_000;
        // Two rows of one float column, and a 64th over the rows for a compressed file.
        let more = 2 * precision;
        let with = file(vec![("float_precision", Value::Integer(1_000_000))]);
        assert!(with >= none + more && with <= none + more + more / 64 + 1);
        // A precision that the rows cannot hold is held back, and one of a table with no float
        // or with no row is not.
        let huge = csv(vec![("float_precision", Value::Integer(i64::MAX))]);
        assert!(writes_too_much(&huge, &table));
        assert!(!writes_too_much(&huge, &table.clear()));
        assert!(!writes_too_much(&huge, &one_row()));
        // The greatest precision that Polars writes is asked on a few rows.
        let greatest = csv(vec![("float_precision", Value::Integer(65_535))]);
        assert!(!writes_too_much(&greatest, &table));
    }

    #[test]
    fn the_repeated_floats_of_a_decimal_comma_count_for_each_row() {
        let floats = vec![1.5_f64; 1_000];
        let table = df!("f" => floats).expect("a column of a thousand rows");
        let writer = csv(vec![
            ("decimal_comma", Value::Boolean(Some(true))),
            ("float_scientific", Value::Boolean(Some(true))),
        ]);
        let size = size_of_a_write(&writer, &table).expect("a count");
        // Each of the 1,000 floats holds 32 bytes for each of the 1,000 rows.
        assert!(size.file >= 32_000_000);
    }

    #[test]
    fn a_category_counts_for_each_row_that_writes_it() {
        let categorical = |bytes: usize, rows: usize| {
            let long = "x".repeat(bytes);
            let column = Series::new("c".into(), vec![long.as_str(); rows])
                .cast(&DataType::from_categories(Categories::global()))
                .expect("a column of one category")
                .into_column();
            DataFrame::new(rows, vec![column]).expect("a column")
        };
        let writer = csv(Vec::new());
        let size = size_of_a_write(&writer, &categorical(1_000, 100)).expect("a count");
        assert!(size.file >= 2 * 1_000 * 100);
        // The table holds its category once, and a file of its rows is past the bound.
        assert!(writes_too_much(&writer, &categorical(40_000, 1_000)));
    }

    #[test]
    fn a_large_level_of_zstd_counts_its_memory_and_runs_one_at_a_time() {
        let zstd = |level: i64| {
            csv(vec![
                ("compression", Value::Choice("zstd".to_owned())),
                ("compression_level", Value::Integer(level)),
            ])
        };
        for (level, bytes, alone) in [
            (3, 16 << 20, false),
            (9, 16 << 20, false),
            (10, 96 << 20, true),
            (15, 96 << 20, true),
            (16, 128 << 20, true),
            (19, 128 << 20, true),
            (20, 192 << 20, true),
            (21, 384 << 20, true),
            (22, 800 << 20, true),
            (23, 800 << 20, true),
            (i64::from(i32::MAX), 800 << 20, true),
            // Past `2^31 - 1` Polars reads a fast level.
            (1 << 31, 16 << 20, false),
            (-1, 16 << 20, false),
        ] {
            assert_eq!(
                size_of_a_write(&zstd(level), &one_row()),
                Some(WriteSize {
                    file: size_of_a_write(&zstd(0), &one_row()).expect("a count").file,
                    level: bytes,
                }),
                "{level}"
            );
            assert_eq!(runs_one_at_a_time(&zstd(level)), alone, "{level}");
            assert!(bytes <= MOST_LEVEL_BYTES);
            assert!(!writes_too_much(&zstd(level), &one_row()), "{level}");
        }
        let gzip = csv(vec![("compression", Value::Choice("gzip".to_owned()))]);
        let size = size_of_a_write(&gzip, &one_row()).expect("a count");
        assert_eq!(size.level, 16 << 20);
    }

    #[test]
    fn each_string_of_a_csv_writer_counts_for_each_row_that_can_write_it() {
        let table = df!("n" => vec![1_i64; 100]).expect("a column of a hundred rows");
        let long = "x".repeat(1 << 20);
        for parameter in [
            "line_terminator",
            "null_value",
            "datetime_format",
            "date_format",
            "time_format",
        ] {
            let writer = csv(vec![(parameter, Value::String(long.clone()))]);
            assert!(writes_too_much(&writer, &table), "{parameter}");
            assert!(!writes_too_much(&writer, &table.clear()), "{parameter}");
        }
    }

    #[test]
    fn each_record_batch_of_an_ipc_file_counts_and_its_values_count_twice() {
        let table = df!("n" => vec![1_i64; 1_000]).expect("a column of a thousand rows");
        let file = |arguments| {
            size_of_a_write(&ipc(arguments), &table)
                .expect("a count")
                .file
        };
        let one = file(Vec::new());
        assert_eq!(file(vec![("record_batch_size", Value::Integer(0))]), one);
        // A batch of each row holds 500 bytes and 300 for the column beside its row.
        let each = file(vec![("record_batch_size", Value::Integer(1))]);
        assert_eq!(each, one + 1_000 * 800);
        assert!(!writes_too_much(&ipc(Vec::new()), &table));
        // The values of a long column are past the bound, and none of no row are.
        let long = strings(1 << 10, 1 << 16);
        assert!(writes_too_much(&ipc(Vec::new()), &long));
        assert!(!writes_too_much(&ipc(Vec::new()), &long.clear()));
    }

    /// The table of the one column `values`, called `v`.
    fn column(values: Series) -> DataFrame {
        let rows = values.len();
        let column = values.with_name("v".into()).into_column();
        DataFrame::new(rows, vec![column]).expect("a column")
    }

    /// A `List` of one row that holds `values`.
    fn list(values: Series) -> Series {
        values.implode().expect("a list").into_series()
    }

    /// An `Array` of one row that holds `values`.
    fn array(values: Series) -> Series {
        let dtype = DataType::Array(Box::new(values.dtype().clone()), values.len());
        list(values).cast(&dtype).expect("an array")
    }

    /// A `Struct` of one field, `field`, that holds `values`.
    fn structs(field: &str, values: Series) -> Series {
        let values = values.with_name(field.into());
        StructChunked::from_series("".into(), values.len(), [values].iter())
            .expect("a struct")
            .into_series()
    }

    /// A `Map` of one row, of as many entries as `values`, each under a key of its own.
    fn map(values: Series) -> Series {
        let keys: Vec<String> = (0..values.len()).map(|at| at.to_string()).collect();
        let dtype = DataType::Map(Box::new(DataType::String), Box::new(values.dtype().clone()));
        let entries = StructChunked::from_series(
            "".into(),
            values.len(),
            [
                Series::new("key".into(), keys),
                values.with_name("value".into()),
            ]
            .iter(),
        )
        .expect("a key and a value")
        .into_series();
        list(entries).cast(&dtype).expect("a map")
    }

    /// `values` as an extension dtype of theirs.
    fn extension(values: Series) -> Series {
        let extension = get_extension_type_or_generic("dageist.example", values.dtype(), None);
        values.into_extension(extension)
    }

    fn nulls(count: usize) -> Series {
        Series::new_null("".into(), count)
    }

    fn structs_of_no_field(count: usize) -> Series {
        StructChunked::from_series("".into(), count, [].iter())
            .expect("a struct of no field")
            .into_series()
    }

    /// `count` values of the `category` of an `Enum` of `categories`.
    fn enumeration(categories: &[&str], category: &str, count: usize) -> Series {
        let categories =
            FrozenCategories::new(categories.iter().copied()).expect("distinct categories");
        Series::new("".into(), vec![category; count])
            .cast(&DataType::from_frozen_categories(categories))
            .expect("values of the enum")
    }

    /// `count` values of the `category` of a `Categorical`.
    fn categorical(category: &str, count: usize) -> Series {
        Series::new("".into(), vec![category; count])
            .cast(&DataType::from_categories(Categories::global()))
            .expect("values of a category")
    }

    /// The bytes that the guard counts of the file of JSON lines of `table`.
    fn lines(table: &DataFrame) -> u64 {
        size_of_a_write(&ndjson(Vec::new()), table)
            .expect("a count")
            .file
    }

    #[test]
    fn each_value_of_a_file_of_json_lines_counts_its_text() {
        let writer = ndjson(Vec::new());
        assert!(!writes_too_much(&writer, &strings(1 << 10, 100)));
        // A byte of a string is at most 6 bytes of text.
        let long = strings(12 << 20, 1);
        assert!(writes_too_much(&writer, &long));
        assert!(!writes_too_much(&writer, &long.clear()));
        let binary = column(
            long.columns()[0]
                .as_materialized_series()
                .cast(&DataType::Binary)
                .expect("the bytes of a string"),
        );
        assert!(writes_too_much(&writer, &binary));
        // A name is written on each row.
        let named = df!("x".repeat(1 << 12).as_str() => vec![1_i64; 4_096]).expect("a column");
        assert!(writes_too_much(&writer, &named));
    }

    #[test]
    fn a_list_of_nulls_is_asked_at_the_bound_and_held_back_past_it() {
        // One row holds 3 bytes and 10 of its name, the list 64 and each null 64, and a 64th and
        // 1,024 bytes come on top: 65 bytes for each null and 1,102 beside them.
        let at = usize::try_from((MOST_BYTES - 1_102) / 65).expect("a length");
        let table = column(list(nulls(at)));
        assert_eq!(
            lines(&table),
            65 * u64::try_from(at).expect("a count") + 1_102
        );
        assert!(!writes_too_much(&ndjson(Vec::new()), &table));
        let past = column(list(nulls(at + 1)));
        assert!(writes_too_much(&ndjson(Vec::new()), &past));
    }

    #[test]
    fn each_element_of_a_nested_column_counts_at_every_depth() {
        let writer = ndjson(Vec::new());
        // Each holds few bytes in the table, or none.
        type Nest = fn(usize) -> Series;
        let nests: [(&str, Nest); 7] = [
            ("a list of nulls", |count| list(nulls(count))),
            ("a list of structs of no field", |count| {
                list(structs_of_no_field(count))
            }),
            ("an array of nulls", |count| array(nulls(count))),
            ("a list of a list", |count| list(list(nulls(count)))),
            ("a struct of a list", |count| {
                structs("x", list(nulls(count)))
            }),
            ("an extension dtype of a list", |count| {
                extension(list(nulls(count)))
            }),
            ("a map", |count| map(nulls(count))),
        ];
        for (label, nest) in nests {
            assert!(!writes_too_much(&writer, &column(nest(1_000))), "{label}");
            assert!(writes_too_much(&writer, &column(nest(1 << 20))), "{label}");
        }
        // Each value of a `Struct` writes the name of its field.
        let name = "x".repeat(1_000);
        let named = |count| column(list(structs(&name, nulls(count))));
        assert!(!writes_too_much(&writer, &named(100)));
        assert!(writes_too_much(&writer, &named(20_000)));
    }

    #[test]
    fn each_category_of_a_nested_column_counts_for_each_value() {
        let writer = ndjson(Vec::new());
        let long = "x".repeat(1_000);
        let value = |count| enumeration(&[&long], &long, count);
        type Nest = fn(Series) -> Series;
        let nests: [(&str, Nest); 6] = [
            ("a column", |values| values),
            ("a list", list),
            ("an array", array),
            ("a struct", |values| structs("x", values)),
            ("an extension dtype", |values| extension(list(values))),
            ("a map", map),
        ];
        for (label, nest) in nests {
            assert!(
                !writes_too_much(&writer, &column(nest(value(1_000)))),
                "{label}"
            );
            let past = column(nest(value(12_000)));
            assert!(past.estimated_size(true) < 1 << 20, "{label}");
            assert!(writes_too_much(&writer, &past), "{label}");
        }
        assert!(writes_too_much(
            &writer,
            &column(list(categorical(&long, 12_000)))
        ));
    }

    #[test]
    fn each_dictionary_of_an_ipc_file_counts_its_categories_twice() {
        let file = |values: Series| {
            size_of_a_write(&ipc(Vec::new()), &column(values))
                .expect("a count")
                .file
        };
        let long = "y".repeat(1_000);
        // Each category of an `Enum`, held by a value or not.
        assert_eq!(
            file(enumeration(&["a", &long], "a", 1)),
            file(enumeration(&["a", "b"], "a", 1)) + 2 * 999
        );
        // The categories that a `Categorical` column holds, and no other.
        assert_eq!(
            file(categorical(&long, 1)),
            file(categorical("a", 1)) + 2 * 999
        );
        // Each category holds 8 bytes beside its own.
        assert_eq!(
            file(enumeration(&["a", "b", "c"], "a", 1)),
            file(enumeration(&["a"], "a", 1)) + 2 * 2 * (1 + 8)
        );
        // A dictionary counts at every depth.
        let huge = "z".repeat(33 << 20);
        let value = enumeration(&["a", &huge], "a", 1);
        type Nest = fn(Series) -> Series;
        let nests: [(&str, Nest); 7] = [
            ("a column", |values| values),
            ("a list", list),
            ("an array", array),
            ("a struct", |values| structs("x", values)),
            ("an extension dtype", |values| extension(list(values))),
            ("a map", map),
            ("a list of a struct", |values| list(structs("x", values))),
        ];
        for (label, nest) in nests {
            for writer in [ipc(Vec::new()), parquet(Vec::new())] {
                assert!(
                    writes_too_much(&writer, &column(nest(value.clone()))),
                    "{label}"
                );
            }
        }
        let small = column(list(enumeration(&["a", &long], "a", 1)));
        assert!(!writes_too_much(&ipc(Vec::new()), &small));
        assert!(!writes_too_much(&parquet(Vec::new()), &small));
    }

    #[test]
    fn each_row_group_of_a_parquet_file_holds_the_dictionaries() {
        let long = "w".repeat(1_000);
        let file = |arguments| {
            let values = enumeration(&[&long, "b"], "b", 4);
            size_of_a_write(&parquet(arguments), &column(values))
                .expect("a count")
                .file
        };
        let rows = |size| vec![("row_group_size", Value::Integer(size))];
        // One row group holds the dictionary of the two categories once, counted twice.
        let one = file(rows(4));
        // Four row groups hold it four times, and so does a file whose size is not set.
        for arguments in [rows(1), rows(0), Vec::new()] {
            assert_eq!(file(arguments), one + 3 * 2 * ((1_000 + 8) + (1 + 8)));
        }
        assert_eq!(file(rows(2)), one + 2 * ((1_000 + 8) + (1 + 8)));
        // Forty row groups of a dictionary of 1 MiB are past the bound, and one is asked.
        let huge = "v".repeat(1 << 20);
        let table = column(enumeration(&["a", &huge], "a", 40));
        assert!(writes_too_much(&parquet(Vec::new()), &table));
        assert!(!writes_too_much(&parquet(rows(40)), &table));
    }

    #[test]
    fn a_large_level_of_zstd_counts_its_memory_for_json_lines_as_for_csv() {
        let level = |level: i64| {
            ndjson(vec![
                ("compression", Value::Choice("zstd".to_owned())),
                ("compression_level", Value::Integer(level)),
            ])
        };
        let size = |level_of: i64| {
            size_of_a_write(&level(level_of), &one_row())
                .expect("a count")
                .level
        };
        assert_eq!(size(9), 16 << 20);
        assert_eq!(size(22), 800 << 20);
        assert_eq!(size(1 << 31), 16 << 20);
        assert!(runs_one_at_a_time(&level(10)));
        assert!(!runs_one_at_a_time(&level(9)));
        let zstd = ipc(vec![("compression", Value::Choice("zstd".to_owned()))]);
        assert_eq!(
            size_of_a_write(&zstd, &one_row()).expect("a count").level,
            16 << 20
        );
    }

    #[test]
    fn a_write_that_cannot_be_counted_is_held_back() {
        let table = one_row();
        for unread in [
            parquet(vec![("compression", Value::String("zstd".to_owned()))]),
            parquet(vec![("compression_level", Value::Float(1.0))]),
            parquet(vec![(
                "metadata",
                Value::Pairs(vec![(Value::Integer(1), Value::String(String::new()))]),
            )]),
            parquet(vec![("metadata", Value::Integer(1))]),
            parquet(vec![("row_group_size", Value::Float(1.0))]),
            csv(vec![("float_precision", Value::Float(1.0))]),
            csv(vec![("null_value", Value::Integer(1))]),
            csv(vec![("decimal_comma", Value::Integer(1))]),
            call("LazyFrame.sink_delta", vec![]),
            ipc(vec![("record_batch_size", Value::Float(1.0))]),
            ipc(vec![("compression", Value::String("zstd".to_owned()))]),
            ndjson(vec![("compression_level", Value::Float(1.0))]),
        ] {
            assert!(writes_too_much(&unread, &table), "{unread:?}");
        }
        // A dtype that the count of the lines does not read, as a field too.
        let offsets = Series::new("".into(), [b"a".as_slice()])
            .cast(&DataType::BinaryOffset)
            .expect("the bytes of a row encoding");
        for unread in [offsets.clone(), structs("x", offsets)] {
            assert!(writes_too_much(&ndjson(Vec::new()), &column(unread)));
        }
    }
}
