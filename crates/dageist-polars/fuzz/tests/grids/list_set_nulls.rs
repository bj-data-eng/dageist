//! The grid of this file holds the set operations of two lists, beside a null, to Polars. It checks
//! that the walk and Polars both allow or both refuse the step of each cell.
//!
//! `Expr.list.set_union`, `set_difference`, `set_intersection` and `set_symmetric_difference`
//! combine the lists of the receiver with the lists of `other`. Polars means to accept a null as
//! either: the documentation of the methods names no dtype or value they refuse, a null of a list
//! is a null of a list in a select, a filter, `with_columns` and a window of one group, and on a
//! table with no rows, and a set beside a list of nulls is a set. Where the null is a scalar beside
//! the lists of many rows or groups, its kernel reads the validity of the scalar beside the
//! validity of those lists and panics ("validity mask length must match the number of values"), in
//! contexts and after calls that its engine decides: a Polars bug (#292), which the worker reports
//! as "Polars panicked" and the walk does not refuse, as it models what Polars is meant to accept.
//! This grid names the cells where it panics, and holds every other cell to Polars both ways.
//!
//! What the grid crosses:
//!
//! - the side the null stands on, the receiver or the other list, beside a column of lists;
//! - the null: a literal without an explicit dtype, one given the dtype `List(Int64)`, one cast to
//!   it, one integer null imploded (a list of one null), and a condition of nulls, on a literal, on
//!   an aggregate and on a column, with and without an `otherwise`; the controls beside them, a
//!   column of lists and a column of lists that are all null, which Polars takes in every context;
//!   and the values that panic as a null does and are no null (the expressions that the review of
//!   this batch found, a scalar of a column made by a call that gives a wrong validity: `floordiv`
//!   and `truncdiv` of the first of a column of lists, its `diff` by 0 and a count made by
//!   `is_empty` of a null with an explicit dtype), which Polars means to accept as well, and
//!   `implode` of a null with an explicit dtype added to the first of a column, whose dtype the
//!   walk cannot tell (#237);
//! - the four methods;
//! - every context: those of the tables, a window that does not join and one that does, a pivot's
//!   aggregate, the step `with_columns`, a group by with no key and a window over a key that is a
//!   scalar;
//! - what follows the call: no call, `first`, `implode`, the sum and the greatest of the lengths, a
//!   sort and a test of the lengths, where the engine Polars chooses for a group by or a window
//!   executes a call it takes and panics on another. A context that needs a predicate is given the
//!   call tested as one, and one that needs one value per group the same tested for every value.
//!
//! Polars is asked as a step, on a table of three rows and on an empty table. A cell is agreed on
//! where the walk and Polars both allow it with the dtype Polars gives, and a panic of Polars where
//! the walk allows is a `Known` line that names it as a Polars bug candidate.
//!
//! What the axes leave out, and why:
//!
//! - the explicit dtype of the null is `List(Int64)`: the grid `list-set-null-classes` crosses
//!   every dtype word of a null literal, and a null with the explicit dtype of every class, beside
//!   a receiver of every class in every context and the same four methods, with no call after the
//!   call;
//! - the receiver and the other list are lists of integers: what the elements are does not change
//!   what the validity of a scalar beside the validity of many lists does, which
//!   `list-set-null-classes` holds, and the grids of the pairs cross every class beside every
//!   class;
//! - a null that is an `Array`, which the document holds no dtype of, and a list of structs, which
//!   the rule of the elements refuses first;
//! - a null that a call other than `cast` and `implode` keeps or makes (`shift`, `sort`, `replace`,
//!   an operator beside it and the like): the cell would hold the call that precedes the set and
//!   not the set, and Polars takes or panics on the null of a scalar the same wherever it comes
//!   from.

use dageist_catalog::allowed::{Context, Nested, Outer};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{
    self, call, column, expression_from, integer_literal, many, named, then,
};
use dageist_polars_fuzz::judge::{Case, Connections, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::Written;
use dageist_polars_fuzz::world::World;
use polars::prelude::{DataType, Series, df};
use serde_json::{Value, json};

use super::rolling::ExpressionContext;
use super::two_expressions::question as asked;

/// The method of the cell: one of the four sets of lists.
const SETS: [&str; 4] = [
    "Expr.list.set_union",
    "Expr.list.set_difference",
    "Expr.list.set_intersection",
    "Expr.list.set_symmetric_difference",
];

/// The explicit dtype a null is given, the one the column of lists has.
const LIST_OF_INT64: &str = "List(Int64)";

/// The name of the column of lists that are all null, which the table of a cell holds beside the
/// world's.
const NULL_LISTS: &str = "z";

/// The side of the call a value stands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Receiver,
    Other,
}

/// What a condition is asked on: a scalar, or a column with one value per row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Predicate {
    /// A literal, `true`: a scalar.
    Literal,
    /// An aggregate, the sum of a column compared with a numeric literal: a scalar.
    Aggregate,
    /// A column compared with a numeric literal: one value per row.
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
        let above_one = || call("Expr.gt", json!({ "other": integer_literal(1) }));
        let (root, mut methods) = if pivot {
            (
                expression_from(call("polars.element", json!({})), Vec::new()),
                vec![call("Expr.list.len", json!({}))],
            )
        } else {
            (column("n"), Vec::new())
        };
        match self {
            Self::Literal => Written::Boolean(true).expression(None),
            Self::Aggregate => {
                methods.push(call("Expr.sum", json!({})));
                methods.push(above_one());
                then(root, methods)
            }
            Self::Column => {
                methods.push(above_one());
                then(root, methods)
            }
        }
    }
}

/// What stands on that side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Given {
    /// A null literal without an explicit dtype.
    NullWithoutDtype,
    /// A null literal given the dtype of a list of integers.
    NullWithDtype,
    /// A null literal cast to the dtype of a list of integers.
    Cast,
    /// A null integer, imploded: a list of one null, which is no null.
    Imploded,
    /// A condition of nulls with an explicit dtype, on a predicate, with or without an `otherwise`.
    Condition(Predicate, bool),
    /// The first of a column of lists, divided by one with `floordiv`.
    FloorDivided,
    /// The first of a column of lists, divided by one with `truncdiv`.
    TruncDivided,
    /// The first of a column of lists, its difference by 0.
    DiffByZero,
    /// The first of a column of lists, its `list.head` of a count that `is_empty` of a null with an
    /// explicit dtype makes.
    ListHeadByIsEmpty,
    /// A null with an explicit dtype, imploded and added to the first of a column of integers, cast
    /// to the lists.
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
            Self::Lists => Some(World::get().column(LIST_OF_INT64).name.clone()),
            Self::NullLists => Some(NULL_LISTS.to_owned()),
            _ => None,
        }
    }

    /// Every form the grid crosses, with the label of the cell.
    fn all() -> Vec<(String, Self)> {
        let mut forms = vec![
            (
                "a null without an explicit dtype".to_owned(),
                Self::NullWithoutDtype,
            ),
            (
                "a null with an explicit list dtype".to_owned(),
                Self::NullWithDtype,
            ),
            ("a null cast to a list".to_owned(), Self::Cast),
            ("a null integer imploded".to_owned(), Self::Imploded),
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
                Self::DiffByZero,
            ),
            (
                "the first of a column of lists, list.head by is_empty of a null with an explicit \
                dtype"
                    .to_owned(),
                Self::ListHeadByIsEmpty,
            ),
            (
                "an imploded null with an explicit dtype added to the first of a column".to_owned(),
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

    fn methods(self) -> Vec<Value> {
        let length = || call("Expr.list.len", json!({}));
        match self {
            Self::Nothing => Vec::new(),
            Self::First => vec![call("Expr.first", json!({}))],
            Self::Implode => vec![call("Expr.implode", json!({}))],
            Self::TotalLength => vec![length(), call("Expr.sum", json!({}))],
            Self::LongestLength => vec![length(), call("Expr.max", json!({}))],
            Self::Sort => vec![call("Expr.list.sort", json!({}))],
            Self::Test => vec![
                length(),
                call("Expr.gt", json!({ "other": integer_literal(0) })),
            ],
        }
    }
}

/// Where the call stands: a context of the framework's, or one of the three the grid adds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CallContext {
    ExpressionContext(ExpressionContext),
    /// The step `with_columns`.
    WithColumns,
    /// A group by that has no key.
    GroupWithNoKey,
    /// A window over a key that is a scalar, a literal.
    WindowOverAScalar,
}

/// One cell of the grid.
#[derive(Default)]
struct Point {
    side: Option<Side>,
    given: Option<Given>,
    method: Option<&'static str>,
    context: Option<CallContext>,
    tail: Option<Tail>,
}

/// A null literal given the dtype of a list of integers.
fn null_with_dtype() -> Value {
    Written::Null.expression(Some(LIST_OF_INT64))
}

/// An integer literal of the dtype `Int64`, which an operator is given as its other value.
fn int64_one() -> Value {
    Written::Integer(1).expression(Some("Int64"))
}

/// A null literal cast to a list of integers.
fn cast_null() -> Value {
    then(
        Written::Null.expression(None),
        [call(
            "Expr.cast",
            json!({ "dtype": doc::dtype(LIST_OF_INT64) }),
        )],
    )
}

/// The column of lists the world holds, which a pivot's aggregate reads as the values of its group.
fn lists(pivot: bool) -> Value {
    if pivot {
        expression_from(call("polars.element", json!({})), Vec::new())
    } else {
        column(&World::get().column(LIST_OF_INT64).name)
    }
}

/// The first of the column of lists.
fn first_of_the_lists(pivot: bool) -> Value {
    then(lists(pivot), [call("Expr.first", json!({}))])
}

/// The first of a column of integers, which a pivot's aggregate reads as the lengths of its lists.
fn first_of_the_integers(pivot: bool) -> Value {
    let (root, mut methods) = if pivot {
        (
            expression_from(call("polars.element", json!({})), Vec::new()),
            vec![call("Expr.list.len", json!({}))],
        )
    } else {
        (column("n"), Vec::new())
    };
    methods.push(call("Expr.first", json!({})));
    then(root, methods)
}

/// A condition whose values are nulls with an explicit dtype.
fn condition_of(predicate: Predicate, otherwise: bool, pivot: bool) -> Value {
    let mut methods = vec![call("When.then", json!({ "statement": null_with_dtype() }))];
    if otherwise {
        methods.push(call(
            "Then.otherwise",
            json!({ "statement": null_with_dtype() }),
        ));
    }
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![predicate.expression(pivot)]) }),
        ),
        methods,
    )
}

/// What a side is: a null, a value that is no null, or the column the control reads.
fn side_of(given: Given, pivot: bool) -> Value {
    match given {
        Given::NullWithoutDtype => Written::Null.expression(None),
        Given::NullWithDtype => null_with_dtype(),
        Given::Cast => cast_null(),
        Given::Imploded => then(
            Written::Null.expression(Some("Int64")),
            [call("Expr.implode", json!({}))],
        ),
        Given::Condition(predicate, otherwise) => condition_of(predicate, otherwise, pivot),
        Given::FloorDivided => then(
            first_of_the_lists(pivot),
            [call("Expr.floordiv", json!({ "other": int64_one() }))],
        ),
        Given::TruncDivided => then(
            first_of_the_lists(pivot),
            [call("Expr.truncdiv", json!({ "other": int64_one() }))],
        ),
        Given::DiffByZero => then(
            first_of_the_lists(pivot),
            [call("Expr.diff", json!({ "n": integer_literal(0) }))],
        ),
        Given::ListHeadByIsEmpty => then(
            first_of_the_lists(pivot),
            [call(
                "Expr.list.head",
                json!({ "n": then(
                    null_with_dtype(),
                    [call("Expr.is_empty", json!({ "ignore_nulls": doc::boolean(true) }))],
                ) }),
            )],
        ),
        Given::ImplodedNullAdded => then(
            null_with_dtype(),
            [
                call("Expr.implode", json!({})),
                call("Expr.add", json!({ "other": first_of_the_integers(pivot) })),
                call("Expr.cast", json!({ "dtype": doc::dtype(LIST_OF_INT64) })),
            ],
        ),
        Given::Lists | Given::NullLists => match given.column() {
            Some(_) if pivot => lists(true),
            Some(name) => column(&name),
            None => unreachable!("a control reads a column"),
        },
    }
}

/// The call the cell asks, with what follows it, and whether the context holds a predicate.
fn held(point: &Point, context: CallContext) -> Result<Value, String> {
    let side = point.side.ok_or("no side")?;
    let given = point.given.ok_or("no null")?;
    let method = point.method.ok_or("no method")?;
    let tail = point.tail.ok_or("no tail")?;
    let pivot = context == CallContext::ExpressionContext(ExpressionContext::PivotAggregate);
    let nulled = side_of(given, pivot);
    // What stands on the other side is the column of lists the world holds, or the values of the
    // group in a pivot's aggregate.
    let list = side_of(Given::Lists, pivot);
    let (receiver, other) = match side {
        Side::Receiver => (nulled, list),
        Side::Other => (list, nulled),
    };
    let mut methods = vec![call(method, json!({ "other": other }))];
    methods.extend(tail.methods());
    methods.extend(predicate_methods(context));
    Ok(then(receiver, methods))
}

/// What a context that needs a predicate, or one value per group, follows the call with.
fn predicate_methods(context: CallContext) -> Vec<Value> {
    let CallContext::ExpressionContext(ExpressionContext::Context(context)) = context else {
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
    let mut working = World::get().of(&[LIST_OF_INT64]);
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
    let context = point.context.ok_or("no context")?;
    let held = held(point, context)?;
    let working = working();
    match context {
        CallContext::ExpressionContext(ExpressionContext::Context(context)) => {
            contexts::at(context, held, working)
        }
        CallContext::ExpressionContext(
            ExpressionContext::Window | ExpressionContext::WindowThatJoins,
        ) => {
            let mut over = json!({ "partition_by": many(vec![column("k")]) });
            if context == CallContext::ExpressionContext(ExpressionContext::WindowThatJoins) {
                over["mapping_strategy"] = json!({ "choice": "join" });
            }
            Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![then(held, [call("Expr.over", over)])]) }),
                working,
                Connections::new(),
            )
        }
        CallContext::ExpressionContext(ExpressionContext::PivotAggregate) => Case::of_step(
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
        CallContext::WithColumns => Case::of_step(
            "LazyFrame.with_columns",
            json!({ "exprs": many(vec![held]) }),
            working,
            Connections::new(),
        ),
        CallContext::GroupWithNoKey => Case::of_grouping(
            json!({}),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "named_aggs": named(vec![("out", held)]) }),
            )],
            working,
            Connections::new(),
        ),
        CallContext::WindowOverAScalar => Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![then(
                held,
                [call("Expr.over", json!({ "partition_by": many(vec![int64_one()]) }))],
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
        .unwrap_or_else(|| World::get().column(LIST_OF_INT64).name.clone())
}

fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let case = case_of(point);
    let select = point.context
        == Some(CallContext::ExpressionContext(ExpressionContext::Context(
            Context::step(Outer::Select),
        )));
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

fn contexts_of_the_cell() -> Choices<CallContext> {
    ExpressionContext::axis("context")
        .map(CallContext::ExpressionContext)
        .and(Choices::of(
            "context",
            [
                ("with_columns", CallContext::WithColumns),
                ("group by with no key", CallContext::GroupWithNoKey),
                ("window over a scalar", CallContext::WindowOverAScalar),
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
        .axis(contexts_of_the_cell(), |point, context| {
            point.context = Some(*context);
        })
        .axis(Choices::of("tail", Tail::ALL), |point, tail| {
            point.tail = Some(*tail);
        })
        .judge(|point| judged(point, &question))
}

/// The labels of the nulls the grid crosses that are a scalar: a literal without an explicit dtype,
/// one with an explicit dtype and one cast, and the conditions whose predicate is a literal or an
/// aggregate.
fn scalar_nulls() -> Vec<String> {
    Given::all()
        .into_iter()
        .filter(|(_, given)| {
            matches!(
                given,
                Given::NullWithoutDtype
                    | Given::NullWithDtype
                    | Given::Cast
                    | Given::Condition(Predicate::Literal | Predicate::Aggregate, _)
            )
        })
        .map(|(label, _)| label)
        .collect()
}

/// What the grid leaves to a `Known` line.
fn known() -> Vec<Known<Kind>> {
    let mut scalar = scalar_nulls();
    scalar.push("the first of a column of lists, diff by 0".to_owned());
    let at_then: Vec<String> = Given::all()
        .into_iter()
        .filter(|(_, given)| matches!(given, Given::Condition(_, false)))
        .map(|(label, _)| label)
        .collect();
    vec![
        // The Polars bug candidates: the walk models what Polars is meant to accept, which is a set
        // beside a null of a scalar and beside the values that make a validity of the wrong length.
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().one_of("null", scalar),
            "Polars means to accept a set beside a null or a value that is no list of its rows, \
             and its kernel reads the validity of the scalar beside the validity of the lists \
             of many rows or groups and panics, in the contexts and after the calls its engines \
             decide (a Polars bug candidate, #292)",
        )
        .saying_one_of(&[
            "validity mask length must match the number of values",
            "assertion `left == right` failed",
        ]),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .one_of(
                    "null",
                    [
                        "a condition on a column, a null and a null",
                        "a condition on a column, a null alone",
                    ],
                )
                .is("context", "window over a scalar")
                .is("tail", "first"),
            "Polars means to accept a set beside one null per row, and in a window over a scalar, \
             which makes one group of the table, its kernel panics on the validity of the lists of the \
             group once `first` follows the call (a Polars bug candidate, #292)",
        )
        .saying("assertion `left == right` failed"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().one_of(
                "null",
                [
                    "the first of a column of lists, floordiv one",
                    "the first of a column of lists, truncdiv one",
                ],
            ),
            "`floordiv` and `truncdiv` of the first of a column of lists by an integer run alone \
             in every context, and beside a set Polars panics on an assertion about lengths in the \
             contexts and after the calls its engines decide, its in-memory engine in more of them \
             than its streaming engine (a Polars bug candidate, #292)",
        )
        .saying("assertion `left == right` failed"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().is(
                "null",
                "the first of a column of lists, list.head by is_empty of a null with an explicit \
                dtype",
            ),
            "Polars means to accept a count that is the `is_empty` of a null with an explicit \
             dtype, which it takes in a select and panics on in a group by and a window (`entered \
             unreachable code`), where a count that reads a column and a literal run in all three \
             (a Polars bug candidate, #292)",
        )
        .saying("entered unreachable code"),
        // What the walk cannot tell or refuses of the contexts and calls around the set.
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("side", "receiver").one_of("null", at_then),
            "the walk allows a method only after a condition that is ended, where Polars takes one left \
             at its `then`: stricter by design",
        )
        .saying("cannot follow `then`"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("tail", "implode"),
            "the walk gives what `implode` makes of a list, a list of lists, no dtype to follow into a \
             window, a condition or a predicate, where Polars settles it (#237)",
        )
        .saying("is not known"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("null", "an imploded null with an explicit dtype added to the first \
                of a column"),
            "`implode` of a null list with an explicit dtype is a list of lists, which the tables \
             have no class for, so the walk gives no dtype to what an operator makes of it, where \
             Polars settles it (#237)",
        )
        .saying("the dtype of the expression before `Expr.add` is not known"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new().is(
                "null",
                "an imploded null with an explicit dtype added to the first of a column",
            ),
            "the walk gives no dtype to what an operator makes of an imploded null, and Polars \
             panics where it adds a list of one row that holds a single null to a longer column \
             (#827)",
        )
        .saying("called `Option::unwrap()` on a `None` value"),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("null", "a null cast to a list"),
            "the walk does not know the dtype of a null cast to a list, and thus its supertype \
             with the other list, where Polars settles it (#228)",
        )
        .saying("is not known"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "filter > condition.value"),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars takes \
             the condition as a Boolean, and the call is not why it is refused",
        )
        .saying("rule filter-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "pivot aggregate"),
            "the tables measure a set method in a pivot's aggregate beside a null, as a group has \
             no other column, and Polars' kernel asserts that the one null is as many as the \
             three values of the group and panics, and the walk keeps the refusal the tables \
             record: the data decide whether the two lists are as many, and Polars panics where \
             they are not (#826)",
        )
        .saying("Polars panicked"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of(
                    "null",
                    [
                        "a null integer imploded",
                        "the first of a column of lists, diff by 0",
                    ],
                )
                .one_of(
                    "context",
                    [
                        "aggregate > over.order_by",
                        "aggregate > over.partition_by",
                        "join_left",
                    ],
                ),
            "`diff` and `implode` are not elementwise, so the tables refuse them as the key of a window \
             in an aggregate and of a join where Polars takes the value of a list: stricter by design",
        )
        .saying_one_of(&["non-elementwise", "must be elementwise"]),
    ]
}

#[test]
fn a_set_of_lists_beside_a_null_is_what_polars_says_in_every_context_and_after_every_call() {
    set_nulls_grid().assert_agree(&known(), 10_000);
}
