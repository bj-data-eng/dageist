//! The size of the file that a writer writes, and the memory of its compression level, counted
//! before Polars is asked of a case that writes one.
//!
//! The bytes of a file of Parquet are at most those of its footer, of its columns, of its key and
//! value metadata and of its pages: 1,000 bytes, 500 for each column and 6 for each byte of the
//! names of the columns, twice the bytes of `metadata`, 600 for each row of each column, and twice
//! the bytes that the table holds. The bound is generous, since no case needs a tight one. A level
//! of `zstd` or of `brotli` reserves at most 32 MiB beside the rows, measured at the greatest level
//! of each on a few rows, and each other codec at most 8 MiB. No level of `sink_parquet` reserves
//! hundreds of megabytes, so no case runs alone.
//!
//! The guard holds back a case past [`MOST_BYTES`], and a case whose bytes it cannot count.

use dageist_engine_contract::{Call, Value};
use polars::prelude::DataFrame;

/// The most bytes that the file and the compression level of a case hold where Polars is asked of
/// it.
pub const MOST_BYTES: u64 = 64 << 20;

/// Why a case that the guard holds back is not asked.
pub const HELD_BACK: &str = "Polars is not asked of a write whose file and compression level hold \
    more than 64 MiB, or cannot be counted";

/// Whether the write of `table` by `writer`, the call of `sink_parquet`, holds more than
/// [`MOST_BYTES`], or cannot be counted.
#[must_use]
pub fn writes_too_much(writer: &Call, table: &DataFrame) -> bool {
    bytes_of_a_write(writer, table).is_none_or(|bytes| bytes > MOST_BYTES)
}

/// The bytes of the file of the write of `table` by `writer` and those of its compression level,
/// or `None` where an argument that says them is not one that the guard reads.
#[must_use]
pub fn bytes_of_a_write(writer: &Call, table: &DataFrame) -> Option<u64> {
    if writer.entry_id() != "LazyFrame.sink_parquet" {
        return None;
    }
    let level = match writer.argument("compression") {
        None => 32 << 20,
        Some(Value::Choice(word)) if word == "zstd" || word == "brotli" => 32 << 20,
        Some(Value::Choice(_)) => 8 << 20,
        Some(_) => return None,
    };
    match writer.argument("compression_level") {
        None | Some(Value::Integer(_)) => {}
        Some(_) => return None,
    }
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
    let names = u64::try_from(
        table
            .columns()
            .iter()
            .map(|column| column.name().len())
            .sum::<usize>(),
    )
    .ok()?;
    let rows = u64::try_from(table.height()).ok()?;
    let held = u64::try_from(table.estimated_size(true)).ok()?;
    let file = 1_000_u64
        .checked_add(columns.checked_mul(500)?)?
        .checked_add(names.checked_mul(6)?)?
        .checked_add(metadata.checked_mul(2)?)?
        .checked_add(rows.checked_mul(columns)?.checked_mul(600)?)?
        .checked_add(held.checked_mul(2)?)?;
    file.checked_add(level)
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::{Call, NamedArgument, Value};
    use polars::prelude::{DataFrame, df};

    use super::{MOST_BYTES, bytes_of_a_write, writes_too_much};

    fn call(arguments: Vec<(&str, Value)>) -> Call {
        Call::from_parts(
            "LazyFrame.sink_parquet",
            arguments
                .into_iter()
                .map(|(name, value)| NamedArgument::new(name, value))
                .collect(),
        )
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
        let zstd = bytes_of_a_write(&call(vec![metadata(0)]), &table).expect("a count");
        // Each byte of the metadata counts twice.
        let room = (MOST_BYTES - zstd) / 2;
        let at = call(vec![metadata(room)]);
        assert_eq!(bytes_of_a_write(&at, &table), Some(zstd + 2 * room));
        assert!(!writes_too_much(&at, &table));
        let past = call(vec![metadata(room + 1)]);
        assert!(writes_too_much(&past, &table));
        // The greatest level of `zstd`, which reserves the most, is asked on a few rows.
        let greatest = call(vec![("compression_level", Value::Integer(22))]);
        assert!(!writes_too_much(&greatest, &table));
    }

    #[test]
    fn a_write_that_cannot_be_counted_is_held_back() {
        let table = one_row();
        for unread in [
            call(vec![("compression", Value::String("zstd".to_owned()))]),
            call(vec![("compression_level", Value::Float(1.0))]),
            call(vec![(
                "metadata",
                Value::Pairs(vec![(Value::Integer(1), Value::String(String::new()))]),
            )]),
            call(vec![("metadata", Value::Integer(1))]),
            Call::from_parts("LazyFrame.sink_csv", vec![]),
        ] {
            assert!(writes_too_much(&unread, &table), "{unread:?}");
        }
    }
}
