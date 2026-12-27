//! The grids of this file hold to Polars the step `LazyFrame.update`. They check that the walk and
//! Polars both allow or both refuse the step of each cell.
//!
//! What Python does before and after it asks Polars, as `lazyframe/frame.py` of the release reads:
//! `on` replaces `left_on` and `right_on`; with no key, a column of the row index is added to each
//! table and is the key; one of `left_on` and `right_on` alone is refused, as is a key that its
//! table lacks. Where `how` is not `full` and the second table has exactly as many columns as
//! right keys are written, the first table is the result, before any join. Otherwise Python joins
//! the tables, the second one selected to its keys and the columns the first one has, coalescing
//! the keys, and takes for each such column the coalesce of the two, or where `include_nulls` is
//! true the value of the second table where the row of the first one matched. The walk refuses keys
//! that are not paired or written twice, and a column of the two tables whose dtypes
//! `polars.coalesce` refuses on the rows, whatever `include_nulls` says.
//!
//! What the grids cross:
//!
//! - every pair of the dtypes of two tables, as a column of both, with `include_nulls` omitted,
//!   true and false, each `how` omitted and given, the rows matched by a key, all, some or none of
//!   them, and by the row index, in each of Polars' engines;
//! - every pair of the dtypes, as a column of both, with each `include_nulls`, on tables of rows,
//!   of no rows and of nulls, in each of Polars' engines;
//! - every pair of the dtypes, as the key, with each `how`, the second table of the keys and a
//!   column of the first, of the keys alone and of the keys and a column the first lacks, on the
//!   same tables and engines;
//! - every dtype in both tables with each `maintain_order`, `how` and `include_nulls`, by a key and
//!   by the row index, in each of Polars' engines;
//! - a `Binary` beside each of the dtypes without a class that are a `List` or an `Array`, a column
//!   of both tables, in both places, with each `include_nulls`, in each of Polars' engines. The
//!   walk must refuse each of these, so a cell it cannot tell is a difference there;
//! - each form of the keys, those that pair and repeat names and those that name no column, with
//!   each `how`, `include_nulls`, the columns of the second table, among them a column of both
//!   tables of a name that Polars reads as a pattern, and tables of rows, of no rows and of nulls,
//!   in each of Polars' engines.
//!
//! The grids compare what is allowed and refused. The value tests of the builder hold the rows.

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes::{TableRows, engines, shaped, table_rows};
use dageist_polars_fuzz::doc::{columns, many};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::two_tables::{UNEQUAL, dtype_pairs, dtypes, pair_label, table};
use polars::prelude::{DataFrame, DataType, Engine, IntoSeries, NamedFrom, Series, StructChunked};
use serde_json::{Map, Value, json};

const UPDATE: &str = "LazyFrame.update";
/// The two dtypes of `Struct`s of the same field names in two orders.
const XY: &str = "Struct(x: Int64, y: String)";
const YX: &str = "Struct(y: String, x: Int64)";

/// Every refusal of the walk and of Polars answers, each cell runs its rows, and a step that the
/// walk cannot tell is counted apart.
fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .cannot_tell(|_| true)
}

fn how() -> Choices<Option<&'static str>> {
    Choices::of(
        "how",
        [
            ("omitted", None),
            ("left", Some("left")),
            ("inner", Some("inner")),
            ("full", Some("full")),
        ],
    )
}

fn include_nulls() -> Choices<Option<bool>> {
    Choices::of(
        "include_nulls",
        [
            ("omitted", None),
            ("true", Some(true)),
            ("false", Some(false)),
        ],
    )
}

fn maintain_order() -> Choices<Option<&'static str>> {
    Choices::of(
        "maintain_order",
        [
            ("omitted", None),
            ("none", Some("none")),
            ("left", Some("left")),
            ("right", Some("right")),
            ("left_right", Some("left_right")),
            ("right_left", Some("right_left")),
        ],
    )
}

/// The keys a step gives, the names of each parameter it gives, in order.
#[derive(Debug, Clone, Copy, Default)]
struct Keys {
    on: Option<&'static [&'static str]>,
    left_on: Option<&'static [&'static str]>,
    right_on: Option<&'static [&'static str]>,
}

/// The arguments of an update with the second table.
fn arguments(
    keys: Keys,
    how: Option<&str>,
    include_nulls: Option<bool>,
    maintain_order: Option<&str>,
) -> Value {
    let mut arguments = Map::new();
    arguments.insert("other".to_owned(), json!({ "table": "other" }));
    for (parameter, given) in [
        ("on", keys.on),
        ("left_on", keys.left_on),
        ("right_on", keys.right_on),
    ] {
        if let Some(names) = given {
            arguments.insert(
                parameter.to_owned(),
                many(names.iter().map(|name| columns(&[name])).collect()),
            );
        }
    }
    if let Some(how) = how {
        arguments.insert("how".to_owned(), json!({ "choice": how }));
    }
    if let Some(include_nulls) = include_nulls {
        arguments.insert(
            "include_nulls".to_owned(),
            json!({ "boolean": include_nulls }),
        );
    }
    if let Some(order) = maintain_order {
        arguments.insert("maintain_order".to_owned(), json!({ "choice": order }));
    }
    Value::Object(arguments)
}

fn integers(values: [i64; 3]) -> Series {
    Series::new("integers".into(), values)
}

fn judged(
    arguments: Value,
    left: DataFrame,
    right: DataFrame,
    engine: Option<Engine>,
) -> Judged<Outcome> {
    let built = Case::of_step(
        UPDATE,
        arguments,
        left,
        Connections::new().table("other", right),
    );
    question().on(engine.unwrap_or(Engine::Auto)).judge(built)
}

// ---------------------------------------------------------------------------
// The dtypes of a column of both tables

/// How the rows of the two tables are matched: by the key `k`, whose values in the second table are
/// those of the first from the given one on, or by the row index.
fn matching() -> Choices<Option<[i64; 3]>> {
    Choices::of(
        "matched",
        [
            ("by k, every row", Some([1, 2, 3])),
            ("by k, some rows", Some([2, 3, 4])),
            ("by k, no row", Some([7, 8, 9])),
            ("by the row index", None),
        ],
    )
}

#[derive(Default, Clone)]
struct OfValues {
    pair: Option<(Series, Series)>,
    include_nulls: Option<bool>,
    how: Option<&'static str>,
    keys_of_other: Option<[i64; 3]>,
    left_rows: Option<TableRows>,
    right_rows: Option<TableRows>,
    engine: Option<Engine>,
}

fn judged_values(point: &OfValues) -> Judged<Outcome> {
    let (first, second) = point.pair.as_ref().expect("a pair of dtypes");
    let left = table(&[("k", &integers([1, 2, 3])), ("v", first)]);
    let (keys, right) = match point.keys_of_other {
        Some(held) => (
            Keys {
                on: Some(&["k"]),
                ..Keys::default()
            },
            table(&[("k", &integers(held)), ("v", second)]),
        ),
        None => (Keys::default(), table(&[("v", second)])),
    };
    judged(
        arguments(keys, point.how, point.include_nulls, None),
        shaped(&left, point.left_rows.unwrap_or(TableRows::AsTheyAre)),
        shaped(&right, point.right_rows.unwrap_or(TableRows::AsTheyAre)),
        point.engine,
    )
}

fn values_verdicts() -> Verdicts<Outcome> {
    Grid::<OfValues>::new("update-values")
        .axis(dtype_pairs("dtypes"), |point, pair| {
            point.pair = Some(pair.clone());
        })
        .axis(include_nulls(), |point, given| point.include_nulls = *given)
        .axis(how(), |point, given| point.how = *given)
        .axis(matching(), |point, held| point.keys_of_other = *held)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_values)
}

fn rows_verdicts() -> Verdicts<Outcome> {
    Grid::<OfValues>::new("update-values-rows")
        .axis(dtype_pairs("dtypes"), |point, pair| {
            point.pair = Some(pair.clone());
            point.keys_of_other = Some([2, 3, 4]);
        })
        .axis(include_nulls(), |point, given| point.include_nulls = *given)
        .axis(table_rows().named("left rows"), |point, rows| {
            point.left_rows = Some(*rows);
        })
        .axis(table_rows().named("right rows"), |point, rows| {
            point.right_rows = Some(*rows);
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_values)
}

// ---------------------------------------------------------------------------
// The dtypes of the key

/// What the second table holds beside its key `k`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Holds {
    #[default]
    AColumnOfTheTable,
    NoColumn,
    ANewColumn,
}

fn holds() -> Choices<Holds> {
    Choices::of(
        "other",
        [
            (
                "the key and a column of the table",
                Holds::AColumnOfTheTable,
            ),
            ("the key alone", Holds::NoColumn),
            ("the key and a column the table lacks", Holds::ANewColumn),
        ],
    )
}

#[derive(Default, Clone)]
struct OfKeys {
    pair: Option<(Series, Series)>,
    holds: Holds,
    how: Option<&'static str>,
    left_rows: Option<TableRows>,
    right_rows: Option<TableRows>,
    engine: Option<Engine>,
}

fn judged_keys(point: &OfKeys) -> Judged<Outcome> {
    let (first, second) = point.pair.as_ref().expect("a pair of dtypes");
    let (mine, theirs) = (integers([1, 2, 3]), integers([10, 20, 30]));
    let left = table(&[("k", first), ("v", &mine)]);
    let right = match point.holds {
        Holds::AColumnOfTheTable => table(&[("k", second), ("v", &theirs)]),
        Holds::NoColumn => table(&[("k", second)]),
        Holds::ANewColumn => table(&[("k", second), ("x", &theirs)]),
    };
    let keys = Keys {
        on: Some(&["k"]),
        ..Keys::default()
    };
    judged(
        arguments(keys, point.how, None, None),
        shaped(&left, point.left_rows.unwrap_or(TableRows::AsTheyAre)),
        shaped(&right, point.right_rows.unwrap_or(TableRows::AsTheyAre)),
        point.engine,
    )
}

fn keys_verdicts() -> Verdicts<Outcome> {
    Grid::<OfKeys>::new("update-keys")
        .axis(dtype_pairs("dtypes"), |point, pair| {
            point.pair = Some(pair.clone());
        })
        .axis(how(), |point, given| point.how = *given)
        .axis(holds(), |point, held| point.holds = *held)
        .axis(table_rows().named("left rows"), |point, rows| {
            point.left_rows = Some(*rows);
        })
        .axis(table_rows().named("right rows"), |point, rows| {
            point.right_rows = Some(*rows);
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_keys)
}

// ---------------------------------------------------------------------------
// The options

#[derive(Default, Clone)]
struct OfOptions {
    column: Option<Series>,
    maintain_order: Option<&'static str>,
    how: Option<&'static str>,
    include_nulls: Option<bool>,
    keyed: bool,
    engine: Option<Engine>,
}

fn keyed() -> Choices<bool> {
    Choices::of("keys", [("on k", true), ("none", false)])
}

fn options_verdicts() -> Verdicts<Outcome> {
    Grid::<OfOptions>::new("update-options")
        .axis(
            dtypes("dtype").leave_out(
                "a pair of dtypes",
                "the grids of the pairs cross them; maintain_order orders the rows and reads no \
                 dtype",
            ),
            |point, column| point.column = Some(column.clone()),
        )
        .axis(maintain_order(), |point, given| {
            point.maintain_order = *given
        })
        .axis(how(), |point, given| point.how = *given)
        .axis(include_nulls(), |point, given| point.include_nulls = *given)
        .axis(keyed(), |point, given| point.keyed = *given)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let column = point.column.as_ref().expect("a column");
            let (left, right, keys) = if point.keyed {
                (
                    table(&[("k", &integers([1, 2, 3])), ("v", column)]),
                    table(&[("k", &integers([2, 3, 4])), ("v", column)]),
                    Keys {
                        on: Some(&["k"]),
                        ..Keys::default()
                    },
                )
            } else {
                (
                    table(&[("v", column)]),
                    table(&[("v", column)]),
                    Keys::default(),
                )
            };
            judged(
                arguments(keys, point.how, point.include_nulls, point.maintain_order),
                left,
                right,
                point.engine,
            )
        })
}

// ---------------------------------------------------------------------------
// The keys and the names

/// The forms the keys take. The names `k` and `j` are columns of the first table, and `k`, `j`,
/// `a` and `b` those of the second where the step names them as its keys.
fn key_forms() -> Choices<Keys> {
    let on = |on| Keys {
        on: Some(on),
        ..Keys::default()
    };
    let paired = |left_on, right_on| Keys {
        on: None,
        left_on: Some(left_on),
        right_on: Some(right_on),
    };
    Choices::of(
        "keys",
        [
            ("none", Keys::default()),
            ("on k", on(&["k"])),
            ("on k and j", on(&["k", "j"])),
            ("on no name", on(&[])),
            ("on a name no table has", on(&["zz"])),
            ("on k twice", on(&["k", "k"])),
            ("left_on k, right_on k", paired(&["k"], &["k"])),
            ("left_on k, right_on a", paired(&["k"], &["a"])),
            ("left_on k, right_on j", paired(&["k"], &["j"])),
            (
                "left_on k and j, right_on a and b",
                paired(&["k", "j"], &["a", "b"]),
            ),
            ("left_on and right_on of no name", paired(&[], &[])),
            (
                "left_on k twice, right_on a and b",
                paired(&["k", "k"], &["a", "b"]),
            ),
            (
                "left_on k and j, right_on a twice",
                paired(&["k", "j"], &["a", "a"]),
            ),
            (
                "left_on k twice, right_on a twice",
                paired(&["k", "k"], &["a", "a"]),
            ),
            ("left_on k and j, right_on a", paired(&["k", "j"], &["a"])),
            ("left_on k, right_on a and b", paired(&["k"], &["a", "b"])),
            (
                "left_on a name the first table lacks",
                paired(&["zz"], &["a"]),
            ),
            (
                "right_on a name the second table lacks",
                paired(&["k"], &["zz"]),
            ),
            (
                "on beside left_on",
                Keys {
                    on: Some(&["k"]),
                    left_on: Some(&["k"]),
                    right_on: None,
                },
            ),
            (
                "on beside right_on",
                Keys {
                    on: Some(&["k"]),
                    left_on: None,
                    right_on: Some(&["k"]),
                },
            ),
            (
                "on beside left_on and right_on",
                Keys {
                    on: Some(&["k"]),
                    left_on: Some(&["k"]),
                    right_on: Some(&["k"]),
                },
            ),
            (
                "left_on alone",
                Keys {
                    on: None,
                    left_on: Some(&["k"]),
                    right_on: None,
                },
            ),
            (
                "right_on alone",
                Keys {
                    on: None,
                    left_on: None,
                    right_on: Some(&["k"]),
                },
            ),
        ],
    )
    .leave_out(
        "a key that both tables name `*` or `^v$`",
        "Polars reads the name of a key as `pl.col` does, `*` as every column and `^v$` as a \
         regular expression, so it refuses some of these joins; where `how` is not `full` and \
         the second table holds its keys alone, Python gives the first table back before the \
         join; in another step, where the only key is `*`, the tables share no other column, \
         `include_nulls` is not true, `*` takes as many columns of each table and the dtypes of \
         each pair match, Polars joins by all of the columns, paired by position; the walk does \
         not read the names of the keys: a Polars bug candidate (#292)",
    )
}

/// What the second table holds beside the columns its keys name, and whether it holds them before
/// its keys. The first table has `v`, `w` and `k`, and `both`, a column of each table whose name
/// Polars reads as a pattern.
#[derive(Debug, Clone, Copy, Default)]
struct Beside {
    names: &'static [&'static str],
    first: bool,
    both: Option<&'static str>,
}

/// The choices of the second table with a column of a name that Polars reads as a pattern.
const EVERY_COLUMN: &str = "the keys and a column `*` of both tables";
const A_REGEX: &str = "the keys and a column `^v$` of both tables";

fn beside_the_keys() -> Choices<Beside> {
    let after = |names| Beside {
        names,
        first: false,
        both: None,
    };
    Choices::of(
        "other",
        [
            ("the keys and v", after(&["v"])),
            ("the keys alone", after(&[])),
            (
                "w and v before the keys, in another order than the first table's",
                Beside {
                    names: &["w", "v"],
                    first: true,
                    both: None,
                },
            ),
            ("the keys, v and k", after(&["v", "k"])),
            ("the keys and x, which the first lacks", after(&["x"])),
            (
                "the keys and the row index of Python",
                after(&["__POLARS_ROW_INDEX"]),
            ),
            (
                "the keys, v and a column of the suffix",
                after(&["v", "v__POLARS_RIGHT"]),
            ),
            (
                EVERY_COLUMN,
                Beside {
                    both: Some("*"),
                    ..after(&["*"])
                },
            ),
            (
                A_REGEX,
                Beside {
                    both: Some("^v$"),
                    ..after(&["^v$"])
                },
            ),
        ],
    )
}

/// The first table: the keys `k` and `j`, the columns `v` and `w`, and `both` where there is one.
fn first_table(both: Option<&str>) -> DataFrame {
    let (keys, v, w) = (
        integers([1, 2, 3]),
        integers([10, 20, 30]),
        integers([40, 50, 60]),
    );
    let mut columns = vec![("k", &keys), ("j", &keys), ("v", &v), ("w", &w)];
    if let Some(name) = both {
        columns.push((name, &w));
    }
    table(&columns)
}

/// The second table of the step `keys`: the columns its keys name on the right, once each, the
/// name no column has left out, and the columns `beside`, before the keys or after them.
fn second_table(keys: Keys, beside: Beside) -> DataFrame {
    let keyed = keys.right_on.or(keys.on).unwrap_or_default();
    let (first, then) = if beside.first {
        (beside.names, keyed)
    } else {
        (keyed, beside.names)
    };
    let mut names: Vec<&str> = Vec::new();
    for name in first.iter().chain(then) {
        if *name != "zz" && !names.contains(name) {
            names.push(name);
        }
    }
    if names.is_empty() {
        return DataFrame::empty();
    }
    let held: Vec<(&str, Series)> = names
        .iter()
        .map(|name| (*name, integers([2, 3, 4])))
        .collect();
    table(
        &held
            .iter()
            .map(|(name, series)| (*name, series))
            .collect::<Vec<_>>(),
    )
}

#[derive(Default, Clone)]
struct OfNames {
    keys: Keys,
    beside: Beside,
    how: Option<&'static str>,
    include_nulls: Option<bool>,
    left_rows: Option<TableRows>,
    right_rows: Option<TableRows>,
    engine: Option<Engine>,
}

fn names_verdicts() -> Verdicts<Outcome> {
    Grid::<OfNames>::new("update-names")
        .axis(key_forms(), |point, keys| point.keys = *keys)
        .axis(beside_the_keys(), |point, beside| point.beside = *beside)
        .axis(how(), |point, given| point.how = *given)
        .axis(include_nulls(), |point, given| point.include_nulls = *given)
        .axis(table_rows().named("left rows"), |point, rows| {
            point.left_rows = Some(*rows);
        })
        .axis(table_rows().named("right rows"), |point, rows| {
            point.right_rows = Some(*rows);
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            judged(
                arguments(point.keys, point.how, point.include_nulls, None),
                shaped(
                    &first_table(point.beside.both),
                    point.left_rows.unwrap_or(TableRows::AsTheyAre),
                ),
                shaped(
                    &second_table(point.keys, point.beside),
                    point.right_rows.unwrap_or(TableRows::AsTheyAre),
                ),
                point.engine,
            )
        })
}

// ---------------------------------------------------------------------------
// What differs

/// The cells of the grids of the values that differ from what the walk says, and why.
fn known_of_the_values() -> Vec<Known<Kind>> {
    let refused_by_design = |held: &'static str, said: &'static str, reason: &'static str| {
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("dtypes", [held]),
            reason,
        )
        .saying(said)
    };
    let not_known = |held: &'static str, said: &'static str, reason: &'static str| {
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().contains_one_of("dtypes", [held]),
            reason,
        )
        .saying(said)
    };
    vec![
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("dtypes", ["List(", "Array("]),
            "the tables do not measure `coalesce` of lists or arrays of these two inner dtypes, \
             which Polars may panic on, so the rule element-dtype-is-measured refuses the pair, as \
             it refuses `polars.coalesce` of the two columns: stricter by design",
        )
        .saying("rule element-dtype-is-measured"),
        refused_by_design(
            "Duration(",
            "casting from ",
            "`coalesce` refuses to cast a `Duration` to the supertype of the pair, which Polars \
             does only where the cast meets a value, as the rows, the keys and `include_nulls` \
             decide; the walk refuses the pair whatever they are, as it refuses \
             `polars.coalesce` of the two: stricter by design (#598)",
        ),
        refused_by_design(
            "String",
            "cannot cast List type",
            "`coalesce` refuses to cast a `List` to a `String`, which Polars does only where the \
             cast meets a value, as the rows, the keys and `include_nulls` decide; the walk \
             refuses the pair whatever they are, as it refuses `polars.coalesce` of the two: \
             stricter by design (#598)",
        ),
        refused_by_design(
            "String",
            "cannot cast Array type",
            "`coalesce` refuses to cast an `Array` to a `String`, which Polars does only where \
             the cast meets a value, as the rows, the keys and `include_nulls` decide; the walk \
             refuses the pair whatever they are, as it refuses `polars.coalesce` of the two: \
             stricter by design (#598)",
        ),
        refused_by_design(
            "Struct(",
            "conversion from ",
            "`coalesce` refuses to cast a `Struct` to a `String`, which Polars does only where the \
             cast meets a value, as the rows, the keys and `include_nulls` decide; the walk \
             refuses the pair whatever they are, as it refuses `polars.coalesce` of the two: \
             stricter by design (#598)",
        ),
        refused_by_design(
            "Struct(",
            "must specify one field in the struct",
            "the tables measure `coalesce` of a number and a `Struct` of two fields, to which \
             Polars casts no number, and the walk refuses a number beside any `Struct`. Polars \
             casts it where no value of the number is cast, casts it to a `Struct` of one field, \
             and refuses such a cast of a null in the in-memory engine, and in the streaming engine in \
             cells that depend on how many threads Polars has, a difference that is a Polars bug \
             candidate (#292): stricter by design (#598)",
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .contains_one_of("dtypes", ["Struct("])
                .is("include_nulls", "true"),
            "with `include_nulls` Polars merges the fields of two `Struct`s of other field names, \
             where `coalesce` refuses them; the walk refuses the pair whatever `include_nulls` \
             says, as `coalesce` does: stricter by design (#598)",
        )
        .saying("rule update-columns-share-a-dtype"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().contains_one_of("dtypes", ["Enum"]),
            "Polars tells two `Enum`s apart by their categories and refuses two of other \
             categories at schema resolution; the walk does not read the categories, and leaves \
             them to Polars (#237)",
        )
        .saying("failed to determine supertype of enum and enum"),
        not_known(
            "Array(",
            "the width of the supertype of `Array`s",
            "the walk does not know the width of the supertype of `Array`s of different widths, \
             so it cannot tell the step, and Polars gives a `List` for the two",
        ),
        not_known(
            "List(Struct(z: Int64))",
            "the dtype of an argument of `polars.coalesce` is not known",
            "the tables have no class of a `List` of a `Struct` of the field `z`, so the walk \
             cannot tell the step, and Polars judges it",
        ),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("dtypes", [pair_label(XY, YX), pair_label(YX, XY)]),
            "the walk does not know the fields of the supertype of two `Struct`s of the same \
             field names in another order, so it cannot tell the step, and Polars gives the fields \
             of one of them",
        )
        .saying("the fields of the supertype of `Struct`s"),
        not_known(
            "Decimal(",
            "the supertype of a column of both tables of `update` is not known",
            "the tables do not say the supertype of an 8-bit integer and a `Decimal`, so the walk \
             cannot tell the step, and Polars gives a `Decimal`",
        ),
    ]
}

/// The cells of the grid of the keys where the two keys have no common dtype.
fn keys_of_two_dtypes() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().starts("dtypes", UNEQUAL),
        "Polars refuses two keys of dtypes with no lossless supertype at schema resolution, and \
         the walk does not judge the dtypes of the keys of a join, as for `join`",
    )
    .saying("datatypes of join keys don't match")
}

/// The choices of `how` that are not `full`, where Python may give the first table back.
const NOT_FULL: [&str; 3] = ["omitted", "left", "inner"];

fn early_return_of_a_repeated_key() -> &'static str {
    "where `how` is not `full` and the second table has exactly as many columns as right keys are \
     written, a repeated one counted each time, Python gives the first table back with no update, \
     before it joins by the keys; the walk refuses the repeated key: stricter by design (#598)"
}

/// The cells of the grid of the keys and the names that differ from what the walk says, and why.
fn known_of_the_names() -> Vec<Known<Kind>> {
    let unpaired = |said: &'static str, pattern: Pattern, reason: &'static str| {
        Known::new(Kind::WalkRefusesOnly, pattern, reason).saying(said)
    };
    vec![
        unpaired(
            "rule update-keys-are-paired",
            Pattern::new()
                .one_of(
                    "keys",
                    ["left_on k and j, right_on a", "left_on k, right_on a and b"],
                )
                .is("other", "the keys alone")
                .one_of("how", NOT_FULL),
            "where `how` is not `full` and the second table has exactly as many columns as right \
             keys are written, Python gives the first table back before it compares the lengths \
             of `left_on` and `right_on`; the walk refuses lengths that differ: stricter by design \
             (#598)",
        ),
        unpaired(
            "rule update-key-names-are-not-repeated",
            Pattern::new()
                .is("keys", "on k twice")
                .one_of(
                    "other",
                    [
                        "the keys and v",
                        "the keys, v and k",
                        "the keys and x, which the first lacks",
                        "the keys and the row index of Python",
                        EVERY_COLUMN,
                        A_REGEX,
                    ],
                )
                .one_of("how", NOT_FULL),
            early_return_of_a_repeated_key(),
        ),
        unpaired(
            "rule update-key-names-are-not-repeated",
            Pattern::new()
                .one_of(
                    "keys",
                    [
                        "left_on k and j, right_on a twice",
                        "left_on k twice, right_on a twice",
                    ],
                )
                .one_of(
                    "other",
                    [
                        "the keys and v",
                        "the keys and x, which the first lacks",
                        "the keys and the row index of Python",
                        EVERY_COLUMN,
                        A_REGEX,
                    ],
                )
                .one_of("how", NOT_FULL),
            early_return_of_a_repeated_key(),
        ),
        unpaired(
            "rule update-key-names-are-not-repeated",
            Pattern::new().is("keys", "left_on k twice, right_on a and b"),
            "Polars takes a name that `left_on` writes twice beside two names of `right_on`, \
             and matches the rows where the column equals both; where `how` is not `full` and the \
             second table holds its keys alone, Python gives the first table back before the \
             join. The walk refuses a key written twice: stricter by design (#598)",
        ),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new().one_of(
                "keys",
                [
                    "on a name no table has",
                    "left_on a name the first table lacks",
                    "right_on a name the second table lacks",
                ],
            ),
            "Python refuses a key that its table lacks before it joins the tables, so the \
             catalogue refuses to build the step, and the walk does not read the names of the keys",
        )
        .saying("join column 'zz' not found"),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new()
                .is("keys", "none")
                .is("other", "the keys and the row index of Python"),
            "Python adds a column of the row index to each table where `update` is given no key, \
             which Polars refuses beside one of that name, so the catalogue refuses to build the \
             step",
        )
        .saying("__POLARS_ROW_INDEX"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("keys", ["on no name", "left_on and right_on of no name"]),
            "Polars refuses a join by no key at schema resolution, which Python reaches where the \
             second table has a column besides the keys or `how` is `full`; the walk leaves the \
             keys to Polars",
        )
        .saying("expected join keys"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("other", EVERY_COLUMN),
            "before it joins, Python selects from the second table its keys and the columns that \
             both tables hold, by their names, where `*` takes every column, so Polars refuses the \
             step for a name selected twice: that of a key, which is the row index of Python where \
             no key is given, or, where the keys are empty lists and `include_nulls` is true, that \
             of the column by which Python marks a matched row; the walk does not read the names: \
             a Polars bug candidate (#292)",
        )
        .saying("duplicate output name"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().is("other", A_REGEX),
            "before it joins, Python selects from the second table its keys and the columns that \
             both tables hold, by their names, where `^v$` is a regular expression that matches \
             no column of that table, so the column is not joined and the step finds none under \
             the suffix; the walk does not read the names: a Polars bug candidate (#292)",
        )
        .saying("^v$__POLARS_RIGHT"),
    ]
}

#[test]
fn an_update_of_a_column_of_every_pair_of_dtypes_is_what_polars_says() {
    values_verdicts().assert_agree(&known_of_the_values(), 10_000);
}

#[test]
fn an_update_of_a_column_of_every_pair_of_dtypes_on_each_table_is_what_polars_says() {
    rows_verdicts().assert_agree(&known_of_the_values(), 10_000);
}

#[test]
fn an_update_by_a_key_of_every_pair_of_dtypes_is_what_polars_says() {
    keys_verdicts().assert_agree(&[keys_of_two_dtypes()], 10_000);
}

#[test]
fn an_update_of_every_dtype_with_each_option_is_what_polars_says() {
    options_verdicts().assert_agree(&[], 1_000);
}

#[test]
fn an_update_by_each_form_of_the_keys_is_what_polars_says() {
    names_verdicts().assert_agree(&known_of_the_names(), 5_000);
}

// ---------------------------------------------------------------------------
// A binary beside a dtype without a class

/// The dtypes without a class that are a `List` or an `Array`, each as a column of three rows.
/// Polars finds no supertype of a `Binary` and any of them.
pub(super) fn nested_without_a_class() -> Vec<(&'static str, Series)> {
    let listed = |inner: &Series| Series::new("".into(), [inner.clone(), inner.clone()]);
    let rows = |element: &Series| {
        Series::new(
            "v".into(),
            [element.clone(), element.clone(), element.clone()],
        )
    };
    let integers = Series::new("".into(), [1_i64, 2]);
    let binary = Series::new("".into(), ["1", "2"])
        .cast(&DataType::Binary)
        .expect("strings as bytes");
    let fields = [Series::new("x".into(), [1_i64, 2])];
    let structs = StructChunked::from_series("".into(), 2, fields.iter())
        .expect("fields of two rows")
        .into_series();
    let pairs = DataType::Array(Box::new(DataType::Int64), 2);
    let arrays = rows(&listed(&integers))
        .cast(&DataType::Array(Box::new(pairs), 2))
        .expect("two lists of two as arrays of arrays");
    vec![
        ("List(List(Int64))", rows(&listed(&integers))),
        ("List(List(Binary))", rows(&listed(&binary))),
        ("List(Struct(x: Int64))", rows(&structs)),
        ("Array(Array(Int64, 2), 2)", arrays),
    ]
}

/// A column of `Binary` of three rows.
pub(super) fn a_binary() -> Series {
    Series::new("v".into(), ["1", "2", "3"])
        .cast(&DataType::Binary)
        .expect("strings as bytes")
}

#[derive(Default, Clone)]
struct OfABinary {
    other: Option<Series>,
    binary_first: bool,
    include_nulls: Option<bool>,
    engine: Option<Engine>,
}

#[test]
fn an_update_of_a_binary_beside_a_dtype_without_a_class_is_what_polars_says() {
    let dtypes = nested_without_a_class();
    Grid::<OfABinary>::new("update-binary-beside-nested")
        .axis(Choices::of("beside", dtypes), |point, other| {
            point.other = Some(other.clone());
        })
        .axis(
            Choices::of(
                "place",
                [
                    ("Binary in the first table", true),
                    ("Binary in the second table", false),
                ],
            ),
            |point, first| point.binary_first = *first,
        )
        .axis(include_nulls(), |point, given| point.include_nulls = *given)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let (binary, other) = (a_binary(), point.other.clone().expect("a dtype"));
            let (first, second) = if point.binary_first {
                (&binary, &other)
            } else {
                (&other, &binary)
            };
            let built = Case::of_step(
                UPDATE,
                arguments(Keys::default(), None, point.include_nulls, None),
                table(&[("v", first)]),
                Connections::new().table("other", table(&[("v", second)])),
            );
            let question = Question::any_refusal()
                .at(Depth::Execution)
                .on(point.engine.expect("an engine"));
            question.judge(built)
        })
        .assert_agree(&[], 40);
}
