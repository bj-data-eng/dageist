//! Native Arrow blocks use Polars' string representation of each cell and preserve table metadata,
//! and the same string is what an editor preview of the same Parquet data returns.

use dageist_editor::document::Document;
use dageist_engine_contract::{EngineContext, Inputs, RequestContext, StepId, TimeZonePolicy};
use dageist_polars::InProcessEngine;
use dageist_polars::{ParquetTable, Table};
use polars::prelude::*;

use crate::block_fixture::{Folder, blocks, cells_of, read_ipc, write_table};

/// The preview of every row of `frame` as the step document writes it, found
/// through a step that selects every column.
fn preview_of(frame: &DataFrame) -> Vec<(String, Vec<Option<String>>)> {
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    let engine = InProcessEngine::new();
    let context = EngineContext::new(&engine, &request);
    let fields: Vec<String> = frame
        .get_column_names()
        .iter()
        .map(|name| {
            format!(
                r#"{{"expression":{{"root":{{"entry":"polars.col","arguments":{{"name":{{"columns":["{name}"]}}}}}},"methods":[]}}}}"#
            )
        })
        .collect();
    let text = format!(
        r#"{{"version":1,"steps":[{{"id":"all","call":{{"entry":"LazyFrame.select","arguments":{{"exprs":{{"list":[{}]}}}}}}}}]}}"#,
        fields.join(",")
    );
    let preview = Document::read(&text, TimeZonePolicy::Validate)
        .expect("a document")
        .preview(
            &Inputs::new(),
            &engine.working_rows_from_native(frame.clone()),
            &StepId::new("all").expect("an id"),
            frame.height(),
            context,
        )
        .expect("the preview");
    preview
        .columns()
        .iter()
        .enumerate()
        .map(|(at, column)| {
            (
                column.name().to_owned(),
                preview.rows().iter().map(|row| row[at].clone()).collect(),
            )
        })
        .collect()
}

#[test]
fn a_cell_of_every_dtype_class_is_written_in_a_block_as_the_preview_writes_it() {
    let folder = Folder::new("preview");
    write_table(&folder);
    // What the preview works on is what Parquet gives back, so a dtype that
    // Parquet turns into another one is previewed as the other.
    let stored = LazyFrame::scan_parquet(
        PlRefPath::try_from_path(&folder.path.join("table.parquet")).expect("a path"),
        ScanArgsParquet::default(),
    )
    .and_then(LazyFrame::collect)
    .expect("the file is read");
    let preview = preview_of(&stored);

    for (served, block) in blocks(&folder) {
        assert_eq!(block.width(), preview.len(), "{served}");
        for (name, expected) in &preview {
            assert_eq!(&cells_of(&block, name), expected, "{name} in {served}");
        }
    }
}

#[test]
fn common_dtypes_are_written_as_polars_writes_them() {
    let folder = Folder::new("by-hand");
    write_table(&folder);
    // Each expectation is what Polars writes for the value: integers in
    // decimal, a float with the digits it needs, a Boolean as a word, a date
    // as `2026-03-02`, a timestamp as `2026-03-02 09:15:00` with its fraction
    // only where it has one and its zone after it, a time as `09:15:00`, a
    // duration in days, hours and minutes or the smaller unit it needs, a
    // decimal with its scale, a list in brackets and a struct in braces.
    let expected: Vec<(&str, [Option<&str>; 4])> = vec![
        ("int8", [Some("-8"), Some("0"), Some("127"), None]),
        (
            "int64",
            [
                Some("-9223372036854775808"),
                Some("0"),
                Some("9223372036854775807"),
                None,
            ],
        ),
        (
            "uint64",
            [Some("0"), Some("7"), Some("18446744073709551615"), None],
        ),
        ("int128", [Some("1"), Some("-2"), Some("3"), Some("4")]),
        ("uint128", [Some("1"), Some("2"), Some("3"), None]),
        ("float16", [Some("1.5"), Some("2.0"), Some("3.0"), None]),
        ("float32", [Some("0.1"), Some("NaN"), Some("inf"), None]),
        (
            "float64",
            [Some("100.0"), Some("1.2500e-7"), Some("-inf"), None],
        ),
        ("boolean", [Some("true"), Some("false"), Some("true"), None]),
        (
            "string",
            [Some(""), Some("héllo ✓"), Some("a \"quoted\" b"), None],
        ),
        (
            "binary",
            [
                Some("b\"ab\""),
                Some("b\"\""),
                Some("b\"\\x00\\xff\\x10\""),
                None,
            ],
        ),
        (
            "date",
            [
                Some("2026-03-02"),
                Some("1970-01-01"),
                Some("1969-12-31"),
                None,
            ],
        ),
        (
            "datetime",
            [
                Some("2026-03-02 09:15:00"),
                Some("2026-03-02 00:00:01.500"),
                Some("1970-01-01 00:00:00"),
                None,
            ],
        ),
        (
            "zoned",
            [
                Some("2026-03-02 01:00:00 UTC"),
                Some("1970-01-01 00:00:00 UTC"),
                Some("1970-01-01 00:00:00.001 UTC"),
                None,
            ],
        ),
        (
            "time",
            [
                Some("09:15:00"),
                Some("00:00:00"),
                Some("00:00:00.000000001"),
                None,
            ],
        ),
        (
            "duration",
            [Some("1d 7h 25m"), Some("0µs"), Some("-1500µs"), None],
        ),
        (
            "decimal",
            [Some("1.50"), Some("-0.25"), Some("100.00"), None],
        ),
        ("categorical", [Some("a"), Some("b"), Some("a"), None]),
        ("enumeration", [Some("a"), Some("b"), Some("a"), None]),
        ("list", [Some("[1, 2]"), Some("[]"), Some("[3]"), None]),
        (
            "array",
            [Some("[1, 2]"), Some("[3, 4]"), None, Some("[5, 6]")],
        ),
        (
            "structure",
            [
                Some("{1,\"x\"}"),
                Some("{2,\"y\"}"),
                Some("{3,\"z\"}"),
                Some("{4,\"w\"}"),
            ],
        ),
        ("nothing", [None, None, None, None]),
    ];

    for (served, block) in blocks(&folder) {
        for (name, cells) in &expected {
            let cells: Vec<Option<String>> =
                cells.iter().map(|cell| cell.map(str::to_owned)).collect();
            assert_eq!(cells_of(&block, name), cells, "{name} in {served}");
        }
    }
}

#[test]
fn a_null_is_a_missing_cell_whatever_the_dtype() {
    let folder = Folder::new("nulls");
    let frame = write_table(&folder);

    for (served, block) in blocks(&folder) {
        for column in frame.columns() {
            let name = column.name().as_str();
            // These have no null in their last row; the array has its null in the third.
            if ["key", "int128", "structure", "array"].contains(&name) {
                continue;
            }
            assert_eq!(
                cells_of(&block, name)[3],
                None,
                "{name} in {served}: a null is a missing cell, not the string \"null\" or an empty \
                 string"
            );
        }
    }
}

#[test]
fn a_block_of_a_selection_holds_only_the_columns_asked_for_as_strings() {
    let folder = Folder::new("selection");
    write_table(&folder);
    let window = Table::load_keys(&folder.path, "key", 4).expect("the window loads");
    let asked = ["datetime".to_owned(), "int8".to_owned()];

    let block = read_ipc(window.block(1, 2, &asked).expect("the block"));

    let names: Vec<&str> = block
        .get_column_names()
        .iter()
        .map(|name| name.as_str())
        .collect();
    assert_eq!(names, ["datetime", "int8"]);
    assert_eq!(
        cells_of(&block, "int8"),
        [Some("0".to_owned()), Some("127".to_owned())]
    );
}

#[test]
fn a_column_is_numeric_where_its_dtype_is_an_integer_a_float_or_a_decimal() {
    let folder = Folder::new("numeric");
    let written = write_table(&folder);
    let numeric = [
        "key", "int8", "int16", "int32", "int64", "uint8", "uint16", "uint32", "uint64", "int128",
        "uint128", "float16", "float32", "float64", "decimal",
    ];
    let window = Table::load_keys(&folder.path, "key", 4).expect("the window loads");
    let stored = ParquetTable::open(&folder.path).expect("the table opens");

    for (served, columns) in [
        ("a working window", window.columns()),
        ("a stored result", stored.columns()),
    ] {
        assert_eq!(columns.len(), written.width(), "{served}");
        for column in columns {
            assert_eq!(
                column.numeric,
                numeric.contains(&column.name.as_str()),
                "{} in {served}",
                column.name
            );
        }
    }
}

#[test]
fn a_block_knows_how_many_rows_and_columns_it_holds() {
    let folder = Folder::new("counts");
    let written = write_table(&folder);
    let window = Table::load_keys(&folder.path, "key", 4).expect("the window loads");
    let stored = ParquetTable::open(&folder.path).expect("the table opens");
    let asked = ["datetime".to_owned(), "int8".to_owned()];
    let all = written.width();

    // Each case is the rows and the columns that were asked for and the rows and columns
    // the block holds: the table has four rows, so a block that runs past them is shorter.
    let cases = [
        (1, 2, &asked[..], 2, 2),
        (2, 10, &asked[..], 2, 2),
        (0, 4, &[][..], 4, all),
        (4, 3, &asked[..], 0, 2),
        (9, 3, &asked[..], 0, 2),
    ];
    for (offset, length, columns, rows, width) in cases {
        for (served, block) in [
            ("a working window", window.block(offset, length, columns)),
            ("a stored result", stored.block(offset, length, columns)),
        ] {
            let block = block.expect("the block");
            assert_eq!(block.rows(), rows, "rows of {offset}+{length} in {served}");
            assert_eq!(
                block.columns(),
                width,
                "columns of {offset}+{length} in {served}"
            );
            assert_eq!(read_ipc(block).height(), rows, "{served}");
        }
    }
}
