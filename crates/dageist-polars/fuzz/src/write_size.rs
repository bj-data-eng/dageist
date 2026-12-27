//! The size of the file that a writer writes, and the memory of its compression level, counted
//! before Polars is asked of a case that writes one.
//!
//! The bytes of a file of Parquet are at most those of its footer, of its columns, of its key and
//! value metadata and of its pages: 1,000 bytes, 500 for each column and 6 for each byte of the
//! names of the columns, twice the bytes of `metadata`, 600 for each row of each column, and twice
//! the bytes that the table holds. A level of `zstd` or of `brotli` reserves at most 32 MiB beside
//! the rows, measured at the greatest level of each on a few rows, and each other codec at most
//! 8 MiB.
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
//! The bounds are generous, since no case needs a tight one. The guard holds back a case whose
//! file is past [`MOST_BYTES`] or whose level is past [`MOST_LEVEL_BYTES`], and a case whose
//! bytes it cannot count. Of the cases whose level reserves more than [`MOST_BYTES`], a caller
//! runs one at a time, beside the other cases: see [`runs_one_at_a_time`].

use dageist_engine_contract::{Call, Value};
use polars::prelude::{DataFrame, DataType};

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
        "LazyFrame.sink_csv" => Some(match word {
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
    let columns = u64::try_from(table.width()).ok()?;
    let rows = u64::try_from(table.height()).ok()?;
    let held = u64::try_from(table.estimated_size(true)).ok()?;
    1_000_u64
        .checked_add(columns.checked_mul(500)?)?
        .checked_add(names_of(table)?.checked_mul(6)?)?
        .checked_add(metadata.checked_mul(2)?)?
        .checked_add(rows.checked_mul(columns)?.checked_mul(600)?)?
        .checked_add(held.checked_mul(2)?)
}

/// The bytes of the categories that the rows of the `Categorical` and `Enum` columns of `table`
/// write, which the table itself holds once: the longest category of each column for each row.
fn categories_of(table: &DataFrame) -> Option<u64> {
    table.columns().iter().try_fold(0_u64, |sum, column| {
        if !matches!(
            column.dtype(),
            DataType::Categorical(..) | DataType::Enum(..)
        ) {
            return Some(sum);
        }
        // The distinct values alone, so that the count builds no string of each row.
        let distinct = column.unique().ok()?.cast(&DataType::String).ok()?;
        let longest = distinct.str().ok()?.iter().flatten().map(str::len).max();
        let bytes = longest.unwrap_or(0).checked_mul(column.len())?;
        sum.checked_add(u64::try_from(bytes).ok()?)
    })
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
    use polars::prelude::{Categories, DataFrame, DataType, IntoColumn, NamedFrom, Series, df};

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
            csv(vec![("float_precision", Value::Float(1.0))]),
            csv(vec![("null_value", Value::Integer(1))]),
            csv(vec![("decimal_comma", Value::Integer(1))]),
            call("LazyFrame.sink_ipc", vec![]),
        ] {
            assert!(writes_too_much(&unread, &table), "{unread:?}");
        }
    }
}
