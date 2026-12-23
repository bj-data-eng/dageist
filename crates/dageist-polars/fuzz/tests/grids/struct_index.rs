//! The grids of this file hold `Expr.struct.__getitem__` to Polars: a field of a `Struct` by its
//! index. They check that the walk and Polars both allow or both refuse the step of each cell, and
//! compare the names and dtypes that the walk gives with those that Polars resolves.
//!
//! What Python and Polars do, as `expr/struct.py` and `expr_expansion.rs` of the release read:
//! `struct[index]` of an `int` is `struct_field_by_index`, which Polars expands at schema
//! resolution to `struct.field` of the field at the index, counted from the end where it is
//! negative. It refuses an index out of bounds and a column that is no `Struct`, whatever the
//! rows.
//!
//! The grids are named `struct-index-` and what follows. What they cross, each in the in-memory and
//! the streaming engine, on a table of rows and a table of no rows:
//!
//! - `of-every-dtype`: each column of the world wrapped in a `Struct` of two fields, and the column
//!   itself, which is no `Struct` but for the column of the `Struct` class, at the indices inside
//!   the `Struct` and one out of bounds at each end, with no method after, `name.keep` and an
//!   aggregation, in a `select`;
//! - `at-the-ends`: a `Struct` of two fields, of one and of none, a `Struct` that a call makes, one
//!   whose fields are renamed, two `Struct` columns of one `col` and a column that is no `Struct`,
//!   at each index at and past the ends and the two ends of `Int64`, with each method, in each
//!   context.
//!
//! What the axes leave out: a `Boolean` index, which Python takes as `0` or `1` and no document
//! writes, and an index that is a string, which is `struct.field`.

use dageist_catalog::allowed::{Context, Outer};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{
    call, column_call, columns, expression_from, integer, many, string,
};
use dageist_polars_fuzz::judge::{
    Case, Depth, Kind, Outcome, Question, exact_end_dtype_difference,
};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{
    DataFrame, Engine, IntoColumn, IntoSeries, NamedFrom, Series, StructChunked,
};
use serde_json::{Value, json};

/// The column that holds the struct of the cell, or the column itself.
const HELD: &str = "s";

/// The helpers of the world's table that the contexts read.
const HELPERS: [&str; 4] = ["k", "n", "m", "f"];

/// A struct named `name` of the fields `fields`, three rows.
fn struct_of(name: &str, fields: Vec<Series>) -> Series {
    StructChunked::from_series(name.into(), 3, fields.iter())
        .expect("fields of one length")
        .into_series()
}

/// The table of the cell: the helpers of the world's table and the column `held`.
fn table_of(held: Series, more: Vec<Series>) -> DataFrame {
    let mut frame = World::get().frame().select(HELPERS).expect("the helpers");
    for series in std::iter::once(held).chain(more) {
        frame
            .with_column(series.into_column())
            .expect("a column of three rows");
    }
    frame
}

/// The column of the world, under the name `name`.
fn column_of(held: &Column, name: &str) -> Series {
    World::get()
        .frame()
        .column(&held.name)
        .expect("a column of the world")
        .as_materialized_series()
        .clone()
        .with_name(name.into())
}

/// The second field of the structs of the grids.
fn g() -> Series {
    Series::new("g".into(), [Some(1_i64), None, Some(3)])
}

/// What the column of the grid of every dtype holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wrapped {
    AsAField,
    Itself,
}

/// The receiver of the grid at the ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    TwoFields,
    OneField,
    NoField,
    MadeByACall,
    Renamed,
    TwoColumns,
    NoStruct,
}

fn forms() -> Choices<Form> {
    Choices::of(
        "receiver",
        [
            ("Struct(x, g)", Form::TwoFields),
            ("Struct(x)", Form::OneField),
            ("Struct()", Form::NoField),
            ("polars.struct(x, g)", Form::MadeByACall),
            ("rename_fields(['p', 'q'])", Form::Renamed),
            ("col of two Structs", Form::TwoColumns),
            ("Int64", Form::NoStruct),
        ],
    )
}

/// The indices, at and past the ends of a `Struct` of two fields, and the ends of `Int64`.
fn indices() -> Choices<i64> {
    Choices::of(
        "index",
        [
            ("0", 0),
            ("1", 1),
            ("2", 2),
            ("-1", -1),
            ("-2", -2),
            ("-3", -3),
            ("i64::MAX", i64::MAX),
            ("i64::MIN", i64::MIN),
        ],
    )
}

fn followers() -> Choices<Vec<Value>> {
    Choices::of(
        "after",
        [
            ("nothing", Vec::new()),
            ("name.keep", vec![call("Expr.name.keep", json!({}))]),
            (
                "name.prefix",
                vec![call("Expr.name.prefix", json!({ "prefix": string("p_") }))],
            ),
            (
                "alias",
                vec![call("Expr.alias", json!({ "name": string("z") }))],
            ),
            ("sum", vec![call("Expr.sum", json!({}))]),
        ],
    )
}

fn engines() -> Choices<Engine> {
    Choices::of(
        "engine",
        [
            ("in memory", Engine::InMemory),
            ("streaming", Engine::Streaming),
        ],
    )
}

fn rows() -> Choices<bool> {
    Choices::of("table", [("three rows", true), ("no rows", false)])
}

#[derive(Default, Clone)]
struct Point {
    held: Option<Column>,
    wrapped: Option<Wrapped>,
    form: Option<Form>,
    index: i64,
    after: Vec<Value>,
    context: Option<Context>,
    rows: bool,
    engine: Option<Engine>,
}

fn getitem(index: i64) -> Value {
    call("Expr.struct.__getitem__", json!({ "item": integer(index) }))
}

/// The table and the expression of the cell.
fn built(point: &Point) -> (DataFrame, Value) {
    let mut root = column_call(HELD);
    let mut before = Vec::new();
    let table = match (&point.held, point.form) {
        (Some(held), _) => {
            let series = match point.wrapped.expect("wrapped") {
                Wrapped::AsAField => struct_of(HELD, vec![column_of(held, "x"), g()]),
                Wrapped::Itself => column_of(held, HELD),
            };
            table_of(series, Vec::new())
        }
        (None, Some(form)) => {
            let x = Series::new("x".into(), [Some(5_i64), None, Some(7)]);
            let y = Series::new("g".into(), [Some("a"), None, Some("c")]);
            match form {
                Form::TwoFields | Form::Renamed => {
                    if form == Form::Renamed {
                        before.push(call(
                            "Expr.struct.rename_fields",
                            json!({ "names": many(vec![string("p"), string("q")]) }),
                        ));
                    }
                    table_of(struct_of(HELD, vec![x, y]), Vec::new())
                }
                Form::OneField => table_of(struct_of(HELD, vec![x]), Vec::new()),
                Form::NoField => table_of(struct_of(HELD, Vec::new()), Vec::new()),
                Form::MadeByACall => {
                    root = call(
                        "polars.struct",
                        json!({ "exprs": many(vec![
                            expression_from(column_call("x"), Vec::new()),
                            expression_from(column_call("g"), Vec::new()),
                        ]) }),
                    );
                    table_of(x, vec![y])
                }
                Form::TwoColumns => {
                    root = call(
                        "polars.col",
                        json!({ "name": columns(&[HELD]), "more_names": many(vec![columns(&["t"])]) }),
                    );
                    let t = struct_of("t", vec![y.clone(), x.clone()]);
                    table_of(struct_of(HELD, vec![x, y]), vec![t])
                }
                Form::NoStruct => table_of(x.with_name(HELD.into()), Vec::new()),
            }
        }
        (None, None) => unreachable!("a cell has a column or a form"),
    };
    before.push(getitem(point.index));
    before.extend(point.after.clone());
    let table = if point.rows { table } else { table.clear() };
    (table, expression_from(root, before))
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .with_names()
        .cannot_tell(|_| true)
}

fn case(point: &Point) -> Result<Case, String> {
    let (table, expression) = built(point);
    let context = point
        .context
        .unwrap_or_else(|| Context::step(Outer::Select));
    let other = prefixed(&table);
    contexts::at_with(context, expression, table, other)
}

/// The table a join takes, which holds the columns of `frame` under the names that
/// [`contexts::on_the_other_table`] gives them.
fn prefixed(frame: &DataFrame) -> DataFrame {
    let columns: Vec<_> = frame
        .columns()
        .iter()
        .map(|held| held.clone().with_name(format!("r{}", held.name()).into()))
        .collect();
    DataFrame::new(frame.height(), columns).expect("columns of one height")
}

fn judged(point: &Point) -> Judged<Outcome> {
    let built = case(point);
    let select = point
        .context
        .is_none_or(|context| context == Context::step(Outer::Select));
    let in_full = built
        .as_ref()
        .ok()
        .filter(|_| select && point.after.is_empty())
        .map(exact_end_dtype_difference);
    let judged = question().on(point.engine.expect("an engine")).judge(built);
    match (judged.outcome(), in_full.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

fn dtype_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("struct-index-of-every-dtype")
        .axis(
            World::get().columns_of_run("field"),
            |point, held| point.held = Some(held.clone()),
        )
        .axis(
            Choices::of(
                "struct",
                [
                    ("as a field", Wrapped::AsAField),
                    ("the column itself", Wrapped::Itself),
                ],
            ),
            |point, wrapped| point.wrapped = Some(*wrapped),
        )
        .axis(
            indices().keep_unless(|_, index| {
                (index.unsigned_abs() > 3).then(|| {
                    "the ends of Int64 are out of bounds of every Struct, as the grid at the ends holds"
                        .to_owned()
                })
            }),
            |point, index| point.index = *index,
        )
        .axis(
            followers().keep_unless(|label, _| {
                (!matches!(label, "nothing" | "name.keep" | "sum")).then(|| {
                    "the grid at the ends holds the other methods, which the dtype of the field decides nothing of".to_owned()
                })
            }),
            |point, after| point.after = after.clone(),
        )
        .axis(rows(), |point, rows| point.rows = *rows)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn a_field_by_its_index_of_a_struct_of_every_dtype_is_what_polars_says() {
    dtype_grid().assert_agree(&known_dtypes(), 500);
}

fn ends_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("struct-index-at-the-ends")
        .axis(forms(), |point, form| point.form = Some(*form))
        .axis(indices(), |point, index| point.index = *index)
        .axis(followers(), |point, after| point.after = after.clone())
        .axis(contexts::contexts("context"), |point, context| {
            point.context = Some(*context);
        })
        .axis(rows(), |point, rows| point.rows = *rows)
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged)
}

#[test]
fn a_field_by_its_index_at_the_ends_of_a_struct_is_what_polars_says_in_each_context() {
    ends_grid().assert_agree(&known_ends(), 1_000);
}

/// The cells that the grid of every dtype is known to differ in.
fn known_dtypes() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new()
                .one_of("field", ["Binary", "Categorical", "Enum"])
                .is("struct", "as a field")
                .is("after", "name.keep"),
            "the tables have no class of `Binary`, `Categorical` or `Enum`, so the walk gives a \
             field of one of them no dtype and asks no method after it, where Polars renames it \
             (#237)",
        )
        .saying("is not known"),
    ]
}

/// The contexts whose statement holds a predicate of `when`.
const PREDICATES: [&str; 6] = [
    "aggregate > condition.predicate",
    "filter > condition.predicate",
    "group_key > condition.predicate",
    "having > condition.predicate",
    "select > condition.predicate",
    "sort > condition.predicate",
];

/// The contexts of `agg` and `having` whose statement holds a predicate of `when`.
const GROUPED_PREDICATES: [&str; 2] = [
    "aggregate > condition.predicate",
    "having > condition.predicate",
];

/// The contexts of a `having` whose value the walk judges as the predicate.
const HAVING: [&str; 4] = [
    "having",
    "having > condition.value",
    "having > over.order_by",
    "having > over.partition_by",
];

/// The cells that the grid at the ends is known to differ in.
fn known_ends() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("receiver", "col of two Structs"),
            "the walk names each column that a selection takes and gives none of them a dtype \
             where it takes several, so it asks no method from there on, where Polars gives the \
             field of each column (#419)",
        )
        .saying_one_of(&[
            "the dtype of the expression before",
            "the names the expression gives are not known",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", PREDICATES)
                .is("after", "sum")
                .is("table", "no rows")
                .is("engine", "streaming"),
            "the predicate of `when` is the sum of a field of a `Struct`, which is no `Boolean` \
             and which `condition-predicate-is-boolean` refuses; of a table with no rows, the \
             streaming engine does not refuse a predicate that is a sum: stricter by design",
        )
        .saying("condition-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", GROUPED_PREDICATES)
                .one_of("after", ["nothing", "name.keep", "name.prefix", "alias"])
                .is("table", "no rows")
                .is("engine", "streaming"),
            "the predicate of `when` is a field of a `Struct`, renamed or not, which is no \
             `Boolean` and which `condition-predicate-is-boolean` refuses; in `agg` and `having` \
             of a table with no rows, the streaming engine does not refuse it: stricter by design",
        )
        .saying("condition-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", GROUPED_PREDICATES)
                .is("after", "sum")
                .is("table", "no rows")
                .is("engine", "in memory"),
            "the predicate of `when` is the sum of a field of a `Struct`, which is no `Boolean` \
             and which `condition-predicate-is-boolean` refuses; in `agg` and `having` of a table \
             with no rows, which has no group, the in-memory engine does not refuse a predicate \
             that is a sum, though it refuses the field itself: stricter by design",
        )
        .saying("condition-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", HAVING)
                .is("table", "no rows"),
            "the walk refuses a `having` predicate by what it gives for each group, and a table \
             of no rows has no group, so Polars accepts it: stricter by design",
        )
        .saying_one_of(&["having-gives-one-value", "having-casts-to-boolean"]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("context", ["sort", "sort > over.order_by"])
                .one_of("index", ["1", "-1"])
                .is("after", "sum"),
            "Polars takes the sum of a `String` field in a sort key, as the key or as the \
             `order_by` of a window in it, though it refuses it in a `select`; the walk holds \
             every expression to its dtypes: stricter by design",
        )
        .saying("`sum` operation not supported"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "context",
                    [
                        "aggregate > over.partition_by",
                        "having > over.partition_by",
                    ],
                )
                .is("after", "sum")
                .is("table", "no rows")
                .is("engine", "streaming"),
            "a `partition_by` of a sum is not elementwise, which Polars refuses in `agg` and \
             `having`; of a table with no rows, the streaming engine does not refuse it: stricter \
             by design",
        )
        .saying("non-elementwise"),
    ]
}
