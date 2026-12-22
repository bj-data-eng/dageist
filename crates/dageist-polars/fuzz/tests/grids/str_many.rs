//! The grids of this file hold to Polars the four string methods that match many patterns at once.
//! They check that the walk and Polars both allow or both refuse the step of each cell.
//!
//! The methods are `Expr.str.contains_any`, which tells whether any pattern is in a string,
//! `Expr.str.extract_many`, which gives the patterns found, `Expr.str.find_many`, which gives the
//! offsets in characters at which they are, and `Expr.str.replace_many`, which replaces each
//! pattern found by the replacement at the same index in a second list. Python's signatures are
//! `contains_any(patterns, *, ascii_case_insensitive=False)`,
//! `extract_many(patterns, *, ascii_case_insensitive=False, overlapping=False, leftmost=False)`
//! and `find_many(...)` with the same parameters, and
//! `replace_many(patterns, replace_with, *, ascii_case_insensitive=False, leftmost=False)`.
//!
//! What Python does before it asks Polars, as `expr/string.py` reads: it raises a `ValueError` for
//! `overlapping` and `leftmost` together in `extract_many` and `find_many`, and it reads `patterns`
//! given a string as a column name, and `replace_with` given a string as a string literal. A
//! mapping given to `replace_many` is sugar for its two lists, which a document does not hold.
//! Everything else is Polars': the patterns are one list for the whole column, so that a list
//! literal made with `lit` or an expression that gives one list is what `contains_any` and
//! `replace_many` take, and `extract_many` and `find_many` take a list for each row as well.
//!
//! What the grids cross:
//!
//! - the receiver, a column of every class in each of its forms (a column, a scalar, the first row
//!   and a literal), with each Boolean parameter set: the classes that are no string are refused by
//!   Polars and by the walk, whichever the Boolean parameters are;
//! - the patterns: a column of every class in each form, a null literal of each class, a numeric
//!   literal at the edges given each dtype or none, and a null given each dtype or none, beside a
//!   string receiver;
//! - the list literals: every sequence of the classes of their elements to three, the list of one
//!   element of each class with the dtype of a list of it, the list of one value at each edge of
//!   every class and one string at each edge of the strings, and every sequence of the classes of
//!   their elements to three given every dtype word;
//! - the patterns made of expressions: a column of every class imploded once and twice, its first
//!   value and its first row imploded, a list for each row that `concat_list` makes and an array
//!   that `concat_arr` makes of a column of every class;
//! - `replace_with` in each of those forms beside list-literal patterns, and every pair of lists of
//!   strings and nulls of zero elements to three, each given `List(String)` where it holds no
//!   string, and of the null list `lit(None, dtype=List(String))`, which Polars meets in the order
//!   of its own checks: a null list on either side gives nulls whatever the other holds, and
//!   otherwise the lengths are met before the nulls, a lone null replacing nothing beside no
//!   pattern;
//! - a list that an expression gives the same on every table, which the walk does not read as it
//!   reads a list literal (issue #258), as the patterns and as what replaces them, each beside
//!   every list literal of strings and nulls to three on the other side: a string column filtered
//!   to zero rows and imploded, which is the empty list on any table, and every list of strings and
//!   nulls to three, the null list among them, taken as the first value of an expression, which is
//!   the list itself on any table;
//! - every setting: each Boolean parameter omitted, false and true, in every combination, with the
//!   list literals of strings, and every subset of the Boolean parameters set true beside every
//!   list literal and every class of the receiver;
//! - the strings the rows hold: a string of the characters that take more than a byte, beside every
//!   string literal at the edges, which an empty pattern matches inside;
//! - every context: those of the tables, a window that does not join and one that does, and a
//!   pivot's aggregate, beside a column or not, on the rows of the world, on a column of strings
//!   that are all null, as the receiver and as the patterns.
//!
//! Polars is asked as a step, in the rows of a table of three and of a table of zero rows, as the
//! tables count a combination. A cell is agreed on where the walk and Polars both allow it with the
//! dtype Polars gives, the full name of it where both allow the call in a select, or both refuse
//! it, and the dtype of schema resolution is compared even where the execution then fails.
//!
//! What the axes leave out, and why:
//!
//! - a list of lists, which a document does not hold, and the dtype of an array given to a list,
//!   which a document cannot write: the framework's axes of list literals say so;
//! - the mapping of patterns to replacements that Python takes as the first argument of
//!   `replace_many`: it is Python's sugar for the two lists, which the grids cross;
//! - the classes, the forms and the Boolean parameters are crossed in a select only: a context does
//!   not read an argument differently, and the grid of every context crosses each method with the
//!   patterns it is given where a cell varies nothing, in a few forms;
//! - the list literals with more than three elements, which add no class of element, and the lists
//!   of lengths past three, which add no length that Polars reads differently: the lengths that
//!   `replace_many` meets are zero, one, and each of the lengths one beside another, to three;
//! - what each axis that chooses its own values leaves out, which it names itself.

use dageist_catalog::allowed::{Context, Outer, Representative};
use dageist_fuzz::grid::{Choices, Grid, Judged, Known, Pattern, Verdicts};
use dageist_polars_fuzz::contexts;
use dageist_polars_fuzz::doc::{self, call, column, expression_from, many, then};
use dageist_polars_fuzz::judge::{Case, Connections, Kind, Outcome, Question};
use dageist_polars_fuzz::lists::{self, InnerDtype, Listed};
use dageist_polars_fuzz::literals::{self, Written};
use dageist_polars_fuzz::world::{Column, World};
use polars::prelude::{DataType, NamedFrom, Series, df};
use serde_json::{Map, Value, json};

use super::rolling::{ExpressionContext, Form, NO_CLASS, given, known_unbuildable, select};
use super::two_expressions::{SELECT_ONLY_ARGUMENTS, question as asked};
use super::value_methods::{Operand, operands};

/// A method of the batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    ContainsAny,
    ExtractMany,
    FindMany,
    ReplaceMany,
}

/// A Boolean parameter of the batch: the parameters Python gives these methods, which are all
/// keyword-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BooleanParameter {
    AsciiCaseInsensitive,
    Overlapping,
    Leftmost,
}

impl BooleanParameter {
    const ALL: [Self; 3] = [
        Self::AsciiCaseInsensitive,
        Self::Overlapping,
        Self::Leftmost,
    ];

    const fn parameter(self) -> &'static str {
        match self {
            Self::AsciiCaseInsensitive => "ascii_case_insensitive",
            Self::Overlapping => "overlapping",
            Self::Leftmost => "leftmost",
        }
    }
}

impl Which {
    const ALL: [Self; 4] = [
        Self::ContainsAny,
        Self::ExtractMany,
        Self::FindMany,
        Self::ReplaceMany,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::ContainsAny => "Expr.str.contains_any",
            Self::ExtractMany => "Expr.str.extract_many",
            Self::FindMany => "Expr.str.find_many",
            Self::ReplaceMany => "Expr.str.replace_many",
        }
    }

    /// Whether Python's signature of the method holds the parameter.
    const fn takes(self, boolean: BooleanParameter) -> bool {
        match (self, boolean) {
            (_, BooleanParameter::AsciiCaseInsensitive) => true,
            (
                Self::ExtractMany | Self::FindMany,
                BooleanParameter::Overlapping | BooleanParameter::Leftmost,
            ) => true,
            (Self::ReplaceMany, BooleanParameter::Leftmost) => true,
            (Self::ContainsAny | Self::ReplaceMany, BooleanParameter::Overlapping) => false,
            (Self::ContainsAny, BooleanParameter::Leftmost) => false,
        }
    }

    /// Whether the method takes the list of what each pattern is replaced by.
    const fn replaces(self) -> bool {
        matches!(self, Self::ReplaceMany)
    }
}

/// Every method as an axis named `name`.
fn every_method(name: &'static str) -> Choices<Which> {
    let mut axis = Choices::new(name);
    for which in Which::ALL {
        axis = axis.with(which.id(), which);
    }
    axis
}

/// The Boolean parameters a cell sets: each one omitted, set false or set true.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct BooleanParameters {
    ascii_case_insensitive: Option<bool>,
    overlapping: Option<bool>,
    leftmost: Option<bool>,
}

impl BooleanParameters {
    const fn of(self, boolean: BooleanParameter) -> Option<bool> {
        match boolean {
            BooleanParameter::AsciiCaseInsensitive => self.ascii_case_insensitive,
            BooleanParameter::Overlapping => self.overlapping,
            BooleanParameter::Leftmost => self.leftmost,
        }
    }

    fn set(&mut self, boolean: BooleanParameter, to: Option<bool>) {
        match boolean {
            BooleanParameter::AsciiCaseInsensitive => self.ascii_case_insensitive = to,
            BooleanParameter::Overlapping => self.overlapping = to,
            BooleanParameter::Leftmost => self.leftmost = to,
        }
    }

    /// The Boolean parameters of `kept`, each set true.
    fn true_of(kept: &[BooleanParameter]) -> Self {
        let mut boolean_parameters = Self::default();
        for boolean in kept {
            boolean_parameters.set(*boolean, Some(true));
        }
        boolean_parameters
    }
}

/// The three states of one Boolean parameter.
fn states(name: &'static str) -> Choices<Option<bool>> {
    Choices::of(
        name,
        [
            ("omitted", None),
            ("false", Some(false)),
            ("true", Some(true)),
        ],
    )
}

/// How the Boolean parameters are set true, every subset of the three, as an axis named `name`.
fn boolean_parameter_subsets(name: &'static str) -> Choices<BooleanParameters> {
    let mut axis = Choices::new(name);
    for bits in 0_u8..8 {
        let kept: Vec<BooleanParameter> = BooleanParameter::ALL
            .into_iter()
            .enumerate()
            .filter(|(at, _)| bits & (1 << at) != 0)
            .map(|(_, boolean)| boolean)
            .collect();
        let label = if kept.is_empty() {
            "none".to_owned()
        } else {
            kept.iter()
                .map(|boolean| boolean.parameter())
                .collect::<Vec<_>>()
                .join(" and ")
        };
        axis = axis.with(label, BooleanParameters::true_of(&kept));
    }
    axis
}

/// How a column is gathered into the list or the array that a call makes of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wrap {
    /// A list of it for each row, which `concat_list` of it gives.
    List,
    /// An array of that many of it for each row, which `concat_arr` of it that often gives.
    Array(usize),
}

/// An expression a cell holds: the receiver, the patterns or what replaces them.
#[derive(Debug, Clone)]
enum Held {
    /// A column of the world, and how it is given.
    Column(Column, Form),
    /// A literal value, and the dtype it is given where it has one.
    Literal(Written, Option<String>),
    /// A list literal made with `polars.lit`, and the dtype it is given where it has one.
    ListLiteral(Listed, Option<String>),
    /// A column of the world, and how it is given, imploded that many times.
    Imploded(Column, Form, usize),
    /// A column gathered into a list or an array for each row.
    Gathered(Column, Wrap),
    /// A column gathered into a list for each row, of which only the first rows are kept, so that
    /// they are fewer than the rows of the table.
    GatheredHead(Column, i64),
    /// A column of which every row is filtered out and what is left is imploded: the list without
    /// an element, the same on every table, which the walk does not read for it reads only a list
    /// literal (issue #258).
    Emptied(Column),
    /// What the value inside is, taken as the first value of an expression: the same list on every
    /// table, which is no list literal, so that the walk reads its dtype and not the list (issue
    /// #258).
    Given(Box<Held>),
}

impl Held {
    fn column(column: &Column) -> Self {
        Self::Column(column.clone(), Form::Column)
    }

    /// The column the expression reads, where it reads one.
    fn reads(&self) -> Option<&Column> {
        match self {
            Self::Column(held, _)
            | Self::Imploded(held, ..)
            | Self::Gathered(held, _)
            | Self::GatheredHead(held, _)
            | Self::Emptied(held) => Some(held),
            Self::Given(inner) => inner.reads(),
            Self::Literal(..) | Self::ListLiteral(..) => None,
        }
    }
}

impl From<Operand> for Held {
    fn from(operand: Operand) -> Self {
        match operand {
            Operand::Column(held, form) => Self::Column(held, form),
            Operand::Literal(written, word) => Self::Literal(written, word),
        }
    }
}

/// `item` gathered into a list for each row, or into an array of that many of it.
fn gathered(item: Value, wrap: Wrap) -> Value {
    match wrap {
        Wrap::List => expression_from(
            call("polars.concat_list", json!({ "exprs": item })),
            Vec::new(),
        ),
        Wrap::Array(width) => {
            let mut arguments = Map::new();
            arguments.insert("exprs".to_owned(), item.clone());
            if width > 1 {
                arguments.insert(
                    "more_exprs".to_owned(),
                    many(vec![item; width.saturating_sub(1)]),
                );
            }
            expression_from(
                call("polars.concat_arr", Value::Object(arguments)),
                Vec::new(),
            )
        }
    }
}

/// The expression `held` is, as an argument of a call at `expression_context`.
fn expression_of(
    held: &Held,
    expression_context: ExpressionContext,
    what: &str,
) -> Result<Value, String> {
    match held {
        Held::Column(column, form) => {
            let (root, methods) = given(column, *form, expression_context, what)?;
            Ok(expression_from(root, methods))
        }
        Held::Literal(written, word) => Ok(written.expression(word.as_deref())),
        Held::ListLiteral(list, word) => Ok(list.expression(word.as_deref())),
        Held::Imploded(column, form, times) => {
            let (root, mut methods) = given(column, *form, expression_context, what)?;
            for _ in 0..*times {
                methods.push(call("Expr.implode", json!({})));
            }
            Ok(expression_from(root, methods))
        }
        Held::Gathered(column, wrap) => {
            let (root, methods) = given(column, Form::Column, expression_context, what)?;
            Ok(gathered(expression_from(root, methods), *wrap))
        }
        Held::GatheredHead(column, kept) => {
            let (root, methods) = given(column, Form::Column, expression_context, what)?;
            Ok(then(
                gathered(expression_from(root, methods), Wrap::List),
                [call(
                    "Expr.head",
                    json!({ "n": doc::integer_literal(*kept) }),
                )],
            ))
        }
        Held::Emptied(column) => {
            let (root, mut methods) = given(column, Form::Column, expression_context, what)?;
            methods.push(call(
                "Expr.filter",
                json!({ "predicates": many(vec![Written::Boolean(false).expression(None)]) }),
            ));
            methods.push(call("Expr.implode", json!({})));
            Ok(expression_from(root, methods))
        }
        Held::Given(inner) => Ok(then(
            expression_of(inner, expression_context, what)?,
            [call("Expr.first", json!({}))],
        )),
    }
}

/// What stands beside the call in a select.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Beside {
    Alone,
    AColumn,
}

/// Which column of the table the cell replaces by strings that are all null.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Nulls {
    /// No column: the rows of the world.
    No,
    /// The column the receiver reads.
    TheReceiver,
    /// The column the patterns read.
    ThePatterns,
}

/// What a cell asks: one call of a method, in a context.
#[derive(Debug, Clone)]
struct Spec {
    which: Which,
    receiver: Held,
    patterns: Held,
    replace_with: Held,
    boolean_parameters: BooleanParameters,
    beside: Beside,
    nulls: Nulls,
    /// The strings the column of the receiver holds, where the cell sets them.
    sample: Option<Vec<Option<String>>>,
    expression_context: ExpressionContext,
}

/// The expression the cell asks.
fn expression(spec: &Spec) -> Result<Value, String> {
    let root = expression_of(&spec.receiver, spec.expression_context, "as the receiver")?;
    let mut arguments = Map::new();
    arguments.insert(
        "patterns".to_owned(),
        expression_of(&spec.patterns, spec.expression_context, "as the patterns")?,
    );
    if spec.which.replaces() {
        arguments.insert(
            "replace_with".to_owned(),
            expression_of(
                &spec.replace_with,
                spec.expression_context,
                "as the replacement",
            )?,
        );
    }
    for boolean in BooleanParameter::ALL {
        if let Some(set) = spec.boolean_parameters.of(boolean) {
            if !spec.which.takes(boolean) {
                return Err(format!(
                    "{} takes no `{}`, which Python's signature does not hold",
                    spec.which.id(),
                    boolean.parameter()
                ));
            }
            arguments.insert(boolean.parameter().to_owned(), doc::boolean(set));
        }
    }
    Ok(then(
        root,
        [call(spec.which.id(), Value::Object(arguments))],
    ))
}

fn select_context() -> Context {
    Context::step(Outer::Select)
}

/// The case of the cell: the expression in its context, on a table of the columns the cell holds.
fn case_of(spec: &Spec) -> Result<Case, String> {
    let held = expression(spec)?;
    let mut labels: Vec<&str> = Vec::new();
    labels.extend(spec.receiver.reads().map(|held| held.label.as_str()));
    labels.extend(spec.patterns.reads().map(|held| held.label.as_str()));
    if spec.which.replaces() {
        labels.extend(spec.replace_with.reads().map(|held| held.label.as_str()));
    }
    let mut working = World::get().of(&labels);
    let all_null = |name: &str, working: &mut polars::prelude::DataFrame| {
        working
            .with_column(Series::full_null(name.into(), working.height(), &DataType::String).into())
            .map(|_| ())
            .map_err(|error| format!("the column cannot be made null: {error}"))
    };
    let named = |held: &Held| {
        held.reads()
            .filter(|column| column.class == Some(Representative::String))
            .map(|column| column.name.clone())
    };
    match spec.nulls {
        Nulls::No => {}
        Nulls::TheReceiver => match named(&spec.receiver) {
            Some(name) => all_null(&name, &mut working)?,
            None => return Err("the receiver reads no string column".to_owned()),
        },
        Nulls::ThePatterns => match named(&spec.patterns) {
            Some(name) => all_null(&name, &mut working)?,
            None => return Err("the patterns read no string column".to_owned()),
        },
    }
    if let (Some(strings), Some(column)) = (&spec.sample, spec.receiver.reads()) {
        let values: Vec<Option<&str>> = strings.iter().map(Option::as_deref).collect();
        working
            .with_column(Series::new(column.name.as_str().into(), values).into())
            .map_err(|error| format!("the strings cannot be set: {error}"))?;
    }
    let beside = match spec.beside {
        Beside::Alone => None,
        Beside::AColumn => Some(column("n")),
    };
    match spec.expression_context {
        ExpressionContext::Context(context) if context == select_context() && beside.is_some() => {
            let mut items = vec![held];
            items.extend(beside);
            Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(items) }),
                working,
                Connections::new(),
            )
        }
        ExpressionContext::Context(context) => contexts::at(context, held, working),
        ExpressionContext::Window | ExpressionContext::WindowThatJoins => {
            let mut over = json!({ "partition_by": many(vec![column("k")]) });
            if spec.expression_context == ExpressionContext::WindowThatJoins {
                over["mapping_strategy"] = json!({ "choice": "join" });
            }
            let mut items = vec![then(held, [call("Expr.over", over)])];
            items.extend(beside);
            Case::of_step(
                "LazyFrame.select",
                json!({ "exprs": many(items) }),
                working,
                Connections::new(),
            )
        }
        ExpressionContext::PivotAggregate => {
            let values = labels
                .first()
                .map_or("n", |label| World::get().column(label).name.as_str());
            Case::of_step(
                "LazyFrame.pivot",
                json!({
                    "on": { "columns": ["k"] },
                    "on_columns": { "table": "on_k" },
                    "index": { "columns": ["n"] },
                    "values": { "columns": [values] },
                    "aggregate_function": held,
                }),
                working,
                Connections::new().table("on_k", df!("k" => ["a", "b"]).expect("the values")),
            )
        }
    }
}

fn question() -> Question {
    asked()
}

/// One cell of the grids.
struct Point {
    which: Option<Which>,
    receiver: Held,
    patterns: Held,
    replace_with: Held,
    boolean_parameters: BooleanParameters,
    beside: Beside,
    nulls: Nulls,
    sample: Option<Vec<Option<String>>>,
    expression_context: Option<ExpressionContext>,
}

/// The string that a pattern list holds where a cell varies nothing: a string of the framework.
fn a_string() -> Written {
    InnerDtype::String.written()
}

/// The list of patterns a call is given where a cell varies nothing: one string.
fn base_patterns() -> Held {
    Held::ListLiteral(Listed::of(vec![a_string()]), None)
}

/// What replaces the patterns where a cell varies nothing: one string, which Polars broadcasts.
fn base_replacement() -> Held {
    Held::ListLiteral(Listed::of(vec![a_string()]), None)
}

impl Default for Point {
    fn default() -> Self {
        Self {
            which: None,
            receiver: Held::column(World::get().column("String")),
            patterns: base_patterns(),
            replace_with: base_replacement(),
            boolean_parameters: BooleanParameters::default(),
            beside: Beside::Alone,
            nulls: Nulls::No,
            sample: None,
            expression_context: None,
        }
    }
}

impl Point {
    fn spec(&self) -> Result<Spec, String> {
        Ok(Spec {
            which: self.which.ok_or("no method")?,
            receiver: self.receiver.clone(),
            patterns: self.patterns.clone(),
            replace_with: self.replace_with.clone(),
            boolean_parameters: self.boolean_parameters,
            beside: self.beside,
            nulls: self.nulls,
            sample: self.sample.clone(),
            expression_context: self.expression_context.unwrap_or_else(select),
        })
    }

    /// The patterns are `held`.
    fn give(&mut self, held: Held) {
        self.patterns = held;
    }

    /// What replaces the patterns is `held`.
    fn replace(&mut self, held: Held) {
        self.replace_with = held;
    }
}

/// The dtype Polars gives where both allow the call in a select, compared in full with the walk's.
fn judged(point: &Point, question: &Question) -> Judged<Outcome> {
    let spec = point.spec();
    let held = spec
        .as_ref()
        .is_ok_and(|spec| spec.expression_context == select());
    let case = spec.and_then(|spec| case_of(&spec));
    let held_to_polars = case
        .as_ref()
        .ok()
        .filter(|_| held)
        .map(dageist_polars_fuzz::judge::exact_end_dtype_difference);
    let judged = question.judge(case);
    match (judged.outcome(), held_to_polars.flatten()) {
        (Outcome::BothAllow, Some(difference)) => Judged::new(Outcome::DtypeDiffers(difference)),
        _ => judged,
    }
}

fn receivers() -> Choices<Column> {
    World::get().columns_of_run("receiver")
}

/// The grid of every class of the receiver in each form, beside the patterns a cell varies nothing
/// of.
fn receivers_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("many-receivers")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| {
            point.which = Some(*which);
        })
        .axis(receivers(), |point, column| {
            point.receiver = Held::column(column);
        })
        .axis(Form::axis("form"), |point, form| {
            if let Held::Column(_, held) = &mut point.receiver {
                *held = *form;
            }
        })
        .judge(|point| judged(point, &question))
}

/// The grid of every class of the receiver with every subset of the Boolean parameters set.
fn receiver_boolean_parameters_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("many-receiver-boolean-parameters")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| {
            point.which = Some(*which);
        })
        .axis(receivers(), |point, column| {
            point.receiver = Held::column(column);
        })
        .axis(
            boolean_parameter_subsets("Boolean parameters"),
            |point, boolean_parameters| point.boolean_parameters = *boolean_parameters,
        )
        .judge(|point| judged(point, &question))
}

/// The grid of every form of the patterns, beside a string receiver.
fn patterns_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("many-patterns")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| {
            point.which = Some(*which);
        })
        .axis(operands("patterns"), |point, operand| {
            point.give(operand.clone().into());
        })
        .judge(|point| judged(point, &question))
}

/// The list literals: every sequence of the classes of their elements, the list of one element of
/// each class with the dtype of a list of it, the list of one value at each edge of every class and
/// the strings at the edges, each as a list of one.
fn list_literals() -> Choices<Held> {
    let mut axis = Choices::new("patterns");
    for (label, list) in lists::sequences_of_run(3).iter() {
        axis = axis.with(
            format!("list literal {label}"),
            Held::ListLiteral(list.clone(), None),
        );
    }
    for class in Representative::ALL {
        if let Some((list, word)) = lists::one_of_class(class) {
            axis = axis.with(
                format!("list literal {}", list.label_as(Some(&word))),
                Held::ListLiteral(list, Some(word)),
            );
        }
    }
    for (label, list) in lists::of_each_value().iter() {
        axis = axis.with(
            format!("list literal {label} at an edge"),
            Held::ListLiteral(list.clone(), None),
        );
    }
    for (label, written) in literals::of_run(literals::edge_strings(), 4).iter() {
        axis = axis.with(
            format!("list literal of a string [{label}]"),
            Held::ListLiteral(Listed::of(vec![written.clone()]), None),
        );
    }
    axis.leave_out(
        "a list of lists",
        "a document holds a list literal, one deep: the elements it writes are integers, floats, \
         strings, Booleans and nulls",
    )
    .leave_out(
        "a list of more than three elements",
        "Python infers the dtype of a list from its first element that is not null and from each \
         that follows, so a list of three holds every order of the classes of two elements beside \
         a null, and a longer one adds none",
    )
    .leave_out(
        "a list of two inner dtypes or more given a dtype word",
        "the grid of the lists given every dtype word crosses every sequence of the classes of \
         their elements, to three, beside the dtypes of the run; a list of one element of each \
         class is given its own word here",
    )
}

/// The grid of the list literals as the patterns.
fn list_literal_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("many-list-literals")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| {
            point.which = Some(*which);
        })
        .axis(list_literals(), |point, held| point.give(held.clone()))
        .axis(
            boolean_parameter_subsets("Boolean parameters"),
            |point, boolean_parameters| point.boolean_parameters = *boolean_parameters,
        )
        .judge(|point| judged(point, &question))
}

/// The lists given each dtype word: every sequence of the classes of their elements to three, each
/// beside every dtype a document writes.
fn list_literal_dtypes() -> Choices<Held> {
    let mut axis = Choices::new("patterns");
    for (_, list) in lists::sequences_of_run(3).iter() {
        for (_, word) in lists::dtype_words_of_run().iter() {
            axis = axis.with(
                format!("list literal {}", list.label_as(word.as_deref())),
                Held::ListLiteral(list.clone(), word.clone()),
            );
        }
    }
    axis.leave_out(
        "a list of more than three elements given a dtype word, but `Date`, a naive `Datetime`, \
         `Time` or `Duration` itself",
        "Python 2.2.0 accepts a list of two elements or more given the dtype of a list exactly \
         when it accepts each pair of its elements, and one given any other scalar dtype itself, a \
         time-zone-aware Datetime included, exactly when it accepts its first element alone, on \
         every sequence of the classes of its elements to four beside the dtypes of the grid (and \
         a time-zone-aware Datetime of each time unit): the lists to three hold every pair and \
         every first element. A longer list was not asked, and is read as these two rules say",
    )
    .leave_out(
        "a list of more than three elements given `Date`, a naive `Datetime`, `Time` or `Duration` \
         itself",
        "Python 2.2.0 ignores such a dtype for some lists, which it then infers from their \
         elements, and refuses the others, in a way that neither a pair of the elements nor the \
         first one tells, so the lists to three do not tell what a longer one is; the lists of \
         three are crossed and a longer one was not asked",
    )
    .leave_out(
        "the one value at each edge of a class beside a dtype word that is not its own",
        "a value that a dtype cannot hold is refused at execution, whatever reads the list: the \
         grid `list-literal-values` holds it in a select, and the grid of the list literals \
         crosses a list of one element of each class beside its own word",
    )
}

/// The grid of the list literals with every dtype word.
fn list_literal_dtypes_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("many-list-literal-dtypes")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| {
            point.which = Some(*which);
        })
        .axis(list_literal_dtypes(), |point, held| {
            point.give(held.clone())
        })
        .judge(|point| judged(point, &question))
}

/// The ways a list is made of expressions: a column of every class imploded once and twice, its
/// first value and its first row imploded, and a list or an array for each row.
fn built(name: &'static str) -> Choices<Held> {
    let mut axis = Choices::new(name);
    for (label, column) in World::get().columns_of_run(name).iter() {
        for times in [1_usize, 2] {
            axis = axis.with(
                format!("{label} imploded {times} times"),
                Held::Imploded(column.clone(), Form::Column, times),
            );
        }
        axis = axis
            .with(
                format!("{label} a scalar imploded"),
                Held::Imploded(column.clone(), Form::Scalar, 1),
            )
            .with(
                format!("{label} the first row imploded"),
                Held::Imploded(column.clone(), Form::FirstRow, 1),
            )
            .with(
                format!("{label} gathered into a list for each row"),
                Held::Gathered(column.clone(), Wrap::List),
            );
        for kept in [0_i64, 1, 2, 3] {
            axis = axis.with(
                format!("{label} gathered into a list for each row, the first {kept} rows"),
                Held::GatheredHead(column.clone(), kept),
            );
        }
        for width in [1_usize, 2] {
            axis = axis.with(
                format!("{label} gathered into an array of {width} for each row"),
                Held::Gathered(column.clone(), Wrap::Array(width)),
            );
        }
    }
    axis.leave_out(
        "a column imploded three times or more",
        "a third implode nests the list one level deeper, which Polars refuses as it refuses the \
         second, for what the list holds is a list and no string",
    )
    .leave_out(
        "an array of three or more for each row",
        "Polars refuses an array of any width as the patterns, as it does one of one and of two, \
         for the dtype is no list",
    )
    .leave_out(
        "a list for each row of the first rows past the table's three",
        "a head of more rows than the table has keeps them all, as a head of three does",
    )
    .leave_out(
        "a list for each row made of two columns or more",
        "the dtype of what `concat_list` of several columns gives is held by the grids of the \
         functions that gather, which cross every class beside every class; these methods read \
         that dtype and that it is a list for each row, which a list of one column gives of each \
         class",
    )
}

/// The grid of the patterns made of expressions.
fn built_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("many-built")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| {
            point.which = Some(*which);
        })
        .axis(built("patterns"), |point, held| point.give(held.clone()))
        .judge(|point| judged(point, &question))
}

/// The dtype that makes a list of nulls, which Python infers as `List(Null)`, a list of strings.
const LIST_OF_STRINGS: &str = "List(String)";

/// Every list of strings and nulls of zero elements to three, which are the lists whose lengths and
/// nulls `replace_many` meets, each list that holds no string given the dtype `List(String)` as
/// well, since it is a list of `Null` without it, and the null list that
/// `lit(None, dtype=List(String))` is, which Polars answers with nulls before it reads anything
/// else of the two lists.
fn lengths(name: &'static str) -> Choices<Held> {
    let mut axis = Choices::new(name);
    let mut sequences: Vec<Vec<InnerDtype>> = vec![Vec::new()];
    let mut last = sequences.clone();
    for _ in 0..3 {
        let mut next = Vec::new();
        for inner_dtypes in &last {
            for inner_dtype in [InnerDtype::String, InnerDtype::Null] {
                let mut longer = inner_dtypes.clone();
                longer.push(inner_dtype);
                next.push(longer);
            }
        }
        sequences.extend(next.clone());
        last = next;
    }
    for inner_dtypes in sequences {
        let list = Listed::of(
            inner_dtypes
                .iter()
                .map(|inner_dtype| inner_dtype.written())
                .collect(),
        );
        axis = axis.with(
            format!("list literal {}", list.label()),
            Held::ListLiteral(list.clone(), None),
        );
        if !inner_dtypes.contains(&InnerDtype::String) {
            axis = axis.with(
                format!("list literal {}", list.label_as(Some(LIST_OF_STRINGS))),
                Held::ListLiteral(list, Some(LIST_OF_STRINGS.to_owned())),
            );
        }
    }
    axis.with(
        format!("null as {LIST_OF_STRINGS}"),
        Held::Literal(Written::Null, Some(LIST_OF_STRINGS.to_owned())),
    )
    .leave_out(
        "lists of more than three elements",
        "a fourth element adds neither a class of element nor a length that Polars reads \
         differently from three: it meets zero, one, and as many as the other list",
    )
    .leave_out(
        "a list that holds a string, given the dtype List(String)",
        "a string makes the list `List(String)` without it, so the list is the same one",
    )
    .leave_out(
        "a null of another dtype than List(String)",
        "Polars refuses it at schema resolution, whatever the other list is, as the grids of the \
         forms of the patterns and of what replaces them cross it beside list literals",
    )
}

/// The grid of the lengths and the nulls of the two lists of `replace_many`.
fn replacement_lengths_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("many-replacement-lengths")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            every_method("method").keep_unless(|_, which| {
                (!which.replaces()).then(|| {
                    "only `replace_many` takes a list of what each pattern is replaced by"
                        .to_owned()
                })
            }),
            |point, which| point.which = Some(*which),
        )
        .axis(lengths("patterns"), |point, held| point.give(held.clone()))
        .axis(lengths("replace_with"), |point, held| {
            point.replace(held.clone());
        })
        .judge(|point| judged(point, &question))
}

/// The lists that an expression gives the same on every table: a string column filtered to zero
/// rows and imploded, which is the list of zero elements on any table, and each list of [`lengths`]
/// taken as its first value, which is that list on any table. The walk does not read them, for it
/// reads a list literal and not the list an expression gives (issue #258); the rows decide none of
/// them, and Polars refuses or accepts each alike on every table that has rows.
fn given_by_an_expression(name: &'static str) -> Choices<Held> {
    let mut axis = Choices::new(name).with(
        "a column of String filtered to no rows, then gathered into one list",
        Held::Emptied(World::get().column("String").clone()),
    );
    for (label, held) in lengths(name).iter() {
        axis = axis.with(
            format!("{label} taken as an expression"),
            Held::Given(Box::new(held.clone())),
        );
    }
    axis.leave_out(
        "a column of another class filtered to no rows",
        "it is a list of another dtype, which Polars refuses at schema resolution whatever the \
         other list is, as the grids of the forms of the patterns and of what replaces them cross",
    )
    .leave_out(
        "the lists that the lengths axis leaves out",
        "they are the lists of more than three elements, which Polars reads as it reads three, the \
         lists given the dtype `List(String)` where they hold a string, which is the same list, \
         and the nulls of another dtype, which it refuses whatever the other list is",
    )
}

/// The grid of what a list that an expression gives the same on every table, as the patterns, is
/// beside every list literal as what replaces them.
fn expression_patterns_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("many-expression-patterns")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            every_method("method").keep_unless(|_, which| {
                (!which.replaces()).then(|| {
                    "only `replace_many` takes a list of what each pattern is replaced by"
                        .to_owned()
                })
            }),
            |point, which| point.which = Some(*which),
        )
        .axis(given_by_an_expression("patterns"), |point, held| {
            point.give(held.clone())
        })
        .axis(lengths("replace_with"), |point, held| {
            point.replace(held.clone());
        })
        .judge(|point| judged(point, &question))
}

/// The grid of what a list that an expression gives the same on every table, as what replaces the
/// patterns, is beside every list literal as the patterns.
fn expression_replacements_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("many-expression-replacements")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            every_method("method").keep_unless(|_, which| {
                (!which.replaces()).then(|| {
                    "only `replace_many` takes a list of what each pattern is replaced by"
                        .to_owned()
                })
            }),
            |point, which| point.which = Some(*which),
        )
        .axis(lengths("patterns"), |point, held| point.give(held.clone()))
        .axis(given_by_an_expression("replace_with"), |point, held| {
            point.replace(held.clone());
        })
        .judge(|point| judged(point, &question))
}

/// The grid of every form of what replaces the patterns, beside list-literal patterns of two
/// strings.
fn replacement_forms_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("many-replacements")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            every_method("method").keep_unless(|_, which| {
                (!which.replaces()).then(|| {
                    "only `replace_many` takes a list of what each pattern is replaced by"
                        .to_owned()
                })
            }),
            |point, which| point.which = Some(*which),
        )
        .axis(
            Choices::of(
                "patterns",
                [
                    (
                        "list literal [a]",
                        Held::ListLiteral(Listed::of(vec![a_string()]), None),
                    ),
                    (
                        "list literal [a, a]",
                        Held::ListLiteral(Listed::of(vec![a_string(), a_string()]), None),
                    ),
                    (
                        "list literal [a, null]",
                        Held::ListLiteral(
                            Listed::of(vec![a_string(), InnerDtype::Null.written()]),
                            None,
                        ),
                    ),
                    (
                        "null as List(String)",
                        Held::Literal(Written::Null, Some(LIST_OF_STRINGS.to_owned())),
                    ),
                ],
            )
            .leave_out(
                "the empty list and the lists of three strings and of nulls alone",
                "the grid of the lengths crosses every list of strings and nulls to three with \
                 every other, which is more than a form of what replaces the patterns needs: each \
                 form here is judged beside one string, two strings, two strings and a null among \
                 them, and the null list, which are the lists Polars meets differently",
            ),
            |point, held| point.give(held.clone()),
        )
        .axis(operands("replace_with"), |point, operand| {
            point.replace(operand.clone().into());
        })
        .judge(|point| judged(point, &question))
}

/// The grid of the list literals and the ways a list is made, as what replaces the patterns.
fn replacement_lists_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("many-replacement-lists")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            every_method("method").keep_unless(|_, which| {
                (!which.replaces()).then(|| {
                    "only `replace_many` takes a list of what each pattern is replaced by"
                        .to_owned()
                })
            }),
            |point, which| point.which = Some(*which),
        )
        .axis(
            Choices::of(
                "patterns",
                [
                    (
                        "list literal [a]",
                        Held::ListLiteral(Listed::of(vec![a_string()]), None),
                    ),
                    (
                        "a column of String imploded",
                        Held::Imploded(World::get().column("String").clone(), Form::Column, 1),
                    ),
                ],
            )
            .leave_out(
                "the other lists of patterns",
                "the grid of the lengths crosses the list literals of strings and nulls with each \
                 other, and the forms of the patterns beside one string are crossed by the grid \
                 of the forms of what replaces them. Each list here stands beside a list literal \
                 as the replacement: the walk reads one, and the rows decide the other",
            ),
            |point, held| point.give(held.clone()),
        )
        .axis(list_literals().named("replace_with"), |point, held| {
            point.replace(held.clone());
        })
        .judge(|point| judged(point, &question))
}

/// The grid of the lists made of expressions, as what replaces the patterns.
fn replacement_built_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("many-replacement-built")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(
            every_method("method").keep_unless(|_, which| {
                (!which.replaces()).then(|| {
                    "only `replace_many` takes a list of what each pattern is replaced by"
                        .to_owned()
                })
            }),
            |point, which| point.which = Some(*which),
        )
        .axis(built("replace_with"), |point, held| {
            point.replace(held.clone());
        })
        .judge(|point| judged(point, &question))
}

/// The grid of every setting: each Boolean parameter omitted, false and true, in every combination.
fn settings_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("many-settings")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| {
            point.which = Some(*which);
        })
        .axis(states("ascii_case_insensitive"), |point, set| {
            point
                .boolean_parameters
                .set(BooleanParameter::AsciiCaseInsensitive, *set);
        })
        .axis(states("overlapping"), |point, set| {
            point
                .boolean_parameters
                .set(BooleanParameter::Overlapping, *set);
        })
        .axis(states("leftmost"), |point, set| {
            point
                .boolean_parameters
                .set(BooleanParameter::Leftmost, *set);
        })
        .judge(|point| judged(point, &question))
}

/// The strings the rows hold: a string of the characters that take more than a byte, one that is
/// empty, one of capitals and a null.
fn samples() -> Choices<Vec<Option<String>>> {
    let rows = |strings: [Option<&str>; 3]| {
        strings
            .into_iter()
            .map(|string| string.map(str::to_owned))
            .collect::<Vec<_>>()
    };
    Choices::of(
        "rows",
        [
            ("é, a null and AB", rows([Some("é"), None, Some("AB")])),
            (
                "an empty string and ab",
                rows([Some(""), Some("ab"), Some("é ab")]),
            ),
            ("all null", rows([None, None, None])),
        ],
    )
    .leave_out(
        "a string with a character of three or four bytes",
        "`find_many` counts the characters of a string by the bytes that begin one, so a character \
         of two bytes, which é is, is counted once, as one of three or four bytes is, so the rows \
         hold the one of two bytes and no other",
    )
}

/// The grid of the strings the rows hold beside each string literal at the edges, as a list of one,
/// with every subset of the Boolean parameters.
fn samples_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("many-rows")
        .axis(
            ExpressionContext::select_only(SELECT_ONLY_ARGUMENTS),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| {
            point.which = Some(*which);
        })
        .axis(samples(), |point, rows| point.sample = Some(rows.clone()))
        .axis(
            Choices::of(
                "patterns",
                literals::of_run(literals::edge_strings(), 4)
                    .iter()
                    .map(|(label, written)| {
                        (
                            format!("list literal of a string [{label}]"),
                            Held::ListLiteral(Listed::of(vec![written.clone()]), None),
                        )
                    }),
            ),
            |point, held| point.give(held.clone()),
        )
        .axis(
            boolean_parameter_subsets("Boolean parameters"),
            |point, boolean_parameters| point.boolean_parameters = *boolean_parameters,
        )
        .judge(|point| judged(point, &question))
}

/// The forms of the patterns the grid of every context holds: a list literal of two strings, a
/// string column imploded and a list for each row.
fn context_patterns() -> Choices<Held> {
    let string = World::get().column("String").clone();
    Choices::of(
        "patterns",
        [
            (
                "list literal [a, a]".to_owned(),
                Held::ListLiteral(Listed::of(vec![a_string(), a_string()]), None),
            ),
            (
                "a column of String imploded".to_owned(),
                Held::Imploded(string.clone(), Form::Column, 1),
            ),
            (
                "a list for each row".to_owned(),
                Held::Gathered(string, Wrap::List),
            ),
        ],
    )
    .leave_out(
        "the other forms of the patterns",
        "a context does not read an argument differently, so the grids above cross the classes, \
         the list literals, the dtype words and the other expressions in a select only; the forms \
         here are the one the walk reads as a literal, the one it reads as a value of the table \
         and the one it reads as a list for each row",
    )
}

/// The grid of every context, for each method with patterns in three forms, beside a column or not,
/// on the rows, and on a column of strings that are all null as the receiver and as the patterns.
fn contexts_grid() -> Verdicts<Outcome> {
    let question = question();
    Grid::<Point>::new("many-contexts")
        .axis(
            ExpressionContext::axis("context"),
            |point, expression_context| {
                point.expression_context = Some(*expression_context);
            },
        )
        .axis(every_method("method"), |point, which| {
            point.which = Some(*which);
        })
        .axis(context_patterns(), |point, held| point.give(held.clone()))
        .axis(
            Choices::of(
                "beside",
                [("alone", Beside::Alone), ("a column", Beside::AColumn)],
            ),
            |point, beside| point.beside = *beside,
        )
        .axis(
            Choices::of(
                "table",
                [
                    ("the rows of the world", Nulls::No),
                    (
                        "strings that are all null as the receiver",
                        Nulls::TheReceiver,
                    ),
                    (
                        "strings that are all null as the patterns",
                        Nulls::ThePatterns,
                    ),
                ],
            ),
            |point, nulls| point.nulls = *nulls,
        )
        .judge(|point| judged(point, &question))
}

/// The cells no grid can build, and what the grids of the settings cannot set.
fn known() -> Vec<Known<Kind>> {
    let mut known = known_unbuildable();
    known.extend([
        Known::new(
            Kind::Unbuildable,
            Pattern::new()
                .one_of("method", ["Expr.str.contains_any", "Expr.str.replace_many"])
                .contains_one_of("Boolean parameters", ["leftmost", "overlapping"]),
            "a Boolean parameter a method does not take is no parameter of it in Python's \
             signature, so no document sets it",
        )
        .saying("takes no")
        .shared(),
        Known::new(
            Kind::Unbuildable,
            Pattern::new().one_of("method", ["Expr.str.contains_any", "Expr.str.replace_many"]),
            "a Boolean parameter a method does not take is no parameter of it in Python's \
             signature, so no document sets it",
        )
        .saying("takes no")
        .shared(),
    ]);
    known.extend(known_strings());
    known
}

/// What the walk and Polars say apart where the patterns are expressions of the table, and the
/// contexts a string method stands in.
fn known_strings() -> Vec<Known<Kind>> {
    [
        Known::new(
            Kind::Unbuildable,
            Pattern::new()
                .is("table", "strings that are all null as the patterns")
                .is("patterns", "list literal [a, a]"),
            "a list literal reads no column, so there is no string column to make null as the \
             patterns",
        )
        .saying("the patterns read no string column"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new().is("context", "pivot aggregate"),
            "Polars lets an aggregation that gives one value per row of its group stand in a pivot \
             where the walk refuses it: stricter by design",
        )
        .saying("rule pivot-aggregate-gives-one-value"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .is("context", "filter > condition.value")
                .is("method", "Expr.str.contains_any"),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, whatever the call is: Polars \
             accepts the condition as a Boolean, and the call is not why it is refused",
        )
        .saying("rule filter-predicate-is-boolean"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", ["Expr.str.extract_many", "Expr.str.find_many"])
                .contains_one_of("patterns", [" the first row"]),
            "the first row is a scalar on every table that has a row, which Polars broadcasts to \
             the rows of the others or accepts as a scalar, and the walk reads it as a count the \
             data decide, which is neither a scalar nor the table's rows: stricter by design",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::WalkRefusesOnly,
            Pattern::new()
                .one_of("method", ["Expr.str.extract_many", "Expr.str.find_many"])
                .contains_one_of("patterns", [" the first 1 rows", " the first 3 rows"]),
            "a head of one row is one list for the whole column, and a head of the three rows the \
             table has is a list for each row, which Polars accepts where the count is one or the \
             table's, and the walk reads the count of a head as one the data decide, which is \
             neither a scalar nor the table's rows: stricter by design",
        )
        .saying("rule values-meet-in-count"),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.str.replace_many")
                .contains_one_of("patterns", ["imploded"]),
            "the string column that is imploded into the patterns holds a null in the rows of the \
             world and in the table of strings that are all null, and as many strings as the rows, \
             and Polars refuses a null among the patterns of `replace_many`, and a list of \
             replacements that is neither one string nor as long as the patterns, at execution: \
             the rows decide, which the walk does not read",
        )
        .saying_one_of(&["should not have nulls", "can't broadcast"]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.str.replace_many")
                .contains_one_of("replace_with", ["List(String) a scalar", "imploded"]),
            "the number of the strings a column of lists or an implode of a column gives is what \
             the rows hold, and Polars refuses a list of replacements that is neither one string \
             nor as long as the patterns at execution: the rows decide, which the walk does not \
             read",
        )
        .saying_one_of(&["can't broadcast", "should not have nulls"]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.str.replace_many")
                .contains_one_of(
                    "patterns",
                    [" taken as an expression", "filtered to no rows"],
                )
                .contains_one_of("replace_with", ["list literal "]),
            "the patterns are a list that an expression gives the same on every table, a column \
             filtered to zero rows and imploded or a list literal taken as its first value, which \
             Polars refuses on every table that has rows, for a list of replacements that is \
             neither one string nor as long as the patterns or for a null in either list; the rows \
             decide none of it. The walk reads only a list literal by the rules of the two lists, \
             and not the list an expression gives, so it leaves the cell to Polars (#258)",
        )
        .saying_one_of(&["can't broadcast", "should not have nulls"]),
        Known::new(
            Kind::PolarsRefusesOnly,
            Pattern::new()
                .is("method", "Expr.str.replace_many")
                .contains_one_of("patterns", ["list literal "])
                .contains_one_of(
                    "replace_with",
                    [" taken as an expression", "filtered to no rows"],
                ),
            "what replaces the patterns is a list that an expression gives the same on every \
             table, a column filtered to zero rows and imploded or a list literal taken as its \
             first value, which Polars refuses on every table that has rows, for a list that is \
             neither one string nor as long as the patterns or for a null in either list; the rows \
             decide none of it. The walk reads only a list literal by the rules of the two lists, \
             and not the list an expression gives, so it leaves the cell to Polars (#258)",
        )
        .saying_one_of(&["can't broadcast", "should not have nulls"]),
        Known::new(
            Kind::BuildRefusesOnly,
            Pattern::new()
                .one_of("receiver", NO_CLASS)
                .contains_one_of("Boolean parameters", ["overlapping and leftmost"]),
            "the tables have no class for Binary, Categorical or Enum, so the walk cannot tell \
             what a call gives of one or whether it accepts one, and does not reach the rule that \
             refuses matches that overlap and the match that begins first together, which Python \
             refuses when the step is built (#237)",
        )
        .saying("can not match overlapping patterns"),
        Known::new(
            Kind::PolarsPanicked,
            Pattern::new()
                .is("method", "Expr.str.extract_many")
                .is("patterns", "list literal of a string [\"\"]"),
            "Polars panics in `extract_many` with an empty string among the patterns over a string \
             of characters of more than one byte, which it slices inside a character; the call is \
             meant to be accepted, and it gives an empty string for each match over a string of \
             one-byte characters (a Polars bug candidate, #292)",
        )
        .saying("is not a char boundary"),
    ]
    .map(Known::shared)
    .into()
}

#[test]
fn every_receiver_of_the_methods_is_what_polars_says() {
    receivers_grid().assert_agree(&known(), 100);
}

#[test]
fn every_receiver_with_every_boolean_parameter_is_what_polars_says() {
    receiver_boolean_parameters_grid().assert_agree(&known(), 100);
}

#[test]
fn every_form_of_the_patterns_is_what_polars_says() {
    patterns_grid().assert_agree(&known(), 100);
}

#[test]
fn a_list_literal_as_the_patterns_is_what_polars_says() {
    list_literal_grid().assert_agree(&known(), 100);
}

#[test]
fn a_list_literal_with_every_dtype_word_is_what_polars_says() {
    list_literal_dtypes_grid().assert_agree(&known(), 100);
}

#[test]
fn patterns_made_of_expressions_are_what_polars_says() {
    built_grid().assert_agree(&known(), 100);
}

#[test]
fn the_lengths_and_nulls_of_the_replacement_lists_are_what_polars_says() {
    replacement_lengths_grid().assert_agree(&known(), 100);
}

#[test]
fn a_list_the_same_on_every_table_as_the_patterns_is_what_polars_says() {
    expression_patterns_grid().assert_agree(&known(), 100);
}

#[test]
fn a_list_the_same_on_every_table_as_what_replaces_is_what_polars_says() {
    expression_replacements_grid().assert_agree(&known(), 100);
}

#[test]
fn every_form_of_what_replaces_the_patterns_is_what_polars_says() {
    replacement_forms_grid().assert_agree(&known(), 100);
}

#[test]
fn a_list_literal_as_what_replaces_the_patterns_is_what_polars_says() {
    replacement_lists_grid().assert_agree(&known(), 100);
}

#[test]
fn what_replaces_the_patterns_made_of_expressions_is_what_polars_says() {
    replacement_built_grid().assert_agree(&known(), 100);
}

#[test]
fn every_setting_of_the_boolean_parameters_is_what_python_and_polars_say() {
    settings_grid().assert_agree(&known(), 60);
}

#[test]
fn the_strings_the_rows_hold_are_what_polars_says() {
    samples_grid().assert_agree(&known(), 100);
}

#[test]
fn each_method_is_what_polars_says_in_every_context() {
    contexts_grid().assert_agree(&known(), 500);
}
