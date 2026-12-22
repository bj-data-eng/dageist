//! The grids of this file hold to Polars the lists of keys and of Booleans of five entries. They
//! check that the walk and Polars both allow or both refuse the step of each cell.
//!
//! The entries are `Expr.top_k_by` and `Expr.bottom_k_by`, which give the `k` values of what they
//! follow whose keys rank highest or lowest; `polars.arg_sort_by`, which gives the indices of the
//! rows in the order the keys put them; and the frame steps `LazyFrame.top_k` and
//! `LazyFrame.bottom_k`, which keep the `k` rows whose keys rank highest or lowest. Each takes its
//! keys as a list, and a Boolean for each key: `reverse` for the four that rank, `descending` and
//! `nulls_last` for `arg_sort_by`. `Expr.sort_by` and `LazyFrame.sort`, which take keys and
//! Booleans so already, are held beside them as the controls of the Booleans: what Python does of a
//! list of Booleans is one thing for all seven.
//!
//! What Python does before it asks Polars, as `expr/expr.py`, `functions/lazy.py` and
//! `lazyframe/frame.py` read: it parses the keys into expressions, a string being a column, and
//! `extend_bool` turns one Boolean into one for each key and refuses a list of Booleans that is not
//! as long as the keys, with `ValueError: the length of `reverse` (1) does not match the length of
//! `by` (2)`; a Boolean of the list that is not set is refused by the binding, with `TypeError:
//! 'None' is not an instance of 'bool'`. `k` of the frame steps is a `UInt32` in the Polars the
//! engine builds, so `OverflowError` for a negative one and for one above 4294967295. Everything
//! else is Polars': it takes a key of every class, a nested one included, and a key beside a column
//! whose count of values is not the rows', and it panics on a call of `top_k_by` or `bottom_k_by`
//! with no key where the table has rows, which it is meant to accept, as it accepts the empty list
//! of `sort_by` and of the steps: the walk allows it and a line names the panic. `arg_sort_by`
//! takes its first key as a parameter of its own, so a document gives it no empty list of keys.
//!
//! What the grids cross:
//!
//! - one key of every class and dtype of the world, as a column, beside a receiver of every class
//!   (the ranking methods), and as the one key of each of the other entries;
//! - two keys, every class beside every class, each a column;
//! - three keys, where a key takes its class from a list that holds one for each of these dtype
//!   groups: integers, floats, strings, Booleans, dates, datetimes, lists, structs and nulls;
//! - the forms of a key beside a key: a column, its first value as a scalar, its first row, a
//!   literal, a null with an explicit dtype, a numeric literal and a null, in every combination of
//!   a first key of a few classes and a second of every class and form;
//! - the Booleans: omitted, one Boolean each way, and a list of every length from zero to one more
//!   than the keys, true and false, with an unset Boolean among them, for one key, two and three,
//!   beside a first key of every class, in a grid of the four entries that take one parameter of
//!   Booleans, `reverse`, and a grid of the three that take two, `descending` and `nulls_last`,
//!   which are crossed with each other;
//! - the count `k`: the forms of an expression (a column, its first value as a scalar, its first
//!   row, a literal, a null with an explicit dtype and a numeric literal) for the ranking methods,
//!   and the integers at their edges for the frame steps, which take an integer and no expression;
//! - the table: three rows with a null among them, and every column all null, and no rows, which a
//!   call of no key is asked on as a table of its own, in the engine Polars picks, in memory and
//!   streaming, for the engines differ on a ranking of a column given no key;
//! - the dtype each entry gives: the receiver of every time unit, time zone and precision, stored
//!   and made by `concat_list` and `concat_arr`, nested ones included, and a datetime of every time
//!   unit in one time zone of each zone group of the time zone database, for the ranking methods,
//!   and the schema of every column of the world for the frame steps; and the calls that follow;
//! - every context: those of the tables, a window that does not join and one that does, and a
//!   pivot's aggregate.
//!
//! Polars is asked as a step, on a table of three rows and on an empty table, as the tables count a
//! combination. A cell is agreed on where the walk and Polars both allow it with the dtype Polars
//! gives, the full name of it where both allow the call in a select, or both refuse it, and the
//! dtype of the schema is compared even where execution then fails.
//!
//! What the axes leave out, and why:
//!
//! - `multithreaded` of `arg_sort_by`, which changes no result and is kept for Python's signature
//!   and not offered;
//! - a list of expressions as the first of `arg_sort_by` or of `sort_by`: Python reads it as the
//!   same call as its items given one by one, which the document holds as the keys that follow;
//! - the keys are crossed in a select only, and with the receivers that the rule of each reads: a
//!   context does not read a key differently, and the grid of every context crosses each entry with
//!   its base keys;
//! - the Booleans and `k` are crossed in a select only, for the same reason;
//! - the order of the rows that two engines give a tie or a null, which Polars does not promise:
//!   the cells compare what is allowed and the dtype, and the value tests of the builders hold the
//!   rows;
//! - what each axis that chooses its own classes leaves out, which it names itself.

use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Scale, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Kind, Outcome, Question};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::timezones;
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataFrame, Engine, Series, df};
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, NO_CLASS, given, known_unbuildable, select};
use super::two_expressions::{
    SELECT_ONLY_ARGUMENTS, THE_PAIRS_CROSS_EVERY_COLUMN, of_every_unit, question as asked,
};
use super::value_methods::{Operand, operand_forms, operands};

/// An entry of the batch, or a control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    TopKBy,
    BottomKBy,
    ArgSortBy,
    TopK,
    BottomK,
    /// A control of the Booleans: `Expr.sort_by`.
    SortBy,
    /// A control of the Booleans: `LazyFrame.sort`.
    Sort,
}

impl Which {
    /// The five entries of the batch.
    const NEW: [Self; 5] = [
        Self::TopKBy,
        Self::BottomKBy,
        Self::ArgSortBy,
        Self::TopK,
        Self::BottomK,
    ];

    /// The five and the two controls.
    const ALL: [Self; 7] = [
        Self::TopKBy,
        Self::BottomKBy,
        Self::ArgSortBy,
        Self::TopK,
        Self::BottomK,
        Self::SortBy,
        Self::Sort,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::TopKBy => "Expr.top_k_by",
            Self::BottomKBy => "Expr.bottom_k_by",
            Self::ArgSortBy => "polars.arg_sort_by",
            Self::TopK => "LazyFrame.top_k",
            Self::BottomK => "LazyFrame.bottom_k",
            Self::SortBy => "Expr.sort_by",
            Self::Sort => "LazyFrame.sort",
        }
    }

    /// Whether the entry is a step of a table.
    const fn is_frame(self) -> bool {
        matches!(self, Self::TopK | Self::BottomK | Self::Sort)
    }

    /// Whether the entry follows an expression.
    const fn follows_a_receiver(self) -> bool {
        matches!(self, Self::TopKBy | Self::BottomKBy | Self::SortBy)
    }

    /// Whether the entry takes a count `k`: an expression for the ranking methods of a column and
    /// an integer for the steps.
    const fn takes_k(self) -> bool {
        matches!(
            self,
            Self::TopKBy | Self::BottomKBy | Self::TopK | Self::BottomK
        )
    }

    /// The parameters that hold a Boolean for each key.
    const fn boolean_parameters(self) -> &'static [&'static str] {
        match self {
            Self::TopKBy | Self::BottomKBy | Self::TopK | Self::BottomK => &["reverse"],
            Self::ArgSortBy | Self::SortBy | Self::Sort => &["descending", "nulls_last"],
        }
    }

    /// Whether Python holds the keys in one parameter, which a list of them fills; the others hold
    /// the first in one and the rest after it.
    const fn keys_in_one_parameter(self) -> bool {
        matches!(
            self,
            Self::TopKBy | Self::BottomKBy | Self::TopK | Self::BottomK
        )
    }
}

/// Every entry of `which` as an axis named `method`.
fn methods(which: &[Which]) -> Choices<Which> {
    let mut axis = Choices::new("method");
    for one in which {
        axis = axis.with(one.id(), *one);
    }
    axis
}

/// What a cell gives one Boolean parameter: no value, one Boolean, or a list of Booleans with their
/// own length, which may hold an unset one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Setting {
    #[default]
    Omitted,
    One(bool),
    Listed(Vec<Option<bool>>),
}

impl Setting {
    fn json(&self) -> Option<Value> {
        match self {
            Self::Omitted => None,
            Self::One(set) => Some(doc::boolean(*set)),
            Self::Listed(items) => Some(many(
                items
                    .iter()
                    .map(|item| item.map_or_else(|| json!({ "boolean": null }), doc::boolean))
                    .collect(),
            )),
        }
    }
}

/// The settings a parameter of Booleans is crossed with, beside `keys` keys: omitted, one Boolean
/// each way, and a list of each length from zero to one more than the keys, of Booleans that
/// alternate from true and from false, with the list of the right length once more with its first
/// Boolean unset and once with its last.
fn settings(name: &'static str, keys: usize) -> Choices<Setting> {
    let mut axis = Choices::new(name)
        .with("omitted", Setting::Omitted)
        .with("one Boolean, true", Setting::One(true))
        .with("one Boolean, false", Setting::One(false));
    for length in 0..=keys + 1 {
        for root in [true, false] {
            let items: Vec<Option<bool>> =
                (0..length).map(|at| Some((at % 2 == 0) == root)).collect();
            axis = axis.with(
                format!("a list of {length} from {root}"),
                Setting::Listed(items),
            );
        }
    }
    let mut first_unset: Vec<Option<bool>> = vec![Some(true); keys];
    first_unset[0] = None;
    let mut last_unset: Vec<Option<bool>> = vec![Some(false); keys];
    last_unset[keys - 1] = None;
    axis.with(
        format!("a list of {keys} with the first unset"),
        Setting::Listed(first_unset),
    )
    .with(
        format!("a list of {keys} with the last unset"),
        Setting::Listed(last_unset),
    )
}

/// How the count `k` is given.
#[derive(Debug, Clone)]
enum Count {
    /// Not given: Python's 5 for the ranking methods of a column.
    Omitted,
    /// An expression, as an argument of the ranking methods of a column.
    Expression(Operand),
    /// An integer literal given to a step.
    Integer(i64),
}

/// The table a cell runs on besides the table of no rows, which every cell is asked on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Table {
    Rows,
    AllNull,
    NoRows,
}

fn tables() -> Choices<Table> {
    Choices::of(
        "table",
        [
            ("three rows, a null among them", Table::Rows),
            ("every column all null", Table::AllNull),
        ],
    )
}

/// What the receiver of a ranking method is: a column of the world, one made of it by
/// `concat_list` or by `concat_arr`.
#[derive(Debug, Clone)]
enum Receiver {
    Column(Column, Form),
    List(Column),
    Array(Column),
    /// A datetime in UTC converted to the time zone, by the call that stands before the ranking.
    Zoned(Column, String),
}

impl Receiver {
    fn label(&self) -> &str {
        match self {
            Self::Column(held, _) | Self::List(held) | Self::Array(held) | Self::Zoned(held, _) => {
                &held.label
            }
        }
    }

    /// How many calls stand between the first call of the expression and the ranking.
    const fn calls_before_the_ranking(&self) -> usize {
        match self {
            Self::Zoned(..) => 1,
            _ => 0,
        }
    }
}

/// What a cell asks: one call of an entry, in a context.
#[derive(Debug, Clone)]
struct Spec {
    which: Which,
    receiver: Option<Receiver>,
    keys: Vec<Operand>,
    count: Count,
    boolean_parameters: [Setting; 2],
    /// What follows the call, where the cell asks of the table it gives or of the value it gives.
    after: Vec<Value>,
    table: Table,
    expression_context: ExpressionContext,
}

fn key_expression(
    operand: &Operand,
    expression_context: ExpressionContext,
) -> Result<Value, String> {
    match operand {
        Operand::Column(column, form) => {
            let (root, methods) = given(column, *form, expression_context, "as a key")?;
            Ok(expression_from(root, methods))
        }
        Operand::Literal(written, word) => Ok(written.expression(word.as_deref())),
    }
}

/// The arguments of the entry: its keys in the parameters Python holds them in, its count and its
/// Booleans.
fn arguments(spec: &Spec) -> Result<Map<String, Value>, String> {
    let which = spec.which;
    let keys: Vec<Value> = spec
        .keys
        .iter()
        .map(|key| key_expression(key, spec.expression_context))
        .collect::<Result<_, _>>()?;
    let mut arguments = Map::new();
    if which.keys_in_one_parameter() {
        arguments.insert("by".to_owned(), many(keys));
    } else {
        let (first, more) = match which {
            Which::ArgSortBy => ("exprs", "more_exprs"),
            _ => ("by", "more_by"),
        };
        let mut keys = keys.into_iter();
        let head = keys.next().ok_or("the entry takes a first key")?;
        let rest: Vec<Value> = keys.collect();
        let head = if which == Which::ArgSortBy {
            head
        } else {
            many(vec![head])
        };
        arguments.insert(first.to_owned(), head);
        if !rest.is_empty() {
            arguments.insert(more.to_owned(), many(rest));
        }
    }
    for (name, setting) in which
        .boolean_parameters()
        .iter()
        .zip(&spec.boolean_parameters)
    {
        if let Some(value) = setting.json() {
            arguments.insert((*name).to_owned(), value);
        }
    }
    match (&spec.count, which.takes_k()) {
        (Count::Omitted, _) | (_, false) => {}
        (Count::Expression(operand), _) => {
            arguments.insert(
                "k".to_owned(),
                key_expression(operand, spec.expression_context)?,
            );
        }
        (Count::Integer(number), _) => {
            arguments.insert("k".to_owned(), doc::integer(*number));
        }
    }
    if which.is_frame() && which.takes_k() && !arguments.contains_key("k") {
        arguments.insert("k".to_owned(), doc::integer(2));
    }
    Ok(arguments)
}

/// The expression of the entries that give one.
fn expression(spec: &Spec) -> Result<Value, String> {
    let arguments = Value::Object(arguments(spec)?);
    let held = match &spec.receiver {
        Some(Receiver::Column(held, form)) => {
            let (root, mut methods) =
                given(held, *form, spec.expression_context, "as the receiver")?;
            methods.push(call(spec.which.id(), arguments));
            expression_from(root, methods)
        }
        Some(Receiver::List(held)) => expression_from(
            call("polars.concat_list", json!({ "exprs": column(&held.name) })),
            vec![call(spec.which.id(), arguments)],
        ),
        Some(Receiver::Array(held)) => expression_from(
            call(
                "polars.concat_arr",
                json!({ "exprs": column(&held.name), "more_exprs": many(vec![column(&held.name)]) }),
            ),
            vec![call(spec.which.id(), arguments)],
        ),
        Some(Receiver::Zoned(held, zone)) => {
            let (root, mut methods) = given(
                held,
                Form::Column,
                spec.expression_context,
                "as the receiver",
            )?;
            methods.push(call(
                "Expr.dt.convert_time_zone",
                json!({ "time_zone": { "time_zone": zone } }),
            ));
            methods.push(call(spec.which.id(), arguments));
            expression_from(root, methods)
        }
        None => expression_from(call(spec.which.id(), arguments), Vec::new()),
    };
    Ok(then(held, spec.after.clone()))
}

/// The columns the cell reads.
fn labels(spec: &Spec) -> Vec<&str> {
    let mut labels: Vec<&str> = Vec::new();
    if let Some(receiver) = &spec.receiver {
        labels.push(receiver.label());
    }
    for key in &spec.keys {
        if let Operand::Column(held, _) = key {
            labels.push(held.label.as_str());
        }
    }
    if let Count::Expression(Operand::Column(held, _)) = &spec.count {
        labels.push(held.label.as_str());
    }
    labels
}

fn shaped(frame: DataFrame, table: Table) -> DataFrame {
    match table {
        Table::Rows => frame,
        Table::NoRows => frame.clear(),
        Table::AllNull => {
            let nulls: Vec<_> = frame
                .columns()
                .iter()
                .map(|held| Series::full_null(held.name().clone(), held.len(), held.dtype()).into())
                .collect();
            DataFrame::new(frame.height(), nulls).expect("columns of one height")
        }
    }
}

/// The case of the cell: the entry in its context, on a table of the columns the cell holds.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let working = shaped(World::get().of(&labels(spec)), spec.table);
    if spec.which.is_frame() {
        return Case::of_step(
            spec.which.id(),
            Value::Object(arguments(spec)?),
            working,
            Connections::new(),
        );
    }
    let held = expression(spec)?;
    match spec.expression_context {
        ExpressionContext::Context(context) => contexts::at(context, held, working),
        ExpressionContext::Window | ExpressionContext::WindowThatJoins => {
            let mut over = json!({ "partition_by": many(vec![column("k")]) });
            if spec.expression_context == ExpressionContext::WindowThatJoins {
                over["mapping_strategy"] = json!({ "choice": "join" });
            }
            Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(vec![then(held, [call("Expr.over", over)])]) }),
                working,
                Connections::new(),
            )
        }
        ExpressionContext::PivotAggregate => Case::of_step(
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["k"] },
                "on_columns": { "table": "on_k" },
                "index": { "columns": ["n"] },
                "values": { "columns": ["n"] },
                "aggregate_function": held,
            }),
            working,
            Connections::new().table("on_k", df!("k" => ["a", "b"]).expect("the values")),
        ),
    }
}

/// One cell of the grids.
#[derive(Default)]
struct Point {
    which: Option<Which>,
    receiver: Option<Receiver>,
    keys: Vec<Operand>,
    /// How many keys the cell holds, where an axis says: the keys that are given fill the first
    /// positions and the base key the rest.
    count: Option<usize>,
    k: Option<Count>,
    boolean_parameters: [Setting; 2],
    after: Vec<Value>,
    table: Option<Table>,
    expression_context: Option<ExpressionContext>,
    /// The engine that executes the query, where a grid asks for one: Polars' own choice
    /// otherwise.
    engine: Option<Engine>,
}

/// What a key is by default: the column of `Int64`.
fn base_key() -> Operand {
    Operand::Column(World::get().column("Int64").clone(), Form::Column)
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        let which = self.which.ok_or("no entry")?;
        let mut keys = self.keys.clone();
        if let Some(count) = self.count {
            keys.resize(count, base_key());
        }
        if keys.is_empty() && !matches!(self.count, Some(0)) {
            keys.push(base_key());
        }
        let receiver = match (&self.receiver, which.follows_a_receiver()) {
            (Some(receiver), true) => Some(receiver.clone()),
            (None, true) => Some(Receiver::Column(
                World::get().column("Int64").clone(),
                Form::Column,
            )),
            (_, false) => None,
        };
        Ok(Spec {
            which,
            receiver,
            keys,
            count: self.k.clone().unwrap_or(Count::Omitted),
            boolean_parameters: self.boolean_parameters.clone(),
            after: self.after.clone(),
            table: self.table.unwrap_or(Table::Rows),
            expression_context: self.expression_context.unwrap_or_else(select),
        })
    }

    /// The key at `at` is `operand`, and the keys before it are the base key where there are none.
    fn give(&mut self, at: usize, operand: Operand) {
        while self.keys.len() <= at {
            self.keys.push(base_key());
        }
        self.keys[at] = operand;
    }
}

/// The cell as Polars and the walk answer it, with the dtype of a select held to Polars in full.
fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let question = &question.on(point.engine.unwrap_or(Engine::Auto));
    let spec = point.spec();
    let held = spec
        .as_ref()
        .is_ok_and(|spec| spec.expression_context == select());
    let case = spec.and_then(|spec| case_of(&spec));
    // The dtype a call gives is held to Polars in full where the call makes it: the first method of
    // a ranking that follows a column, and the call of `arg_sort_by`. A step gives no dtype but the
    // table's, which the grid of the schema holds, and `sort_by` is the control of the Booleans
    // alone.
    let before = point
        .receiver
        .as_ref()
        .map_or(0, Receiver::calls_before_the_ranking);
    let held_to_polars = case
        .as_ref()
        .ok()
        .filter(|_| held)
        .and_then(|case| match point.which {
            Some(Which::TopKBy | Which::BottomKBy) => {
                dageist_polars_fuzz::judge::exact_method_dtype_difference(case, before)
            }
            Some(Which::ArgSortBy) => dageist_polars_fuzz::judge::exact_root_dtype_difference(case),
            _ => None,
        });
    let judged = question.judge(case);
    match (judged.outcome(), held_to_polars) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

/// A key of every class of the world, as a column, at the quick scale one of each dtype group.
fn key_classes(name: &'static str) -> Choices<Operand> {
    World::get()
        .columns_of_run(name)
        .map(|held| Operand::Column(held, Form::Column))
}

/// The classes a key is crossed with where a grid crosses two or three of them, one of each dtype
/// group that the code tells apart.
const KEY_DTYPES: [&str; 9] = [
    "Int64",
    "Float64",
    "String",
    "Boolean",
    "Date",
    "Datetime(us)",
    "List(Int64)",
    "Struct(x: Int64, y: String)",
    "Null",
];

fn kinds(name: &'static str) -> Choices<Operand> {
    let mut axis = Choices::new(name);
    for label in KEY_DTYPES {
        axis = axis.with(
            label,
            Operand::Column(World::get().column(label).clone(), Form::Column),
        );
    }
    axis.leave_out(
        "every other class",
        format!(
            "the grid crosses a key of an integer, a float, a string, a Boolean, a date, a \
             datetime, a list, a struct and a null: {THE_PAIRS_CROSS_EVERY_COLUMN}"
        ),
    )
}

/// The receiver of the ranking methods, a column of every class.
fn receivers() -> Choices<Receiver> {
    World::get()
        .columns_of_run("receiver")
        .map(|held| Receiver::Column(held, Form::Column))
}

/// The receivers the grids that cross what follows it keep: an integer, a float, a string, a
/// Boolean, a date and a datetime.
fn own_receivers() -> Choices<Receiver> {
    let mut axis = Choices::new("receiver");
    for label in [
        "Int64",
        "Float64",
        "String",
        "Boolean",
        "Date",
        "Datetime(us)",
    ] {
        axis = axis.with(
            label,
            Receiver::Column(World::get().column(label).clone(), Form::Column),
        );
    }
    axis.leave_out(
        "every other class",
        "the grid crosses a receiver of an integer, a float, a string, a Boolean, a date and a \
         datetime: the grid of the receivers crosses every column of the world beside a key of \
         every column in a full run, and one column of each dtype group beside one of each in a \
         quick run",
    )
}

fn question() -> Question {
    asked()
}

/// The axes that name a key, a receiver or a count, which the lines below read by name.
const KEY_AXES: [&str; 4] = ["key", "first key", "second key", "third key"];

/// What the walk and Polars say apart, with the reason of each.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    let ranking = ["Expr.bottom_k_by", "Expr.top_k_by"];
    let mut no_class = vec![Pattern::new().contains_one_of("receiver", NO_CLASS)];
    no_class.extend(
        KEY_AXES
            .iter()
            .map(|axis| Pattern::new().contains_one_of(axis, NO_CLASS)),
    );
    for pattern in no_class {
        known.push(
            Known::new(
                Kind::CannotTellPolarsAllows,
                pattern,
                "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell \
                 what a call gives of one or whether it takes it as a key, and does not offer it \
                 (#237)",
            )
            .saying("is not known")
            .shared(),
        );
    }
    for axis in std::iter::once("k").chain(KEY_AXES) {
        known.push(
            Known::new(
                Kind::CannotTellPolarsAllows,
                Pattern::new().contains_one_of(axis, [" as none"]),
                "the walk lacks a dtype for a numeric literal without an explicit dtype, alone or \
                 beside another operand. The result of a call that takes the literal as a key or a \
                 count is therefore unknown to it, and it withholds the call (#227)",
            )
            .saying("is not known")
            .shared(),
        );
        known.push(
            Known::new(
                Kind::BuildRefusesOnly,
                Pattern::new().contains_one_of(axis, [" as "]),
                "a literal with an explicit dtype it cannot be cast to is refused by the engine as \
                 it builds the literal, as Python's `lit` refuses it, and the walk reads no \
                 literal's value (#259)",
            )
            .saying("conversion from")
            .shared(),
        );
    }
    known.extend([
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new().one_of("method", ["LazyFrame.bottom_k", "LazyFrame.top_k"]),
            "the catalogue holds the count of rows of `top_k` and `bottom_k` to the range Python's \
             binding takes, a `UInt32`, and refuses one outside it when it builds the step, as \
             Python does; the walk reads no literal's value (#259)",
        )
        .saying("takes an integer `")
        .shared(),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new().one_of("method", ranking),
            "Polars reads the count of top_k_by and bottom_k_by as it reads that of top_k and \
             bottom_k, as an index of 32 bits. At execution it refuses a negative count, a null, a \
             string or a numeric value out of the range of the index dtype. The walk reads no \
             value of a count (#229)",
        )
        .saying("invalid value of 'k' in top_k")
        .shared(),
    ]);
    // The first row is a count that the data decide. Polars takes it beside another value and in a
    // context that wants a scalar or one value per row, where the walk refuses it.
    for axis in KEY_AXES {
        known.push(
            Known::new(
                Kind::WalkRefusesOnly,
                Pattern::new().contains_one_of(axis, ["the first row"]),
                "the first row is one row on every table that has one, which Polars broadcasts to \
                 the rows of a key beside it. The walk reads it as a count that the data decide, \
                 neither a scalar nor one value per row, and refuses it beside other values: \
                 stricter by design (#232)",
            )
            .saying_one_of(&["rule values-meet-in-count", "cannot end in"])
            .shared(),
        );
    }
    known.extend([Known::new(
        Kind::WalkRefusesOnly,
        Pattern::new().one_of("method", ranking),
        "the call gives at most as many values as its count says. The data and the arguments \
             decide that count, which is the sample's rows by chance. The walk refuses such a \
             count in each of these: a context that wants a scalar or one value per row, a pivot's \
             aggregate, the input of a window, a condition, and the end or a key of an \
             expression: stricter by design (#232)",
    )
    .saying_one_of(&[
        "rule pivot-aggregate-gives-one-value",
        "rule values-meet-in-count",
        "rule window-input-is-not-counted",
        "cannot end in",
    ])
    .shared()]);
    known
}

// ---------------------------------------------------------------------------
// One key

/// The ranking methods of a column: a receiver of every class beside a key of every class.
fn receivers_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("keys-receivers")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(&[Which::TopKBy, Which::BottomKBy]),
            |point, which| point.which = Some(*which),
        )
        .axis(receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(key_classes("key"), |point, key| point.give(0, key.clone()))
        .judge(|point| judged(point, &question))
}

/// The entries that follow no column: one key of every class, on each table.
fn own_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("keys-one-key")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(&[Which::ArgSortBy, Which::TopK, Which::BottomK]),
            |point, which| point.which = Some(*which),
        )
        .axis(key_classes("key"), |point, key| point.give(0, key.clone()))
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(|point| judged(point, &question))
}

#[test]
fn a_key_of_every_class_beside_a_receiver_of_every_class_is_what_polars_says() {
    receivers_verdicts().assert_agree(&known(), 3200);
}

#[test]
fn a_key_of_every_class_of_each_other_entry_is_what_polars_says() {
    own_verdicts().assert_agree(&known(), 240);
}

// ---------------------------------------------------------------------------
// Two keys and three

fn pairs_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("keys-pairs")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods(&Which::NEW), |point, which| {
            point.which = Some(*which)
        })
        .axis(own_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(key_classes("first key"), |point, key| {
            point.give(0, key.clone());
        })
        .axis(key_classes("second key"), |point, key| {
            point.give(1, key.clone());
        })
        .judge(|point| judged(point, &question))
}

fn triples_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("keys-triples")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods(&Which::NEW), |point, which| {
            point.which = Some(*which)
        })
        .axis(kinds("first key"), |point, key| point.give(0, key.clone()))
        .axis(kinds("second key"), |point, key| point.give(1, key.clone()))
        .axis(kinds("third key"), |point, key| point.give(2, key.clone()))
        .judge(|point| judged(point, &question))
}

#[test]
fn every_pair_of_keys_is_what_polars_says() {
    pairs_verdicts().assert_agree(&known(), 48000);
}

#[test]
fn every_three_keys_are_what_polars_says() {
    triples_verdicts().assert_agree(&known(), 3645);
}

// ---------------------------------------------------------------------------
// The forms of a key

/// A key of a few classes in every form, beside a second key of every class in every form.
fn forms_verdicts() -> Verdicts<Outcome> {
    let question = question();
    let mut firsts = Choices::new("first key");
    for label in ["Int64", "String", "Datetime(us)", "List(Int64)"] {
        for (form_label, form) in operand_forms().iter() {
            firsts = firsts.with(
                format!("{label} {form_label}"),
                Operand::Column(World::get().column(label).clone(), *form),
            );
        }
    }
    let firsts = firsts.leave_out(
        "every other class",
        format!(
            "the grid crosses the forms of a first key of an integer, a string, a datetime and a \
             list: {THE_PAIRS_CROSS_EVERY_COLUMN}, each key as a column"
        ),
    );
    Grid::<Point>::new("keys-forms")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods(&Which::NEW), |point, which| {
            point.which = Some(*which)
        })
        .axis(firsts, |point, key| point.give(0, key.clone()))
        .axis(operands("second key"), |point, key| {
            point.give(1, key.clone());
        })
        .judge(|point| judged(point, &question))
}

#[test]
fn every_form_of_a_key_is_what_polars_says() {
    forms_verdicts().assert_agree(&known(), 31990);
}

// ---------------------------------------------------------------------------
// The Boolean parameters

/// The Booleans of the entries that take one parameter of Booleans (`reverse`) or two (`descending`
/// and `nulls_last`, which are crossed with each other), for `keys` keys, beside a first key of
/// every class. A second parameter of Booleans exists only in the grid of the entries that take
/// two.
fn boolean_parameters_verdicts(keys: usize, two_parameters: bool) -> Verdicts<Outcome> {
    let question = question();
    let name = match (keys, two_parameters) {
        (1, false) => "keys-reverse-one",
        (2, false) => "keys-reverse-two",
        (_, false) => "keys-reverse-three",
        (1, true) => "keys-boolean-parameters-one",
        (2, true) => "keys-boolean-parameters-two",
        (_, true) => "keys-boolean-parameters-three",
    };
    let methods_of_the_grid: Vec<Which> = Which::ALL
        .into_iter()
        .filter(|which| (which.boolean_parameters().len() == 2) == two_parameters)
        .collect();
    let grid = Grid::<Point>::new(name)
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods(&methods_of_the_grid), |point, which| {
            point.which = Some(*which)
        })
        .axis(
            Choices::of("keys", [(format!("{keys} keys"), keys)]),
            |point, count| point.count = Some(*count),
        )
        .axis(key_classes("first key"), |point, key| {
            point.give(0, key.clone());
        })
        .axis(settings("first Booleans", keys), |point, setting| {
            point.boolean_parameters[0] = setting.clone();
        });
    let grid = if two_parameters {
        grid.axis(settings("second Booleans", keys), |point, setting| {
            point.boolean_parameters[1] = setting.clone();
        })
    } else {
        grid
    };
    grid.judge(|point| judged(point, &question))
}

#[test]
fn every_reverse_beside_one_key_is_what_polars_says() {
    boolean_parameters_verdicts(1, false).assert_agree(&known(), 1760);
}

#[test]
fn every_reverse_beside_two_keys_is_what_polars_says() {
    boolean_parameters_verdicts(2, false).assert_agree(&known(), 2080);
}

#[test]
fn every_reverse_beside_three_keys_is_what_polars_says() {
    boolean_parameters_verdicts(3, false).assert_agree(&known(), 2400);
}

#[test]
fn every_descending_and_nulls_last_beside_one_key_is_what_polars_says() {
    boolean_parameters_verdicts(1, true).assert_agree(&known(), 14520);
}

#[test]
fn every_descending_and_nulls_last_beside_two_keys_is_what_polars_says() {
    boolean_parameters_verdicts(2, true).assert_agree(&known(), 20280);
}

#[test]
fn every_descending_and_nulls_last_beside_three_keys_is_what_polars_says() {
    boolean_parameters_verdicts(3, true).assert_agree(&known(), 27000);
}

// ---------------------------------------------------------------------------
// The count

/// The count of the ranking methods of a column: every form of an expression, beside one key and
/// two.
fn expression_counts() -> Choices<Count> {
    let mut axis = Choices::new("k").with("omitted", Count::Omitted);
    for (label, operand) in operands("k").iter() {
        axis = axis.with(label, Count::Expression(operand.clone()));
    }
    axis
}

fn counts_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("keys-counts")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(&[Which::TopKBy, Which::BottomKBy]),
            |point, which| point.which = Some(*which),
        )
        .axis(own_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("keys", [("one key", 1_usize), ("two keys", 2)]),
            |point, count| point.count = Some(*count),
        )
        .axis(expression_counts(), |point, k| point.k = Some(k.clone()))
        .judge(|point| judged(point, &question))
}

fn step_counts_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("keys-step-counts")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods(&[Which::TopK, Which::BottomK]), |point, which| {
            point.which = Some(*which);
        })
        .axis(
            literals::edge_integers().map(|written| match written {
                Written::Integer(number) => Count::Integer(number),
                _ => Count::Omitted,
            }),
            |point, k| point.k = Some(k.clone()),
        )
        .axis(key_classes("key"), |point, key| point.give(0, key.clone()))
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(|point| judged(point, &question))
}

#[test]
fn every_count_of_a_ranking_method_is_what_polars_says() {
    counts_verdicts().assert_agree(&known(), 8712);
}

#[test]
fn every_count_of_a_step_is_what_polars_says() {
    step_counts_verdicts().assert_agree(&known(), 3520);
}

// ---------------------------------------------------------------------------
// The tables

fn tables_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("keys-tables")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods(&Which::NEW), |point, which| {
            point.which = Some(*which)
        })
        .axis(
            Choices::of(
                "keys",
                [("one key", 1_usize), ("two keys", 2), ("three keys", 3)],
            ),
            |point, count| point.count = Some(*count),
        )
        .axis(own_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(kinds("first key"), |point, key| point.give(0, key.clone()))
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(|point| judged(point, &question))
}

#[test]
fn every_table_is_what_polars_says() {
    tables_verdicts().assert_agree(&known(), 1620);
}

// ---------------------------------------------------------------------------
// The dtype each entry gives

/// The receivers of every time unit, time zone and precision, as a column, as a list or an array
/// that an expression makes of it, and as the lists and arrays stored in the world; and a datetime
/// of every time unit in a time zone other than UTC, which the world stores in none, made by
/// `convert_time_zone` of the datetime in UTC, in one time zone of each zone group of the time zone
/// database at quick scale and in every name of it at full scale.
fn receivers_of_every_unit() -> Choices<Receiver> {
    let mut axis = Choices::new("receiver");
    for (label, held) in of_every_unit("receiver").iter() {
        let held = held.clone();
        axis = axis
            .with(label, Receiver::Column(held.clone(), Form::Column))
            .with(format!("a list of {label}"), Receiver::List(held.clone()))
            .with(format!("an array of {label}"), Receiver::Array(held));
    }
    for (label, _) in dageist_polars_fuzz::world::nested_units() {
        axis = axis.with(
            format!("stored {label}"),
            Receiver::Column(World::get().column(&label).clone(), Form::Column),
        );
    }
    let every_zone = timezones::database_names().len();
    let zones =
        timezones::database_names().one_of_each(Scale::of_run(), "zone group", |_, name| {
            timezones::zone_group(name).to_owned()
        });
    let thinned = zones.len() < every_zone;
    for unit in [
        "Datetime(ms, UTC)",
        "Datetime(us, UTC)",
        "Datetime(ns, UTC)",
    ] {
        let held = World::get().column(unit).clone();
        for (zone, _) in zones.iter() {
            axis = axis.with(
                format!("{unit} in {zone}"),
                Receiver::Zoned(held.clone(), zone.to_owned()),
            );
        }
    }
    if thinned {
        axis = axis.leave_out(
            "every other name of the zone database",
            "a quick run crosses one name of each zone group, which the walk reads alike: \
             it follows the time zone of a datetime by its name, and the dtype it gives is told by \
             the time unit and the name",
        );
    }
    axis.leave_out(
        "every other class",
        "the grid crosses a receiver of every time unit, time zone and precision the walk gives a \
         dtype of: a datetime, stored, made into a list and made into an array, naive and in \
         UTC, a duration of every time unit and a decimal of two precisions, and a list or \
         an array of each stored; and a datetime of every time unit in time zones other than UTC, \
         as a column: the datetimes of the world are naive or in UTC, so a datetime in \
         another time zone is made by converting one in UTC to it with `dt.convert_time_zone`; a \
         list or an array of datetimes in a time zone other than UTC is left out, for the walk \
         gives the class alone of a list or an \
         array of datetimes, which the lists and arrays of naive and UTC datetimes \
         hold; the grid of the receivers crosses every column of the world in a full run, and one \
         column of each dtype group in a quick run",
    )
}

/// The calls that follow, which receive the dtype the walk gave: no call, one that every dtype
/// takes, one that reads the value, and ones for numeric dtypes and for datetimes.
fn afters() -> Choices<Vec<Value>> {
    let mut axis = Choices::new("then").with("nothing", Vec::new());
    for entry in [
        "Expr.is_null",
        "Expr.first",
        "Expr.max",
        "Expr.abs",
        "Expr.n_unique",
        "Expr.dt.year",
    ] {
        axis = axis.with(entry, vec![call(entry, json!({}))]);
    }
    axis
}

fn dtypes_verdicts() -> Verdicts<Outcome> {
    let question = question().with_dtypes();
    Grid::<Point>::new("keys-dtypes")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(&[Which::TopKBy, Which::BottomKBy]),
            |point, which| point.which = Some(*which),
        )
        .axis(receivers_of_every_unit(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("keys", [("one key", 1_usize), ("two keys", 2)]),
            |point, count| point.count = Some(*count),
        )
        .axis(afters(), |point, after| point.after = after.clone())
        .judge(|point| judged(point, &question))
}

/// `arg_sort_by` gives the indices as `UInt32`, whatever its keys are, and the calls that follow
/// take them as such.
fn indices_verdicts() -> Verdicts<Outcome> {
    let question = question().with_dtypes();
    Grid::<Point>::new("keys-indices-dtype")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(methods(&[Which::ArgSortBy]), |point, which| {
            point.which = Some(*which);
        })
        .axis(kinds("first key"), |point, key| point.give(0, key.clone()))
        .axis(
            Choices::of("keys", [("one key", 1_usize), ("two keys", 2)]),
            |point, count| point.count = Some(*count),
        )
        .axis(afters(), |point, after| point.after = after.clone())
        .judge(|point| judged(point, &question))
}

#[test]
fn the_dtype_a_ranking_method_gives_is_what_polars_resolves() {
    dtypes_verdicts().assert_agree(&known(), 3304);
}

#[test]
fn the_dtype_arg_sort_by_gives_is_what_polars_resolves() {
    indices_verdicts().assert_agree(&known(), 126);
}

// ---------------------------------------------------------------------------
// The schema the steps give

/// A step keeps the columns of the table as they are: its resolved schema and the result of its
/// execution are the dtypes the table has, for every column of the world.
fn same_schema(spec: &Spec) -> Result<(), String> {
    let case = case_of(spec)?;
    let one = &case.document.steps()[0];
    let tables = |_: &str| None;
    let literals = |_: &str| None;
    let connected = dageist_polars_fuzz::ask::Connected::new(&tables, &literals);
    let planned = dageist_polars_fuzz::panics::watch(|| {
        dageist_polars_fuzz::ask::schema_of(one, 0, &case.working, connected)
    })
    .map_err(|panic| format!("Polars panicked at schema resolution: {panic}"))?
    .ok_or("the step cannot be asked")?
    .map_err(|refused| format!("Polars refused at schema resolution: {}", refused.reason))?;
    let ran = dageist_polars_fuzz::panics::watch(|| {
        dageist_polars_fuzz::ask::collect(one, 0, &case.working, connected, 100)
    })
    .map_err(|panic| format!("Polars panicked running the step: {panic}"))??;
    for (name, dtype) in case.working.schema().iter() {
        if planned.get(name) != Some(dtype) {
            return Err(format!(
                "schema resolution gives {} for {name}, where the table has {dtype}",
                planned
                    .get(name)
                    .map_or_else(|| "no column".to_owned(), ToString::to_string),
            ));
        }
        if ran.schema().get(name) != Some(dtype) {
            return Err(format!(
                "execution gives {} for {name}, where the table has {dtype}",
                ran.schema()
                    .get(name)
                    .map_or_else(|| "no column".to_owned(), ToString::to_string),
            ));
        }
    }
    if planned.len() != case.working.width() || ran.width() != case.working.width() {
        return Err(format!(
            "the step gives {} columns at schema resolution and {} at execution, where the \
             table has {}",
            planned.len(),
            ran.width(),
            case.working.width()
        ));
    }
    Ok(())
}

fn schema_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("keys-schema")
        .axis(methods(&[Which::TopK, Which::BottomK]), |point, which| {
            point.which = Some(*which);
        })
        .axis(
            World::get()
                .columns("column")
                .map(|held| Operand::Column(held, Form::Column)),
            |point, key| point.give(0, key.clone()),
        )
        .axis(
            Choices::of("keys", [("one key", 1_usize), ("two keys", 2)]),
            |point, count| point.count = Some(*count),
        )
        .axis(tables(), |point, table| point.table = Some(*table))
        .judge(|point| {
            let judged = judged(point, &question);
            if !matches!(judged.outcome(), Outcome::BothAllow) {
                return judged;
            }
            match point.spec().and_then(|spec| same_schema(&spec)) {
                Ok(()) => judged,
                Err(words) => Judged::new(Outcome::DtypeDiffers(words)).decided_by("the schema"),
            }
        })
}

#[test]
fn the_schema_a_step_gives_is_the_one_of_the_table() {
    schema_verdicts().assert_agree(&known(), 736);
}

// ---------------------------------------------------------------------------
// Every context

fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("keys-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(&[Which::TopKBy, Which::BottomKBy, Which::ArgSortBy]),
            |point, which| point.which = Some(*which),
        )
        .axis(own_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(
            Choices::of("keys", [("one key", 1_usize), ("two keys", 2)]),
            |point, count| point.count = Some(*count),
        )
        .axis(kinds("first key"), |point, key| point.give(0, key.clone()))
        .judge(|point| judged(point, &question))
}

#[test]
fn an_entry_of_keys_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 12312);
}

// ---------------------------------------------------------------------------
// No key

/// The table a call of no key is asked on: three rows with a null among them, every column all
/// null, and no rows, where the in-memory engine gives what the streaming engine panics on.
fn tables_of_no_key() -> Choices<Table> {
    tables().with("no rows", Table::NoRows)
}

/// The engines a call of no key is run by: the one Polars picks for the plan, which is the one that
/// streams where the plan holds a ranking of a column, and each of the two.
fn engines() -> Choices<Engine> {
    Choices::of(
        "engine",
        [
            ("the one Polars picks", Engine::Auto),
            ("in memory", Engine::InMemory),
            ("streaming", Engine::Streaming),
        ],
    )
}

/// The entries that take their keys as one list, given no key: Python takes the list as it is, and
/// Polars takes the steps in each engine, and the ranking methods of a column in memory on a table
/// of no rows, and panics on them elsewhere.
fn no_keys_verdicts() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("keys-empty")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            methods(&[Which::TopKBy, Which::BottomKBy, Which::TopK, Which::BottomK]),
            |point, which| point.which = Some(*which),
        )
        .axis(
            Choices::of("keys", [("no keys", 0_usize)]),
            |point, count| point.count = Some(*count),
        )
        .axis(own_receivers(), |point, receiver| {
            point.receiver = Some(receiver.clone());
        })
        .axis(settings("Booleans", 1), |point, setting| {
            point.boolean_parameters[0] = setting.clone();
        })
        .axis(tables_of_no_key(), |point, table| {
            point.table = Some(*table)
        })
        .axis(engines(), |point, engine| point.engine = Some(*engine))
        .judge(|point| judged(point, &question))
}

/// What the walk allows and Polars panics on in the grid of no key.
fn known_of_no_key() -> Vec<Known<Kind>> {
    let mut known = known();
    let ranking = ["Expr.bottom_k_by", "Expr.top_k_by"];
    known.extend([
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .one_of("method", ranking)
                .is("keys", "no keys")
                .one_of("engine", ["the one Polars picks", "streaming"]),
            "Polars means to accept a list of no key, as it takes that of `sort_by`, of `sort` and \
             of the steps `top_k` and `bottom_k`, and its typing of `by` is an expression or an \
             iterable of them, but the streaming engine reads the first key of the ranking of a \
             column without a check, an unwrap of a key that is not there in `polars-stream` \
             `top_k.rs`, on a table that has rows and on one that has no rows; Polars picks that \
             engine for the plan, so the call it picks panics as well (a Polars bug candidate, \
             #292)",
        )
        .saying("called `Option::unwrap()` on a `None` value"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .one_of("method", ranking)
                .is("keys", "no keys")
                .is("engine", "in memory")
                .one_of(
                    "table",
                    ["three rows, a null among them", "every column all null"],
                ),
            "Polars means to accept a list of no key, as it takes that of `sort_by`, of `sort` and \
             of the steps `top_k` and `bottom_k`, but the in-memory engine reads the first key of \
             the ranking of a column without a check, an index out of bounds of the keys in \
             `polars-core` `arg_bottom_k.rs`, on a table that has rows; on a table of no rows it \
             gives no value, which the cells of that table say (a Polars bug candidate, #292)",
        )
        .saying("index out of bounds"),
    ]);
    known
}

#[test]
fn a_call_of_no_key_is_what_polars_says() {
    no_keys_verdicts().assert_agree(&known_of_no_key(), 2376);
}
