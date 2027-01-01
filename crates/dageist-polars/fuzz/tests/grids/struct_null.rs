//! The grids of this file hold to Polars what the walk says of arithmetic between a `Struct` and a
//! null. Polars plans the `Struct` for such a step and applies the operator field by field, each
//! field beside a null of the field's dtype. Where that gives a field of another dtype, such as a
//! `Duration` of `-` of two `Date`s, or a `Decimal` of precision 38, the rows are not what the
//! schema says, which a refusal of Polars stands for here. Polars panics on an `Array` of `Null`.
//!
//! What the first grid crosses: a field of each dtype, alone, in a `Struct` and in a `Struct` of a
//! `Struct`; each operator of arithmetic; the `Struct` beside a null column, the null column beside
//! the `Struct`, and the `Struct` beside a null literal; the in-memory and the streaming engine; a
//! table of three rows and one of none.
//!
//! What the axes leave out: fields of several dtypes in one `Struct`, as Polars applies the
//! operator to each alone, and `Map` and extension dtypes, which no document writes.
//!
//! What the second grid crosses: each call that makes a `Struct` of the values of a column, of
//! dtypes that a class does not say in full and of a `Boolean`, as they are, cast, renamed or
//! sorted before; `+`, `-` and `/` of a null literal, which the walk judges as a null column and
//! which meets a `Struct` of any count of values; the in-memory and the streaming engine; a table
//! of three rows and one of none. The other operators and places of the null are the first
//! grid's, which builds its structs natively, as are the dtypes that a class says in full.
//! `struct.eval` makes its fields as `with_fields` does. A document writes no `Decimal` and no
//! `Array`, so no call casts to one.
//!
//! What the third grid crosses: each call of the second, the field of its values read by
//! `struct.field`, and `shift` of it filled with a value of `Int8` or of `Boolean`, which its class
//! decides.

use dageist_catalog::allowed::{Context, Outer};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc;
use dageist_polars_fuzz::judge::{
    Case, Depth, Kind as Cell, Outcome, Question, rows_dtype_difference,
};
use dageist_polars_fuzz::literals::Written;
use dageist_polars_fuzz::world::{World, name_of};
use polars::prelude::{
    DataFrame, DataType, Engine, IntoSeries, ListChunked, Series, StructChunked, TimeUnit,
};
use serde_json::{Value, json};

/// The columns of the world whose dtypes are the fields of the grid.
const OF_THE_WORLD: [&str; 29] = [
    "Int8",
    "Int16",
    "Int32",
    "Int64",
    "Int128",
    "UInt8",
    "UInt32",
    "UInt64",
    "UInt128",
    "Float16",
    "Float32",
    "Float64",
    "String",
    "Binary",
    "Categorical",
    "Enum",
    "Boolean",
    "Date",
    "Time",
    "Datetime(us)",
    "Datetime(us, UTC)",
    "Duration(us)",
    "Null",
    "Decimal(10, 2)",
    "List(Int64)",
    "List(Boolean)",
    "List(Decimal(10, 2))",
    "Array(Boolean, 2)",
    "Array(Null, 2)",
];

/// The column of the world of the label `label`, as a series.
fn of_the_world(label: &str) -> Series {
    let column = World::get().column(label);
    World::get()
        .frame()
        .column(&column.name)
        .expect("the world holds its columns")
        .as_materialized_series()
        .clone()
}

/// Each value of `values` as a list of itself.
fn lists_of(values: &Series) -> Series {
    ListChunked::from_iter((0..values.len()).map(|row| Some(values.slice((row as i64, 1)))))
        .into_series()
}

/// Each value of `values` as an array of itself.
fn arrays_of(values: &Series) -> Series {
    lists_of(values)
        .cast(&DataType::Array(Box::new(values.dtype().clone()), 1))
        .expect("lists of one value cast to arrays of one")
}

/// The dtypes of the fields, each as a column of three rows by its label.
fn fields() -> Vec<(&'static str, Series)> {
    let cast = |label: &str, dtype: &DataType| {
        of_the_world(label)
            .cast(dtype)
            .expect("a cast of the column")
    };
    let mut fields: Vec<(&'static str, Series)> = OF_THE_WORLD
        .into_iter()
        .map(|label| (label, of_the_world(label)))
        .collect();
    fields.extend([
        (
            "Datetime(ms)",
            cast(
                "Datetime(us)",
                &DataType::Datetime(TimeUnit::Milliseconds, None),
            ),
        ),
        (
            "Decimal(38, 2)",
            cast("Decimal(10, 2)", &DataType::Decimal(38, 2)),
        ),
        (
            "List(List(Boolean))",
            lists_of(&of_the_world("List(Boolean)")),
        ),
        (
            "Array(Array(Boolean, 2), 1)",
            arrays_of(&of_the_world("Array(Boolean, 2)")),
        ),
        (
            "Array(Array(Null, 2), 1)",
            arrays_of(&of_the_world("Array(Null, 2)")),
        ),
        (
            "List(Array(Boolean, 2))",
            lists_of(&of_the_world("Array(Boolean, 2)")),
        ),
        (
            "Array(List(Boolean), 1)",
            arrays_of(&of_the_world("List(Boolean)")),
        ),
    ]);
    fields
}

/// How deep the field stands.
const DEPTHS: [(&str, usize); 3] = [
    ("the field of a struct", 1),
    ("a struct in a struct", 2),
    ("a struct in a struct in a struct", 3),
];

/// The name of the column of `depth` structs around the field of the label `label`.
fn held_name(label: &str, depth: usize) -> String {
    name_of(&format!("{label} in {depth}"))
}

/// The columns of structs around each field, a null column and the helpers of the world.
fn table() -> DataFrame {
    static TABLE: std::sync::LazyLock<DataFrame> = std::sync::LazyLock::new(|| {
        let mut frame = World::get().of(&[]);
        for (label, values) in fields() {
            let mut held = values.with_name("f".into());
            for (_, depth) in DEPTHS {
                held = StructChunked::from_series("g".into(), 3, [held].iter())
                    .expect("a struct of one field")
                    .into_series();
                let column = held.clone().with_name(held_name(label, depth).into());
                frame.with_column(column.into()).expect("three rows");
            }
        }
        frame
            .with_column(Series::new_null("nulls".into(), 3).into())
            .expect("three rows");
        frame
    });
    TABLE.clone()
}

/// How the struct and the null stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Column,
    NullFirst,
    Literal,
}

#[derive(Default)]
struct Point {
    field: Option<&'static str>,
    depth: Option<usize>,
    operator: Option<&'static str>,
    side: Option<Side>,
    engine: Option<Engine>,
    rows: Option<usize>,
}

fn case(point: &Point) -> Result<Case, String> {
    let held = held_name(
        point.field.ok_or("no field")?,
        point.depth.ok_or("no depth")?,
    );
    let operator = point.operator.ok_or("no operator")?;
    let given = |other: Value| vec![doc::call(operator, json!({ "other": other }))];
    let expression = match point.side.ok_or("no side")? {
        Side::Column => doc::column_then(&held, given(doc::column("nulls"))),
        Side::NullFirst => doc::column_then("nulls", given(doc::column(&held))),
        Side::Literal => doc::column_then(&held, given(Written::Null.expression(None))),
    };
    contexts::at_with(
        Context::step(Outer::Select),
        expression,
        table().head(Some(point.rows.ok_or("no table")?)),
        World::get().other().clone(),
    )
}

/// The outcome of the cell of the case that `case` makes. Rows of another dtype than Polars' schema
/// says stand for a refusal of Polars: where the walk refuses the step both refuse it, and where it
/// does not the dtype differs.
fn judged(engine: Engine, case: impl Fn() -> Result<Case, String>) -> Judged<Outcome> {
    let question = Question::any_refusal()
        .at(Depth::Execution)
        .cannot_tell(|words| words.contains("not known"))
        .on(engine);
    let judged = question.judge(case());
    let walk_refuses = matches!(judged.outcome(), Outcome::WalkRefusesOnly { .. });
    if !walk_refuses
        && !matches!(
            judged.outcome(),
            Outcome::BothAllow
                | Outcome::CannotTellPolarsAllows { .. }
                | Outcome::CannotTellPolarsRefuses
        )
    {
        return judged;
    }
    let Ok(case) = case() else { return judged };
    rows_dtype_difference(&case, engine).map_or(judged, |words| {
        let outcome = if walk_refuses {
            Outcome::BothRefuse
        } else {
            Outcome::DtypeDiffers(words)
        };
        Judged::new(outcome).decided_by("the dtypes")
    })
}

#[test]
fn arithmetic_of_a_struct_and_a_null_is_what_polars_says() {
    let operators = [
        ("add", "Expr.add"),
        ("sub", "Expr.sub"),
        ("mul", "Expr.mul"),
        ("truediv", "Expr.truediv"),
        ("floordiv", "Expr.floordiv"),
        ("mod", "Expr.mod"),
        ("truncdiv", "Expr.truncdiv"),
    ];
    Grid::<Point>::new("struct-null")
        .axis(
            Choices::of(
                "field",
                fields().into_iter().map(|(label, _)| (label, label)),
            ),
            |point, label| point.field = Some(*label),
        )
        .axis(Choices::of("depth", DEPTHS), |point, depth| {
            point.depth = Some(*depth);
        })
        .axis(Choices::of("operator", operators), |point, operator| {
            point.operator = Some(*operator);
        })
        .axis(
            Choices::of(
                "side",
                [
                    ("the struct and a null column", Side::Column),
                    ("a null column and the struct", Side::NullFirst),
                    ("the struct and a null literal", Side::Literal),
                ],
            ),
            |point, side| point.side = Some(*side),
        )
        .axis(
            Choices::of(
                "engine",
                [
                    ("in memory", Engine::InMemory),
                    ("streaming", Engine::Streaming),
                ],
            ),
            |point, engine| point.engine = Some(*engine),
        )
        .axis(
            Choices::of("rows", [("three rows", 3), ("no rows", 0)]),
            |point, rows| point.rows = Some(*rows),
        )
        .judge(|point| judged(point.engine.expect("an engine"), || case(point)))
        .assert_agree(&known(), 1);
}

fn known() -> Vec<Known<Cell>> {
    vec![
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new(),
            "the walk does not tell arithmetic on a struct, which Polars does field by field: a \
             limit the walk has by design",
        )
        .saying("arithmetic on a `Struct`"),
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new()
                .is("side", "the struct and a null literal")
                .one_of("field", ["Array(Null, 2)", "Array(Array(Null, 2), 1)"]),
            "Polars panics on an `Array` of `Null` beside a null column, and beside a null literal \
             in the streaming engine on rows; it answers beside the literal in memory and on no \
             rows, where the walk refuses all the same: stricter by design (#861)",
        )
        .saying("struct-arithmetic-needs-numbers"),
    ]
}

/// The columns whose values the calls make structs of, by their labels.
const HELD: [&str; 5] = [
    "Decimal(10, 2)",
    "Decimal(38, 2)",
    "Datetime(ms)",
    "Duration(us)",
    "Boolean",
];

/// The name of the column of the values of the label `label`, as they are, each as a list of
/// itself and each as an array of itself.
fn given_name(form: &str, label: &str) -> String {
    name_of(&format!("{form} {label}"))
}

/// The columns the calls make structs of, and a struct of one integer.
fn made_table() -> DataFrame {
    static TABLE: std::sync::LazyLock<DataFrame> = std::sync::LazyLock::new(|| {
        let mut frame = World::get().of(&[]);
        for (label, values) in fields() {
            if !HELD.contains(&label) {
                continue;
            }
            for (form, held) in [
                ("of", values.clone()),
                ("lists of", lists_of(&values)),
                ("arrays of", arrays_of(&values)),
            ] {
                let column = held.with_name(given_name(form, label).into());
                frame.with_column(column.into()).expect("three rows");
            }
        }
        let integers = of_the_world("Int64").with_name("z".into());
        let base = StructChunked::from_series("base".into(), 3, [integers].iter())
            .expect("a struct of one field")
            .into_series();
        frame.with_column(base.into()).expect("three rows");
        for label in ["Int8", "Int64", "Boolean"] {
            let column = of_the_world(label).with_name(given_name("plain", label).into());
            frame.with_column(column.into()).expect("three rows");
        }
        frame
    });
    TABLE.clone()
}

/// A call that makes a `Struct` of the values of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Maker {
    Struct,
    StructOfASortedColumn,
    StructOfACastColumn,
    StructOfARenamedColumn,
    WithFields,
    Rle,
    ValueCounts,
    ListToStruct,
    SortedListToStruct,
    ArrToStruct,
}

/// Each maker by its label.
const MAKERS: [(&str, Maker); 10] = [
    ("polars.struct", Maker::Struct),
    (
        "polars.struct of a sorted column",
        Maker::StructOfASortedColumn,
    ),
    ("polars.struct of a cast column", Maker::StructOfACastColumn),
    (
        "polars.struct of a renamed column",
        Maker::StructOfARenamedColumn,
    ),
    ("struct.with_fields", Maker::WithFields),
    ("rle", Maker::Rle),
    ("value_counts", Maker::ValueCounts),
    ("list.to_struct", Maker::ListToStruct),
    ("list.to_struct of sorted lists", Maker::SortedListToStruct),
    ("arr.to_struct", Maker::ArrToStruct),
];

impl Maker {
    /// The name of the field of the values of the label `label` in the struct it makes.
    fn field(self, label: &str) -> String {
        match self {
            Self::Struct | Self::StructOfASortedColumn | Self::WithFields | Self::ValueCounts => {
                given_name("of", label)
            }
            Self::StructOfACastColumn => given_name("plain", "Int64"),
            Self::StructOfARenamedColumn => "x".to_owned(),
            Self::Rle => "value".to_owned(),
            Self::ListToStruct | Self::SortedListToStruct | Self::ArrToStruct => "f".to_owned(),
        }
    }
}

/// The dtype of the label `label` as a document writes it, where it writes it.
fn written(label: &str) -> Result<&'static str, String> {
    match label {
        "Boolean" => Ok("Boolean"),
        "Datetime(ms)" => Ok("Datetime(time_unit='ms', time_zone=None)"),
        "Duration(us)" => Ok("Duration(time_unit='us')"),
        _ => Err("a document writes no `Decimal` dtype".to_owned()),
    }
}

/// The expression that `maker` makes of the values of the label `label`.
fn made(maker: Maker, label: &str) -> Result<Value, String> {
    let values = || doc::column(&given_name("of", label));
    let call = |entry: &str| doc::call(entry, json!({}));
    let of_column =
        |form: &str, calls: Vec<Value>| doc::column_then(&given_name(form, label), calls);
    let structs = |held: Value| {
        doc::expression_from(
            doc::call("polars.struct", json!({ "exprs": doc::many(vec![held]) })),
            Vec::new(),
        )
    };
    let named = |entry: &str| {
        doc::call(
            entry,
            json!({ "fields": doc::many(vec![doc::string("f")]) }),
        )
    };
    Ok(match maker {
        Maker::Struct => structs(values()),
        Maker::StructOfASortedColumn => structs(of_column("of", vec![call("Expr.sort")])),
        Maker::StructOfACastColumn => structs(doc::column_then(
            &given_name("plain", "Int64"),
            vec![doc::call(
                "Expr.cast",
                json!({ "dtype": doc::dtype(written(label)?) }),
            )],
        )),
        Maker::StructOfARenamedColumn => structs(of_column(
            "of",
            vec![doc::call("Expr.alias", json!({ "name": doc::string("x") }))],
        )),
        Maker::WithFields => doc::column_then(
            "base",
            vec![doc::call(
                "Expr.struct.with_fields",
                json!({ "exprs": doc::many(vec![values()]) }),
            )],
        ),
        Maker::Rle => of_column("of", vec![call("Expr.rle")]),
        Maker::ValueCounts => of_column("of", vec![call("Expr.value_counts")]),
        Maker::ListToStruct => of_column("lists of", vec![named("Expr.list.to_struct")]),
        Maker::SortedListToStruct => of_column(
            "lists of",
            vec![call("Expr.list.sort"), named("Expr.list.to_struct")],
        ),
        Maker::ArrToStruct => of_column("arrays of", vec![named("Expr.arr.to_struct")]),
    })
}

#[derive(Default)]
struct Made {
    values: Option<&'static str>,
    maker: Option<Maker>,
    operator: Option<&'static str>,
    engine: Option<Engine>,
    rows: Option<usize>,
}

fn made_case(point: &Made) -> Result<Case, String> {
    let expression = doc::then(
        made(
            point.maker.ok_or("no maker")?,
            point.values.ok_or("no values")?,
        )?,
        [doc::call(
            point.operator.ok_or("no operator")?,
            json!({ "other": Written::Null.expression(None) }),
        )],
    );
    contexts::at_with(
        Context::step(Outer::Select),
        expression,
        made_table().head(Some(point.rows.ok_or("no table")?)),
        World::get().other().clone(),
    )
}

#[test]
fn arithmetic_of_a_struct_made_by_a_call_and_a_null_is_what_polars_says() {
    Grid::<Made>::new("struct-null-of-a-call")
        .axis(
            Choices::of("values", HELD.map(|label| (label, label))),
            |point, label| point.values = Some(*label),
        )
        .axis(Choices::of("made by", MAKERS), |point, maker| {
            point.maker = Some(*maker);
        })
        .axis(
            Choices::of(
                "operator",
                [
                    ("add", "Expr.add"),
                    ("sub", "Expr.sub"),
                    ("truediv", "Expr.truediv"),
                ],
            ),
            |point, operator| point.operator = Some(*operator),
        )
        .axis(
            Choices::of(
                "engine",
                [
                    ("in memory", Engine::InMemory),
                    ("streaming", Engine::Streaming),
                ],
            ),
            |point, engine| point.engine = Some(*engine),
        )
        .axis(
            Choices::of("rows", [("three rows", 3), ("no rows", 0)]),
            |point, rows| point.rows = Some(*rows),
        )
        .judge(|point| judged(point.engine.expect("an engine"), || made_case(point)))
        .assert_agree(&known_made(), 1);
}

fn known_made() -> Vec<Known<Cell>> {
    vec![
        Known::new(
            Cell::CannotTellPolarsAllows,
            Pattern::new(),
            "the walk does not tell arithmetic on a struct, which Polars does field by field: a \
             limit the walk has by design",
        )
        .saying("arithmetic on a `Struct`"),
        Known::new(
            Cell::DtypeDiffers,
            Pattern::new()
                .is("values", "Decimal(10, 2)")
                .one_of(
                    "made by",
                    [
                        "polars.struct of a sorted column",
                        "list.to_struct of sorted lists",
                    ],
                )
                .one_of("operator", ["add", "sub"]),
            "the walk does not follow the precision of a `Decimal` after a sort, so the field has \
             no dtype and the walk does not refuse it (#425). It cannot tell arithmetic on a \
             `Struct`, and a run of the step refuses it by the dtype that Polars resolves, which \
             `tests/document/lists.rs` holds",
        )
        .saying("where Polars plans"),
        no_cast_to_a_decimal(),
        Known::new(
            Cell::DtypeDiffers,
            Pattern::new()
                .is("made by", "rle")
                .is("engine", "streaming")
                .is("rows", "no rows"),
            "on no rows the streaming engine gives the fields of `rle` in the other order than it \
             plans (a Polars bug candidate, #292)",
        )
        .saying("where Polars plans"),
        Known::new(
            Cell::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "made by",
                    ["polars.struct of a sorted column", "value_counts"],
                )
                .is("engine", "streaming")
                .is("rows", "no rows"),
            "on no rows the streaming engine computes nothing after a sort or a `value_counts` and \
             gives the planned dtype, where the walk refuses all the same: stricter by design",
        )
        .saying("struct-arithmetic-needs-numbers"),
    ]
}

#[derive(Default)]
struct Read {
    values: Option<&'static str>,
    maker: Option<Maker>,
    fill: Option<&'static str>,
    engine: Option<Engine>,
    rows: Option<usize>,
}

fn read_case(point: &Read) -> Result<Case, String> {
    let maker = point.maker.ok_or("no maker")?;
    let values = point.values.ok_or("no values")?;
    let fill = doc::column_then(
        &given_name("plain", point.fill.ok_or("no fill")?),
        vec![doc::call("Expr.first", json!({}))],
    );
    let expression = doc::then(
        made(maker, values)?,
        [
            doc::call(
                "Expr.struct.field",
                json!({
                    "name": { "field": maker.field(values) },
                    "more_names": doc::many(Vec::new()),
                }),
            ),
            doc::call(
                "Expr.shift",
                json!({ "n": Written::Integer(1).expression(None), "fill_value": fill }),
            ),
        ],
    );
    contexts::at_with(
        Context::step(Outer::Select),
        expression,
        made_table().head(Some(point.rows.ok_or("no table")?)),
        World::get().other().clone(),
    )
}

#[test]
fn a_call_after_a_field_that_a_call_made_is_what_polars_says() {
    Grid::<Read>::new("struct-field-of-a-call")
        .axis(
            Choices::of("values", HELD.map(|label| (label, label))),
            |point, label| point.values = Some(*label),
        )
        .axis(Choices::of("made by", MAKERS), |point, maker| {
            point.maker = Some(*maker);
        })
        .axis(
            Choices::of("fill", [("Int8", "Int8"), ("Boolean", "Boolean")]),
            |point, fill| point.fill = Some(*fill),
        )
        .axis(
            Choices::of(
                "engine",
                [
                    ("in memory", Engine::InMemory),
                    ("streaming", Engine::Streaming),
                ],
            ),
            |point, engine| point.engine = Some(*engine),
        )
        .axis(
            Choices::of("rows", [("three rows", 3), ("no rows", 0)]),
            |point, rows| point.rows = Some(*rows),
        )
        .judge(|point| judged(point.engine.expect("an engine"), || read_case(point)))
        .assert_agree(&known_read(), 1);
}

/// The line of the cells that cast to a `Decimal`, which no document writes.
fn no_cast_to_a_decimal() -> Known<Cell> {
    Known::new(
        Cell::Unbuildable,
        Pattern::new()
            .is("made by", "polars.struct of a cast column")
            .one_of("values", ["Decimal(10, 2)", "Decimal(38, 2)"]),
        "a document writes no `Decimal` dtype, so no call casts to one",
    )
    .saying("a document writes no `Decimal` dtype")
}

fn known_read() -> Vec<Known<Cell>> {
    // Each value and fill that have no supertype: a temporal value beside either fill, and a
    // `Decimal` beside a `Boolean`.
    let temporal = || Pattern::new().one_of("values", ["Datetime(ms)", "Duration(us)"]);
    let decimal = || {
        Pattern::new()
            .one_of("values", ["Decimal(10, 2)", "Decimal(38, 2)"])
            .is("fill", "Boolean")
    };
    let answered = |pattern: Pattern| {
        Known::new(
            Cell::WalkRefusesOnly,
            pattern,
            "the tables measure the streaming engine, which panics on the rows where a value and \
             its fill have no supertype; the walk refuses it whatever the engine and the rows \
             (#889)",
        )
        .saying("should not fail: SchemaMismatch")
    };
    let mut known = Vec::new();
    for pair in [temporal, decimal] {
        known.push(answered(pair().is("engine", "in memory")));
        known.push(answered(
            pair().is("engine", "streaming").is("rows", "no rows"),
        ));
    }
    known.push(no_cast_to_a_decimal());
    known
}
