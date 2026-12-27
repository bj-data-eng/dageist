//! `struct.json_encode`, built through the catalogue. The JSON text, the output names and the
//! number of rows are those Polars gives for its own call. Where the planned dtype holds `Binary`,
//! the catalogue's expression gives an error in the words of the rule `json-encode-takes-no-binary`
//! in place of Polars' panic, in the in-memory and the streaming engine. The plan that Polars
//! executes is the one of its own call.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use dageist_catalog::entry;
use polars::datatypes::extension::get_extension_type_or_generic;
use polars::frame::PivotColumnNaming;
use polars::prelude::{
    Column, DataFrame, DataType, Engine, Expr, IntoColumn, IntoLazy, IntoSeries, LazyFrame, NULL,
    NamedFrom, Series, SortMultipleOptions, StructChunked, TimeUnit, UniqueKeepStrategy, as_struct,
    col, cols, concat_list, element, lit, when,
};
use polars_core::query_result::QueryResult;

use super::build::{builder_for, columns, expression_arg, many, method, no_arguments};
use crate::catalog::{Argument, Arguments, Build};

type Encode = fn(Expr) -> Expr;

/// The call as the catalogue builds it.
fn built(receiver: Expr) -> Expr {
    method("Expr.struct.json_encode", receiver, &no_arguments()).expect("the method builds")
}

/// The call as Polars builds it.
fn native(receiver: Expr) -> Expr {
    receiver.struct_().json_encode()
}

fn collected(frame: LazyFrame, engine: Engine) -> Result<DataFrame, String> {
    crate::startup::ensure();
    frame
        .collect_with_engine(engine)
        .map(|result| match result {
            QueryResult::Single(frame) => frame,
            QueryResult::Multiple(_) => panic!("one table"),
        })
        .map_err(|error| error.to_string())
}

const ENGINES: [Engine; 2] = [Engine::InMemory, Engine::Streaming];

fn binary(name: &str) -> Series {
    Series::new(name.into(), [Some("1"), None, Some("3")])
        .cast(&DataType::Binary)
        .expect("strings as bytes")
}

fn struct_of(name: &str, fields: Vec<Series>) -> Series {
    StructChunked::from_series(name.into(), 3, fields.iter())
        .expect("fields of three rows")
        .into_series()
}

fn extension_of(name: &str, storage: Series) -> Series {
    let extension = get_extension_type_or_generic("dageist.example", storage.dtype(), None);
    storage.with_name(name.into()).into_extension(extension)
}

/// A `Map` named `name` of one entry in each row, whose values are those of `values`.
fn map_of(name: &str, values: Series) -> Series {
    let dtype = DataType::Map(Box::new(DataType::String), Box::new(values.dtype().clone()));
    let keys = Series::new("key".into(), ["a", "b", "c"]);
    let entries = struct_of("v", vec![keys, values.with_name("value".into())]);
    let row = |at| {
        entries
            .take_slice(&[at])
            .and_then(|entry| entry.implode())
            .expect("a list of the entry")
    };
    let mut lists = row(0);
    for at in 1..3 {
        lists.append(&row(at)).expect("lists of one dtype");
    }
    lists
        .into_series()
        .with_name(name.into())
        .cast(&dtype)
        .expect("a list of entries as a map")
}

/// `g` groups the table and `h` splits a pivot. `b` is `Binary`, and the other columns hold none.
fn table() -> LazyFrame {
    let integers = Series::new("i".into(), [Some(1_i64), None, Some(3)]);
    let strings = Series::new("s".into(), [Some("a\"b"), None, Some("")]);
    let lists = integers
        .clone()
        .with_name("l".into())
        .implode()
        .expect("one list")
        .into_series()
        .new_from_index(0, 3);
    let columns: Vec<Column> = [
        Series::new("g".into(), ["x", "y", "x"]),
        Series::new("h".into(), ["p", "p", "p"]),
        integers.clone(),
        strings.clone(),
        struct_of("st", vec![integers.clone(), strings]),
        lists,
        map_of("m", integers.clone()),
        extension_of("e", integers.clone()),
        binary("b"),
        Series::new("t".into(), [0_i64, 1, 2]),
        integers
            .cast(&DataType::Date)
            .expect("dates")
            .with_name("d".into()),
        integers
            .cast(&DataType::Duration(TimeUnit::Microseconds))
            .expect("durations")
            .with_name("u".into()),
        integers
            .cast(&DataType::Date)
            .and_then(|dates| dates.implode())
            .map(|dates| {
                dates
                    .into_series()
                    .new_from_index(0, 3)
                    .with_name("ld".into())
            })
            .expect("lists of dates"),
        Series::new("f".into(), [Some(true), Some(false), None]),
    ]
    .into_iter()
    .map(IntoColumn::into_column)
    .collect();
    DataFrame::new(3, columns)
        .expect("columns of three rows")
        .lazy()
}

fn on_columns() -> Arc<DataFrame> {
    Arc::new(
        DataFrame::new(1, vec![Series::new("h".into(), ["p"]).into()]).expect("a column of a row"),
    )
}

/// The columns of [`table`] that hold no `Binary`.
const TAKEN: [&str; 6] = ["i", "s", "st", "l", "m", "e"];

fn pivoted(frame: LazyFrame, value: &str, aggregate: Expr) -> LazyFrame {
    frame.pivot(
        cols(["h"]),
        on_columns(),
        cols(["g"]),
        cols([value]),
        aggregate,
        true,
        "_".into(),
        PivotColumnNaming::Auto,
    )
}

/// The same table through `call`, which is [`built`] or [`native`].
type Step = fn(Encode) -> LazyFrame;

const STEPS: [(&str, Step); 11] = [
    // Polars plans each of these with an unknown part, `Unknown` or `List(Unknown)`.
    ("values of a planned unknown part", |call| {
        let chosen = |column: &str| when(col("f")).then(col(column)).otherwise(lit(1));
        let concat = |column: &str| {
            let other = Arguments::new().with("other", many(vec![expression_arg(lit(1))]));
            method("Expr.list.concat", col(column), &other).expect("the method builds")
        };
        table().select([
            call(concat("d")).alias("concat"),
            call(concat("ld")).alias("concat of lists"),
            call(chosen("d")).alias("chosen"),
            call(chosen("u")).alias("chosen durations"),
            call(concat_list([col("d"), lit(1)]).expect("two values")).alias("listed"),
            call(as_struct(vec![concat("d")])).alias("made"),
        ])
    }),
    ("a key of a window grouping", |call| {
        let given = Arguments::new()
            .with("index_column", columns(&["t"]))
            .with("every", Argument::Duration("1i".to_owned()))
            .with("group_by", many(vec![expression_arg(call(col("s")))]));
        let id = entry("LazyFrame.group_by_dynamic").expect("an entry");
        let Build::Grouping(start) = builder_for(id) else {
            panic!("the entry groups");
        };
        start(table(), &given)
            .expect("a grouping")
            .agg([col("g").first()])
    }),
    ("each column in select", |call| {
        table().select(TAKEN.map(|name| call(col(name))))
    }),
    ("a selection of columns", |call| {
        table().select([call(Expr::Selector(cols(TAKEN)))])
    }),
    ("literals", |call| {
        table().select([
            call(lit(1)).alias("integer"),
            call(lit("a")).alias("string"),
            call(lit(NULL)).alias("null"),
            col("i"),
        ])
    }),
    ("a scalar alone", |call| {
        table().select([call(col("i").sum())])
    }),
    ("a scalar beside a column", |call| {
        table().with_columns([call(col("i").first()).alias("first"), call(col("l"))])
    }),
    ("name.keep", |call| {
        table().select([call(col("i").alias("y")).name().keep()])
    }),
    ("agg", |call| {
        table().group_by_stable([col("g")]).agg([
            call(col("i")),
            call(col("s").first()).alias("first"),
            call(col("st").implode(false)).alias("all"),
        ])
    }),
    ("a pivot", |call| {
        pivoted(table(), "i", call(element()).first())
    }),
    ("keys of sort and unique", |call| {
        table()
            .sort_by_exprs([call(col("i"))], SortMultipleOptions::default())
            .unique_stable_generic(Some(vec![call(col("s"))]), UniqueKeepStrategy::First)
    }),
];

#[test]
fn json_encode_gives_what_polars_gives() {
    crate::startup::ensure();
    for (what, step) in STEPS {
        // The plan that Polars executes is the one it makes of its own call.
        assert_eq!(
            step(built).explain(true).expect("a plan"),
            step(native).explain(true).expect("a plan"),
            "{what}"
        );
        for engine in ENGINES {
            let expected = collected(step(native), engine).expect("Polars takes it");
            let given = collected(step(built), engine).unwrap_or_else(|error| {
                panic!("{what}, {engine:?}: {error}");
            });
            assert_eq!(given.schema(), expected.schema(), "{what}, {engine:?}");
            assert!(
                given.equals_missing(&expected),
                "{what}, {engine:?}: {given} {expected}"
            );
        }
    }
}

/// The steps that write a value that holds `Binary`.
const REFUSED: [(&str, Step); 8] = [
    ("select", |call| table().select([call(col("b"))])),
    ("name.keep in select", |call| {
        table().select([call(Expr::Selector(cols(["b"])).alias("y")).name().keep()])
    }),
    ("agg", |call| {
        table().group_by_stable([col("g")]).agg([call(col("b"))])
    }),
    ("name.keep in agg", |call| {
        table()
            .group_by_stable([col("g")])
            .agg([call(col("b").alias("y")).name().keep()])
    }),
    ("a pivot", |call| {
        pivoted(table(), "b", call(element()).first())
    }),
    ("a key of sort", |call| {
        table().sort_by_exprs([call(col("b"))], SortMultipleOptions::default())
    }),
    ("a key of unique", |call| {
        table().unique_stable_generic(Some(vec![call(col("b"))]), UniqueKeepStrategy::First)
    }),
    ("a field of a struct", |call| {
        table().select([call(polars::prelude::as_struct(vec![col("b")]))])
    }),
];

/// What the error of a step that writes `Binary` says, as the rule's statement does.
const WORDS: &str = "`struct.json_encode` does not take a value that holds `Binary`";

#[test]
fn json_encode_of_binary_gives_an_error_in_place_of_a_panic() {
    for (what, step) in REFUSED {
        for engine in ENGINES {
            for rows in [true, false] {
                let frame = step(built);
                let frame = if rows { frame } else { frame.limit(0) };
                let error = collected(frame, engine)
                    .expect_err(&format!("{what}, {engine:?}, rows: {rows}"));
                assert!(
                    error.contains(WORDS),
                    "{what}, {engine:?}, rows: {rows}: {error}"
                );
            }
        }
    }
}

/// A column of `Binary` in each holder that the rule names: itself, a field of a `Struct`, a
/// `List`, an `Array`, a `Map` and an extension dtype.
fn binary_holders() -> LazyFrame {
    let list = binary("v")
        .implode()
        .expect("one list")
        .into_series()
        .new_from_index(0, 3);
    let array = list
        .cast(&DataType::Array(Box::new(DataType::Binary), 3))
        .expect("lists of one width");
    let columns: Vec<Column> = [
        binary("itself"),
        struct_of("a field", vec![binary("x")]),
        list.with_name("a list".into()),
        array.with_name("an array".into()),
        map_of("a map", binary("v")),
        extension_of("an extension", binary("v")),
    ]
    .into_iter()
    .map(IntoColumn::into_column)
    .collect();
    DataFrame::new(3, columns)
        .expect("columns of three rows")
        .lazy()
}

/// What the check is for. A release of Polars that writes `Binary` in one of these holders, or
/// refuses it, ends this.
#[test]
fn polars_panics_on_binary_written_as_json() {
    let columns = binary_holders().collect_schema().expect("a schema");
    for column in columns.iter_names() {
        for engine in ENGINES {
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                collected(
                    binary_holders().select([native(col(column.clone()))]),
                    engine,
                )
            }));
            assert!(outcome.is_err(), "{column}, {engine:?}: {outcome:?}");
        }
    }
}

/// What a step is named by, the step, and Polars' engines that take it.
type Taken = (&'static str, fn() -> LazyFrame, &'static [Engine]);

/// The check also refuses calls on `Binary` where Polars writes no row, such as these, which
/// Polars takes: `agg` of a table with no rows and a filter that leaves no row in its streaming
/// engine, and `over` on a table with no rows in each engine.
#[test]
fn polars_takes_binary_written_as_json_where_it_writes_no_row() {
    let agg = || {
        table()
            .limit(0)
            .group_by_stable([col("g")])
            .agg([native(col("b"))])
    };
    let over = || {
        let written = native(col("b")).over([col("g")]).expect("a window");
        table().limit(0).select([written])
    };
    let filtered = || {
        table()
            .filter(col("g").eq(lit("no group")))
            .select([native(col("b"))])
    };
    let taken: [Taken; 3] = [
        ("agg", agg, &[Engine::Streaming]),
        ("a filter", filtered, &[Engine::Streaming]),
        ("over", over, &ENGINES),
    ];
    for (what, frame, engines) in taken {
        for &engine in engines {
            let rows = collected(frame(), engine)
                .unwrap_or_else(|error| panic!("{what}, {engine:?}: {error}"));
            assert_eq!(rows.height(), 0, "{what}, {engine:?}");
        }
    }
}
