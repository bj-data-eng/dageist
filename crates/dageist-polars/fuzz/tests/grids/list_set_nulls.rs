//! The sets of two lists beside a null, held to Polars over a grid, both ways.
//!
//! `Expr.list.set_union`, `set_difference`, `set_intersection` and `set_symmetric_difference` meet
//! the lists of the receiver with the lists of `other`. Polars means to accept a null as either:
//! the documentation of the methods names no dtype or value they refuse, a null of a list is a null
//! of a list in a select, a filter, `with_columns` and a window of one group, and on a table with no
//! rows, and a set beside a list of nulls is a set. Where the null is one value that meets the lists
//! of many rows or groups, its kernel reads the validity of the one beside the validity of the many
//! and panics ("validity mask length must match the number of values"), in places and after calls
//! that its engine decides: a Polars bug (#292), which the worker reports as "Polars panicked" and
//! the walk does not refuse, as it models what Polars is meant to accept. This grid names the cells
//! where it panics, and holds every other cell to Polars both ways.
//!
//! What the grid crosses:
//!
//! - the side the null stands on, the receiver or the other list, beside a column of lists;
//! - the null: a literal with no dtype, one given the dtype `List(Int64)`, one cast to it, one
//!   whole-number null imploded (a list of one null), and a condition of nulls, on a literal, on an
//!   aggregate and on a column, with and without an `otherwise`; the controls beside them, a column
//!   of lists and a column of lists that are all null, which Polars takes at every place; and the
//!   values that panic as a null does and are no null (the chains that the review of this batch
//!   found, one value of a column made by a call that gives a wrong validity: `floordiv` and
//!   `truncdiv` of the first of a column of lists, its `diff` by 0 and a count made by `is_empty` of
//!   a typed null), which Polars means to accept as well, and `implode` of a typed null added to the
//!   first of a column, whose dtype the walk cannot tell (#237);
//! - the four methods;
//! - every place an expression stands: those of the tables, a window that does not join and one
//!   that does, a pivot's aggregate, the step `with_columns`, a group by with no key and a window
//!   over a key that is one value;
//! - what follows the call: nothing, `first`, `implode`, the sum and the greatest of the lengths, a
//!   sort and a test of the lengths, where the engine Polars chooses for a group by or a window
//!   runs a call it takes and panics on another. A place that needs a predicate is given the call
//!   tested as one, and one that needs a value for each group the same tested for every value.
//!
//! Polars is asked as a step, in the rows of a table of three and of a table of none. A cell is
//! agreed on where the walk and Polars both allow it with the dtype Polars gives, and a panic of
//! Polars where the walk allows is a `Known` line that names it as a Polars bug candidate.
//!
//! What the axes leave out, and why:
//!
//! - the dtype of the typed null is `List(Int64)`: the grid `list-set-null-classes` crosses every
//!   dtype word of a null typed in, and a typed null of every class, beside a receiver of every
//!   class at every place and the same four methods, with nothing after the call;
//! - the receiver and the other list are lists of whole numbers: what the elements are does not
//!   change what a validity of one beside the validity of many does, which `list-set-null-classes`
//!   holds, and the grids of the pairs cross every class beside every class;
//! - a null that is an `Array`, which the document holds no dtype of, and a list of structs, which
//!   the rule of the elements refuses first;
//! - a null that a call other than `cast` and `implode` keeps or makes (`shift`, `sort`, `replace`,
//!   an operator beside it and the like): the cell would hold the call that precedes the set and
//!   not the set, and Polars takes or panics on the null of one value the same wherever it comes
//!   from.

use dageist_catalog::allowed::{Context, Nested, Outer};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Verdicts};
use dageist_polars_fuzz::doc::{self, call, chain, column, many, named, then, whole};
use dageist_polars_fuzz::judge::{Case, Connections, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::Written;
use dageist_polars_fuzz::places;
use dageist_polars_fuzz::world::World;
use polars::prelude::{DataType, Series, df};
use serde_json::{Value, json};

use super::rolling::Stand;
use super::two_expressions::question as asked;

/// The method of the cell: one of the four sets of lists.
const SETS: [&str; 4] = [
    "Expr.list.set_union",
    "Expr.list.set_difference",
    "Expr.list.set_intersection",
    "Expr.list.set_symmetric_difference",
];

/// The dtype a null is given where it is typed, the one the column of lists has.
const LIST_OF_WHOLE_NUMBERS: &str = "List(Int64)";

/// The name of the column of lists that are all null, which the table of a cell holds beside the
/// world's.
const NULL_LISTS: &str = "z";

/// The side of the call a value stands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Receiver,
    Other,
}

/// What a condition is asked on: a value that is one, or a column that is many.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Predicate {
    /// A literal, `true`: one value.
    Literal,
    /// An aggregate, the sum of a column compared with a number: one value.
    Aggregate,
    /// A column compared with a number: a value for each row.
    Column,
}

impl Predicate {
    const fn words(self) -> &'static str {
        match self {
            Self::Literal => "a literal",
            Self::Aggregate => "an aggregate",
            Self::Column => "a column",
        }
    }

    /// The expression, which a pivot's aggregate reads from the values of its group.
    fn expression(self, pivot: bool) -> Value {
        let above_one = || call("Expr.gt", json!({ "other": whole(1) }));
        let (start, mut links) = if pivot {
            (
                chain(call("polars.element", json!({})), Vec::new()),
                vec![call("Expr.list.len", json!({}))],
            )
        } else {
            (column("n"), Vec::new())
        };
        match self {
            Self::Literal => Written::Flag(true).expression(None),
            Self::Aggregate => {
                links.push(call("Expr.sum", json!({})));
                links.push(above_one());
                then(start, links)
            }
            Self::Column => {
                links.push(above_one());
                then(start, links)
            }
        }
    }
}

/// What stands on that side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Given {
    /// A null literal that has no dtype.
    Untyped,
    /// A null literal given the dtype of a list of whole numbers.
    Typed,
    /// A null literal cast to the dtype of a list of whole numbers.
    Cast,
    /// A null whole number, imploded: a list of one null, which is no null.
    Imploded,
    /// A condition of typed nulls, on a predicate, with or without an `otherwise`.
    Condition(Predicate, bool),
    /// The first of a column of lists, divided by one with `floordiv`.
    FloorDivided,
    /// The first of a column of lists, divided by one with `truncdiv`.
    TruncDivided,
    /// The first of a column of lists, its difference by 0.
    DifferenceByNothing,
    /// The first of a column of lists, cut by a count that `is_empty` of a typed null makes.
    CutByAnEmptiness,
    /// A typed null imploded and added to the first of a column of numbers, cast to the lists.
    ImplodedNullAdded,
    /// A column of lists, the control that is no null.
    Lists,
    /// A column of lists, each of them null, which the rows say is.
    NullLists,
}

impl Given {
    /// The column the call reads where it reads one, the control's.
    fn column(self) -> Option<String> {
        match self {
            Self::Lists => Some(World::get().column(LIST_OF_WHOLE_NUMBERS).name.clone()),
            Self::NullLists => Some(NULL_LISTS.to_owned()),
            _ => None,
        }
    }

    /// Every form the grid crosses, with the label of the cell.
    fn all() -> Vec<(String, Self)> {
        let mut forms = vec![
            ("a null with no dtype".to_owned(), Self::Untyped),
            ("a null typed as a list".to_owned(), Self::Typed),
            ("a null cast to a list".to_owned(), Self::Cast),
            ("a null whole number imploded".to_owned(), Self::Imploded),
        ];
        for predicate in [Predicate::Literal, Predicate::Aggregate, Predicate::Column] {
            for (otherwise, words) in [(true, "a null and a null"), (false, "a null alone")] {
                forms.push((
                    format!("a condition on {}, {words}", predicate.words()),
                    Self::Condition(predicate, otherwise),
                ));
            }
        }
        forms.extend([
            (
                "the first of a column of lists, floordiv one".to_owned(),
                Self::FloorDivided,
            ),
            (
                "the first of a column of lists, truncdiv one".to_owned(),
                Self::TruncDivided,
            ),
            (
                "the first of a column of lists, diff by 0".to_owned(),
                Self::DifferenceByNothing,
            ),
            (
                "the first of a column of lists, list.head by is_empty of a typed null".to_owned(),
                Self::CutByAnEmptiness,
            ),
            (
                "an imploded typed null added to the first of a column".to_owned(),
                Self::ImplodedNullAdded,
            ),
            ("a column of lists".to_owned(), Self::Lists),
            (
                "a column of lists that are all null".to_owned(),
                Self::NullLists,
            ),
        ]);
        forms
    }
}

/// What follows the call of the set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tail {
    Nothing,
    First,
    Implode,
    TotalLength,
    LongestLength,
    Sort,
    Test,
}

impl Tail {
    const ALL: [(&'static str, Self); 7] = [
        ("nothing", Self::Nothing),
        ("first", Self::First),
        ("implode", Self::Implode),
        ("the sum of the lengths", Self::TotalLength),
        ("the greatest length", Self::LongestLength),
        ("sort", Self::Sort),
        ("a test of the lengths", Self::Test),
    ];

    fn links(self) -> Vec<Value> {
        let length = || call("Expr.list.len", json!({}));
        match self {
            Self::Nothing => Vec::new(),
            Self::First => vec![call("Expr.first", json!({}))],
            Self::Implode => vec![call("Expr.implode", json!({}))],
            Self::TotalLength => vec![length(), call("Expr.sum", json!({}))],
            Self::LongestLength => vec![length(), call("Expr.max", json!({}))],
            Self::Sort => vec![call("Expr.list.sort", json!({}))],
            Self::Test => vec![length(), call("Expr.gt", json!({ "other": whole(0) }))],
        }
    }
}

/// Where the call stands: a place of the framework's, or one of the three the grid adds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Where {
    Stand(Stand),
    /// The step `with_columns`.
    WithColumns,
    /// A group by that has no key.
    GroupWithNoKey,
    /// A window over a key that is one value, a literal.
    WindowOverOneValue,
}

/// One cell of the grid.
#[derive(Default)]
struct Point {
    side: Option<Side>,
    given: Option<Given>,
    method: Option<&'static str>,
    place: Option<Where>,
    tail: Option<Tail>,
}

/// A null literal typed as a list of whole numbers.
fn typed_null() -> Value {
    Written::Null.expression(Some(LIST_OF_WHOLE_NUMBERS))
}

/// A whole number typed in as `Int64`, which an operator is given as its other value.
fn typed_one() -> Value {
    Written::Integer(1).expression(Some("Int64"))
}

/// A null literal cast to a list of whole numbers.
fn cast_null() -> Value {
    then(
        Written::Null.expression(None),
        [call(
            "Expr.cast",
            json!({ "dtype": doc::dtype(LIST_OF_WHOLE_NUMBERS) }),
        )],
    )
}

/// The column of lists the world holds, which a pivot's aggregate reads as the values of its group.
fn lists(pivot: bool) -> Value {
    if pivot {
        chain(call("polars.element", json!({})), Vec::new())
    } else {
        column(&World::get().column(LIST_OF_WHOLE_NUMBERS).name)
    }
}

/// The first of the column of lists.
fn first_of_the_lists(pivot: bool) -> Value {
    then(lists(pivot), [call("Expr.first", json!({}))])
}

/// The first of a column of numbers, which a pivot's aggregate reads as the lengths of its lists.
fn first_of_the_numbers(pivot: bool) -> Value {
    let (start, mut links) = if pivot {
        (
            chain(call("polars.element", json!({})), Vec::new()),
            vec![call("Expr.list.len", json!({}))],
        )
    } else {
        (column("n"), Vec::new())
    };
    links.push(call("Expr.first", json!({})));
    then(start, links)
}

/// A condition whose values are typed nulls.
fn condition_of(predicate: Predicate, otherwise: bool, pivot: bool) -> Value {
    let mut links = vec![call("When.then", json!({ "statement": typed_null() }))];
    if otherwise {
        links.push(call("Then.otherwise", json!({ "statement": typed_null() })));
    }
    chain(
        call(
            "polars.when",
            json!({ "predicates": many(vec![predicate.expression(pivot)]) }),
        ),
        links,
    )
}

/// What a side is: a null, a value that is none, or the column the control reads.
fn side_of(given: Given, pivot: bool) -> Value {
    match given {
        Given::Untyped => Written::Null.expression(None),
        Given::Typed => typed_null(),
        Given::Cast => cast_null(),
        Given::Imploded => then(
            Written::Null.expression(Some("Int64")),
            [call("Expr.implode", json!({}))],
        ),
        Given::Condition(predicate, otherwise) => condition_of(predicate, otherwise, pivot),
        Given::FloorDivided => then(
            first_of_the_lists(pivot),
            [call("Expr.floordiv", json!({ "other": typed_one() }))],
        ),
        Given::TruncDivided => then(
            first_of_the_lists(pivot),
            [call("Expr.truncdiv", json!({ "other": typed_one() }))],
        ),
        Given::DifferenceByNothing => then(
            first_of_the_lists(pivot),
            [call("Expr.diff", json!({ "n": whole(0) }))],
        ),
        Given::CutByAnEmptiness => then(
            first_of_the_lists(pivot),
            [call(
                "Expr.list.head",
                json!({ "n": then(
                    typed_null(),
                    [call("Expr.is_empty", json!({ "ignore_nulls": doc::flag(true) }))],
                ) }),
            )],
        ),
        Given::ImplodedNullAdded => then(
            typed_null(),
            [
                call("Expr.implode", json!({})),
                call("Expr.add", json!({ "other": first_of_the_numbers(pivot) })),
                call(
                    "Expr.cast",
                    json!({ "dtype": doc::dtype(LIST_OF_WHOLE_NUMBERS) }),
                ),
            ],
        ),
        Given::Lists | Given::NullLists => match given.column() {
            Some(_) if pivot => lists(true),
            Some(name) => column(&name),
            None => unreachable!("a control reads a column"),
        },
    }
}

/// The call the cell asks, with what follows it, and whether the place holds a predicate.
fn held(point: &Point, place: Where) -> Result<Value, String> {
    let side = point.side.ok_or("no side")?;
    let given = point.given.ok_or("no null")?;
    let method = point.method.ok_or("no method")?;
    let tail = point.tail.ok_or("no tail")?;
    let pivot = place == Where::Stand(Stand::PivotAggregate);
    let nulled = side_of(given, pivot);
    // What stands on the other side is the column of lists the world holds, or the values of the
    // group in a pivot's aggregate.
    let list = side_of(Given::Lists, pivot);
    let (receiver, other) = match side {
        Side::Receiver => (nulled, list),
        Side::Other => (list, nulled),
    };
    let mut links = vec![call(method, json!({ "other": other }))];
    links.extend(tail.links());
    links.extend(predicate_links(place));
    Ok(then(receiver, links))
}

/// What a place that needs a predicate, or one value for each group, follows the call with.
fn predicate_links(place: Where) -> Vec<Value> {
    let Where::Stand(Stand::Context(context)) = place else {
        return Vec::new();
    };
    let tested = || call("Expr.is_not_null", json!({}));
    match (context.outer(), context.nested()) {
        (Outer::Having, None) => vec![tested(), call("Expr.all", json!({}))],
        (Outer::Filter | Outer::Having, _) | (_, Some(Nested::ConditionPredicate)) => {
            vec![tested()]
        }
        _ => Vec::new(),
    }
}

/// The table of the cell: the world's column of lists, and the column of lists that are all null.
fn working() -> polars::prelude::DataFrame {
    let mut working = World::get().of(&[LIST_OF_WHOLE_NUMBERS]);
    working
        .with_column(
            Series::full_null(
                NULL_LISTS.into(),
                working.height(),
                &DataType::List(Box::new(DataType::Int64)),
            )
            .into(),
        )
        .expect("a column of as many rows as the table");
    working
}

fn case_of(point: &Point) -> Result<Case, String> {
    let place = point.place.ok_or("no place")?;
    let held = held(point, place)?;
    let working = working();
    match place {
        Where::Stand(Stand::Context(context)) => places::at(context, held, working),
        Where::Stand(Stand::Window | Stand::WindowThatJoins) => {
            let mut over = json!({ "partition_by": many(vec![column("k")]) });
            if place == Where::Stand(Stand::WindowThatJoins) {
                over["mapping_strategy"] = json!({ "choice": "join" });
            }
            Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![then(held, [call("Expr.over", over)])]) }),
                working,
                Connections::new(),
            )
        }
        Where::Stand(Stand::PivotAggregate) => Case::of_step(
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["k"] },
                "on_columns": { "table": "on_k" },
                "index": { "columns": ["n"] },
                "values": { "columns": [pivot_values(point)] },
                "aggregate_function": held,
            }),
            working,
            Connections::new().table("on_k", df!("k" => ["a", "b"]).expect("the values")),
        ),
        Where::WithColumns => Case::of_step(
            "LazyFrame.with_columns",
            json!({ "exprs": many(vec![held]) }),
            working,
            Connections::new(),
        ),
        Where::GroupWithNoKey => Case::of_grouping(
            json!({}),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "named_aggs": named(vec![("out", held)]) }),
            )],
            working,
            Connections::new(),
        ),
        Where::WindowOverOneValue => Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![then(
                held,
                [call("Expr.over", json!({ "partition_by": many(vec![typed_one()]) }))],
            )]) }),
            working,
            Connections::new(),
        ),
    }
}

/// The column a pivot's aggregate reads the values of: the one the control reads, or the column of
/// lists.
fn pivot_values(point: &Point) -> String {
    point
        .given
        .and_then(Given::column)
        .unwrap_or_else(|| World::get().column(LIST_OF_WHOLE_NUMBERS).name.clone())
}

fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let case = case_of(point);
    let select = point.place == Some(Where::Stand(Stand::Context(Context::step(Outer::Select))));
    let held_to_polars = case
        .as_ref()
        .ok()
        .filter(|_| select)
        .map(dageist_polars_fuzz::judge::exact_end_dtype_difference);
    let judged = question.judge(case);
    match (judged.outcome(), held_to_polars.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

fn places_of_the_cell() -> Choices<Where> {
    Stand::axis("place").map(Where::Stand).and(Choices::of(
        "place",
        [
            ("with_columns", Where::WithColumns),
            ("group by with no key", Where::GroupWithNoKey),
            ("window over one value", Where::WindowOverOneValue),
        ],
    ))
}

fn set_nulls_grid() -> Verdicts<Outcome> {
    let question = asked();
    Grid::<Point>::new("list-set-nulls")
        .axis(
            Choices::of(
                "side",
                [("receiver", Side::Receiver), ("other", Side::Other)],
            ),
            |point, side| point.side = Some(*side),
        )
        .axis(Choices::of("null", Given::all()), |point, given| {
            point.given = Some(*given);
        })
        .axis(
            Choices::of("method", SETS.map(|set| (set, set))),
            |point, method| point.method = Some(method),
        )
        .axis(places_of_the_cell(), |point, place| {
            point.place = Some(*place);
        })
        .axis(Choices::of("tail", Tail::ALL), |point, tail| {
            point.tail = Some(*tail);
        })
        .judge(|point| judged(point, &question))
}

/// What the grid leaves to a `Known` line.
fn known() -> Vec<Known<Kind>> {
    Vec::new()
}

#[test]
fn a_set_of_lists_beside_a_null_is_what_polars_says_at_every_place_and_after_every_call() {
    set_nulls_grid().assert_agree(&known(), 10_000);
}
