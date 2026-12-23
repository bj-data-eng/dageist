//! The grids of this file hold the columns that a selection takes, and their order, to Polars: the
//! names of `polars.col`, a `^...$` pattern, `*`, the indices of `nth`, `first` and `last`,
//! `polars.all`, `polars.exclude` and `Expr.exclude`. They check that the walk and Polars both
//! allow or both refuse the step of each cell, and compare the names and the dtypes that the walk
//! gives after each call with those that Polars resolves.
//!
//! What Polars does, as `dsl/selector.rs` and `dsl_to_ir` of the release read:
//!
//! - `col(name)` is a column, `col("*")` every column of the table and `col("^...$")` the columns
//!   that the pattern matches, both in the order of the table;
//! - `col(a, b)` is the columns in the order written, once each, and in the order of the table
//!   where one of them is `*` or a pattern. A name that the table lacks is refused;
//! - `nth` gives the columns at the indices in the order written, and refuses an index written
//!   twice;
//! - `all()` is `col("*")`, and `all(*names)` is `col(*names).all(ignore_nulls)`;
//! - `exclude`, which Python makes of the selector of the expression it follows, gives the columns
//!   of that selector but the ones named, in the order of the table, and refuses an expression that
//!   is no column or selector as it builds it;
//! - in `agg` and `having` of a `group_by`, `*` and a pattern leave out the columns that the output
//!   names of the keys name. A column given by name or by index stays.
//!
//! The grids are named `selections-` and what follows. What they cross, each in the in-memory
//! engine and the streaming engine:
//!
//! - `contexts`: each selection with no method after, a method that keeps the dtype, an
//!   aggregation, `alias`, a `name` method and `name.keep`, in each context that holds an
//!   expression, on a table of rows, a table with no rows and a table whose values are all null;
//! - `on-narrow-tables`: the selections on a table of one column and on a table of no column, in
//!   the contexts that read no other column;
//! - `in-groups`: the selections in `agg`, `having` and `agg` given names, beside the keys of a
//!   group by: a column, a computed column, a column under another name, a name given to another
//!   column, a literal, two columns, a pattern and a column given by its index;
//! - `excluded-from`: `exclude` after each form of a root, the selections and the calls that are
//!   none, on the contexts `select` and `agg`;
//! - `as-unique-keys`: `unique` given the selections that take no column and some that take
//!   columns, with each `keep` and `maintain_order`, on tables of rows, of no rows and of no
//!   column.
//!
//! What the axes leave out, and why, each on its axis and named in the tally: a `drop`, a
//! `drop_nulls`, a `drop_nans`, an `explode`, an `unnest` and an `unpivot` take the names of
//! columns and no selection; the dtypes of the columns that a selection takes, which the walk does
//! not give where it takes several (#419).

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::doc::{
    boolean, call, choice, column, column_then, columns, expression_from, integer, integer_literal,
    many, named, string,
};
use dageist_polars_fuzz::judge::{
    Case, Connections, Depth, Kind, Outcome, Question, exact_end_dtype_difference,
};
use polars::prelude::{
    DataFrame, DataType, Engine, IntoColumn, NamedFrom, Series, TimeUnit, TimeZone,
};
use serde_json::{Value, json};

// ---------------------------------------------------------------------------
// the tables

/// The table a cell runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Table {
    Rows,
    NoRows,
    AllNull,
    OneColumn,
    NoColumns,
}

/// The columns of the tables of the grids: `k`, the key of the groups, then `b`, `a`, `c` and `d`,
/// which are written in another order than the alphabetical one.
fn world() -> DataFrame {
    let k = Series::new("k".into(), ["x", "y", "x"]);
    let b = Series::new("b".into(), [Some(1_i64), None, Some(3)]);
    let a = Series::new("a".into(), [Some(4_i64), Some(5), None]);
    let c = Series::new("c".into(), [Some(true), None, Some(false)]);
    let d = Series::new("d".into(), [Some(0_i64), Some(1), None])
        .cast(&DataType::Datetime(
            TimeUnit::Milliseconds,
            Some(TimeZone::UTC),
        ))
        .expect("a datetime of integers");
    DataFrame::new(3, [k, b, a, c, d].map(IntoColumn::into_column).to_vec())
        .expect("columns of one height")
}

fn working(table: Table) -> DataFrame {
    let frame = world();
    match table {
        Table::Rows => frame,
        Table::NoRows => frame.clear(),
        Table::AllNull => {
            let nulls: Vec<_> = frame
                .columns()
                .iter()
                .map(|held| {
                    Series::full_null(held.name().clone(), held.len(), held.dtype()).into_column()
                })
                .collect();
            DataFrame::new(frame.height(), nulls).expect("columns of one height")
        }
        Table::OneColumn => frame.select(["b"]).expect("the column b"),
        Table::NoColumns => DataFrame::new(0, Vec::new()).expect("a table of no column"),
    }
}

fn wide_tables() -> Choices<Table> {
    Choices::of(
        "table",
        [
            ("three rows, with nulls", Table::Rows),
            ("no rows", Table::NoRows),
            ("every column all null", Table::AllNull),
        ],
    )
}

fn narrow_tables() -> Choices<Table> {
    Choices::of(
        "table",
        [
            ("one column", Table::OneColumn),
            ("no column", Table::NoColumns),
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

// ---------------------------------------------------------------------------
// the selections

/// `polars.col` of `names`: the first as `name`, the others as `more_names`.
fn col(names: &[&str]) -> Value {
    let (first, more) = names.split_first().expect("a name at least");
    let mut arguments = json!({ "name": columns(&[first]) });
    if !more.is_empty() {
        arguments["more_names"] = many(more.iter().map(|name| columns(&[name])).collect());
    }
    call("polars.col", arguments)
}

/// `polars.nth` of the indices, with `strict` as it is given.
fn nth(indices: &[i64], strict: Option<bool>) -> Value {
    let mut arguments =
        json!({ "indices": many(indices.iter().map(|index| integer(*index)).collect()) });
    if let Some(strict) = strict {
        arguments["strict"] = boolean(strict);
    }
    call("polars.nth", arguments)
}

/// A selection: the root of an expression, and the calls after it that are part of it.
#[derive(Debug, Clone)]
struct Selection {
    root: Value,
    calls: Vec<Value>,
}

impl Selection {
    fn of(root: Value) -> Self {
        Self {
            root,
            calls: Vec::new(),
        }
    }

    /// The expression of the selection and the methods `after`.
    fn expression(&self, after: &[Value]) -> Value {
        expression_from(
            self.root.clone(),
            self.calls.iter().chain(after).cloned().collect(),
        )
    }
}

/// `polars.all` of `names`, with `ignore_nulls` where it is given.
fn all(names: &[&str], ignore_nulls: Option<bool>) -> Value {
    let mut arguments = json!({});
    if !names.is_empty() {
        arguments["names"] = many(names.iter().map(|name| columns(&[name])).collect());
    }
    if let Some(ignore_nulls) = ignore_nulls {
        arguments["ignore_nulls"] = boolean(ignore_nulls);
    }
    call("polars.all", arguments)
}

/// The arguments of `exclude` of `names`: the first as `columns` and the others as
/// `more_columns`, and `columns` of no name where there is none.
fn excluding(names: &[&str]) -> Value {
    let Some((first, more)) = names.split_first() else {
        return json!({ "columns": columns(&[]) });
    };
    let mut arguments = json!({ "columns": columns(&[first]) });
    if !more.is_empty() {
        arguments["more_columns"] = many(more.iter().map(|name| columns(&[name])).collect());
    }
    arguments
}

/// `polars.exclude` of `names`.
fn exclude(names: &[&str]) -> Value {
    call("polars.exclude", excluding(names))
}

/// `Expr.exclude` of `names`.
fn then_exclude(names: &[&str]) -> Value {
    call("Expr.exclude", excluding(names))
}

/// Each form of a selection, over the columns of [`world`].
fn selections() -> Choices<Selection> {
    let of = |root| Selection::of(root);
    let excluded = |root, excludes: &[&[&str]]| Selection {
        root,
        calls: excludes.iter().map(|names| then_exclude(names)).collect(),
    };
    Choices::of(
        "selection",
        [
            ("col('b')", of(col(&["b"]))),
            ("col('zz')", of(col(&["zz"]))),
            ("col('a', 'b')", of(col(&["a", "b"]))),
            ("col('b', 'zz')", of(col(&["b", "zz"]))),
            ("col('b', 'b')", of(col(&["b", "b"]))),
            (
                "col(['k', 'c'])",
                of(call("polars.col", json!({ "name": columns(&["k", "c"]) }))),
            ),
            ("col('*')", of(col(&["*"]))),
            ("col('b', '*')", of(col(&["b", "*"]))),
            ("col('^b$')", of(col(&["^b$"]))),
            ("col('^(a|b)$')", of(col(&["^(a|b)$"]))),
            ("col('^k$')", of(col(&["^k$"]))),
            ("col('^zzz$')", of(col(&["^zzz$"]))),
            ("col('c', '^a$')", of(col(&["c", "^a$"]))),
            ("col('^.*$')", of(col(&["^.*$"]))),
            ("col('^($')", of(col(&["^($"]))),
            ("nth(2, 1)", of(nth(&[2, 1], None))),
            ("nth(0, 0)", of(nth(&[0, 0], None))),
            ("nth()", of(nth(&[], None))),
            ("nth(9)", of(nth(&[9], None))),
            ("nth(9, strict=False)", of(nth(&[9], Some(false)))),
            ("first()", of(call("polars.first", json!({})))),
            ("last()", of(call("polars.last", json!({})))),
            ("all()", of(all(&[], None))),
            ("all(ignore_nulls=False)", of(all(&[], Some(false)))),
            ("all('c')", of(all(&["c"], None))),
            ("all('c', ignore_nulls=False)", of(all(&["c"], Some(false)))),
            ("all('b')", of(all(&["b"], None))),
            ("all('c', 'b')", of(all(&["c", "b"], None))),
            ("exclude('b')", of(exclude(&["b"]))),
            ("exclude('b', 'zz')", of(exclude(&["b", "zz"]))),
            (
                "exclude(['k', 'c'])",
                of(call(
                    "polars.exclude",
                    json!({ "columns": columns(&["k", "c"]) }),
                )),
            ),
            ("exclude('^(a|b)$')", of(exclude(&["^(a|b)$"]))),
            ("exclude('*')", of(exclude(&["*"]))),
            ("exclude([])", of(exclude(&[]))),
            (
                "exclude('k', 'a', 'c', 'd')",
                of(exclude(&["k", "a", "c", "d"])),
            ),
            (
                "col('a', 'b').exclude('zz')",
                excluded(col(&["a", "b"]), &[&["zz"]]),
            ),
            ("col('b').exclude('b')", excluded(col(&["b"]), &[&["b"]])),
            ("col('zz').exclude('a')", excluded(col(&["zz"]), &[&["a"]])),
            ("col('*').exclude('a')", excluded(col(&["*"]), &[&["a"]])),
            (
                "col('^(a|b)$').exclude('b')",
                excluded(col(&["^(a|b)$"]), &[&["b"]]),
            ),
            (
                "nth(2, 1).exclude([])",
                excluded(nth(&[2, 1], None), &[&[]]),
            ),
            (
                "nth(0, 0).exclude('a')",
                excluded(nth(&[0, 0], None), &[&["a"]]),
            ),
            (
                "first().exclude('zz')",
                excluded(call("polars.first", json!({})), &[&["zz"]]),
            ),
            (
                "all().exclude('a').exclude('b', '^k$')",
                excluded(all(&[], None), &[&["a"], &["b", "^k$"]]),
            ),
            (
                "col('*').exclude('^($')",
                excluded(col(&["*"]), &[&["^($"]]),
            ),
            (
                "exclude('a').exclude('b')",
                excluded(exclude(&["a"]), &[&["b"]]),
            ),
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
            ("is_null", vec![call("Expr.is_null", json!({}))]),
        ],
    )
}

// ---------------------------------------------------------------------------
// where the expression stands

/// Where the expression stands in a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Select,
    WithColumns,
    Filter,
    Sort,
    UniqueSubset,
    JoinOn,
    JoinSides,
    GroupKey,
    Agg,
    AggNamed,
    Having,
    PartitionBy,
    OrderBy,
    ConditionPredicate,
    ConditionValue,
    PivotAggregate,
}

fn places() -> Choices<Place> {
    Choices::of(
        "context",
        [
            ("select", Place::Select),
            ("with_columns", Place::WithColumns),
            ("filter", Place::Filter),
            ("sort by", Place::Sort),
            ("unique subset", Place::UniqueSubset),
            ("join on", Place::JoinOn),
            ("join left_on and right_on", Place::JoinSides),
            ("group_by key", Place::GroupKey),
            ("agg", Place::Agg),
            ("agg by name", Place::AggNamed),
            ("having", Place::Having),
            ("over partition_by", Place::PartitionBy),
            ("over order_by", Place::OrderBy),
            ("condition predicate", Place::ConditionPredicate),
            ("condition value", Place::ConditionValue),
            ("pivot aggregate", Place::PivotAggregate),
        ],
    )
}

/// The places whose step reads no column but what the expression reads.
fn narrow_places() -> Choices<Place> {
    places().keep_unless(|_, place| {
        (!matches!(
            place,
            Place::Select
                | Place::WithColumns
                | Place::Filter
                | Place::Sort
                | Place::UniqueSubset
                | Place::JoinOn
                | Place::JoinSides
                | Place::GroupKey
        ))
        .then(|| "the step reads another column, which these tables lack".to_owned())
    })
}

/// The `group_by` by the column `k` that goes on with `then`.
fn grouped_by_k(then: Vec<Value>, working: DataFrame) -> Result<Case, String> {
    Case::of_grouping(
        json!({ "by": many(vec![column("k")]) }),
        then,
        working,
        Connections::new(),
    )
}

/// The case of the step that holds `expression` at `place`.
fn case_at(place: Place, expression: Value, working: DataFrame) -> Result<Case, String> {
    let one = |entry: &str, parameter: &str, working: DataFrame| {
        Case::of_step(
            entry,
            json!({ parameter: many(vec![expression.clone()]) }),
            working,
            Connections::new(),
        )
    };
    let select = |expression: Value, working: DataFrame| {
        Case::of_step(
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
            working,
            Connections::new(),
        )
    };
    let other = working.clone();
    match place {
        Place::Select => one("LazyFrame.select", "exprs", working),
        Place::WithColumns => one("LazyFrame.with_columns", "exprs", working),
        Place::Filter => one("LazyFrame.filter", "predicates", working),
        Place::Sort => one("LazyFrame.sort", "by", working),
        Place::UniqueSubset => one("LazyFrame.unique", "subset", working),
        Place::JoinOn => Case::of_step(
            "LazyFrame.join",
            json!({ "other": { "table": "other" }, "on": many(vec![expression.clone()]) }),
            working,
            Connections::new().table("other", other),
        ),
        Place::JoinSides => Case::of_step(
            "LazyFrame.join",
            json!({
                "other": { "table": "other" },
                "left_on": many(vec![expression.clone()]),
                "right_on": many(vec![expression.clone()]),
            }),
            working,
            Connections::new().table("other", other),
        ),
        Place::GroupKey => Case::of_grouping(
            json!({ "by": many(vec![expression.clone()]) }),
            vec![call("LazyGroupBy.len", json!({}))],
            working,
            Connections::new(),
        ),
        Place::Agg => grouped_by_k(
            vec![call(
                "LazyGroupBy.agg",
                json!({ "aggs": many(vec![expression.clone()]) }),
            )],
            working,
        ),
        Place::AggNamed => grouped_by_k(
            vec![call(
                "LazyGroupBy.agg",
                json!({ "named_aggs": named(vec![("out", expression.clone())]) }),
            )],
            working,
        ),
        Place::Having => grouped_by_k(
            vec![
                call(
                    "LazyGroupBy.having",
                    json!({ "predicates": many(vec![expression.clone()]) }),
                ),
                call("LazyGroupBy.len", json!({})),
            ],
            working,
        ),
        Place::PartitionBy => select(
            column_then(
                "b",
                vec![
                    call("Expr.sum", json!({})),
                    call(
                        "Expr.over",
                        json!({ "partition_by": many(vec![expression.clone()]) }),
                    ),
                ],
            ),
            working,
        ),
        Place::OrderBy => select(
            column_then(
                "b",
                vec![
                    call("Expr.cum_sum", json!({})),
                    call(
                        "Expr.over",
                        json!({ "order_by": many(vec![expression.clone()]) }),
                    ),
                ],
            ),
            working,
        ),
        Place::ConditionPredicate => select(
            expression_from(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![expression.clone()]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": column("b") })),
                    call("Then.otherwise", json!({ "statement": column("a") })),
                ],
            ),
            working,
        ),
        Place::ConditionValue => select(
            expression_from(
                call(
                    "polars.when",
                    json!({ "predicates": many(vec![column("c")]) }),
                ),
                vec![
                    call("When.then", json!({ "statement": expression.clone() })),
                    call(
                        "Then.otherwise",
                        json!({ "statement": expression_from(
                            call("polars.lit", json!({ "value": { "boolean": null } })),
                            Vec::new(),
                        ) }),
                    ),
                ],
            ),
            working,
        ),
        Place::PivotAggregate => Case::of_step(
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["k"] },
                "on_columns": { "table": "on_k" },
                "index": { "columns": ["a"] },
                "values": { "columns": ["b"] },
                "aggregate_function": expression.clone(),
            }),
            working,
            Connections::new().table(
                "on_k",
                polars::prelude::df!("k" => ["x", "y"]).expect("the values"),
            ),
        ),
    }
}

// ---------------------------------------------------------------------------
// the cells

#[derive(Default, Clone)]
struct Point {
    selection: Option<Selection>,
    after: Vec<Value>,
    place: Option<Place>,
    table: Option<Table>,
    engine: Option<Engine>,
    /// The keys of a group by, and the call that aggregates the selection.
    keys: Option<Value>,
    aggregated: Option<Aggregated>,
    /// The keys of `unique`, and the rest of its arguments.
    subset: Option<Vec<Value>>,
    keep: Option<&'static str>,
    maintain_order: Option<bool>,
    /// What `exclude` follows, and the names it is given.
    receiver: Option<Value>,
    excluded: Option<&'static [&'static str]>,
}

fn question() -> Question {
    Question::any_refusal()
        .at(Depth::Execution)
        .with_dtypes()
        .with_names()
        .cannot_tell(|_| true)
        .holding_none()
}

/// Judges the case, and holds the dtype in full that the walk gives to what Polars resolves where
/// the expression stands in a select and both allow it.
fn judged(point: &Point, built: Result<Case, String>) -> Judged<Outcome> {
    let in_full = built
        .as_ref()
        .ok()
        .filter(|_| point.place == Some(Place::Select))
        .map(exact_end_dtype_difference);
    let mut question = question().on(point.engine.expect("an engine"));
    // The names a pivot's aggregate gives are those of the columns the pivot makes, which no name
    // of an expression decides.
    question.names = point.place != Some(Place::PivotAggregate);
    let judged = question.judge(built);
    match (judged.outcome(), in_full.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

fn judge_in_a_context(point: &Point) -> Judged<Outcome> {
    let selection = point.selection.as_ref().expect("a selection");
    let built = case_at(
        point.place.expect("a context"),
        selection.expression(&point.after),
        working(point.table.expect("a table")),
    );
    judged(point, built)
}

fn contexts_grid(
    name: &'static str,
    contexts: Choices<Place>,
    tables: Choices<Table>,
) -> Verdicts<Outcome> {
    Grid::<Point>::new(name)
        .axis(selections(), |point, selection| {
            point.selection = Some(selection.clone());
        })
        .axis(followers(), |point, after| point.after = after.clone())
        .axis(contexts, |point, place| point.place = Some(*place))
        .axis(tables, |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judge_in_a_context)
}

#[test]
fn the_columns_a_selection_takes_in_each_context_are_what_polars_takes() {
    contexts_grid("selections-contexts", places(), wide_tables()).assert_agree(&known(), 500);
}

#[test]
fn the_columns_a_selection_takes_of_a_narrow_table_are_what_polars_takes() {
    contexts_grid(
        "selections-on-narrow-tables",
        narrow_places(),
        narrow_tables(),
    )
    .assert_agree(&known_on_narrow_tables(), 300);
}

// ---------------------------------------------------------------------------
// the keys of a group by

/// The call of a group by that takes the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aggregated {
    Agg,
    AggNamed,
    Having,
}

fn aggregated() -> Choices<Aggregated> {
    Choices::of(
        "call",
        [
            ("agg", Aggregated::Agg),
            ("agg by name", Aggregated::AggNamed),
            ("having", Aggregated::Having),
        ],
    )
}

/// The keys of the group by, as the arguments of `group_by`.
fn keys() -> Choices<Value> {
    let by = |keys: Vec<Value>| json!({ "by": many(keys) });
    let key = |root: Value| expression_from(root, Vec::new());
    Choices::of(
        "keys",
        [
            ("k", by(vec![column("k")])),
            (
                "b + 1",
                by(vec![column_then(
                    "b",
                    vec![call("Expr.add", json!({ "other": integer_literal(1) }))],
                )]),
            ),
            (
                "a.alias('z')",
                by(vec![column_then(
                    "a",
                    vec![call("Expr.alias", json!({ "name": string("z") }))],
                )]),
            ),
            (
                "b=col('k')",
                json!({ "named_by": named(vec![("b", column("k"))]) }),
            ),
            ("lit(1)", by(vec![integer_literal(1)])),
            ("col('k', 'c')", by(vec![key(col(&["k", "c"]))])),
            ("col('^k$')", by(vec![key(col(&["^k$"]))])),
            ("nth(0)", by(vec![key(nth(&[0], None))])),
        ],
    )
}

/// The selections a group by takes, over the columns of [`world`]: forms of the contexts, and
/// selections that hold the key `k` by its name or by its index followed by an `exclude` of it,
/// written out, as `*` or as a pattern.
fn selections_in_groups() -> Choices<Selection> {
    let holding_the_key = [
        ("col('k', 'b')", col(&["k", "b"])),
        ("nth(0, 1)", nth(&[0, 1], None)),
        ("first()", call("polars.first", json!({}))),
    ];
    let mut axis = selections().keep_unless(|label, _| {
        (!matches!(
            label,
            "col('b')"
                | "col('zz')"
                | "col('a', 'b')"
                | "col(['k', 'c'])"
                | "col('*')"
                | "col('b', '*')"
                | "col('^b$')"
                | "col('^(a|b)$')"
                | "col('^k$')"
                | "col('c', '^a$')"
                | "col('^.*$')"
                | "nth(2, 1)"
                | "first()"
                | "all()"
                | "all('c')"
                | "exclude('b')"
                | "exclude('k', 'a', 'c', 'd')"
                | "col('a', 'b').exclude('zz')"
                | "col('*').exclude('a')"
                | "col('^(a|b)$').exclude('b')"
                | "nth(2, 1).exclude([])"
                | "first().exclude('zz')"
        ))
        .then(|| {
            "the grid of the contexts holds this form, and the keys change nothing of it".to_owned()
        })
    });
    for (held, root) in holding_the_key {
        for excluded in ["k", "*", "^k$"] {
            axis = axis.with(
                format!("{held}.exclude('{excluded}')"),
                Selection {
                    root: root.clone(),
                    calls: vec![then_exclude(&[excluded])],
                },
            );
        }
    }
    axis
}

fn followers_in_groups() -> Choices<Vec<Value>> {
    let mut axis = Choices::of(
        "after",
        [
            ("nothing", Vec::new()),
            ("sum", vec![call("Expr.sum", json!({}))]),
            ("first", vec![call("Expr.first", json!({}))]),
            ("name.keep", vec![call("Expr.name.keep", json!({}))]),
            ("is_null", vec![call("Expr.is_null", json!({}))]),
        ],
    );
    axis = axis.with(
        "name.prefix",
        vec![call("Expr.name.prefix", json!({ "prefix": string("p_") }))],
    );
    axis
}

fn judge_in_a_group(point: &Point) -> Judged<Outcome> {
    let selection = point.selection.as_ref().expect("a selection");
    let expression = selection.expression(&point.after);
    let then = match point.aggregated.expect("a call") {
        Aggregated::Agg => vec![call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![expression]) }),
        )],
        Aggregated::AggNamed => vec![call(
            "LazyGroupBy.agg",
            json!({ "named_aggs": named(vec![("out", expression)]) }),
        )],
        Aggregated::Having => vec![
            call(
                "LazyGroupBy.having",
                json!({ "predicates": many(vec![expression]) }),
            ),
            call("LazyGroupBy.len", json!({})),
        ],
    };
    let built = Case::of_grouping(
        point.keys.clone().expect("keys"),
        then,
        working(point.table.expect("a table")),
        Connections::new(),
    );
    judged(point, built)
}

fn group_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("selections-in-groups")
        .axis(keys(), |point, keys| point.keys = Some(keys.clone()))
        .axis(aggregated(), |point, call| point.aggregated = Some(*call))
        .axis(selections_in_groups(), |point, selection| {
            point.selection = Some(selection.clone());
        })
        .axis(followers_in_groups(), |point, after| {
            point.after = after.clone();
        })
        .axis(
            wide_tables().keep_unless(|_, table| {
                (*table == Table::AllNull).then(|| {
                    "the values of the keys change nothing of the names, and the grid of the contexts holds them".to_owned()
                })
            }),
            |point, table| point.table = Some(*table),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judge_in_a_group)
}

#[test]
fn the_columns_a_selection_takes_beside_the_keys_of_a_group_are_what_polars_takes() {
    group_grid().assert_agree(&known_groups(), 500);
}

// ---------------------------------------------------------------------------
// what `exclude` follows

/// Each form of the expression that `exclude` follows: the selections, and the calls that are none,
/// over the columns of [`world`].
fn receivers() -> Choices<Value> {
    let of = |root: Value, then: Vec<Value>| expression_from(root, then);
    let plain = |root: Value| expression_from(root, Vec::new());
    let condition = |otherwise: bool| {
        let mut then = vec![call("When.then", json!({ "statement": column("b") }))];
        if otherwise {
            then.push(call("Then.otherwise", json!({ "statement": column("a") })));
        }
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![column("c")]) }),
            ),
            then,
        )
    };
    let function = |entry: &str, names: &[&str]| {
        plain(call(
            entry,
            json!({ "exprs": many(names.iter().map(|name| column(name)).collect()) }),
        ))
    };
    Choices::of(
        "receiver",
        [
            ("col('b')", plain(col(&["b"]))),
            ("col('a', 'b')", plain(col(&["a", "b"]))),
            ("col('*')", plain(col(&["*"]))),
            ("col('^(a|b)$')", plain(col(&["^(a|b)$"]))),
            ("nth(0)", plain(nth(&[0], None))),
            ("first()", plain(call("polars.first", json!({})))),
            ("last()", plain(call("polars.last", json!({})))),
            ("all()", plain(all(&[], None))),
            ("exclude('a')", plain(exclude(&["a"]))),
            (
                "col('*').exclude('a')",
                of(col(&["*"]), vec![then_exclude(&["a"])]),
            ),
            (
                "first('b')",
                plain(call(
                    "polars.first",
                    json!({ "columns": many(vec![columns(&["b"])]) }),
                )),
            ),
            (
                "last('a', 'b')",
                plain(call(
                    "polars.last",
                    json!({ "columns": many(vec![columns(&["a"]), columns(&["b"])]) }),
                )),
            ),
            ("all('c')", plain(all(&["c"], None))),
            ("lit(1)", integer_literal(1)),
            ("len()", plain(call("polars.len", json!({})))),
            (
                "col('b').abs()",
                of(col(&["b"]), vec![call("Expr.abs", json!({}))]),
            ),
            (
                "col('b').alias('z')",
                of(
                    col(&["b"]),
                    vec![call("Expr.alias", json!({ "name": string("z") }))],
                ),
            ),
            (
                "col('b').name.keep()",
                of(col(&["b"]), vec![call("Expr.name.keep", json!({}))]),
            ),
            (
                "col('b').sum()",
                of(col(&["b"]), vec![call("Expr.sum", json!({}))]),
            ),
            (
                "col('*').exclude('a').abs()",
                of(
                    col(&["*"]),
                    vec![then_exclude(&["a"]), call("Expr.abs", json!({}))],
                ),
            ),
            (
                "nth().abs()",
                of(nth(&[], None), vec![call("Expr.abs", json!({}))]),
            ),
            ("struct(col('b'))", function("polars.struct", &["b"])),
            (
                "sum_horizontal(col('b'), col('a'))",
                function("polars.sum_horizontal", &["b", "a"]),
            ),
            ("row_index()", plain(call("polars.row_index", json!({})))),
            (
                "ones(3)",
                plain(call("polars.ones", json!({ "n": integer_literal(3) }))),
            ),
            ("when.then", condition(false)),
            ("when.then.otherwise", condition(true)),
        ],
    )
}

fn judge_excluded_from(point: &Point) -> Judged<Outcome> {
    let mut receiver = point.receiver.clone().expect("a receiver");
    let names = point.excluded.expect("names to exclude");
    receiver["expression"]["methods"]
        .as_array_mut()
        .expect("an expression argument")
        .push(then_exclude(names));
    let built = case_at(
        point.place.expect("a context"),
        receiver,
        working(point.table.expect("a table")),
    );
    judged(point, built)
}

fn excluded_from_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("selections-excluded-from")
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of(
                "excluded",
                [
                    ("'a'", &["a"][..]),
                    ("'b'", &["b"][..]),
                    ("'zz'", &["zz"][..]),
                ],
            ),
            |point, names| point.excluded = Some(*names),
        )
        .axis(
            places().keep_unless(|_, place| {
                (!matches!(place, Place::Select | Place::Agg)).then(|| {
                    "the grid of the contexts holds where a selection stands, and what follows it decides nothing of the context".to_owned()
                })
            }),
            |point, place| point.place = Some(*place),
        )
        .axis(wide_tables(), |point, table| point.table = Some(*table))
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judge_excluded_from)
}

#[test]
fn exclude_follows_a_selection_and_no_other_expression_as_polars_says() {
    excluded_from_grid().assert_agree(&known_excluded_from(), 300);
}

// ---------------------------------------------------------------------------
// the keys of unique

fn subsets() -> Choices<Vec<Value>> {
    let key = |root: Value| expression_from(root, Vec::new());
    let abs = |root: Value| expression_from(root, vec![call("Expr.abs", json!({}))]);
    Choices::of(
        "subset",
        [
            ("[]", Vec::new()),
            ("[nth()]", vec![key(nth(&[], None))]),
            ("[col('^zzz$')]", vec![key(col(&["^zzz$"]))]),
            ("[nth(9, strict=False)]", vec![key(nth(&[9], Some(false)))]),
            (
                "[col('^zzz$'), nth()]",
                vec![key(col(&["^zzz$"])), key(nth(&[], None))],
            ),
            ("[col('^zzz$').abs()]", vec![abs(col(&["^zzz$"]))]),
            ("[nth(), col('a')]", vec![key(nth(&[], None)), column("a")]),
            ("[col('*')]", vec![key(col(&["*"]))]),
            ("[all()]", vec![key(all(&[], None))]),
            ("[exclude('*')]", vec![key(exclude(&["*"]))]),
            (
                "[col('a').exclude('a')]",
                vec![expression_from(col(&["a"]), vec![then_exclude(&["a"])])],
            ),
            ("[exclude('b')]", vec![key(exclude(&["b"]))]),
            ("[col('^(a|b)$')]", vec![key(col(&["^(a|b)$"]))]),
            ("[col('a', 'b')]", vec![key(col(&["a", "b"]))]),
            ("[nth(0)]", vec![key(nth(&[0], None))]),
        ],
    )
}

fn judge_unique(point: &Point) -> Judged<Outcome> {
    let built = Case::of_step(
        "LazyFrame.unique",
        json!({
            "subset": many(point.subset.clone().expect("a subset")),
            "keep": choice(point.keep.expect("a keep")),
            "maintain_order": boolean(point.maintain_order.expect("an order")),
        }),
        working(point.table.expect("a table")),
        Connections::new(),
    );
    judged(point, built)
}

fn unique_grid() -> Verdicts<Outcome> {
    Grid::<Point>::new("selections-as-unique-keys")
        .axis(subsets(), |point, subset| {
            point.subset = Some(subset.clone());
        })
        .axis(
            Choices::of(
                "keep",
                [
                    ("any", "any"),
                    ("first", "first"),
                    ("last", "last"),
                    ("none", "none"),
                ],
            ),
            |point, keep| point.keep = Some(*keep),
        )
        .axis(
            Choices::of("maintain_order", [("false", false), ("true", true)]),
            |point, order| point.maintain_order = Some(*order),
        )
        .axis(
            Choices::of(
                "table",
                [
                    ("three rows, with nulls", Table::Rows),
                    ("no rows", Table::NoRows),
                    ("no column", Table::NoColumns),
                ],
            ),
            |point, table| point.table = Some(*table),
        )
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(judge_unique)
}

#[test]
fn unique_given_selections_is_what_polars_says() {
    unique_grid().assert_agree(&known_unique(), 200);
}

// ---------------------------------------------------------------------------
// the cells that are known to differ

/// The selections of [`selections`] that take several columns of the tables of the grids.
const SEVERAL: [&str; 21] = [
    "col('a', 'b')",
    "col(['k', 'c'])",
    "col('*')",
    "col('b', '*')",
    "col('^(a|b)$')",
    "col('^.*$')",
    "col('c', '^a$')",
    "nth(2, 1)",
    "all()",
    "all(ignore_nulls=False)",
    "all('c', 'b')",
    "exclude('b')",
    "exclude('b', 'zz')",
    "exclude(['k', 'c'])",
    "exclude('^(a|b)$')",
    "exclude([])",
    "col('a', 'b').exclude('zz')",
    "col('*').exclude('a')",
    "nth(2, 1).exclude([])",
    "all().exclude('a').exclude('b', '^k$')",
    "exclude('a').exclude('b')",
];

/// The words the walk says where an expression gives several columns, and so no dtype.
const NO_DTYPE: [&str; 3] = [
    "the dtype of the expression before",
    "the dtype of the root of the expression is not known",
    "the names the expression gives are not known",
];

/// An expression of several columns, which the walk names and gives no dtype.
fn several_columns(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::CannotTellPolarsAllows,
        pattern,
        "the walk names each column that a selection takes and gives none of them a dtype where \
         it takes several, so it asks no method from there on, where Polars resolves each column \
         (#419)",
    )
    .saying_one_of(&NO_DTYPE)
}

/// A name that the table lacks, which the walk does not look up.
fn a_name_the_table_lacks(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::PolarsRefusesOnly,
        pattern,
        "the walk looks up no name that `polars.col` is given outside a join's `on`: the editor \
         picks the columns of the table, so the walk is not asked for one it lacks, which Polars \
         refuses as not found, whatever the rows",
    )
    .saying("not found")
}

/// `unique` given no key, on a table of no column.
fn no_key_of_no_column(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern,
        "`unique-keys-are-not-empty` refuses a `unique` given no key whatever the table, and \
         Polars gives a table of no column as it is: stricter by design",
    )
    .saying("unique-keys-are-not-empty")
}

/// A predicate of a `having` that a table of no rows has no group to give.
fn a_having_of_no_group(pattern: Pattern) -> Known<Kind> {
    Known::new(
        Kind::WalkRefusesOnly,
        pattern,
        "the walk refuses a `having` predicate by what it gives for each group, and a table of \
         no rows has no group, so Polars accepts it: stricter by design",
    )
    .saying_one_of(&["having-gives-one-value", "having-casts-to-boolean"])
}

/// The cells that the grid of the contexts is known to differ in.
fn known() -> Vec<Known<Kind>> {
    vec![
        several_columns(Pattern::new().one_of("selection", SEVERAL)),
        a_name_the_table_lacks(Pattern::new().is("selection", "col('zz')")),
        a_having_of_no_group(
            Pattern::new()
                .is("context", "having")
                .is("table", "no rows"),
        ),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "pivot aggregate")
                .is("selection", "first()"),
            "a `pivot` aggregate must be one value per group, which the walk holds by \
             `pivot-aggregate-gives-one-value`, where Polars gives a list of the values of a \
             group: stricter by design",
        )
        .saying("pivot-aggregate-gives-one-value"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "condition predicate")
                .one_of(
                    "selection",
                    [
                        "col('b')",
                        "col('b', 'b')",
                        "col('^b$')",
                        "col('^(a|b)$').exclude('b')",
                        "exclude('k', 'a', 'c', 'd')",
                        "all('b')",
                        "all('c')",
                        "all('c', ignore_nulls=False)",
                    ],
                )
                .is("after", "sum")
                .is("engine", "streaming")
                .is("table", "no rows"),
            "the predicate of `when` is the sum of a column of integers or of `Boolean` values, \
             an integer, which `condition-predicate-is-boolean` refuses; of a table with no rows, \
             the streaming engine does not refuse a predicate that is a sum: stricter by design",
        )
        .saying("condition-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "sort by")
                .is("after", "sum")
                .one_of(
                    "selection",
                    ["col('^k$')", "first()", "first().exclude('zz')", "last()"],
                ),
            "a sort by the sum of a `String` or a `Datetime` column is a sort by a scalar, which \
             Polars leaves unevaluated; the walk holds every expression to its dtypes: stricter \
             by design",
        )
        .saying("`sum` operation not supported"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .one_of("context", ["join on", "join left_on and right_on"])
                .is("after", "name.prefix")
                .is("engine", "streaming")
                .is("table", "no rows"),
            "a Polars bug candidate (#292): the streaming engine panics on a join whose key \
             renames its column by `name.prefix`, on tables that it knows as sorted by the \
             column, such as a table with no rows",
        )
        .saying("merge_join"),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("context", "pivot aggregate")
                .is("selection", "first()")
                .is("after", "sum"),
            "`first()` in a pivot's aggregate is the values of `b`, and the harness resolves it \
             against the table, where it is the column `k`, so it compares the dtype of another \
             column",
        )
        .saying("Polars gives String"),
        Known::new(
            Kind::DtypeDiffers,
            Pattern::new()
                .is("context", "select")
                .is("selection", "last()")
                .one_of("after", ["alias", "name.keep", "name.prefix"]),
            "the walk gives a `Datetime` after `alias` or a `name` method as the example of the \
             class, `Datetime(us)` in UTC, where the column is of the time unit milliseconds, \
             which Polars keeps (#425)",
        )
        .saying("Datetime(ms, UTC)"),
    ]
}

/// The cells that the grid of the narrow tables is known to differ in.
fn known_on_narrow_tables() -> Vec<Known<Kind>> {
    vec![
        a_name_the_table_lacks(Pattern::new().is("selection", "col('zz')")),
        a_name_the_table_lacks(
            Pattern::new()
                .one_of("selection", ["col('b')", "col('b', 'b')", "all('b')"])
                .is("table", "no column"),
        ),
        a_name_the_table_lacks(
            Pattern::new()
                .one_of("selection", ["all('c')", "all('c', ignore_nulls=False)"])
                .one_of("table", ["one column", "no column"]),
        ),
        no_key_of_no_column(
            Pattern::new()
                .is("context", "unique subset")
                .is("table", "no column"),
        ),
    ]
}

/// The cells that the grid of the groups is known to differ in.
fn known_groups() -> Vec<Known<Kind>> {
    vec![
        several_columns(Pattern::new().one_of("selection", SEVERAL)),
        several_columns(Pattern::new().is("keys", "col('k', 'c')")),
        // A pattern that `exclude` is given leaves the key `k` of each of these.
        several_columns(Pattern::new().one_of(
            "selection",
            ["col('k', 'b').exclude('^k$')", "nth(0, 1).exclude('^k$')"],
        )),
        a_name_the_table_lacks(Pattern::new().is("selection", "col('zz')")),
        a_having_of_no_group(Pattern::new().is("call", "having").is("table", "no rows")),
    ]
}

/// The cells that the grid of what `exclude` follows is known to differ in.
fn known_excluded_from() -> Vec<Known<Kind>> {
    vec![several_columns(Pattern::new().one_of(
        "receiver",
        [
            "col('a', 'b')",
            "col('*')",
            "col('^(a|b)$')",
            "all()",
            "exclude('a')",
            "col('*').exclude('a')",
        ],
    ))]
}

/// The cells that the grid of the keys of `unique` is known to differ in.
fn known_unique() -> Vec<Known<Kind>> {
    vec![
        several_columns(Pattern::new().one_of(
            "subset",
            [
                "[col('*')]",
                "[col('^(a|b)$')]",
                "[col('a', 'b')]",
                "[all()]",
                "[exclude('b')]",
            ],
        )),
        no_key_of_no_column(Pattern::new().is("table", "no column")),
    ]
}
