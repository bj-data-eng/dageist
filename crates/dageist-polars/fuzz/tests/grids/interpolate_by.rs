//! The grids of this file hold to Polars `Expr.interpolate_by`. They check that the walk and Polars
//! both allow or both refuse the step of each cell, and that they give it the same dtype, with its
//! unit, its zone, its width and its precision.
//!
//! Python reads `by` as an expression, so that a string names a column and a number is a literal,
//! and builds the call as the native method. Polars refuses at execution, in this order: a `by` of
//! another length than the values, a dtype of the values or of `by` that it does not take, and a
//! null in `by` where the values hold a null beside a value. The walk holds the length by the rule
//! `key-matches-the-values` and the dtypes by the tables, and leaves a null to Polars.
//!
//! What the grids cross:
//!
//! - a column of every class and dtype of the world as the values and as `by`, on three rows with a
//!   null among the values, with a null in `by`, with a null in each, with neither and with the
//!   values all null, and on no rows, in a `select`, in each engine of Polars;
//! - `by` as a column, its first value, a literal, its first 0 and 1 rows, sorted, reversed and a
//!   running count, beside the values as a column or its first value, on tables of a null among the
//!   values, of a null among `by`, of a null in each, of one row and of none, in every context, in
//!   each engine.
//!
//! What the axes leave out, and why, each on its axis: the pivot's aggregate, whose root is
//! `element()`, and a join's right key.

use dageist_catalog::allowed::Context;
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::axes::engines;
use dageist_polars_fuzz::contexts::{at_with, contexts};
use dageist_polars_fuzz::doc::{self, call, column, column_then, then};
use dageist_polars_fuzz::judge::{Depth, Kind, Outcome, Question, exact_end_dtype_difference};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataFrame, Engine, IdxCa, IdxSize, NamedFrom, PlSmallStr, Series};
use serde_json::{Value, json};

const INTERPOLATE_BY: &str = "Expr.interpolate_by";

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
    let built = || at_with(context, expression.clone(), table.clone(), other_of(table));
    let judged = question().on(engine).judge(built());
    if !matches!(judged.outcome(), Outcome::BothAllow) {
        return judged;
    }
    match built().ok().as_ref().and_then(exact_end_dtype_difference) {
        Some(words) => Judged::new(Outcome::DtypeDiffers(words)).decided_by("the dtypes"),
        None => judged,
    }
}

/// Which of the three rows of the world's columns, a value, a null and a value, the values and `by`
/// hold.
#[derive(Debug, Clone, Copy)]
struct Rows {
    values: &'static [IdxSize],
    by: &'static [IdxSize],
}

const NULL_IN_VALUES: (&str, Rows) = (
    "a null among the values",
    Rows {
        values: &[0, 1, 2],
        by: &[0, 0, 2],
    },
);
const NULL_IN_BY: (&str, Rows) = (
    "a null in by",
    Rows {
        values: &[0, 0, 2],
        by: &[0, 1, 2],
    },
);
const NULL_IN_EACH: (&str, Rows) = (
    "a null in each",
    Rows {
        values: &[0, 1, 2],
        by: &[0, 1, 2],
    },
);
const NO_NULL: (&str, Rows) = (
    "no null",
    Rows {
        values: &[0, 0, 2],
        by: &[0, 0, 2],
    },
);
const ALL_VALUES_NULL: (&str, Rows) = (
    "the values all null, a null in by",
    Rows {
        values: &[1, 1, 1],
        by: &[0, 1, 2],
    },
);
const ONE_ROW: (&str, Rows) = (
    "one row",
    Rows {
        values: &[0],
        by: &[0],
    },
);
const NO_ROWS: (&str, Rows) = (
    "no rows",
    Rows {
        values: &[],
        by: &[],
    },
);

/// The column of `values` of the world at `rows`, named `name`.
fn taken(column: &Column, rows: &[IdxSize], name: &str) -> Series {
    World::get()
        .frame()
        .column(&column.name)
        .expect("the column")
        .as_materialized_series()
        .take(&IdxCa::new("rows".into(), rows))
        .expect("rows of the column")
        .with_name(name.into())
}

/// The table of a cell: the values `v`, `b` the key, and the helpers of the world.
fn table(values: &Column, by: &Column, rows: Rows) -> DataFrame {
    let helpers = World::get()
        .of(&[])
        .take(&IdxCa::new("rows".into(), rows.values))
        .expect("rows of the helpers");
    let mut columns = vec![
        taken(values, rows.values, "v").into(),
        taken(by, rows.by, "b").into(),
    ];
    columns.extend(helpers.columns().iter().cloned());
    DataFrame::new(rows.values.len(), columns).expect("columns of one height")
}

fn interpolate_by(by: Value) -> Value {
    call(INTERPOLATE_BY, json!({ "by": by }))
}

#[derive(Default, Clone)]
struct OfBy {
    values: Option<Column>,
    by: Option<Column>,
    value_form: Option<ValueForm>,
    by_form: Option<ByForm>,
    rows: Option<Rows>,
    context: Option<Context>,
    engine: Option<Engine>,
}

impl OfBy {
    fn table(&self) -> DataFrame {
        table(
            self.values.as_ref().expect("the values"),
            self.by.as_ref().expect("by"),
            self.rows.expect("rows"),
        )
    }
}

fn dtype_verdicts() -> Verdicts<Outcome> {
    Grid::<OfBy>::new("interpolate-by-dtypes")
        .axis(World::get().columns("values"), |point, column| {
            point.values = Some(column.clone());
        })
        .axis(World::get().columns("by"), |point, column| {
            point.by = Some(column.clone());
        })
        .axis(
            Choices::of(
                "rows",
                [
                    NULL_IN_VALUES,
                    NULL_IN_BY,
                    NULL_IN_EACH,
                    NO_NULL,
                    NO_ROWS,
                    ALL_VALUES_NULL,
                ],
            ),
            |point, rows| point.rows = Some(*rows),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            judged(
                Context::from_name("select").expect("a context"),
                column_then("v", vec![interpolate_by(column("b"))]),
                &point.table(),
                point.engine.expect("an engine"),
            )
        })
}

/// What the values are.
#[derive(Debug, Clone, Copy)]
enum ValueForm {
    Column,
    First,
}

/// What `by` is.
#[derive(Debug, Clone, Copy)]
enum ByForm {
    Column,
    First,
    Literal,
    Head(i64),
    Sorted,
    Reversed,
    Count,
}

impl ByForm {
    fn expression(self) -> Value {
        let after = |entry: &str, arguments: Value| column_then("b", vec![call(entry, arguments)]);
        match self {
            Self::Column => column("b"),
            Self::First => after("Expr.first", json!({})),
            Self::Literal => doc::integer_literal(1),
            Self::Head(count) => after("Expr.head", json!({ "n": doc::integer_literal(count) })),
            Self::Sorted => after("Expr.sort", json!({})),
            Self::Reversed => after("Expr.reverse", json!({})),
            Self::Count => after("Expr.cum_count", json!({})),
        }
    }
}

fn form_verdicts() -> Verdicts<Outcome> {
    Grid::<OfBy>::new("interpolate-by-keys")
        .axis(
            World::get().columns("values").keep_unless(|label, _| {
                (!matches!(label, "Int64" | "Float32")).then(|| {
                    "the grid of the dtypes crosses every dtype; these hold each float dtype the \
                     call gives"
                        .to_owned()
                })
            }),
            |point, column| point.values = Some(column.clone()),
        )
        .axis(
            World::get().columns("by").keep_unless(|label, _| {
                (!matches!(label, "Int64" | "Float64" | "Date" | "Datetime")).then(|| {
                    "the grid of the dtypes crosses every dtype; these are one of each kind of key \
                     Polars takes"
                        .to_owned()
                })
            }),
            |point, column| point.by = Some(column.clone()),
        )
        .axis(
            Choices::of(
                "value form",
                [
                    ("column", ValueForm::Column),
                    ("first value", ValueForm::First),
                ],
            ),
            |point, form| point.value_form = Some(*form),
        )
        .axis(
            Choices::of(
                "by form",
                [
                    ("column", ByForm::Column),
                    ("first value", ByForm::First),
                    ("literal", ByForm::Literal),
                    ("head(0)", ByForm::Head(0)),
                    ("head(1)", ByForm::Head(1)),
                    ("sorted", ByForm::Sorted),
                    ("reversed", ByForm::Reversed),
                    ("running count", ByForm::Count),
                ],
            ),
            |point, form| point.by_form = Some(*form),
        )
        .axis(
            Choices::of(
                "rows",
                [NULL_IN_VALUES, NULL_IN_BY, NULL_IN_EACH, ONE_ROW, NO_ROWS],
            ),
            |point, rows| point.rows = Some(*rows),
        )
        .axis(contexts("context"), |point, context| {
            point.context = Some(*context);
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| {
            let values = match point.value_form.expect("a value form") {
                ValueForm::Column => column("v"),
                ValueForm::First => column_then("v", vec![call("Expr.first", json!({}))]),
            };
            let by = point.by_form.expect("a by form").expression();
            judged(
                point.context.expect("a context"),
                then(values, [interpolate_by(by)]),
                &point.table(),
                point.engine.expect("an engine"),
            )
        })
}

/// The words of the rule of the key's length.
const LENGTH_RULE: &str = "rule key-matches-the-values";

/// The refusal that the rows decide, on the table of a null beside a value in the values and in
/// `by`.
fn known_of_a_null_in_each() -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        Pattern::new().is("rows", "a null in each"),
        "the values hold a null beside a value and `by` holds one, which Polars refuses at \
         execution; the rows decide it, which the walk leaves to Polars",
    )
    .saying("null values in `by` column are not yet supported")
}

/// What the grid of the keys does not agree on.
fn known_of_the_keys() -> Vec<Known<Kind>> {
    vec![
        known_of_a_null_in_each(),
        Known::new(
            Kind::CannotTellPolarsAllows,
            Pattern::new().is("by form", "literal"),
            "the walk leaves a numeric literal without an explicit dtype not known (#227), so that \
             it cannot tell what a call of such a key gives, which Polars takes where the values \
             are as many as the key, or are not evaluated",
        )
        .saying("the dtype of an argument of `Expr.interpolate_by` is not known"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("rows", "no rows"),
            "on a table of no rows the lengths of the values and of `by` are equal where each is \
             none, and Polars refuses no group or window there; the walk holds the lengths there \
             too",
        )
        .saying(LENGTH_RULE),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("rows", "one row"),
            "on a table of one row a column, a value and a first value are one value each, by \
             chance, which Polars takes; the walk takes a table to have more rows than one (#232)",
        )
        .saying(LENGTH_RULE),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("value form", "first value")
                .is("by form", "head(1)")
                .one_of(
                    "rows",
                    ["a null among the values", "a null in by", "a null in each"],
                ),
            "`head(1)` of a column of rows is one value, as the first value is, which the walk \
             says as a count that the data decide: stricter by design (#232)",
        )
        .saying(LENGTH_RULE),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("value form", "first value")
                .one_of("by form", ["first value", "literal"])
                .one_of(
                    "context",
                    ["aggregate > over.order_by", "having > over.order_by"],
                ),
            "of the first value of the values and a key of one value, the call is a scalar, which \
             Polars takes as the order of a window in the aggregates of a group by; the tables \
             measured the call of columns, which Polars refuses there",
        )
        .saying("window expression with non-elementwise `partition_by` or `order_by`"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("value form", "first value")
                .one_of("by form", ["first value", "literal"])
                .is("context", "join_left"),
            "of the first value of the values and a key of one value, the call is a scalar, which \
             Polars takes as a join's key; the tables measured the call of columns, which is no \
             elementwise key",
        )
        .saying("all join key expressions must be elementwise"),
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
            Pattern::new()
                .is("rows", "no rows")
                .starts("context", "having"),
            "the walk refuses a `having` predicate that is not one `Boolean` per group whatever \
             the rows; a table of no rows has no group, and Polars takes the predicate there",
        )
        .saying("rule having-gives-one-value"),
    ]
}

#[test]
fn interpolate_by_takes_each_dtype_as_polars_does() {
    dtype_verdicts().assert_agree(&[known_of_a_null_in_each()], 1_000);
}

#[test]
fn interpolate_by_takes_each_key_as_polars_does() {
    form_verdicts().assert_agree(&known_of_the_keys(), 1_000);
}
