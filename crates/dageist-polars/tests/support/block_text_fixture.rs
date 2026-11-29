//! The shared Parquet table and native block readers for block text tests.

use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

use dageist_engine_contract::Block;
use dageist_polars::{ParquetTable, Table};
use polars::prelude::*;

/// The directory a test's Parquet file is written in, removed afterwards.
pub(super) struct Folder {
    pub(super) path: PathBuf,
}

impl Folder {
    pub(super) fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("dageist-block-text-{}-{name}", std::process::id()));
        fs::create_dir_all(&path).expect("the folder is created");
        Self { path }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn utc() -> TimeZone {
    TimeZone::opt_try_new(Some("UTC"))
        .expect("a time zone")
        .expect("a zone")
}

/// Microseconds since the Unix epoch at 09:15:00 on 2026-03-02, which is day
/// 20,514 of the epoch: 56 years of 365 days and the 14 leap days of 1972 to
/// 2024 make 20,454 days to 2026-01-01, and January and February add 59 and
/// 1 more day to reach the second of March.
const MARCH_SECOND_MICROS: i64 = (20_454 + 59 + 1) * 86_400 * 1_000_000;
const NINE_FIFTEEN_MICROS: i64 = (9 * 3_600 + 15 * 60) * 1_000_000;

/// A column of each class of dtype, four rows each, the last one null where the
/// dtype can hold a null.
fn columns() -> Vec<Series> {
    let strings: [Option<&str>; 4] = [Some(""), Some("héllo ✓"), Some("a \"quoted\" b"), None];
    let binaries: [Option<&[u8]>; 4] = [Some(b"ab"), Some(b""), Some(&[0, 255, 16]), None];
    let lists = [
        Some(Series::new("".into(), [1i64, 2])),
        Some(Series::new("".into(), Vec::<i64>::new())),
        Some(Series::new("".into(), [3i64])),
        None,
    ];
    let structs = df![
        "a" => [1i64, 2, 3, 4],
        "b" => ["x", "y", "z", "w"],
    ]
    .expect("a frame")
    .into_struct("structure".into())
    .into_series();
    let letters = Series::new("letters".into(), [Some("a"), Some("b"), Some("a"), None]);
    let pairs = [
        Some(Series::new("".into(), [1i32, 2])),
        Some(Series::new("".into(), [3i32, 4])),
        None,
        Some(Series::new("".into(), [5i32, 6])),
    ];
    let days = Series::new("date".into(), [Some(20_514i32), Some(0), Some(-1), None]);
    vec![
        Series::new("key".into(), [0i32, 1, 2, 3]),
        Series::new("int8".into(), [Some(-8i8), Some(0), Some(127), None]),
        Series::new("int16".into(), [Some(-300i16), Some(0), Some(300), None]),
        Series::new(
            "int32".into(),
            [Some(-70_000i32), Some(0), Some(70_000), None],
        ),
        Series::new(
            "int64".into(),
            [Some(i64::MIN), Some(0), Some(i64::MAX), None],
        ),
        Series::new("uint8".into(), [Some(0u8), Some(7), Some(255), None]),
        Series::new("uint16".into(), [Some(0u16), Some(7), Some(65_535), None]),
        Series::new(
            "uint32".into(),
            [Some(0u32), Some(7), Some(4_294_967_295), None],
        ),
        Series::new("uint64".into(), [Some(0u64), Some(7), Some(u64::MAX), None]),
        Series::new(
            "float32".into(),
            [Some(0.1f32), Some(f32::NAN), Some(f32::INFINITY), None],
        ),
        Series::new(
            "float64".into(),
            [Some(100.0f64), Some(1.25e-7), Some(f64::NEG_INFINITY), None],
        ),
        Series::new(
            "boolean".into(),
            [Some(true), Some(false), Some(true), None],
        ),
        Series::new("string".into(), strings),
        Series::new("binary".into(), binaries),
        days.cast(&DataType::Date).expect("dates"),
        Series::new(
            "datetime".into(),
            [
                Some(MARCH_SECOND_MICROS + NINE_FIFTEEN_MICROS),
                Some(MARCH_SECOND_MICROS + 1_500_000),
                Some(0),
                None,
            ],
        )
        .cast(&DataType::Datetime(TimeUnit::Microseconds, None))
        .expect("datetimes"),
        Series::new(
            "zoned".into(),
            [
                Some(MARCH_SECOND_MICROS / 1_000 + 3_600_000),
                Some(0),
                Some(1),
                None,
            ],
        )
        .cast(&DataType::Datetime(TimeUnit::Milliseconds, Some(utc())))
        .expect("datetimes with a zone"),
        Series::new(
            "time".into(),
            [Some(NINE_FIFTEEN_MICROS * 1_000), Some(0), Some(1), None],
        )
        .cast(&DataType::Time)
        .expect("times"),
        Series::new(
            "duration".into(),
            [
                Some((31 * 3_600 + 25 * 60) * 1_000_000i64),
                Some(0),
                Some(-1_500),
                None,
            ],
        )
        .cast(&DataType::Duration(TimeUnit::Microseconds))
        .expect("durations"),
        Series::new(
            "decimal".into(),
            [Some(1.5f64), Some(-0.25), Some(100.0), None],
        )
        .cast(&DataType::Decimal(10, 2))
        .expect("decimals"),
        Series::new("list".into(), lists),
        Series::new("array".into(), pairs)
            .cast(&DataType::Array(Box::new(DataType::Int32), 2))
            .expect("arrays"),
        structs,
        letters
            .cast(&DataType::from_categories(Categories::global()))
            .expect("categories")
            .with_name("categorical".into()),
        letters
            .cast(&DataType::from_frozen_categories(
                FrozenCategories::new(["a", "b"]).expect("categories"),
            ))
            .expect("an enum")
            .with_name("enumeration".into()),
        Series::new("int128".into(), [1i128, -2, 3, 4])
            .cast(&DataType::Int128)
            .expect("128-bit integers"),
        Series::new("uint128".into(), [Some(1u64), Some(2), Some(3), None])
            .cast(&DataType::UInt128)
            .expect("128-bit integers"),
        Series::new("float16".into(), [Some(1.5f32), Some(2.0), Some(3.0), None])
            .cast(&DataType::Float16)
            .expect("half-precision floats"),
        Series::new_null("nothing".into(), 4),
    ]
}

/// The table of [`columns`] written to Parquet in `folder`.
pub(super) fn write_table(folder: &Folder) -> DataFrame {
    let mut frame = DataFrame::new_infer_height(columns().into_iter().map(Column::from).collect())
        .expect("a frame");
    let file = fs::File::create(folder.path.join("table.parquet")).expect("a file");
    ParquetWriter::new(file)
        .finish(&mut frame)
        .expect("the table is written");
    frame
}

pub(super) fn read_ipc(block: Block) -> DataFrame {
    IpcStreamReader::new(Cursor::new(block.into_ipc()))
        .finish()
        .expect("the bytes are an Arrow IPC stream")
}

/// A column of a block read back as text, a null as `None`.
pub(super) fn cells_of(block: &DataFrame, name: &str) -> Vec<Option<String>> {
    let column = block.column(name).expect("the column is in the block");
    assert_eq!(
        column.dtype(),
        &DataType::String,
        "{name} is written as text"
    );
    (0..block.height())
        .map(|row| match column.get(row).expect("a cell") {
            AnyValue::Null => None,
            AnyValue::String(text) => Some(text.to_owned()),
            AnyValue::StringOwned(text) => Some(text.to_string()),
            other => panic!("{name}: a cell is {other:?}, not text"),
        })
        .collect()
}

pub(super) fn blocks(folder: &Folder) -> [(&'static str, DataFrame); 2] {
    let window = Table::load_keys(&folder.path, "key", 4).expect("the window loads");
    let stored = ParquetTable::open(&folder.path).expect("the table opens");
    [
        (
            "a working window",
            read_ipc(window.block(0, 4, &[]).expect("the window's block")),
        ),
        (
            "a stored result",
            read_ipc(stored.block(0, 4, &[]).expect("the stored block")),
        ),
    ]
}
