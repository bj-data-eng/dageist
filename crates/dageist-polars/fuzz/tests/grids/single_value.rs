//! The grids of this file hold to Polars `Expr.item` and `Expr.list.item`, which give one value: of
//! a column, or of a group, and of each sub-list. They check that the walk and Polars both allow or
//! both refuse the step of each cell, and that they give it the same dtype, with its unit, its
//! zone, its width and its precision.
//!
//! Python builds `item` as the native method with `allow_empty`, and `list.item` as the evaluation
//! of `element().item(...)` over each sub-list. Polars refuses at execution another number of
//! values than one, and none unless `allow_empty` is set. The walk refuses `item` by the rule
//! `item-takes-one-value` where it knows the count, and leaves every other count to Polars.
//!
//! What the grids cross:
//!
//! - a column of every class and dtype of the world, as `item` follows it, on tables of no row, one
//!   value, one null, two values, a value and a null, and three rows with a null among them, with
//!   `allow_empty` not set, false and true, in a `select` and in the aggregates of a group by, in
//!   each engine of Polars;
//! - what `item` follows of a count: a column, its first value, its first 0, 1 and 2 rows, its sum,
//!   its values as one list, a literal and a range of 0, 1 and 4 values, in every context, on the
//!   tables above, in each engine of Polars;
//! - a column of lists of every inner dtype of the world, as `list.item` follows it, with sub-lists
//!   of no value, one value and two, a null sub-list, a null element and rows that differ, with
//!   `allow_empty` not set, false and true, in a `select`, the aggregates of a group by and a join
//!   key, in each engine of Polars, and the sub-lists of integers in every context;
//! - a column of every other class and dtype, which `list.item` refuses, with rows and none.
//!
//! What the axes leave out, and why, each on its axis: the pivot's aggregate, whose root is
//! `element()`, and a join's right key.

use dageist_catalog::allowed::Context;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes::engines;
use dageist_polars_fuzz::contexts::{at_with, contexts};
use dageist_polars_fuzz::doc::{self, call, column, column_then, expression_from, then};
use dageist_polars_fuzz::judge::{
    Case, Depth, Kind, Outcome, Question, exact_end_dtype_difference,
};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{
    DataFrame, DataType, Engine, IdxCa, IdxSize, IntoSeries, ListChunked, NamedFrom, PlSmallStr,
    Series,
};
use serde_json::{Value, json};

const ITEM: &str = "Expr.item";
const LIST_ITEM: &str = "Expr.list.item";

/// Every refusal of the walk and of Polars answers, each cell runs its rows, the class the walk
/// gives is held to Polars', and a step that the walk cannot tell is counted apart.
fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .cannot_tell(|_| true)
}

/// The other table of a join: the columns of `table` under the names a join's right key reads.
fn other_of(table: &DataFrame) -> DataFrame {
    let mut other = table.clone();
    let names: Vec<PlSmallStr> = table
        .get_column_names()
        .iter()
        .map(|name| format!("r{name}").into())
        .collect();
    other.set_column_names(&names).expect("names that differ");
    other
}

/// The outcome of the step that holds `expression` at `context` on `table`, with the full dtype of
/// its last call held to Polars'.
fn judged(
    context: Context,
    expression: Value,
    table: &DataFrame,
    engine: Engine,
) -> Judged<Outcome> {
    let built = || -> Result<Case, String> {
        at_with(context, expression.clone(), table.clone(), other_of(table))
    };
    let judged = question().on(engine).judge(built());
    if !matches!(judged.outcome(), Outcome::BothAllow) {
        return judged;
    }
    match built().ok().as_ref().and_then(exact_end_dtype_difference) {
        Some(words) => Judged::new(Outcome::DtypeDiffers(words)).decided_by("the dtypes"),
        None => judged,
    }
}

/// The rows of a table: which of the three rows of the world's columns it holds, a value, a null
/// and a value.
#[derive(Debug, Clone, Copy)]
struct Rows(&'static [IdxSize]);

fn rows() -> Choices<Rows> {
    Choices::of(
        "rows",
        [
            ("no rows", Rows(&[])),
            ("one value", Rows(&[0])),
            ("one null", Rows(&[1])),
            ("two values", Rows(&[0, 2])),
            ("a value and a null", Rows(&[0, 1])),
            ("three rows", Rows(&[0, 1, 2])),
        ],
    )
}

fn taken(table: &DataFrame, rows: Rows) -> DataFrame {
    table
        .take(&IdxCa::new("rows".into(), rows.0))
        .expect("rows of the table")
}

/// `allow_empty` of a call, not set or a Boolean.
fn allows() -> Choices<Option<bool>> {
    Choices::of(
        "allow_empty",
        [
            ("not set", None),
            ("false", Some(false)),
            ("true", Some(true)),
        ],
    )
}

fn item_call(entry: &str, allow: Option<bool>) -> Value {
    let arguments = match allow {
        None => json!({}),
        Some(allow) => json!({ "allow_empty": doc::boolean(allow) }),
    };
    call(entry, arguments)
}

/// The contexts a grid of its receivers asks in: a select and the aggregates of a group by.
fn select_and_aggregate() -> Choices<Context> {
    contexts("context").keep_unless(|label, _| {
        (!matches!(label, "select" | "aggregate"))
            .then(|| "the grid of the counts in every context crosses every context".to_owned())
    })
}

#[derive(Default, Clone)]
struct OfItem {
    receiver: Option<Column>,
    followed: Option<Followed>,
    rows: Option<Rows>,
    allow: Option<Option<bool>>,
    context: Option<Context>,
    engine: Option<Engine>,
}

fn item_receiver_verdicts() -> Verdicts<Outcome> {
    Grid::<OfItem>::new("item-receivers")
        .axis(World::get().columns("receiver"), |point, column| {
            point.receiver = Some(column.clone());
        })
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .axis(allows(), |point, allow| point.allow = Some(*allow))
        .axis(select_and_aggregate(), |point, context| {
            point.context = Some(*context);
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let column = point.receiver.as_ref().expect("a receiver");
            let table = taken(
                &World::get().of(&[&column.label]),
                point.rows.expect("rows"),
            );
            let expression = column_then(
                &column.name,
                vec![item_call(ITEM, point.allow.expect("allow_empty"))],
            );
            judged(
                point.context.expect("a context"),
                expression,
                &table,
                point.engine.expect("an engine"),
            )
        })
}

/// What `item` follows in the grid of the counts, over the helpers of the world: `n` of integers
/// and `f` of Booleans.
#[derive(Debug, Clone, Copy)]
enum Followed {
    Integers,
    Booleans,
    First,
    Head(i64),
    Sum,
    Implode,
    Literal,
    Range(i64),
}

impl Followed {
    fn expression(self) -> Value {
        let n = || column("n");
        match self {
            Self::Integers => n(),
            Self::Booleans => column("f"),
            Self::First => column_then("n", vec![call("Expr.first", json!({}))]),
            Self::Head(count) => column_then(
                "n",
                vec![call(
                    "Expr.head",
                    json!({ "n": doc::integer_literal(count) }),
                )],
            ),
            Self::Sum => column_then("n", vec![call("Expr.sum", json!({}))]),
            Self::Implode => column_then("n", vec![call("Expr.implode", json!({}))]),
            Self::Literal => doc::integer_literal(1),
            Self::Range(end) => expression_from(
                call(
                    "polars.int_range",
                    json!({
                        "start": doc::integer_literal(0),
                        "end": doc::integer_literal(end),
                    }),
                ),
                Vec::new(),
            ),
        }
    }
}

fn followed() -> Choices<Followed> {
    Choices::of(
        "followed",
        [
            ("integers", Followed::Integers),
            ("Booleans", Followed::Booleans),
            ("the first value", Followed::First),
            ("head(0)", Followed::Head(0)),
            ("head(1)", Followed::Head(1)),
            ("head(2)", Followed::Head(2)),
            ("sum", Followed::Sum),
            ("implode", Followed::Implode),
            ("a literal", Followed::Literal),
            ("int_range(0, 0)", Followed::Range(0)),
            ("int_range(0, 1)", Followed::Range(1)),
            ("int_range(0, 4)", Followed::Range(4)),
        ],
    )
}

fn item_count_verdicts() -> Verdicts<Outcome> {
    Grid::<OfItem>::new("item-counts-in-contexts")
        .axis(followed(), |point, followed| {
            point.followed = Some(*followed)
        })
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .axis(
            allows().keep_unless(|label, _| {
                (label == "false").then(|| {
                    "the grid of the receivers crosses it, where Polars reads it as not set"
                        .to_owned()
                })
            }),
            |point, allow| point.allow = Some(*allow),
        )
        .axis(contexts("context"), |point, context| {
            point.context = Some(*context);
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let table = taken(&World::get().of(&[]), point.rows.expect("rows"));
            let expression = then(
                point.followed.expect("what item follows").expression(),
                [item_call(ITEM, point.allow.expect("allow_empty"))],
            );
            judged(
                point.context.expect("a context"),
                expression,
                &table,
                point.engine.expect("an engine"),
            )
        })
}

// ---------------------------------------------------------------------------
// `list.item`

/// The sub-lists of a column of lists, built of the two values of its first sub-list.
#[derive(Debug, Clone, Copy)]
enum SubLists {
    NoRows,
    One,
    Empty,
    Two,
    NullList,
    NullElement,
    OneThenTwo,
}

fn sub_lists() -> Choices<SubLists> {
    Choices::of(
        "sub-lists",
        [
            ("no rows", SubLists::NoRows),
            ("one value in each", SubLists::One),
            ("empty sub-lists", SubLists::Empty),
            ("two values in each", SubLists::Two),
            ("a null sub-list", SubLists::NullList),
            ("a null element in each", SubLists::NullElement),
            ("one value, then two", SubLists::OneThenTwo),
        ],
    )
}

/// The column of lists `column` with the sub-lists `shape`, and the helpers of its rows.
fn list_table(column: &Column, shape: SubLists) -> DataFrame {
    let world = World::get().of(&[&column.label]);
    let held = world
        .column(&column.name)
        .expect("the column")
        .as_materialized_series()
        .clone();
    let DataType::List(inner) = held.dtype().clone() else {
        panic!("{} is no list", column.label);
    };
    let values = held
        .list()
        .expect("lists")
        .get_as_series(0)
        .expect("the first sub-list");
    // Sub-lists of a `Categorical` or an `Enum` are built of its strings: a list built of the
    // values themselves holds their codes, which do not cast back to the categories.
    let (values, inner) = if matches!(*inner, DataType::Categorical(..) | DataType::Enum(..)) {
        let strings = values.cast(&DataType::String).expect("the strings");
        (strings, Box::new(DataType::String))
    } else {
        (values, inner)
    };
    let first = values.slice((0_usize, 1));
    let second = values.slice((values.len().saturating_sub(1), 1));
    let empty = values.slice((0_usize, 0));
    let null = Series::full_null("".into(), 1, &inner);
    let rows: Vec<Option<Series>> = match shape {
        SubLists::NoRows => Vec::new(),
        SubLists::One => vec![Some(first.clone()), Some(second), Some(first)],
        SubLists::Empty => vec![Some(empty.clone()), Some(empty.clone()), Some(empty)],
        SubLists::Two => vec![Some(values.clone()), Some(values.clone()), Some(values)],
        SubLists::NullList => vec![Some(first.clone()), None, Some(second)],
        SubLists::NullElement => vec![Some(null.clone()), Some(null.clone()), Some(null)],
        SubLists::OneThenTwo => vec![Some(first.clone()), Some(values), Some(first)],
    };
    let height = rows.len();
    let lists = ListChunked::from_iter(rows)
        .into_series()
        .with_name(column.name.as_str().into())
        .cast(held.dtype())
        .expect("sub-lists of the inner dtype");
    let helpers = world
        .select(["k", "n", "m", "f"])
        .expect("the helpers")
        .slice((0_usize, height));
    let mut columns = vec![lists.into()];
    columns.extend(helpers.columns().iter().cloned());
    DataFrame::new(height, columns).expect("columns of one height")
}

/// The columns of lists, or the others. The column of empty lists has no value to make sub-lists
/// of, so the grids of the lists leave it out.
fn list_columns(name: &'static str, lists: bool) -> Choices<Column> {
    World::get().columns(name).keep_unless(|label, column| {
        if lists && label == "empty lists" {
            return Some(
                "its sub-lists hold no value to make the other sub-lists of, and the sub-lists of \
                 no value of every inner dtype are a shape of their own"
                    .to_owned(),
            );
        }
        (matches!(column.dtype, DataType::List(_)) != lists).then(|| {
            if lists {
                "no column of lists".to_owned()
            } else {
                "a column of lists, which the grids of the sub-lists cross".to_owned()
            }
        })
    })
}

#[derive(Default, Clone)]
struct OfListItem {
    receiver: Option<Column>,
    shape: Option<SubLists>,
    allow: Option<Option<bool>>,
    context: Option<Context>,
    engine: Option<Engine>,
    empty: Option<bool>,
}

fn judged_list_item(point: &OfListItem) -> Judged<Outcome> {
    let column = point.receiver.as_ref().expect("a receiver");
    let table = list_table(column, point.shape.expect("sub-lists"));
    let expression = column_then(
        &column.name,
        vec![item_call(LIST_ITEM, point.allow.expect("allow_empty"))],
    );
    judged(
        point.context.expect("a context"),
        expression,
        &table,
        point.engine.expect("an engine"),
    )
}

fn list_item_receiver_verdicts() -> Verdicts<Outcome> {
    Grid::<OfListItem>::new("list-item-sub-lists")
        .axis(list_columns("receiver", true), |point, column| {
            point.receiver = Some(column.clone());
        })
        .axis(sub_lists(), |point, shape| point.shape = Some(*shape))
        .axis(allows(), |point, allow| point.allow = Some(*allow))
        .axis(
            contexts("context").keep_unless(|label, _| {
                (!matches!(label, "select" | "aggregate" | "join_left")).then(|| {
                    "the grid of the sub-lists in every context crosses every context".to_owned()
                })
            }),
            |point, context| point.context = Some(*context),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_list_item)
}

fn list_item_context_verdicts() -> Verdicts<Outcome> {
    Grid::<OfListItem>::new("list-item-in-contexts")
        .axis(
            list_columns("receiver", true).keep_unless(|label, _| {
                (!matches!(label, "List(Int64)" | "List(Boolean)")).then(|| {
                    "the grid of the sub-lists crosses every inner dtype; a context takes the call \
                     by its dtype, a predicate a `Boolean` and another position a value of any \
                     dtype, of which these hold one of each"
                        .to_owned()
                })
            }),
            |point, column| point.receiver = Some(column.clone()),
        )
        .axis(sub_lists(), |point, shape| point.shape = Some(*shape))
        .axis(allows(), |point, allow| point.allow = Some(*allow))
        .axis(contexts("context"), |point, context| {
            point.context = Some(*context);
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_list_item)
}

fn list_item_of_no_list_verdicts() -> Verdicts<Outcome> {
    Grid::<OfListItem>::new("list-item-of-no-list")
        .axis(list_columns("receiver", false), |point, column| {
            point.receiver = Some(column.clone());
        })
        .axis(
            Choices::of("table", [("three rows", false), ("no rows", true)]),
            |point, empty| point.empty = Some(*empty),
        )
        .axis(allows(), |point, allow| point.allow = Some(*allow))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let column = point.receiver.as_ref().expect("a receiver");
            let mut table = World::get().of(&[&column.label]);
            if point.empty.expect("rows or none") {
                table = table.clear();
            }
            let expression = column_then(
                &column.name,
                vec![item_call(LIST_ITEM, point.allow.expect("allow_empty"))],
            );
            judged(
                Context::from_name("select").expect("a context"),
                expression,
                &table,
                point.engine.expect("an engine"),
            )
        })
}

/// The columns whose dtype, or whose values' dtype, has a unit, a zone or a precision that the
/// walk does not follow, but gives the dtype of the class that the tables measured.
pub(super) const UNFOLLOWED_PARTS: [&str; 21] = [
    "Datetime(ms)",
    "Datetime(ns)",
    "Datetime(ms, UTC)",
    "Datetime(ns, UTC)",
    "Duration(ms)",
    "Duration(ns)",
    "Decimal(38, 10)",
    "List(Datetime(ms))",
    "List(Datetime(ns))",
    "List(Datetime(ms, UTC))",
    "List(Datetime(ns, UTC))",
    "List(Duration(ms))",
    "List(Duration(ns))",
    "List(Decimal(38, 10))",
    "Array(Datetime(ms), 2)",
    "Array(Datetime(ns), 2)",
    "Array(Datetime(ms, UTC), 2)",
    "Array(Datetime(ns, UTC), 2)",
    "Array(Duration(ms), 2)",
    "Array(Duration(ns), 2)",
    "Array(Decimal(38, 10), 2)",
];

/// The word of the walk where it cannot tell the dtype that `item` follows.
const NOT_KNOWN_BEFORE_ITEM: &str = "the dtype of the expression before `Expr.item` is not known";

fn known_of_a_unit(receivers: Pattern) -> Known<Kind> {
    Known::new(
        Kind::DtypeDiffers,
        receivers
            .is("context", "select")
            .one_of("receiver", UNFOLLOWED_PARTS),
        "the walk gives the unit, the zone or the precision of the class that the tables measured, \
         not that of the value or the sub-lists that the call follows (#425)",
    )
}

fn known_of_no_value_and_more(rows: &'static str, values: [&'static str; 3]) -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is(rows, "no rows")
                .one_of("allow_empty", ["not set", "false"]),
            "the rows decide how many values `item` follows, which the walk leaves to Polars: \
             Polars refuses no value at execution without `allow_empty`",
        )
        .saying("aggregation 'item' expected a single value, got none"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of(rows, values),
            "the rows decide how many values `item` follows, which the walk leaves to Polars: \
             Polars refuses more than one value at execution",
        )
        .saying_one_of(&[
            "aggregation 'item' expected a single value, got",
            "aggregation 'item' expected no or a single value, got",
        ]),
    ]
}

fn known_of_item() -> Vec<Known<Kind>> {
    let mut known =
        known_of_no_value_and_more("rows", ["two values", "a value and a null", "three rows"]);
    known.push(known_of_a_unit(
        Pattern::new().one_of("rows", ["no rows", "one value", "one null"]),
    ));
    known.push(
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().one_of("receiver", ["Categorical", "Enum"]),
            "the tables have no class of a `Categorical` or an `Enum`, so the walk \
             cannot judge `item` after one, and Polars takes it (#237)",
        )
        .saying(NOT_KNOWN_BEFORE_ITEM),
    );
    known
}

/// The sub-lists of no value, and those of more than one, that Polars refuses.
fn known_of_the_sub_lists() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("sub-lists", "empty sub-lists")
                .one_of("allow_empty", ["not set", "false"]),
            "the rows decide how many values a sub-list holds, which the walk leaves to Polars: \
             Polars refuses a sub-list of no value at execution without `allow_empty`",
        )
        .saying("aggregation 'item' expected a single value, got none"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("sub-lists", ["two values in each", "one value, then two"]),
            "the rows decide how many values a sub-list holds, which the walk leaves to Polars: \
             Polars refuses a sub-list of more than one value at execution",
        )
        .saying_one_of(&[
            "aggregation 'item' expected a single value, got",
            "aggregation 'item' expected no or a single value, got",
        ]),
    ]
}

fn known_of_list_item() -> Vec<Known<Kind>> {
    let mut known = known_of_the_sub_lists();
    known.push(known_of_a_unit(Pattern::new()));
    known
}

fn known_of_list_item_in_contexts() -> Vec<Known<Kind>> {
    let mut known = known_of_the_sub_lists();
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "filter > condition.value"),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars \
             takes the condition as a `Boolean`, and the call is not why it is refused",
        )
        .saying("rule filter-predicate-is-boolean")
        .shared(),
    );
    known.push(
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("sub-lists", "no rows")
                .starts("context", "having"),
            "`list.item` gives a value for each row, so a `having` predicate made of it is not one \
             value per group, which the walk refuses on a table of no rows too; a table of no rows \
             has no group, and Polars takes the predicate there",
        )
        .saying("rule having-gives-one-value"),
    );
    known
}

/// Where the rows decide how many values `item` follows, or the walk refuses what Polars skips.
fn known_of_item_in_contexts() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("rows", "no rows")
                .is("allow_empty", "not set")
                .one_of("followed", ["integers", "Booleans", "head(1)", "head(2)"]),
            "the rows decide how many values `item` follows, which the walk leaves to Polars: \
             Polars refuses no value at execution without `allow_empty`",
        )
        .saying("aggregation 'item' expected a single value, got none"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .one_of("rows", ["two values", "a value and a null", "three rows"])
                .one_of("followed", ["integers", "Booleans", "head(2)"]),
            "the rows decide how many values `item` follows, which the walk leaves to Polars: \
             Polars refuses more than one value at execution",
        )
        .saying_one_of(&[
            "aggregation 'item' expected a single value, got",
            "aggregation 'item' expected no or a single value, got",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().one_of(
                "context",
                [
                    "sort",
                    "sort > over.order_by",
                    "select > over.order_by",
                    "filter > over.order_by",
                    "group_key > over.order_by",
                    "aggregate > over.order_by",
                ],
            ),
            "Polars does not check the count of `item` in a sort key or an `order_by` that is a \
             scalar; the walk holds every part of an expression to its count, stricter by design",
        )
        .saying("rule item-takes-one-value"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("rows", "no rows").one_of(
                "context",
                [
                    "aggregate",
                    "aggregate > condition.predicate",
                    "aggregate > condition.value",
                    "having",
                    "having > condition.predicate",
                    "having > condition.value",
                    "having > over.order_by",
                ],
            ),
            "a table of no rows has no group, so Polars checks no count of `item` in the \
             aggregates of a group by or in its `having`; the walk refuses there too a known \
             count that `item` does not take",
        )
        .saying("rule item-takes-one-value"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("rows", "no rows")
                .is("engine", "in memory")
                .one_of(
                    "context",
                    [
                        "filter > over.partition_by",
                        "group_key > condition.value",
                        "group_key > over.partition_by",
                        "select > condition.value",
                        "select > over.partition_by",
                        "sort > condition.value",
                        "sort > over.partition_by",
                    ],
                ),
            "on a table of no rows, the in-memory engine does not check the count of `item` in \
             the value of a condition or in the partitions of a window there; the walk refuses \
             there too a known count that `item` does not take",
        )
        .saying("rule item-takes-one-value"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("rows", "no rows")
                .contains_one_of("context", ["condition.predicate"]),
            "the walk refuses a predicate that is not `Boolean` whatever the rows, and Polars \
             takes it on a table of no rows",
        )
        .saying("rule condition-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "filter > condition.value"),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars \
             takes the condition as a `Boolean`, and the call is not why it is refused",
        )
        .saying("rule filter-predicate-is-boolean")
        .shared(),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("rows", "no rows")
                .starts("context", "having"),
            "the walk refuses a `having` predicate that is not one `Boolean` per group whatever \
             the rows; a table of no rows has no group, and Polars takes the predicate there",
        )
        .saying_one_of(&[
            "rule having-gives-one-value",
            "rule having-casts-to-boolean",
        ]),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("rows", "no rows")
                .one_of("engine", ["streaming", "the one Polars picks"])
                .one_of(
                    "context",
                    [
                        "aggregate > over.partition_by",
                        "having > over.partition_by",
                    ],
                ),
            "the tables record on rows that Polars refuses a window partitioned by an \
             aggregation in the aggregates of a group by; the streaming engine does not refuse \
             such a window on a table of no rows, which has no group",
        )
        .saying("not allowed in aggregation context"),
    ]
}

#[test]
fn item_takes_one_value_as_polars_does() {
    item_receiver_verdicts().assert_agree(&known_of_item(), 1_000);
}

#[test]
fn item_takes_a_count_as_polars_does_in_every_context() {
    item_count_verdicts().assert_agree(&known_of_item_in_contexts(), 1_000);
}

#[test]
fn list_item_takes_one_value_of_each_sub_list_as_polars_does() {
    list_item_receiver_verdicts().assert_agree(&known_of_list_item(), 1_000);
}

#[test]
fn list_item_stands_in_every_context_as_polars_does() {
    list_item_context_verdicts().assert_agree(&known_of_list_item_in_contexts(), 1_000);
}

#[test]
fn list_item_refuses_what_is_no_list_as_polars_does() {
    list_item_of_no_list_verdicts().assert_agree(&[], 100);
}
