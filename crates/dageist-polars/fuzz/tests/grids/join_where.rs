//! The grids of this file hold to Polars the step `LazyFrame.join_where`, and the refusal of an
//! alias in a key of `join` and of `join_asof`.
//!
//! What Python does before it asks Polars, as `lazyframe/frame.py` of the release reads: it takes
//! the predicates as expressions, a name as the column it names, and passes them on with `how` and
//! `suffix`. Polars crosses the two tables, a column of the second one under its name with the
//! suffix where the first one has that name, and reads each predicate there. It splits a predicate
//! of `&` and an `is_between` before it checks them. It refuses at schema resolution no predicate,
//! an `alias` anywhere in one, a selection of columns in one, a predicate that is not `Boolean`, a
//! comparison across the tables of dtypes with no lossless supertype, and `how` other than
//! `inner`, `left`, `right` and `full`. The walk judges each predicate as a filter's against the
//! columns of both tables, and refuses no predicate, a selection and an alias by rules that know
//! the step. A predicate that is not elementwise is refused by the engine as it builds the step,
//! which the walk and the asker of the harness do not do.
//!
//! What the grids cross:
//!
//! - every pair of the dtypes of two tables, compared by every comparison, on tables of rows, of no
//!   rows and of nulls alone, in each of Polars' engines, and by `==` and `<` with each `how`;
//! - forms of a predicate, one and several, with each `how`, on tables of rows, of no rows and of
//!   nulls alone, in each of Polars' engines: elementwise, scalar, counted, aggregated and window
//!   forms, the lossless checks across the tables and the refusals of Polars;
//! - names that both tables have, with each `suffix`, referenced by each name a predicate can
//!   write, in each of Polars' engines;
//! - every root function and method of an expression in a predicate but `over` and `str.strptime`,
//!   which no needed argument gives a key or a temporal dtype, and the forms that select columns;
//! - forms of a predicate, run by the engine: it takes the elementwise ones, whose rows are those
//!   of the cross join filtered by the predicate with the rows without a match that `how` keeps,
//!   and refuses the others by its rule;
//! - every root function and every method of an expression but `over`, run by the engine in the
//!   same way, alone and zipped with a column of each table: on a column of the class it is first
//!   said to accept of one table, with columns of that class of the other table as its arguments,
//!   and, where that compares no rows, on a receiver and with arguments that a search of the
//!   classes of the world finds, or with a format, for the calls that parse a string to a date, a
//!   datetime or a time. Each call for which the search finds nothing that the engine takes on the
//!   table of rows is named, with why;
//! - every root function and every method of an expression but `over` and `str.strptime`, each as a
//!   `left_on`, a `right_on` and an `on` of `join` and of `join_asof`, and `polars.struct` with a
//!   field given by name.
//!
//! The grids compare what is allowed, refused and planned. The two grids of the engine's run
//! compare the number of rows that the engine keeps, and the rows that Polars gives for the same
//! step, with those of a cross join and a filter. The value tests of the builder hold the rows of
//! each `how`.
//!
//! What the grid of the join keys asks is schema resolution of an `alias` and of nothing else: a
//! call that adds one is refused by the walk and by Polars, and a call that adds none by neither. A
//! refusal of Polars for another reason sets the cell aside.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use dageist_catalog::allowed::Representative;
use dageist_catalog::{Applies, Entry, Kind as ParameterKind, Parameter, Role, Shape};
use dageist_engine_contract::{RefusalSource, Rule};
use dageist_fuzz::grid::{
    Choices, Grid, Judged, Kind as GridKind, Known, Outcome as GridOutcome, Pattern, Verdicts,
};
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::axes::{self, TableRows, engines, shaped, table_rows};
use dageist_polars_fuzz::doc::{
    self, call, choice, column, column_then, dtype, expression_from, integer, integer_literal,
    many, named, string, string_literal, then,
};
use dageist_polars_fuzz::judge::{Case, Connections, Depth, Kind, Outcome, Question};
use dageist_polars_fuzz::lists::Listed;
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::panics;
use dageist_polars_fuzz::parity;
use dageist_polars_fuzz::two_tables::{UNEQUAL, dtype_pairs, table};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{
    ClosedInterval, DataFrame, DataType, Engine, Expr, IntoLazy, IntoSeries, JoinArgs, JoinType,
    LazyFrame, ListChunked, NULL, NamedFrom, PlSmallStr, PolarsError, PolarsResult, Series,
    SortMultipleOptions, UnionArgs, col, concat_lf_diagonal, df, lit, when,
};
use serde_json::{Map, Value, json};

use super::panic_support::{Came, Cell, ran};

/// The words Polars refuses an alias in a join key or in a predicate of `join_where` with.
const NO_ALIAS: &str = "'alias' is not allowed in a join key";

/// The one column the calls are given.
const COLUMN: &str = "Int64";

/// A form of a call: what it follows or takes, given the name of the column.
#[derive(Clone, Default)]
enum Form {
    /// A root function, given what it needs.
    Function(Option<&'static dageist_catalog::Entry>),
    /// A method after the column, given what it needs.
    Method(Option<&'static dageist_catalog::Entry>),
    /// `polars.struct` with a field given by name, which is the column.
    #[default]
    NamedStruct,
}

impl Form {
    /// The expression of the form that reads the column `name`.
    fn expression(&self, column_of: &Column, name: &str) -> Result<Value, String> {
        Ok(match self {
            Self::Function(entry) => expression_from(
                axes::call_of(entry.expect("an entry"), Some(column_of))?,
                vec![],
            ),
            Self::Method(entry) => expression_from(
                call("polars.col", json!({ "name": { "columns": [name] } })),
                vec![axes::call_of(entry.expect("an entry"), Some(column_of))?],
            ),
            Self::NamedStruct => expression_from(
                call(
                    "polars.struct",
                    json!({ "named_exprs": named(vec![("x", column(name))]) }),
                ),
                vec![],
            ),
        })
    }
}

/// Every root function and every method of the catalogue but those it leaves out by name, and a
/// named field of a struct.
fn forms() -> Choices<Form> {
    let of_world = World::get().column(COLUMN).clone();
    let mut axis = Choices::new("call");
    for entry in dageist_catalog::entries() {
        let form = match entry.applies() {
            Applies::Function => Form::Function(Some(entry)),
            Applies::Expression => Form::Method(Some(entry)),
            Applies::Condition => {
                axis = axis.leave_out(
                    entry.id().as_str(),
                    "a part of a conditional, which is no call of its own; the forms of a \
                     predicate hold conditionals by shape",
                );
                continue;
            }
            Applies::Frame | Applies::Grouped | Applies::Reader | Applies::Writer => continue,
        };
        axis = axis.with(entry.id().as_str(), form);
    }
    axis.with("polars.struct of a named field", Form::NamedStruct)
        .keep_unless(move |label, form| match label {
            "Expr.over" => {
                Some("a window needs a key, which no needed parameter gives it".to_owned())
            }
            "Expr.str.strptime" => {
                Some("the dtype a needed parameter is given, the column's, is no time".to_owned())
            }
            _ => form.expression(&of_world, &of_world.name).err(),
        })
}

/// The steps that take keys.
fn joins() -> Choices<&'static str> {
    Choices::of(
        "step",
        ["LazyFrame.join", "LazyFrame.join_asof"].map(|entry| (entry, entry)),
    )
}

/// The parameter of the keys that holds the call.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Side {
    #[default]
    Left,
    Right,
    On,
}

fn sides() -> Choices<Side> {
    Choices::of(
        "side",
        [
            ("left_on", Side::Left),
            ("right_on", Side::Right),
            ("on", Side::On),
        ],
    )
}

#[derive(Default)]
struct OfKeys {
    form: Form,
    step: &'static str,
    side: Side,
}

/// Whether the walk refuses for an alias: by its rule, by that of the functions Polars folds into
/// one, or by what the tables record that Polars says.
fn refused_for_an_alias(refusal: &dageist_editor::document::WalkRefusal) -> bool {
    matches!(
        refusal.refusal().source(),
        RefusalSource::Rule(Rule::AliasIsNoJoinKey | Rule::FoldedFunctionIsNoJoinKey)
    ) || refusal.refusal().reason().contains(NO_ALIAS)
}

fn question_of_aliases() -> Question {
    Question {
        walk_counts: refused_for_an_alias,
        polars_counts: |words| words.contains(NO_ALIAS),
        ..Question::any_refusal()
    }
}

fn judged_key(point: &OfKeys) -> Judged<Outcome> {
    let world = World::get();
    let of_world = world.column(COLUMN);
    let name = if point.side == Side::Right {
        of_world.other_name()
    } else {
        of_world.name.clone()
    };
    // `join` takes a list of keys, `join_asof` one.
    let keys = |key: Value| {
        if point.step == "LazyFrame.join" {
            many(vec![key])
        } else {
            key
        }
    };
    let built = point
        .form
        .expression(of_world, &name)
        .and_then(|expression| {
            let mut given = json!({ "other": { "table": "other" } });
            // A key of `on` names a column of both tables, so the second table is the first one.
            let other = match point.side {
                Side::Left => {
                    given["left_on"] = keys(expression);
                    given["right_on"] = keys(column("rn"));
                    world.other().clone()
                }
                Side::Right => {
                    given["left_on"] = keys(column("n"));
                    given["right_on"] = keys(expression);
                    world.other().clone()
                }
                Side::On => {
                    given["on"] = keys(expression);
                    world.of(&[COLUMN])
                }
            };
            Case::of_step(
                point.step,
                given,
                world.of(&[COLUMN]),
                Connections::new().table("other", other),
            )
        });
    question_of_aliases().judge(built)
}

#[test]
fn a_join_key_that_adds_an_alias_is_refused() {
    Grid::<OfKeys>::new("join-keys-of-an-alias")
        .axis(forms(), |point, form| point.form = form.clone())
        .axis(joins(), |point, step| point.step = step)
        .axis(sides(), |point, side| point.side = *side)
        .judge(judged_key)
        .assert_agree(
            &[Known::new(
                Kind::SetAside,
                Pattern::new(),
                "Polars refuses the key for another reason than an alias, which the grids of the \
                 join keys hold",
            ), Known::new(
                Kind::PolarsPanicked,
                Pattern::new().one_of(
                    "call",
                    [
                        "Expr.cat.ends_with",
                        "Expr.cat.len_bytes",
                        "Expr.cat.len_chars",
                        "Expr.cat.slice",
                        "Expr.cat.starts_with",
                    ],
                ),
                "the key is a `cat` method of a column of integers, which the walk refuses by \
                 `cat-method-takes-categories`, a rule whose refusals this grid does not count, \
                 and Polars panics where it plans the join: a Polars bug candidate (#292)",
            )
            .saying("expected an Enum or Categorical type")],
            150,
        );
}

// ---------------------------------------------------------------------------
// The step

const JOIN_WHERE: &str = "LazyFrame.join_where";

/// The arguments of a `join_where` of the table `other` with `predicates`.
fn arguments(predicates: Vec<Value>, how: Option<&str>, suffix: Option<&str>) -> Value {
    let mut arguments = Map::new();
    arguments.insert("other".to_owned(), json!({ "table": "other" }));
    arguments.insert("predicates".to_owned(), many(predicates));
    if let Some(how) = how {
        arguments.insert("how".to_owned(), json!({ "choice": how }));
    }
    if let Some(suffix) = suffix {
        arguments.insert("suffix".to_owned(), string(suffix));
    }
    Value::Object(arguments)
}

/// Every refusal of the walk and of Polars answers, each cell runs its rows, the walk's dtypes are
/// held to Polars', and a step the walk cannot tell is counted apart.
fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .cannot_tell(|_| true)
}

fn judged(
    arguments: Value,
    left: DataFrame,
    right: DataFrame,
    engine: Option<Engine>,
) -> Judged<Outcome> {
    let built = Case::of_step(
        JOIN_WHERE,
        arguments,
        left,
        Connections::new().table("other", right),
    );
    question().on(engine.unwrap_or(Engine::Auto)).judge(built)
}

fn how() -> Choices<Option<&'static str>> {
    Choices::of(
        "how",
        [
            ("omitted", None),
            ("inner", Some("inner")),
            ("left", Some("left")),
            ("right", Some("right")),
            ("full", Some("full")),
        ],
    )
}

fn rows() -> Choices<TableRows> {
    table_rows()
}

// ---------------------------------------------------------------------------
// The dtypes of a comparison across the two tables

/// The comparisons of the column `a` of the first table with the column `b` of the second.
fn comparisons() -> Choices<&'static str> {
    Choices::of(
        "comparison",
        [
            ("==", "Expr.eq"),
            ("!=", "Expr.ne"),
            ("<", "Expr.lt"),
            ("<=", "Expr.le"),
            (">", "Expr.gt"),
            (">=", "Expr.ge"),
            ("eq_missing", "Expr.eq_missing"),
            ("ne_missing", "Expr.ne_missing"),
            ("is_between", "Expr.is_between"),
        ],
    )
}

/// `a` compared by `comparison` with `b`, or between `b` and `b`.
fn compared(comparison: &str) -> Value {
    let arguments = if comparison == "Expr.is_between" {
        json!({ "lower_bound": column("b"), "upper_bound": column("b") })
    } else {
        json!({ "other": column("b") })
    };
    column_then("a", vec![call(comparison, arguments)])
}

#[derive(Default, Clone)]
struct OfDtypes {
    pair: Option<(Series, Series)>,
    comparison: &'static str,
    how: Option<&'static str>,
    rows: Option<TableRows>,
    engine: Option<Engine>,
}

fn judged_dtypes(point: &OfDtypes) -> Judged<Outcome> {
    let (first, second) = point.pair.as_ref().expect("a pair of dtypes");
    let rows = point.rows.unwrap_or(TableRows::AsTheyAre);
    judged(
        arguments(vec![compared(point.comparison)], point.how, None),
        shaped(&table(&[("a", first)]), rows),
        shaped(&table(&[("b", second)]), rows),
        point.engine,
    )
}

fn dtypes_verdicts() -> Verdicts<Outcome> {
    Grid::<OfDtypes>::new("join-where-dtypes")
        .axis(dtype_pairs("dtypes"), |point, pair| {
            point.pair = Some(pair.clone());
        })
        .axis(comparisons(), |point, comparison| {
            point.comparison = comparison;
        })
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_dtypes)
}

fn how_dtypes_verdicts() -> Verdicts<Outcome> {
    Grid::<OfDtypes>::new("join-where-how-dtypes")
        .axis(dtype_pairs("dtypes"), |point, pair| {
            point.pair = Some(pair.clone());
        })
        .axis(
            comparisons().keep_unless(|label, _| {
                (!matches!(label, "==" | "<")).then(|| {
                    "the grid of the dtypes crosses every comparison; `how` reads no dtype"
                        .to_owned()
                })
            }),
            |point, comparison| point.comparison = comparison,
        )
        .axis(how(), |point, how| point.how = *how)
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_dtypes)
}

// ---------------------------------------------------------------------------
// The forms of a predicate

/// The first table of the grids of the forms.
fn first_table() -> DataFrame {
    let lists = ListChunked::from_iter([
        Some(Series::new("".into(), [1_i64, 3])),
        None,
        Some(Series::new("".into(), [5_i64])),
    ])
    .into_series()
    .with_name("l".into());
    let dates = Series::new("d".into(), [Some(0_i32), None, Some(19_000)])
        .cast(&DataType::Date)
        .expect("dates");
    DataFrame::new(
        3,
        vec![
            Series::new("a".into(), [1_i64, 2, 5]).into(),
            Series::new("s".into(), [Some("a"), None, Some("2020-01-02")]).into(),
            Series::new("f".into(), [Some(true), None, Some(false)]).into(),
            Series::new("x".into(), [Some(1.0_f64), None, Some(2.5)]).into(),
            dates.into(),
            lists.into(),
        ],
    )
    .expect("columns of three rows")
}

/// The second table of the grids of the forms, whose columns have names the first one lacks.
fn second_table() -> DataFrame {
    df!(
        "b" => [Some(2_i64), Some(3), None],
        "t" => ["a", "2020", "x"],
        "g" => [Some(true), Some(false), None],
        "y" => [Some(2.0_f64), Some(3.5), None],
    )
    .expect("a table")
}

/// A literal of the Boolean `value`, with the dtype `Boolean` where `typed`.
fn boolean_literal(value: Option<bool>, typed: bool) -> Value {
    let mut arguments = json!({ "value": { "boolean": value } });
    if typed {
        arguments["dtype"] = dtype("Boolean");
    }
    expression_from(call("polars.lit", arguments), vec![])
}

/// The call `entry` of no argument.
fn of_no_argument(entry: &str) -> Value {
    call(entry, json!({}))
}

/// The call `entry` given `other`.
fn with_other(entry: &str, other: Value) -> Value {
    call(entry, json!({ "other": other }))
}

/// A predicate of the forms, or several, and what Polars is asked of the rows where the engine
/// takes them: the same predicates by hand.
#[derive(Clone, Default)]
struct OfPredicates {
    predicates: Vec<Value>,
    native: Vec<Expr>,
}

/// The forms of a predicate that the engine takes, each elementwise or a scalar literal, and those
/// it does not.
fn forms_of_predicates() -> Choices<OfPredicates> {
    let a = || polars::prelude::col("a");
    let b = || polars::prelude::col("b");
    let taken = |predicates: Vec<Value>, native: Vec<Expr>| OfPredicates { predicates, native };
    let other = |predicates: Vec<Value>| OfPredicates {
        predicates,
        native: Vec::new(),
    };
    let lt =
        |left: &str, right: &str| column_then(left, vec![with_other("Expr.lt", column(right))]);
    let eq =
        |left: &str, right: &str| column_then(left, vec![with_other("Expr.eq", column(right))]);
    let against =
        |method: Value| column_then("a", vec![method, with_other("Expr.lt", column("b"))]);
    let after = |name: &str, method: Value| {
        column_then(name, vec![method, with_other("Expr.gt", column("a"))])
    };
    Choices::of(
        "predicate",
        [
            // Elementwise forms.
            ("a < b", taken(vec![lt("a", "b")], vec![a().lt(b())])),
            ("a == b", taken(vec![eq("a", "b")], vec![a().eq(b())])),
            (
                "x < y",
                taken(vec![lt("x", "y")], vec![col("x").lt(col("y"))]),
            ),
            (
                "s == t",
                taken(vec![eq("s", "t")], vec![col("s").eq(col("t"))]),
            ),
            (
                "a column of the first table",
                taken(vec![column("f")], vec![col("f")]),
            ),
            (
                "a column of the second table",
                taken(vec![column("g")], vec![col("g")]),
            ),
            (
                "a < b and f",
                taken(
                    vec![column_then(
                        "a",
                        vec![
                            with_other("Expr.lt", column("b")),
                            call("Expr.and_", json!({ "others": many(vec![column("f")]) })),
                        ],
                    )],
                    vec![a().lt(b()).and(col("f"))],
                ),
            ),
            (
                "a < b or g",
                taken(
                    vec![column_then(
                        "a",
                        vec![
                            with_other("Expr.lt", column("b")),
                            call("Expr.or_", json!({ "others": many(vec![column("g")]) })),
                        ],
                    )],
                    vec![a().lt(b()).or(col("g"))],
                ),
            ),
            (
                "not a < b",
                taken(
                    vec![column_then(
                        "a",
                        vec![
                            with_other("Expr.lt", column("b")),
                            of_no_argument("Expr.not_"),
                        ],
                    )],
                    vec![a().lt(b()).not()],
                ),
            ),
            (
                "a between 0 and b",
                taken(
                    vec![column_then(
                        "a",
                        vec![call(
                            "Expr.is_between",
                            json!({ "lower_bound": integer_literal(0), "upper_bound": column("b") }),
                        )],
                    )],
                    vec![a().is_between(lit(0), b(), ClosedInterval::Both)],
                ),
            ),
            (
                "a in [1, 2]",
                taken(
                    vec![column_then(
                        "a",
                        vec![with_other(
                            "Expr.is_in",
                            expression_from(
                                call(
                                    "polars.lit",
                                    json!({ "value": many(vec![integer(1), integer(2)]) }),
                                ),
                                vec![],
                            ),
                        )],
                    )],
                    vec![a().is_in(lit(Series::new("".into(), [1_i64, 2])).implode(true), false)],
                ),
            ),
            (
                "a in the list l",
                taken(
                    vec![column_then(
                        "l",
                        vec![call("Expr.list.contains", json!({ "item": column("a") }))],
                    )],
                    vec![col("l").list().contains(a(), true)],
                ),
            ),
            (
                "s starts with t",
                taken(
                    vec![column_then(
                        "s",
                        vec![call(
                            "Expr.str.starts_with",
                            json!({ "prefix": column("t") }),
                        )],
                    )],
                    vec![col("s").str().starts_with(col("t"))],
                ),
            ),
            (
                "a condition of a and b",
                taken(
                    vec![expression_from(
                        call(
                            "polars.when",
                            json!({ "predicates": many(vec![column("f")]) }),
                        ),
                        vec![
                            call("When.then", json!({ "statement": lt("a", "b") })),
                            call("Then.otherwise", json!({ "statement": column("g") })),
                        ],
                    )],
                    vec![when(col("f")).then(a().lt(b())).otherwise(col("g"))],
                ),
            ),
            (
                "a cast to a float < y",
                taken(
                    vec![column_then(
                        "a",
                        vec![
                            call("Expr.cast", json!({ "dtype": dtype("Float64") })),
                            with_other("Expr.lt", column("y")),
                        ],
                    )],
                    vec![a().cast(DataType::Float64).lt(col("y"))],
                ),
            ),
            (
                "true",
                taken(vec![boolean_literal(Some(true), false)], vec![lit(true)]),
            ),
            (
                "false",
                taken(vec![boolean_literal(Some(false), false)], vec![lit(false)]),
            ),
            (
                "a null Boolean",
                taken(
                    vec![boolean_literal(None, true)],
                    vec![lit(NULL).cast(DataType::Boolean)],
                ),
            ),
            (
                "a < b, a > 1",
                taken(
                    vec![
                        lt("a", "b"),
                        column_then("a", vec![with_other("Expr.gt", integer_literal(1))]),
                    ],
                    vec![a().lt(b()), a().gt(lit(1))],
                ),
            ),
            (
                "a < b, x < y, true",
                taken(
                    vec![
                        lt("a", "b"),
                        lt("x", "y"),
                        boolean_literal(Some(true), false),
                    ],
                    vec![a().lt(b()), col("x").lt(col("y")), lit(true)],
                ),
            ),
            // Elementwise comparisons of dtypes with no lossless supertype, which the check of
            // the comparisons across the tables does not reach through a call.
            (
                "not a == y",
                taken(
                    vec![column_then(
                        "a",
                        vec![
                            with_other("Expr.eq", column("y")),
                            of_no_argument("Expr.not_"),
                        ],
                    )],
                    vec![a().eq(col("y")).not()],
                ),
            ),
            (
                "abs a == y",
                taken(
                    vec![column_then(
                        "a",
                        vec![
                            of_no_argument("Expr.abs"),
                            with_other("Expr.eq", column("y")),
                        ],
                    )],
                    vec![a().abs().eq(col("y"))],
                ),
            ),
            // Refused by Polars at schema resolution, and elementwise or not told.
            ("an untyped null", other(vec![boolean_literal(None, false)])),
            ("an integer", other(vec![column("a")])),
            ("a string", other(vec![column("s")])),
            ("no predicate", other(vec![])),
            ("a column of neither table", other(vec![column("nowhere")])),
            ("a == y", other(vec![eq("a", "y")])),
            (
                "a == y or f",
                other(vec![column_then(
                    "a",
                    vec![
                        with_other("Expr.eq", column("y")),
                        call("Expr.or_", json!({ "others": many(vec![column("f")]) })),
                    ],
                )]),
            ),
            (
                "a between b and y",
                other(vec![column_then(
                    "a",
                    vec![call(
                        "Expr.is_between",
                        json!({ "lower_bound": column("b"), "upper_bound": column("y") }),
                    )],
                )]),
            ),
            ("d < s", other(vec![lt("d", "s")])),
            // Aggregated.
            (
                "the greatest b > a",
                other(vec![after("b", of_no_argument("Expr.max"))]),
            ),
            (
                "the first b > a",
                other(vec![after("b", of_no_argument("Expr.first"))]),
            ),
            (
                "a < the sum of b",
                other(vec![column_then(
                    "a",
                    vec![with_other(
                        "Expr.lt",
                        column_then("b", vec![of_no_argument("Expr.sum")]),
                    )],
                )]),
            ),
            (
                "any f",
                other(vec![column_then("f", vec![of_no_argument("Expr.any")])]),
            ),
            (
                "a < the number of rows",
                other(vec![column_then(
                    "a",
                    vec![with_other(
                        "Expr.lt",
                        expression_from(call("polars.len", json!({})), vec![]),
                    )],
                )]),
            ),
            // Window forms and forms that read other rows, a value per row.
            (
                "the greatest a of each f < b",
                other(vec![column_then(
                    "a",
                    vec![
                        of_no_argument("Expr.max"),
                        call(
                            "Expr.over",
                            json!({ "partition_by": many(vec![column("f")]) }),
                        ),
                        with_other("Expr.lt", column("b")),
                    ],
                )]),
            ),
            (
                "a shifted < b",
                other(vec![against(call(
                    "Expr.shift",
                    json!({ "n": integer_literal(1) }),
                ))]),
            ),
            (
                "the running sum of a < b",
                other(vec![against(of_no_argument("Expr.cum_sum"))]),
            ),
            (
                "the running evaluation of a < b",
                other(vec![against(call(
                    "Expr.cumulative_eval",
                    json!({ "expr": doc::then(doc::element(), [of_no_argument("Expr.last")]) }),
                ))]),
            ),
            (
                "a sorted < b",
                other(vec![against(of_no_argument("Expr.sort"))]),
            ),
            (
                "a reversed < b",
                other(vec![against(of_no_argument("Expr.reverse"))]),
            ),
            (
                "the rank of a < b",
                other(vec![against(of_no_argument("Expr.rank"))]),
            ),
            (
                "a is unique",
                other(vec![column_then(
                    "a",
                    vec![of_no_argument("Expr.is_unique")],
                )]),
            ),
            (
                "a filled forward < b",
                other(vec![against(call(
                    "Expr.fill_null",
                    json!({ "strategy": choice("forward") }),
                ))]),
            ),
            (
                "a in b gathered",
                other(vec![column_then(
                    "a",
                    vec![with_other(
                        "Expr.is_in",
                        column_then("b", vec![of_no_argument("Expr.implode")]),
                    )],
                )]),
            ),
            (
                "s parsed with no format",
                other(vec![column_then(
                    "s",
                    vec![
                        call(
                            "Expr.str.to_date",
                            json!({ "strict": { "boolean": false } }),
                        ),
                        of_no_argument("Expr.is_not_null"),
                    ],
                )]),
            ),
            (
                "a condition of the sum of a",
                other(vec![expression_from(
                    call(
                        "polars.when",
                        json!({ "predicates": many(vec![column("f")]) }),
                    ),
                    vec![
                        call(
                            "When.then",
                            json!({ "statement": column_then("a", vec![of_no_argument("Expr.sum")]) }),
                        ),
                        call("Then.otherwise", json!({ "statement": integer_literal(0) })),
                        with_other("Expr.gt", column("b")),
                    ],
                )]),
            ),
            (
                "the range of the rows < b",
                other(vec![expression_from(
                    call(
                        "polars.int_range",
                        json!({ "start": integer_literal(0), "end": expression_from(call("polars.len", json!({})), vec![]) }),
                    ),
                    vec![with_other("Expr.lt", column("b"))],
                )]),
            ),
            // A column of Booleans that drops its nulls, which Polars' own analysis says is row
            // separable, and gives as many values as the data leave.
            (
                "f with no nulls",
                other(vec![column_then(
                    "f",
                    vec![of_no_argument("Expr.drop_nulls")],
                )]),
            ),
            // Counted.
            (
                "b filtered by g > a",
                other(vec![after(
                    "b",
                    call(
                        "Expr.filter",
                        json!({ "predicates": many(vec![column("g")]) }),
                    ),
                )]),
            ),
            (
                "b with no nulls > a",
                other(vec![after("b", of_no_argument("Expr.drop_nulls"))]),
            ),
            (
                "the head of b > a",
                other(vec![after(
                    "b",
                    call("Expr.head", json!({ "n": integer_literal(1) })),
                )]),
            ),
            (
                "the values of b > a",
                other(vec![after("b", of_no_argument("Expr.unique"))]),
            ),
            (
                "l exploded > a",
                other(vec![after("l", of_no_argument("Expr.explode"))]),
            ),
        ],
    )
}

#[derive(Default, Clone)]
struct OfForms {
    form: OfPredicates,
    how: Option<&'static str>,
    rows: Option<TableRows>,
    engine: Option<Engine>,
}

fn judged_forms(point: &OfForms) -> Judged<Outcome> {
    let rows = point.rows.unwrap_or(TableRows::AsTheyAre);
    judged(
        arguments(point.form.predicates.clone(), point.how, None),
        shaped(&first_table(), rows),
        shaped(&second_table(), rows),
        point.engine,
    )
}

fn forms_verdicts() -> Verdicts<Outcome> {
    Grid::<OfForms>::new("join-where-predicates")
        .axis(forms_of_predicates(), |point, form| {
            point.form = form.clone()
        })
        .axis(how(), |point, how| point.how = *how)
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_forms)
}

// ---------------------------------------------------------------------------
// The names of the columns of both tables

fn suffixes() -> Choices<Option<&'static str>> {
    Choices::of(
        "suffix",
        [
            ("omitted", None),
            ("_right", Some("_right")),
            ("_x", Some("_x")),
            ("empty", Some("")),
        ],
    )
}

/// The names a predicate writes, of which the columns of the tables are some.
fn references() -> Choices<&'static str> {
    Choices::of(
        "column",
        ["a", "a_right", "a_x", "k", "b", "b_right", "nowhere"].map(|name| (name, name)),
    )
}

#[derive(Default, Clone)]
struct OfNames {
    reference: &'static str,
    suffix: Option<&'static str>,
    how: Option<&'static str>,
    first_rows: Option<TableRows>,
    second_rows: Option<TableRows>,
    engine: Option<Engine>,
}

fn judged_names(point: &OfNames) -> Judged<Outcome> {
    let first = df!("a" => [Some(1_i64), None, Some(3)], "k" => [Some(1_i64), None, Some(2)])
        .expect("a table");
    let second = df!("a" => [Some("x"), None, Some("z")], "b" => [Some(1.0_f64), None, Some(3.0)])
        .expect("a table");
    let predicate = column_then(point.reference, vec![call("Expr.is_not_null", json!({}))]);
    judged(
        arguments(vec![predicate], point.how, point.suffix),
        shaped(&first, point.first_rows.unwrap_or(TableRows::AsTheyAre)),
        shaped(&second, point.second_rows.unwrap_or(TableRows::AsTheyAre)),
        point.engine,
    )
}

fn names_verdicts() -> Verdicts<Outcome> {
    Grid::<OfNames>::new("join-where-names")
        .axis(references(), |point, reference| point.reference = reference)
        .axis(suffixes(), |point, suffix| point.suffix = *suffix)
        .axis(how(), |point, how| point.how = *how)
        .axis(rows().named("first rows"), |point, rows| {
            point.first_rows = Some(*rows);
        })
        .axis(rows().named("second rows"), |point, rows| {
            point.second_rows = Some(*rows);
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_names)
}

// ---------------------------------------------------------------------------
// Every call in a predicate

/// The forms that select columns, beside the one column of each, and the calls of `datetime` and
/// `duration` of literals and of a column.
fn selections() -> Vec<(&'static str, Value)> {
    let name = |name: &str| json!({ "columns": [name] });
    let column_name = World::get().column(COLUMN).name.clone();
    let own = column_name.as_str();
    let root = |entry: &str, arguments: Value| expression_from(call(entry, arguments), vec![]);
    let of_struct = |method: Value| {
        expression_from(
            call("polars.struct", json!({ "exprs": many(vec![column(own)]) })),
            vec![method],
        )
    };
    vec![
        ("col of one name", column(own)),
        (
            "col of two names",
            root(
                "polars.col",
                json!({ "name": name(own), "more_names": many(vec![name("k")]) }),
            ),
        ),
        ("col of a pattern", column("^c_Int.*$")),
        ("col of *", column("*")),
        ("all of no name", root("polars.all", json!({}))),
        (
            "all of one name",
            root("polars.all", json!({ "names": many(vec![name(own)]) })),
        ),
        (
            "all of two names",
            root(
                "polars.all",
                json!({ "names": many(vec![name(own), name("n")]) }),
            ),
        ),
        (
            "exclude",
            root("polars.exclude", json!({ "columns": name("k") })),
        ),
        ("first of no name", root("polars.first", json!({}))),
        (
            "first of one name",
            root("polars.first", json!({ "columns": many(vec![name(own)]) })),
        ),
        (
            "first of two names",
            root(
                "polars.first",
                json!({ "columns": many(vec![name(own), name("n")]) }),
            ),
        ),
        ("last of no name", root("polars.last", json!({}))),
        (
            "all of *",
            root("polars.all", json!({ "names": many(vec![name("*")]) })),
        ),
        (
            "all of a pattern",
            root(
                "polars.all",
                json!({ "names": many(vec![name("^c_Int.*$")]) }),
            ),
        ),
        (
            "first of *",
            root("polars.first", json!({ "columns": many(vec![name("*")]) })),
        ),
        (
            "first of a pattern",
            root(
                "polars.first",
                json!({ "columns": many(vec![name("^c_Int.*$")]) }),
            ),
        ),
        (
            "last of *",
            root("polars.last", json!({ "columns": many(vec![name("*")]) })),
        ),
        (
            "last of a pattern",
            root(
                "polars.last",
                json!({ "columns": many(vec![name("^c_Int.*$")]) }),
            ),
        ),
        (
            "nth of one index",
            root(
                "polars.nth",
                json!({ "indices": { "list": [{ "integer": 0 }] } }),
            ),
        ),
        (
            "exclude after all",
            expression_from(
                call("polars.all", json!({})),
                vec![call("Expr.exclude", json!({ "columns": name("k") }))],
            ),
        ),
        (
            "struct.unnest",
            of_struct(call("Expr.struct.unnest", json!({}))),
        ),
        (
            "struct.field of one name",
            of_struct(call(
                "Expr.struct.field",
                json!({ "name": { "field": own } }),
            )),
        ),
        (
            "struct.field of *",
            of_struct(call(
                "Expr.struct.field",
                json!({ "name": { "field": "*" } }),
            )),
        ),
        (
            "struct.field of two names",
            of_struct(call(
                "Expr.struct.field",
                json!({
                    "name": { "field": own },
                    "more_names": many(vec![json!({ "field": "n" })]),
                }),
            )),
        ),
        (
            "struct.field of a pattern",
            of_struct(call(
                "Expr.struct.field",
                json!({ "name": { "field": "^c_.*$" } }),
            )),
        ),
        (
            "a field of a struct by its index",
            of_struct(call(
                "Expr.struct.__getitem__",
                json!({ "item": { "integer": 0 } }),
            )),
        ),
        (
            "datetime of literals",
            root(
                "polars.datetime",
                json!({ "year": integer_literal(2020), "month": integer_literal(1), "day": integer_literal(1) }),
            ),
        ),
        (
            "datetime of a column",
            root(
                "polars.datetime",
                json!({ "year": column(own), "month": integer_literal(1), "day": integer_literal(1) }),
            ),
        ),
        (
            "duration of literals",
            root("polars.duration", json!({ "days": integer_literal(1) })),
        ),
        (
            "duration of a column",
            root("polars.duration", json!({ "days": column(own) })),
        ),
    ]
}

/// The forms of the calls, as those of a join key, and the selections, each made a `Boolean` by
/// `is_not_null`.
fn predicates_of_calls() -> Choices<Value> {
    let of_world = World::get().column(COLUMN).clone();
    let mut axis = forms().map(|form| {
        form.expression(&of_world, &of_world.name)
            .expect("a form of the axis")
    });
    for (label, expression) in selections() {
        axis = axis.with(label, expression);
    }
    axis.map(|expression| then(expression, [call("Expr.is_not_null", json!({}))]))
}

/// Every refusal of the walk and of Polars answers at schema resolution, and a step the walk
/// cannot tell is counted apart.
fn question_of_a_call() -> Question {
    Question::any_refusal().cannot_tell(|_| true)
}

fn judged_call(predicate: &Value) -> Judged<Outcome> {
    let world = World::get();
    let built = Case::of_step(
        JOIN_WHERE,
        arguments(vec![predicate.clone()], None, None),
        world.of(&[COLUMN]),
        Connections::new().table("other", world.other().clone()),
    );
    question_of_a_call().judge(built)
}

fn calls_verdicts() -> Verdicts<Outcome> {
    Grid::<Value>::new("join-where-calls")
        .axis(predicates_of_calls(), |point, predicate| {
            *point = predicate.clone();
        })
        .judge(judged_call)
}

// ---------------------------------------------------------------------------
// The engine's run of the forms

/// What became of the engine's run of a predicate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Ran {
    /// The engine takes it, and Polars gives the rows of the cross join filtered by the predicate
    /// with the rows without a match that `how` keeps.
    Agreed,
    /// The engine refuses it by the rule of an elementwise predicate.
    NotElementwise,
    /// The engine refuses it, and Polars refuses it too.
    BothRefuse,
    /// The engine refuses it, and Polars takes it.
    Stricter,
    /// The engine takes it where the run must refuse it, or Polars refuses it, or the engine keeps
    /// another number of rows than Polars gives, or Polars gives other rows than the cross join.
    Differs,
    /// The engine panics, or ends the process.
    Panicked,
    /// Polars panics on it in the asker, and the engine does not panic.
    PolarsPanicked,
    /// A guard of the sizes holds the case back.
    NotAsked,
}

impl GridKind for Ran {
    const ALL: &'static [Self] = &[
        Self::Agreed,
        Self::NotElementwise,
        Self::BothRefuse,
        Self::Stricter,
        Self::Differs,
        Self::Panicked,
        Self::PolarsPanicked,
        Self::NotAsked,
    ];

    fn words(self) -> &'static str {
        match self {
            Self::Agreed => "agreed",
            Self::NotElementwise => "refused as not elementwise",
            Self::BothRefuse => "both refuse",
            Self::Stricter => "engine stricter",
            Self::Differs => "differs",
            Self::Panicked => "engine panicked",
            Self::PolarsPanicked => "Polars panicked",
            Self::NotAsked => "not asked",
        }
    }

    fn is_agreed(self) -> bool {
        matches!(self, Self::Agreed | Self::BothRefuse)
    }

    fn is_judged(self) -> bool {
        !matches!(self, Self::NotAsked)
    }
}

#[derive(Clone)]
struct Judgement(Ran, String);

impl GridOutcome for Judgement {
    type Kind = Ran;

    fn kind(&self) -> Ran {
        self.0
    }

    fn said(&self) -> String {
        self.1.clone()
    }
}

/// The rows of the two tables that the predicates keep, and those without a match that `how`
/// keeps, with the columns of the other table null.
fn filtered(
    first: &DataFrame,
    second: &DataFrame,
    predicates: &[Expr],
    how: &str,
) -> PolarsResult<DataFrame> {
    let numbered =
        |frame: &DataFrame, index: &str| frame.clone().lazy().with_row_index(index, None);
    let (first, second) = (numbered(first, "i"), numbered(second, "j"));
    let predicate = predicates
        .iter()
        .cloned()
        .reduce(Expr::and)
        .expect("a predicate");
    let matched = first
        .clone()
        .cross_join(second.clone(), None)
        .filter(predicate)
        .collect()?;
    Ok(
        with_the_unmatched(&first.collect()?, &second.collect()?, matched, how)?
            .drop_many(["i", "j"]),
    )
}

/// The rows `matched` of the cross join of `first` and `second`, each with its index, and the rows
/// without a match that `how` keeps, with the columns of the other table null.
fn with_the_unmatched(
    first: &DataFrame,
    second: &DataFrame,
    matched: DataFrame,
    how: &str,
) -> PolarsResult<DataFrame> {
    let unmatched = |table: LazyFrame, index: &str| {
        table.join(
            matched.clone().lazy().select([col(index)]),
            [col(index)],
            [col(index)],
            JoinArgs::new(JoinType::Anti),
        )
    };
    let mut parts = vec![matched.clone().lazy()];
    if matches!(how, "left" | "full") {
        parts.push(unmatched(first.clone().lazy(), "i")?);
    }
    if matches!(how, "right" | "full") {
        parts.push(unmatched(second.clone().lazy(), "j")?);
    }
    concat_lf_diagonal(parts, UnionArgs::default())?.collect()
}

/// What became of the engine's run of the `join_where` of `case` on `first` and `second`, where
/// `compared` judges the rows that the engine and the harness's asker give. The asker asks first:
/// its guards of the sizes say which cases Polars is not asked of, and the engine is not asked of
/// those either.
fn run_of(
    case: Case,
    first: DataFrame,
    second: DataFrame,
    engine: Engine,
    compared: impl FnOnce(usize, DataFrame) -> Judgement,
) -> Judgement {
    let tables = |name: &str| (name == "other").then(|| second.clone().lazy());
    let polars = panics::watch(|| {
        ask::collect_on(
            engine,
            &case.document.steps()[0],
            0,
            &first,
            Connected::tables(&tables),
            usize::MAX,
        )
    });
    if let Ok(Err(said)) = &polars
        && [
            doc::SAMPLE_NOT_ASKED,
            doc::RANGE_NOT_ASKED,
            doc::REPEAT_NOT_ASKED,
            doc::SHAPE_NOT_ASKED,
        ]
        .contains(&said.as_str())
    {
        return Judgement(Ran::NotAsked, said.clone());
    }
    let cell = Cell {
        document: case.document,
        table: first.clone(),
        other: second.clone(),
        native: None,
        compares_values: false,
        reference: None,
    };
    let came = ran(&cell);
    match (came, polars) {
        (Came::Walk(rule), _) if rule == "join-where-predicate-is-elementwise" => {
            Judgement(Ran::NotElementwise, String::new())
        }
        (Came::Panicked(words) | Came::Ended(words), _) => Judgement(Ran::Panicked, words),
        (Came::Failed(words), _) if words.contains("panicked") => Judgement(Ran::Panicked, words),
        (Came::Rows(kept), Ok(Ok(given))) => compared(kept, given),
        (Came::Rows(_), Ok(Err(said))) => {
            Judgement(Ran::Differs, format!("Polars refuses: {said}"))
        }
        (_, Err(panic)) => Judgement(Ran::PolarsPanicked, panic.to_string()),
        (came, Ok(Ok(_))) => Judgement(Ran::Stricter, format!("the engine refuses: {came:?}")),
        (_, Ok(Err(_))) => Judgement(Ran::BothRefuse, String::new()),
    }
}

/// The cell of the judgement of a grid of the engine's run, which no worker judges a second time.
fn run_cell(judgement: Judgement) -> Judged<Judgement> {
    Judged::new(judgement).second_judge(parity::unwired())
}

/// Whether the engine keeps as many rows as `given`, which the asker gives of the step, and `given`
/// holds the rows `expected` of the cross join, each sorted by `by`.
fn same_rows(
    kept: usize,
    given: &DataFrame,
    expected: PolarsResult<DataFrame>,
    by: &[PlSmallStr],
) -> Judgement {
    let sorted = |frame: &DataFrame| {
        frame
            .sort(
                by.to_vec(),
                SortMultipleOptions::default().with_nulls_last(true),
            )
            .expect("columns that order")
    };
    match expected {
        Ok(expected)
            if kept == given.height() && sorted(given).equals_missing(&sorted(&expected)) =>
        {
            Judgement(Ran::Agreed, String::new())
        }
        Ok(expected) => Judgement(
            Ran::Differs,
            format!(
                "the engine keeps {kept} rows, Polars {} and the cross join {}",
                given.height(),
                expected.height()
            ),
        ),
        Err(error) => Judgement(Ran::Differs, format!("the cross join fails: {error}")),
    }
}

/// The names of the columns of `frame` that are no lists, which order its rows.
fn ordering(frame: &DataFrame) -> Vec<PlSmallStr> {
    frame
        .schema()
        .iter()
        .filter(|(_, dtype)| !matches!(dtype, DataType::List(_)))
        .map(|(name, _)| name.clone())
        .collect()
}

fn judged_run(point: &OfForms) -> Judged<Judgement> {
    let rows = point.rows.unwrap_or(TableRows::AsTheyAre);
    let how = point.how.unwrap_or("inner");
    let first = shaped(&first_table(), rows);
    let second = shaped(&second_table(), rows);
    let case = Case::of_step(
        JOIN_WHERE,
        arguments(point.form.predicates.clone(), point.how, None),
        first.clone(),
        Connections::new().table("other", second.clone()),
    )
    .expect("a document");
    let (of_first, of_second) = (first.clone(), second.clone());
    run_cell(run_of(
        case,
        first,
        second,
        point.engine.unwrap_or(Engine::Auto),
        move |kept, given| {
            if point.form.native.is_empty() {
                return Judgement(
                    Ran::Differs,
                    "the engine takes a predicate that has no reference".to_owned(),
                );
            }
            let by = ordering(&given);
            let expected = filtered(&of_first, &of_second, &point.form.native, how);
            same_rows(kept, &given, expected, &by)
        },
    ))
}

fn run_verdicts() -> Verdicts<Judgement> {
    Grid::<OfForms>::new("join-where-elementwise")
        .axis(forms_of_predicates(), |point, form| {
            point.form = form.clone()
        })
        .axis(how(), |point, how| point.how = *how)
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_run)
}

// ---------------------------------------------------------------------------
// The engine's run of every call

/// The table that holds the receiver of a call of the run; the columns that are its arguments are
/// the other table's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Receiver {
    #[default]
    First,
    Second,
}

fn receivers() -> Choices<Receiver> {
    Choices::of(
        "receiver",
        [
            ("the first table", Receiver::First),
            ("the second table", Receiver::Second),
        ],
    )
}

/// How the needed expression arguments of a call of the run are written, but those that
/// [`written_by_the_run`] writes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Arguments {
    /// Each a column of the receiver's class, or of its inner class for a method of the `list` and
    /// `arr` namespaces that takes values of it.
    #[default]
    OfTheReceiver,
    /// Each a column of the class.
    Columns(Representative),
    /// Each a literal of the class.
    Literals(Representative),
    /// Each the list literal `[0]`, an index in bounds of every sub-list that holds a value,
    /// which `list.gather` takes as its indices.
    ZeroLists,
}

/// A call of the run.
#[derive(Clone, Default)]
struct RunCall {
    form: Form,
    /// The class of the receiver and of the columns the call names, or the one that the entry is
    /// first said to accept.
    receiver: Option<Representative>,
    arguments: Arguments,
    /// Whether each count is `1` in place of what [`axes::filler_of`] gives, which some calls
    /// refuse as `0`.
    counts_of_one: bool,
    /// Whether the call is given the format of [`PARSES`], and its receiver holds strings of it.
    parsed: bool,
    /// Whether the engine must refuse the call: it is one of [`NOT_ELEMENTWISE_CALLS`].
    refused: bool,
}

/// The entry that [`forms`] leaves out and the run gives the dtype `Date`.
const STRPTIME: &str = "Expr.str.strptime";

/// The calls that parse a string to a date, a datetime or a time, each with a format that the run
/// gives it and two strings of that format, which no column of the world holds: without a format
/// Polars reads one from the values.
const PARSES: [(&str, &str, [&str; 2]); 4] = [
    ("Expr.str.to_date", "%Y-%m-%d", ["2024-01-01", "2024-03-05"]),
    (
        "Expr.str.to_datetime",
        "%Y-%m-%d %H:%M:%S",
        ["2024-01-01 00:00:00", "2024-03-05 13:30:00"],
    ),
    ("Expr.str.to_time", "%H:%M:%S", ["01:00:00", "13:30:00"]),
    (STRPTIME, "%Y-%m-%d", ["2024-01-01", "2024-03-05"]),
];

/// The format and the strings of [`PARSES`] for `entry`.
fn parse_of(entry: &Entry) -> Option<(&'static str, [&'static str; 2])> {
    PARSES
        .iter()
        .find(|(id, _, _)| *id == entry.id().as_str())
        .map(|(_, format, strings)| (*format, *strings))
}

/// The calls that decode each string or binary value, of which no column of the world holds a
/// valid one: without `strict` Polars gives a null for such a value in place of its refusal.
const DECODES: [&str; 2] = ["Expr.bin.decode", "Expr.str.decode"];

/// The calls whose body Polars takes from the elements and not from a column: a body of another
/// height than the sub-arrays, and a predicate that is no `Boolean`.
const BODIES_OF_THE_ELEMENTS: [&str; 2] = ["Expr.arr.eval", "Expr.list.filter"];

/// Whether the run gives `parameter` of `entry` an argument in `run_call`: each needed one; the
/// days of `duration`, whose parts are all optional, and whose call of literals alone Polars folds
/// into a literal, which a rule refuses; `strict` of a call of [`DECODES`]; and the format of a
/// call of [`PARSES`] that is given one.
fn is_given_by_the_run(entry: &Entry, parameter: &Parameter, run_call: &RunCall) -> bool {
    parameter.is_needed()
        || (DECODES.contains(&entry.id().as_str()) && parameter.name() == "strict")
        || (entry.id().as_str() == "polars.duration" && parameter.name() == "days")
        || (run_call.parsed && parameter.name() == "format" && parse_of(entry).is_some())
}

/// The argument of `parameter` that [`Arguments`] does not write, or `None` where it does: the
/// literal of [`axes::filler_of`] for what is no expression, for a count, an offset, a length or a
/// share, which the guards of a size read, and for the patterns a string method matches many of at
/// once, which are one list for the whole column. A count is `1` where the call takes counts of
/// one, and the body of a call of [`BODIES_OF_THE_ELEMENTS`]. Values that no filler and no column
/// of the world give: `strict` of `False` for a call of [`DECODES`], a duration string where the
/// catalogue says the parameter holds one, a JSON path where it says it holds one, two names for
/// the fields of the world's `Struct`, which Polars takes as many names of as it has fields, the
/// dtype `Date` of `str.strptime`, whose dtype is temporal, and the format of [`PARSES`].
fn written_by_the_run(
    entry: &Entry,
    parameter: &Parameter,
    receiver: &Column,
    run_call: &RunCall,
) -> Option<Result<Value, String>> {
    if entry.id().as_str() == STRPTIME && parameter.name() == "dtype" {
        return Some(Ok(dtype("Date")));
    }
    if let Some((format, _)) = parse_of(entry)
        && parameter.name() == "format"
    {
        return Some(Ok(string(format)));
    }
    if DECODES.contains(&entry.id().as_str()) && parameter.name() == "strict" {
        return Some(Ok(doc::boolean(false)));
    }
    if parameter.is_json_path() {
        return Some(Ok(string("$.a")));
    }
    if entry.id().as_str() == "Expr.struct.rename_fields" {
        return Some(Ok(many(vec![string("a"), string("b")])));
    }
    let is_expression = matches!(parameter.kind(), ParameterKind::Expression(_));
    if is_expression && parameter.duration_string().is_some() {
        return Some(Ok(string_literal("1d")));
    }
    // The tables of the run hold `n`, sorted and with no null, as their index column.
    if entry.id().as_str() == "Expr.rolling" && parameter.kind() == ParameterKind::Column {
        return Some(Ok(doc::columns(&["n"])));
    }
    if run_call.counts_of_one && parameter.role().is_a_count() {
        return Some(Ok(if is_expression {
            integer_literal(1)
        } else {
            integer(1)
        }));
    }
    let is_literal = !is_expression
        || parameter.role().is_a_count()
        || matches!(parameter.role(), Role::Length | Role::Share)
        || parameter.name() == "offset"
        || (parameter.body().is_some() && BODIES_OF_THE_ELEMENTS.contains(&entry.id().as_str()))
        || (entry.id().as_str().starts_with("Expr.str.")
            && matches!(parameter.name(), "patterns" | "replace_with"));
    is_literal.then(|| axes::filler_of(entry, parameter, Some(receiver)))
}

/// The call of `entry` on `receiver` with `arguments`, and the names of the columns it reads.
/// `argument` names a column of the table the arguments stand in.
fn call_with_arguments(
    entry: &'static Entry,
    receiver: &Column,
    run_call: &RunCall,
    argument: &dyn Fn(&Column) -> String,
) -> Result<(Value, Vec<String>), String> {
    let arguments = run_call.arguments;
    let world = World::get();
    let of_receiver = match receiver.class {
        Some(Representative::List(inner) | Representative::Array(inner))
            if axes::takes_only_nested(entry) =>
        {
            world.column(inner.class().name())
        }
        _ => receiver,
    };
    let mut given = Map::new();
    let mut read = Vec::new();
    for parameter in entry
        .parameters()
        .iter()
        .filter(|held| is_given_by_the_run(entry, held, run_call))
    {
        let value = match written_by_the_run(entry, parameter, receiver, run_call) {
            Some(written) => written?,
            None => {
                let written = match arguments {
                    Arguments::OfTheReceiver | Arguments::Columns(_) => {
                        let of = match arguments {
                            Arguments::Columns(class) => world.column(class.name()),
                            _ => of_receiver,
                        };
                        let name = argument(of);
                        read.push(name.clone());
                        column(&name)
                    }
                    Arguments::Literals(class) => expression_from(
                        literals::one_of(class)
                            .ok_or("the editor writes no literal of the class")?
                            .call(),
                        vec![],
                    ),
                    Arguments::ZeroLists => Listed::of(vec![Written::Integer(0)]).expression(None),
                };
                match parameter.shape() {
                    Shape::Many => many(vec![written]),
                    Shape::One | Shape::PerItem(_) => written,
                }
            }
        };
        given.insert(parameter.name().to_owned(), value);
    }
    Ok((call(entry.id().as_str(), Value::Object(given)), read))
}

/// The column of the world that stands for the receiver of `call`.
fn receiver_of(call: &RunCall) -> &'static Column {
    let world = World::get();
    match (&call.form, call.receiver) {
        (_, Some(class)) => world.column(class.name()),
        (Form::Function(Some(entry)) | Form::Method(Some(entry)), None) => {
            world.column(axes::accepted_class(entry).name())
        }
        _ => world.column(COLUMN),
    }
}

/// How the predicate of the run holds its call.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Held {
    /// In a struct with a column of each table, so that the predicate reads both.
    #[default]
    Zipped,
    /// Alone, so that Polars' analysis of the call is that of the predicate.
    Alone,
}

fn held() -> Choices<Held> {
    Choices::of(
        "predicate",
        [
            ("the call zipped with columns", Held::Zipped),
            ("the call alone", Held::Alone),
        ],
    )
}

#[derive(Default, Clone)]
struct OfRun {
    call: RunCall,
    held: Held,
    receiver: Receiver,
    how: Option<&'static str>,
    rows: Option<TableRows>,
    engine: Option<Engine>,
}

/// A predicate of the run, and the tables it stands over.
struct Built {
    predicate: Value,
    first: DataFrame,
    second: DataFrame,
}

/// The predicate of the call of `point`: the hash of what the call gives, alone or in a struct
/// with a column of each table, is even, so that the rows it keeps depend on the values that the
/// call gives.
fn built_of_run(point: &OfRun) -> Result<Built, String> {
    let world = World::get();
    let of_receiver = receiver_of(&point.call);
    let in_first = point.receiver == Receiver::First;
    let receiver_name = |column: &Column| {
        if in_first {
            column.name.clone()
        } else {
            column.other_name()
        }
    };
    let argument_name = |column: &Column| {
        if in_first {
            column.other_name()
        } else {
            column.name.clone()
        }
    };
    let held_receiver = Column {
        name: receiver_name(of_receiver),
        ..of_receiver.clone()
    };
    let of_call = |entry: &'static Entry| {
        call_with_arguments(entry, &held_receiver, &point.call, &argument_name)
    };
    let (expression, mut read) = match &point.call.form {
        Form::Function(Some(entry)) => {
            let (root, read) = of_call(entry)?;
            (expression_from(root, vec![]), read)
        }
        Form::Method(Some(entry)) => {
            let (method, mut read) = of_call(entry)?;
            read.push(held_receiver.name.clone());
            let root = call(
                "polars.col",
                json!({ "name": { "columns": [held_receiver.name] } }),
            );
            (expression_from(root, vec![method]), read)
        }
        _ => (
            expression_from(
                call(
                    "polars.struct",
                    json!({ "named_exprs": named(vec![("x", column(&held_receiver.name))]) }),
                ),
                vec![],
            ),
            vec![held_receiver.name.clone()],
        ),
    };
    // The columns of each table that the predicate reads, and the helpers of no null.
    let of_table = |table: &DataFrame, helper: &str, columns: &[String]| {
        let mut names = vec![helper.to_owned()];
        for name in columns {
            if !names.contains(name) && table.column(name).is_ok() {
                names.push(name.clone());
            }
        }
        table.select(names).expect("columns of the world")
    };
    read.push(of_receiver.name.clone());
    read.push(of_receiver.other_name());
    let parity = [
        call("Expr.hash", json!({})),
        call("Expr.mod", json!({ "other": integer_literal(2) })),
        call("Expr.eq", json!({ "other": integer_literal(0) })),
    ];
    let predicate = match point.held {
        Held::Alone => then(expression, parity),
        Held::Zipped => expression_from(
            call(
                "polars.struct",
                json!({ "exprs": many(vec![expression, column("n"), column("rn")]) }),
            ),
            parity.to_vec(),
        ),
    };
    let mut first = of_table(world.frame(), "n", &read);
    let mut second = of_table(world.other(), "rn", &read);
    if let Form::Method(Some(entry)) = &point.call.form
        && let Some((_, [one, other])) = parse_of(entry)
        && point.call.parsed
    {
        let strings = Series::new(
            held_receiver.name.as_str().into(),
            [Some(one), None, Some(other)],
        );
        let table = if in_first { &mut first } else { &mut second };
        table
            .with_column(strings.into())
            .expect("a column of as many values");
    }
    Ok(Built {
        predicate,
        first,
        second,
    })
}

/// The rows of the cross join of `first` and `second`, each with its index, that the filter of
/// `predicate` keeps, as the harness's asker gives them, and those without a match that `how`
/// keeps.
fn filtered_by_a_filter(
    first: &DataFrame,
    second: &DataFrame,
    predicate: &Value,
    how: &str,
) -> PolarsResult<DataFrame> {
    let crossed = first
        .clone()
        .lazy()
        .cross_join(second.clone().lazy(), None)
        .collect()?;
    let case = Case::of_step(
        "LazyFrame.filter",
        json!({ "predicates": many(vec![predicate.clone()]) }),
        crossed.clone(),
        Connections::new(),
    )
    .expect("a document");
    let none = |_: &str| None;
    let matched = panics::watch(|| {
        ask::collect_on(
            Engine::Auto,
            &case.document.steps()[0],
            0,
            &crossed,
            Connected::tables(&none),
            usize::MAX,
        )
    })
    .map_err(|panic| PolarsError::ComputeError(panic.to_string().into()))?
    .map_err(|said| PolarsError::ComputeError(said.into()))?;
    with_the_unmatched(first, second, matched, how)
}

/// The tables of `built`, shaped by `rows`, each with its index.
fn numbered_of_run(built: &Built, rows: TableRows) -> (DataFrame, DataFrame) {
    let numbered = |frame: &DataFrame, index: &str| {
        shaped(frame, rows)
            .lazy()
            .with_row_index(index, None)
            .collect()
            .expect("a row index")
    };
    (numbered(&built.first, "i"), numbered(&built.second, "j"))
}

/// What became of the engine's run of the call of `point`.
fn run_of_call(point: &OfRun) -> Judgement {
    let built = match built_of_run(point) {
        Ok(built) => built,
        Err(reason) => return Judgement(Ran::NotAsked, reason),
    };
    let how = point.how.unwrap_or("inner");
    let (first, second) = numbered_of_run(&built, point.rows.unwrap_or(TableRows::AsTheyAre));
    let case = Case::of_step(
        JOIN_WHERE,
        arguments(vec![built.predicate.clone()], point.how, None),
        first.clone(),
        Connections::new().table("other", second.clone()),
    )
    .expect("a document");
    let (of_first, of_second) = (first.clone(), second.clone());
    let predicate = built.predicate;
    let refused = point.call.refused;
    run_of(
        case,
        first,
        second,
        point.engine.unwrap_or(Engine::Auto),
        move |kept, given| {
            if refused {
                return Judgement(
                    Ran::Differs,
                    "the engine takes a call that it must refuse".to_owned(),
                );
            }
            let expected = filtered_by_a_filter(&of_first, &of_second, &predicate, how);
            same_rows(kept, &given, expected, &["i".into(), "j".into()])
        },
    )
}

fn judged_call_run(point: &OfRun) -> Judged<Judgement> {
    run_cell(run_of_call(point))
}

/// Whether the engine takes `call` on the table of rows and its rows are compared with those of
/// the cross join, which the filter of the asker must give first, and what became of its run.
fn compared_on_rows(call: &RunCall) -> (bool, Option<Ran>) {
    let point = OfRun {
        call: RunCall {
            refused: false,
            ..call.clone()
        },
        ..OfRun::default()
    };
    let Ok(built) = built_of_run(&point) else {
        return (false, None);
    };
    let (first, second) = numbered_of_run(&built, TableRows::AsTheyAre);
    if filtered_by_a_filter(&first, &second, &built.predicate, "inner").is_err() {
        return (false, None);
    }
    let Judgement(kind, said) = run_of_call(&point);
    // A sample drawn without a seed differs by chance, and its rows are compared.
    let compared =
        kind == Ran::Agreed || (kind == Ran::Differs && said.starts_with("the engine keeps"));
    (compared, Some(kind))
}

/// The classes of the world, one of each.
fn classes_of_the_world() -> Vec<Representative> {
    World::get()
        .classes("receiver")
        .iter()
        .filter_map(|(_, column)| column.class)
        .collect()
}

/// The call of `form` whose rows the engine's run compares: that with arguments of the receiver's
/// class, else the first that the search finds, else `None`. A call of [`PARSES`] is searched with
/// its format only. For a call that the rule refuses with the arguments of the receiver's class,
/// the search adds no receiver and no column of another class.
fn search(form: &Form) -> Option<RunCall> {
    let of_the_form = |receiver, arguments, counts_of_one| RunCall {
        form: form.clone(),
        receiver,
        arguments,
        counts_of_one,
        parsed: false,
        refused: false,
    };
    let classes = classes_of_the_world();
    let by_default = of_the_form(None, Arguments::OfTheReceiver, false);
    let (compared, kind) = compared_on_rows(&by_default);
    if compared {
        return Some(by_default);
    }
    if let Form::Method(Some(entry)) = form
        && parse_of(entry).is_some()
    {
        let parsed = RunCall {
            parsed: true,
            ..by_default.clone()
        };
        return compared_on_rows(&parsed).0.then_some(parsed);
    }
    let literals_only = kind == Some(Ran::NotElementwise);
    let accepted = receiver_of(&by_default).class;
    let receivers: Vec<Option<Representative>> = if literals_only {
        vec![None]
    } else {
        std::iter::once(None)
            .chain(
                classes
                    .iter()
                    .copied()
                    .filter(|class| Some(*class) != accepted)
                    .map(Some),
            )
            .collect()
    };
    let shapes: Vec<Arguments> = [Arguments::OfTheReceiver, Arguments::ZeroLists]
        .into_iter()
        .chain(classes.iter().flat_map(|class| {
            let columns = (!literals_only).then_some(Arguments::Columns(*class));
            let literal = literals::one_of(*class).map(|_| Arguments::Literals(*class));
            columns.into_iter().chain(literal)
        }))
        .collect();
    let entry = match form {
        Form::Function(Some(entry)) | Form::Method(Some(entry)) => Some(*entry),
        _ => None,
    };
    let given = || {
        entry.into_iter().flat_map(|entry| {
            entry
                .parameters()
                .iter()
                .filter(|parameter| is_given_by_the_run(entry, parameter, &by_default))
                .map(move |parameter| (entry, parameter))
        })
    };
    let column_of = World::get().column(COLUMN);
    let takes_arguments = given().any(|(entry, parameter)| {
        written_by_the_run(entry, parameter, column_of, &by_default).is_none()
    });
    let shapes = if takes_arguments {
        shapes
    } else {
        vec![Arguments::OfTheReceiver]
    };
    let counts: &[bool] = if given().any(|(_, parameter)| parameter.role().is_a_count()) {
        &[false, true]
    } else {
        &[false]
    };
    receivers.into_iter().find_map(|receiver| {
        shapes.iter().find_map(|arguments| {
            counts.iter().find_map(|counts_of_one| {
                let call = of_the_form(receiver, *arguments, *counts_of_one);
                compared_on_rows(&call).0.then_some(call)
            })
        })
    })
}

/// The forms of the run: those of [`forms`], and `str.strptime`.
fn forms_of_the_run() -> Choices<Form> {
    let all = forms();
    let mut axis = Choices::new("call");
    for (label, form) in all.iter() {
        axis = axis.with(label, form.clone());
    }
    for left in all.left_out() {
        if left.label != STRPTIME {
            axis = axis.leave_out(left.label.clone(), left.reason.clone());
        }
    }
    let strptime = dageist_catalog::entry(STRPTIME).expect("an entry");
    axis.with(STRPTIME, Form::Method(Some(strptime)))
}

/// The search of each form of [`forms_of_the_run`], by its label.
static SEARCHED: LazyLock<Vec<(String, Option<RunCall>)>> = LazyLock::new(|| {
    let calls = forms_of_the_run();
    let forms: Vec<(&str, &Form)> = calls.iter().collect();
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8)
            .map(|first| {
                let forms = &forms;
                scope.spawn(move || {
                    forms
                        .iter()
                        .skip(first)
                        .step_by(8)
                        .map(|(label, form)| ((*label).to_owned(), search(form)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut found: Vec<_> = threads
            .into_iter()
            .flat_map(|thread| thread.join().expect("a search that does not panic"))
            .collect();
        found.sort_by(|(first, _), (second, _)| first.cmp(second));
        found
    })
});

/// The calls of the run: each form of [`forms_of_the_run`] with arguments of the receiver's class,
/// and, where those compare no rows, with what the search finds.
fn calls_of_the_run() -> Choices<RunCall> {
    let axis = forms_of_the_run().map(|form| RunCall {
        form,
        ..RunCall::default()
    });
    let mut calls = Choices::new("call");
    for (label, call) in axis.iter() {
        calls = calls.with(
            label,
            RunCall {
                refused: NOT_ELEMENTWISE_CALLS.contains(&label),
                ..call.clone()
            },
        );
    }
    for left in axis.left_out() {
        calls = calls.leave_out(left.label.clone(), left.reason.clone());
    }
    for (label, found) in SEARCHED.iter() {
        if let Some(found) = found
            && (found.receiver.is_some()
                || found.arguments != Arguments::OfTheReceiver
                || found.counts_of_one
                || found.parsed)
        {
            calls = calls.with(format!("{label}, with arguments it takes"), found.clone());
        }
    }
    calls
}

fn call_run_verdicts() -> Verdicts<Judgement> {
    Grid::<OfRun>::new("join-where-run-of-calls")
        .axis(calls_of_the_run(), |point, call| point.call = call.clone())
        .axis(held(), |point, held| point.held = *held)
        .axis(receivers(), |point, receiver| point.receiver = *receiver)
        .axis(how(), |point, how| point.how = *how)
        .axis(rows(), |point, rows| point.rows = Some(*rows))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judged_call_run)
}

/// The lines of the pairs of dtypes, which both grids of them hold: the grid of `how` crosses no
/// `is_between` and no `!=`, so their lines name no cell there.
fn known_of_the_dtypes() -> Vec<Known<Kind>> {
    let of = |kind, pattern, saying: &[&'static str], reason| {
        Known::new(kind, pattern, reason)
            .saying_one_of(saying)
            .shared()
    };
    let nested = || Pattern::new().contains_one_of("dtypes", ["Array(", "List("]);
    let no_class = || Pattern::new().contains_one_of("dtypes", ["List(Struct"]);
    vec![
        of(
            Kind::WalkRefusesOnly,
            nested().one_of("comparison", ["==", "!=", "eq_missing", "ne_missing"]),
            &["rule element-dtype-is-measured"],
            "`element-dtype-is-measured` refuses an equality of lists or arrays of an inner dtype \
             the tables did not measure it on, as in a `filter`; Polars takes it: stricter by \
             design (#607)",
        ),
        of(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("table", "no rows")
                .contains_one_of("dtypes", ["Array(", "List(", "Struct("])
                .one_of("engine", ["streaming", "the one Polars picks"]),
            &["comparison between series"],
            "the tables record that Polars refuses the order comparison of lists, arrays or \
             structs where it compares values, and the walk refuses it as in a `filter`; a table of \
             no rows makes no pair to compare, and the streaming engine, which the one Polars picks \
             may be, answers, where the in-memory engine refuses: stricter by design (#607)",
        ),
        of(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("table", ["no rows", "every column all null"])
                .contains_one_of("dtypes", ["Array(", "List(", "Duration("]),
            &[
                "cannot cast Array type",
                "cannot cast List type",
                "casting from Duration",
                "comparison between series of dtype: Duration",
            ],
            "the tables record that Polars refuses a cast that the comparison makes, or a \
             comparison of a `Duration` with a `String`, where it reads values, and the walk refuses \
             it as in a `filter`; a table of no rows or of nulls alone holds no value, and Polars \
             answers: stricter by design (#607)",
        ),
        of(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("comparison", "is_between")
                .contains_one_of("dtypes", ["String"])
                .contains_one_of("dtypes", ["Struct("]),
            &[
                "conversion from",
                "comparison between series of dtype: struct",
            ],
            "Polars splits an `is_between` into two comparisons before it checks them, which take a \
             `String` beside a `Struct`; the walk refuses the `is_between`, as in a `filter`: \
             stricter by design (#607)",
        ),
        of(
            Kind::WalkRefusesOnly,
            Pattern::new().contains_one_of("dtypes", ["String"]),
            &["cannot compare 'date/datetime/time' to a string value"],
            "a comparison of a `String` with a temporal column across the two tables, which Polars \
             takes in `join_where` and refuses in a `filter`: the walk refuses it as in a `filter`, \
             stricter by design (#607)",
        ),
        of(
            Kind::PolarsRefusesOnly,
            Pattern::new().starts("dtypes", UNEQUAL),
            &["'join_where' cannot compare"],
            "Polars refuses at schema resolution a comparison across the two tables of dtypes with \
             no lossless supertype, such as an integer beside a float or a temporal dtype beside a \
             numeric one, which a `filter` takes; the walk judges it as a filter's and leaves it to \
             Polars (#607)",
        ),
        of(
            Kind::CannotTellPolarsAllows,
            no_class(),
            &["the dtype of the expression before"],
            "the walk has no class of the dtype of the column of the first table, a list of \
             structs, and cannot tell what follows it, as in a `filter`; Polars takes the \
             comparison (#237)",
        ),
        of(
            Kind::CannotTellPolarsAllows,
            no_class(),
            &["the dtype of an argument of"],
            "the walk has no class of the dtype of the column of the second table, a list of \
             structs, and cannot tell what it is compared with, as in a `filter`; Polars takes \
             the comparison (#237)",
        ),
        of(
            Kind::CannotTellPolarsAllows,
            Pattern::new().contains_one_of("dtypes", ["Struct("]),
            &["are cast field by field"],
            "the walk does not tell a comparison of `Struct`s of other fields, which Polars casts \
             field by field, as in a `filter`; Polars takes it (#607)",
        ),
        of(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("comparison", "!=")
                .is("table", "every column all null")
                .is("engine", "in memory")
                .starts("dtypes", "unequal: Struct("),
            &["assertion `left == right` failed"],
            "the walk does not tell a comparison of `Struct`s of other fields, and Polars' \
             in-memory engine panics on `!=` of them where every value is null: a Polars bug \
             candidate (#292)",
        ),
        of(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("comparison", "!=")
                .is("table", "three rows, a null among them")
                .is("engine", "in memory")
                .contains_one_of("dtypes", ["Null beside Struct("]),
            &["assertion `left == right` failed"],
            "`!=` of a `Null` column and a `Struct` panics Polars' in-memory engine where it \
             compares the pairs of rows and Polars has two or more threads, as it does in a \
             `filter` of a cross join, so that a run names these cells or none by the threads \
             Polars has: a Polars bug candidate (#292)",
        ),
        of(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("comparison", "!=")
                .is("table", "every column all null")
                .is("engine", "in memory")
                .contains_one_of("dtypes", ["Struct("]),
            &["assertion `left == right` failed"],
            "`!=` of a `Struct` of nulls alone and a `Struct` or a `Null` column panics Polars' \
             in-memory engine where it compares the pairs of rows and Polars has two or more \
             threads, as it does in a `filter` of a cross join, so that a run names these cells or \
             none by the threads Polars has: a Polars bug candidate (#292)",
        ),
    ]
}

/// The calls whose counted number of values the walk refuses in a predicate, as in a `filter`.
const COUNTED: [&str; 9] = [
    "Expr.gather_every",
    "Expr.head",
    "Expr.limit",
    "Expr.rle",
    "Expr.sample",
    "Expr.slice",
    "Expr.tail",
    "polars.linear_space",
    "polars.repeat",
];

/// The calls whose argument the walk does not tell the dtype of where the grid gives it a numeric
/// literal without an explicit dtype.
const ARGUMENT_NOT_TOLD: [&str; 38] = [
    "Expr.bottom_k_by",
    "Expr.ewm_mean_by",
    "Expr.ewm_sum_by",
    "Expr.filter",
    "Expr.gather",
    "Expr.interpolate_by",
    "Expr.list.concat",
    "Expr.max_by",
    "Expr.min_by",
    "Expr.replace_strict",
    "Expr.rolling_max_by",
    "Expr.rolling_mean_by",
    "Expr.rolling_median_by",
    "Expr.rolling_min_by",
    "Expr.rolling_quantile_by",
    "Expr.rolling_rank_by",
    "Expr.rolling_std_by",
    "Expr.rolling_sum_by",
    "Expr.rolling_var_by",
    "Expr.search_sorted",
    "Expr.sort_by",
    "Expr.top_k_by",
    "polars.all_horizontal",
    "polars.any_horizontal",
    "polars.arctan2",
    "polars.coalesce",
    "polars.concat_arr",
    "polars.concat_list",
    "polars.concat_str",
    "polars.corr",
    "polars.cov",
    "polars.list",
    "polars.max_horizontal",
    "polars.mean_horizontal",
    "polars.min_horizontal",
    "polars.rolling_corr",
    "polars.rolling_cov",
    "polars.sum_horizontal",
];

/// The forms of a predicate that gives a counted number of values.
const COUNTED_FORMS: [&str; 5] = [
    "b filtered by g > a",
    "l exploded > a",
    "the head of b > a",
    "the range of the rows < b",
    "the values of b > a",
];

/// The forms of a predicate that the engine refuses as not elementwise.
const NOT_ELEMENTWISE_FORMS: [&str; 19] = [
    "a < the number of rows",
    "a < the sum of b",
    "a condition of the sum of a",
    "a filled forward < b",
    "a in b gathered",
    "a is unique",
    "a reversed < b",
    "a shifted < b",
    "a sorted < b",
    "any f",
    "b with no nulls > a",
    "f with no nulls",
    "s parsed with no format",
    "the first b > a",
    "the greatest a of each f < b",
    "the greatest b > a",
    "the rank of a < b",
    "the running evaluation of a < b",
    "the running sum of a < b",
];

#[test]
fn the_walk_and_polars_agree_on_the_dtypes_of_a_predicate_of_join_where() {
    dtypes_verdicts().assert_agree(&known_of_the_dtypes(), 100_000);
}

#[test]
fn the_walk_and_polars_agree_on_the_dtypes_of_each_how_of_join_where() {
    how_dtypes_verdicts().assert_agree(&known_of_the_dtypes(), 100_000);
}

#[test]
fn the_walk_and_polars_agree_on_the_forms_of_a_predicate_of_join_where() {
    forms_verdicts().assert_agree(
        &[
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().one_of("predicate", COUNTED_FORMS),
                "the walk refuses a predicate of a counted number of values, as in a `filter`; \
                 Polars takes it (#607)",
            )
            .saying("rule values-meet-in-count"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new().one_of("predicate", ["a == y", "a == y or f"]),
                "Polars refuses at schema resolution a comparison across the two tables of an \
                 `Int64` and a `Float64`, which have no lossless supertype; the walk judges it as \
                 a filter's and leaves it to Polars (#607)",
            )
            .saying("'join_where' cannot compare"),
            Known::new(
                Kind::PolarsRefusesOnly,
                Pattern::new()
                    .one_of("predicate", ["b with no nulls > a", "f with no nulls"])
                    .one_of(
                        "table",
                        ["three rows, a null among them", "every column all null"],
                    ),
                "the walk leaves how many values `drop_nulls` gives to the rows, as in a `filter`; \
                 on these rows they are not as many as the pairs, and Polars refuses them (#607)",
            )
            .saying("lengths don't match"),
            Known::new(
                Kind::PolarsPanicked,
                Pattern::new()
                    .is("predicate", "the greatest a of each f < b")
                    .one_of("how", ["left", "right", "full"])
                    .one_of(
                        "table",
                        ["three rows, a null among them", "every column all null"],
                    ),
                "a `join_where` that keeps the rows without a match runs a predicate with a \
                 window on parts of the pairs, in the join of the in-memory engine whichever \
                 engine is asked, and the parts share the groups of the window: Polars panics or \
                 ends the process by chance, such as where it has two threads, so that a run \
                 names some of these cells or none; the engine refuses the predicate by \
                 `join-where-predicate-is-elementwise`: a Polars bug candidate (#292)",
            )
            .saying_one_of(&[
                "assertion failed: (*idx as usize) < len",
                "assertion failed: idx < len",
                "invalid SlotMap key used",
            ])
            .shared(),
        ],
        1_500,
    );
}

#[test]
fn the_walk_and_polars_agree_on_the_names_of_the_columns_of_join_where() {
    names_verdicts().assert_agree(&[], 500);
}

#[test]
fn the_walk_and_polars_agree_on_every_call_in_a_predicate_of_join_where() {
    calls_verdicts().assert_agree(
        &[
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().one_of("call", COUNTED),
                "the walk refuses a predicate of a counted number of values, as in a `filter`; \
                 Polars resolves its schema (#607)",
            )
            .saying("cannot end in `filter`"),
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().one_of("call", ARGUMENT_NOT_TOLD),
                "the walk does not tell the dtype of a numeric literal without an explicit dtype \
                 that the grid gives an argument of the call, as in a `filter`; Polars resolves the \
                 schema (#607)",
            )
            .saying("the dtype of an argument of"),
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().is("call", "struct.field of two names"),
                "Polars refuses a field of two names, which is a selection; the builder builds the \
                 first name alone (#637), so that the harness's asker takes it: the walk refuses it",
            )
            .saying("join-where-predicate-is-no-selection"),
        ],
        400,
    );
}

#[test]
fn the_engine_takes_the_elementwise_predicates_of_join_where() {
    run_verdicts().assert_agree(
        &[
            Known::new(
                Ran::NotElementwise,
                Pattern::new().one_of("predicate", NOT_ELEMENTWISE_FORMS),
                "the predicate aggregates, reads other rows or otherwise is not elementwise, and the \
                 engine refuses it by `join-where-predicate-is-elementwise`: stricter by design \
                 (#607)",
            ),
            Known::new(
                Ran::Stricter,
                Pattern::new().one_of("predicate", COUNTED_FORMS),
                "the walk refuses a predicate of a counted number of values, as in a `filter`; \
                 Polars takes it: stricter by design (#607)",
            )
            .saying("values-meet-in-count"),
        ],
        1_500,
    );
}

/// The calls that the engine refuses as not elementwise with the arguments of the receiver's
/// class.
const NOT_ELEMENTWISE_CALLS: [&str; 124] = [
    "Expr.all",
    "Expr.any",
    "Expr.append",
    "Expr.approx_n_unique",
    "Expr.approx_quantile",
    "Expr.arg_max",
    "Expr.arg_min",
    "Expr.arg_sort",
    "Expr.arg_true",
    "Expr.arg_unique",
    "Expr.arr.explode",
    "Expr.backward_fill",
    "Expr.bin_quantiles",
    "Expr.bin_ranks",
    "Expr.bitwise_and",
    "Expr.bitwise_or",
    "Expr.bitwise_xor",
    "Expr.bottom_k",
    "Expr.bottom_k_by",
    "Expr.count",
    "Expr.cum_count",
    "Expr.cum_max",
    "Expr.cum_min",
    "Expr.cum_prod",
    "Expr.cum_sum",
    "Expr.cumulative_eval",
    "Expr.diff",
    "Expr.dot",
    "Expr.drop_nans",
    "Expr.drop_nulls",
    "Expr.entropy",
    "Expr.ewm_mean",
    "Expr.ewm_mean_by",
    "Expr.ewm_std",
    "Expr.ewm_sum",
    "Expr.ewm_sum_by",
    "Expr.ewm_var",
    "Expr.explode",
    "Expr.first",
    "Expr.forward_fill",
    "Expr.gather",
    "Expr.get",
    "Expr.has_nulls",
    "Expr.head",
    "Expr.hist",
    "Expr.implode",
    "Expr.interpolate",
    "Expr.interpolate_by",
    "Expr.is_duplicated",
    "Expr.is_empty",
    "Expr.is_first_distinct",
    "Expr.is_last_distinct",
    "Expr.is_sorted",
    "Expr.is_unique",
    "Expr.item",
    "Expr.kurtosis",
    "Expr.last",
    "Expr.len",
    "Expr.limit",
    "Expr.list.explode",
    "Expr.max",
    "Expr.max_by",
    "Expr.mean",
    "Expr.median",
    "Expr.min",
    "Expr.min_by",
    "Expr.mode",
    "Expr.n_unique",
    "Expr.nan_max",
    "Expr.nan_min",
    "Expr.null_count",
    "Expr.pct_change",
    "Expr.peak_max",
    "Expr.peak_min",
    "Expr.product",
    "Expr.quantile",
    "Expr.rank",
    "Expr.replace",
    "Expr.replace_strict",
    "Expr.reshape",
    "Expr.reverse",
    "Expr.rle",
    "Expr.rle_id",
    "Expr.rolling",
    "Expr.rolling_kurtosis",
    "Expr.rolling_max",
    "Expr.rolling_mean",
    "Expr.rolling_median",
    "Expr.rolling_min",
    "Expr.rolling_quantile",
    "Expr.rolling_rank",
    "Expr.rolling_skew",
    "Expr.rolling_std",
    "Expr.rolling_sum",
    "Expr.rolling_var",
    "Expr.sample",
    "Expr.search_sorted",
    "Expr.shift",
    "Expr.shuffle",
    "Expr.skew",
    "Expr.slice",
    "Expr.sort",
    "Expr.sort_by",
    "Expr.std",
    "Expr.str.join",
    "Expr.str.strptime",
    "Expr.str.to_date",
    "Expr.str.to_datetime",
    "Expr.str.to_time",
    "Expr.sum",
    "Expr.tail",
    "Expr.top_k",
    "Expr.top_k_by",
    "Expr.unique",
    "Expr.unique_counts",
    "Expr.value_counts",
    "Expr.var",
    "polars.corr",
    "polars.cov",
    "polars.int_range",
    "polars.len",
    "polars.rolling_corr",
    "polars.rolling_cov",
    "polars.time_range",
];

/// The calls whose receiver or columns of its class, as arguments, have a dtype that the tables or
/// a rule refuse, where Polars answers with no value.
const REFUSED_WITH_NO_VALUES: [&str; 12] = [
    "Expr.arr.join",
    "Expr.dt.base_utc_offset",
    "Expr.dt.combine",
    "Expr.dt.dst_offset",
    "Expr.filter",
    "Expr.list.set_difference",
    "Expr.list.set_intersection",
    "Expr.list.set_symmetric_difference",
    "Expr.list.set_union",
    "polars.arg_where",
    "polars.business_day_count",
    "polars.date_diff",
];

/// The calls whose counted number of values, alone as a predicate, the walk refuses and Polars
/// takes.
const COUNTED_CALLS_ALONE: [&str; 21] = [
    "Expr.append",
    "Expr.arg_true",
    "Expr.arg_unique",
    "Expr.arr.explode",
    "Expr.bottom_k",
    "Expr.bottom_k_by",
    "Expr.gather_every",
    "Expr.head",
    "Expr.limit",
    "Expr.list.explode",
    "Expr.mode",
    "Expr.rle",
    "Expr.sample",
    "Expr.slice",
    "Expr.tail",
    "Expr.top_k",
    "Expr.top_k_by",
    "Expr.unique",
    "Expr.unique_counts",
    "Expr.value_counts",
    "polars.int_range",
];

/// Why a call that adds an alias has no compared rows.
const ADDS_AN_ALIAS: &str = "it adds an alias, which `alias-is-no-join-key` refuses";
/// Why a call that selects columns has no compared rows.
const SELECTS: &str = "it selects columns, which `join-where-predicate-is-no-selection` refuses; \
     `all`, `first` and `last` given one name, which is optional, aggregate, which the elementwise \
     rule refuses";
/// Why a call of a counted number of values has no compared rows.
const COUNTED_VALUES: &str = "it gives a counted number of values, which the walk refuses";
/// Why a call that reads other rows has no compared rows.
const READS_OTHER_ROWS: &str = "it aggregates, appends, filters or reads the rows of a window, \
     which the rule refuses where the walk takes its arguments";

/// The calls for which the search finds nothing that the engine takes on the table of rows, each
/// with why, beside those of [`NOT_ELEMENTWISE_CALLS`].
const NOT_COMPARED: [(&str, &str); 39] = [
    ("Expr.alias", ADDS_AN_ALIAS),
    ("polars.arg_sort_by", ADDS_AN_ALIAS),
    ("polars.cum_sum_horizontal", ADDS_AN_ALIAS),
    ("polars.date", ADDS_AN_ALIAS),
    ("polars.ones", ADDS_AN_ALIAS),
    ("polars.row_index", ADDS_AN_ALIAS),
    ("polars.struct of a named field", ADDS_AN_ALIAS),
    ("polars.time", ADDS_AN_ALIAS),
    ("polars.zeros", ADDS_AN_ALIAS),
    ("Expr.exclude", SELECTS),
    ("Expr.struct.__getitem__", SELECTS),
    ("Expr.struct.unnest", SELECTS),
    ("polars.all", SELECTS),
    ("polars.exclude", SELECTS),
    ("polars.first", SELECTS),
    ("polars.last", SELECTS),
    ("polars.nth", SELECTS),
    ("polars.date_range", COUNTED_VALUES),
    ("polars.datetime_range", COUNTED_VALUES),
    ("polars.linear_space", COUNTED_VALUES),
    ("polars.repeat", COUNTED_VALUES),
    ("Expr.extend_constant", READS_OTHER_ROWS),
    ("Expr.filter", READS_OTHER_ROWS),
    ("Expr.index_of", READS_OTHER_ROWS),
    ("polars.arg_where", READS_OTHER_ROWS),
    ("Expr.rolling_max_by", READS_OTHER_ROWS),
    ("Expr.rolling_mean_by", READS_OTHER_ROWS),
    ("Expr.rolling_median_by", READS_OTHER_ROWS),
    ("Expr.rolling_min_by", READS_OTHER_ROWS),
    ("Expr.rolling_quantile_by", READS_OTHER_ROWS),
    ("Expr.rolling_rank_by", READS_OTHER_ROWS),
    ("Expr.rolling_std_by", READS_OTHER_ROWS),
    ("Expr.rolling_sum_by", READS_OTHER_ROWS),
    ("Expr.rolling_var_by", READS_OTHER_ROWS),
    (
        "polars.element",
        "it stands only where the elements of a list or the values of a pivot are evaluated",
    ),
    (
        "polars.field",
        "it stands only in a body over the fields of a struct",
    ),
    (
        "Expr.list.filter",
        "Polars' `join_where` refuses its predicate, which reads `element()`: it finds no column \
         `''` (a Polars bug candidate, #292)",
    ),
    (
        "Expr.list.to_array",
        "it takes sub-lists of one width, which no column of a class of the world holds",
    ),
    (
        "Expr.list.item",
        "the column of each class of lists of the world holds a sub-list of two values, of which \
         Polars refuses `list.item` at execution",
    ),
];

/// The calls of [`NOT_ELEMENTWISE_CALLS`] that the engine takes with other arguments, or with a
/// format.
const ELEMENTWISE_WITH_ARGUMENTS: [&str; 6] = [
    "Expr.replace",
    "Expr.replace_strict",
    "Expr.str.strptime",
    "Expr.str.to_date",
    "Expr.str.to_datetime",
    "Expr.str.to_time",
];

#[test]
fn each_call_is_compared_on_rows_in_the_engines_run_or_named() {
    let found: BTreeSet<&str> = SEARCHED
        .iter()
        .filter(|(_, call)| call.is_none())
        .map(|(label, _)| label.as_str())
        .collect();
    let named: BTreeSet<&str> = NOT_ELEMENTWISE_CALLS
        .into_iter()
        .filter(|call| !ELEMENTWISE_WITH_ARGUMENTS.contains(call))
        .chain(NOT_COMPARED.map(|(call, _)| call))
        .collect();
    assert_eq!(found, named);
}

#[test]
fn the_engine_takes_the_elementwise_calls_of_a_predicate_of_join_where() {
    call_run_verdicts().assert_agree(
        &[
            Known::new(
                Ran::NotElementwise,
                Pattern::new().one_of("call", NOT_ELEMENTWISE_CALLS),
                "the call aggregates, orders or draws rows, reads other rows, changes how many \
                 values there are, or reads its format or its mapping from the values of a column, \
                 and the engine refuses it by `join-where-predicate-is-elementwise`: stricter by \
                 design (#607)",
            ),
            Known::new(
                Ran::Stricter,
                Pattern::new()
                    .one_of("call", REFUSED_WITH_NO_VALUES)
                    .one_of("table", ["no rows", "every column all null"]),
                "the dtype of the receiver or of a column given to the call is one that the tables \
                 or a rule refuse where Polars reads values, and the walk refuses it as in a \
                 `filter`; a table of no rows or of nulls alone holds no value, and Polars \
                 answers: stricter by design (#607)",
            )
            .saying_one_of(&[
                "invalid series dtype",
                "operation not supported for dtype",
                "casting from",
                "filter predicate must be of type",
                "expects Date, Datetime or Time inputs",
            ]),
            Known::new(
                Ran::Stricter,
                Pattern::new()
                    .one_of("call", COUNTED_CALLS_ALONE)
                    .is("predicate", "the call alone"),
                "the call alone gives a counted number of values, which the walk refuses in a \
                 predicate, as in a `filter`; Polars takes it on some of the tables and with some \
                 numbers of threads: stricter by design (#607)",
            )
            .saying("cannot end in `filter`"),
            Known::new(
                Ran::Stricter,
                Pattern::new()
                    .is("call", "Expr.str.replace_all")
                    .is("predicate", "the call alone"),
                "Polars refuses a null as what `str.replace_all` puts where it evaluates one row, \
                 so that the engine refuses it where the asker gives rows, by how Polars splits \
                 the rows: a Polars bug candidate (#292)",
            )
            .saying("value cannot be 'null' in 'replace' expression")
            .shared(),
            Known::new(
                Ran::Stricter,
                Pattern::new().is("call", "Expr.is_in"),
                "`is_in` given a column of its own dtype, which Polars deprecates and \
                 `is-in-takes-a-list` refuses, as in a `filter`: stricter by design (#607)",
            )
            .saying("is-in-takes-a-list"),
            Known::new(
                Ran::Differs,
                Pattern::new()
                    .is("call", "Expr.str.replace_all")
                    .is("table", "every column all null"),
                "Polars refuses a null as what `str.replace_all` puts where it evaluates one row, \
                 and gives nulls where it evaluates more, so that whether the engine, the asker and \
                 the cross join refuse it depends on how Polars splits the rows, by its engine and \
                 its threads: a Polars bug candidate (#292)",
            )
            .saying("value cannot be 'null' in 'replace' expression")
            .shared(),
            Known::new(
                Ran::Differs,
                Pattern::new()
                    .is("call", "Expr.list.sample")
                    .is("table", "three rows, a null among them"),
                "a sample without a seed is drawn anew each time Polars evaluates it, as in a \
                 `filter`, so that the engine, the asker and the cross join keep other rows by \
                 chance",
            )
            .saying("the engine keeps")
            .shared(),
        ],
        10_000,
    );
}
