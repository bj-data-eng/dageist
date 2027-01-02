//! Two statements about the categories of what the walk tells, held for cases made from the
//! catalogue on values of `Categorical` and `Enum` dtypes, and of lists, arrays and structs of
//! them.
//!
//! 1. No dtype that the walk tells holds the categories the tables were measured on, at any depth.
//!    The columns here hold other categories and no call here names those, so each such dtype comes
//!    from the tables.
//! 2. The categories that a value carries are those of its told dtype at every depth. Another walk
//!    follows the value with `append` of a column of the told dtype, and another gives the value to
//!    `append` of that column: neither is refused for its categories at that `append`. With a
//!    column of that dtype with other categories, the walk passes neither `append` without saying
//!    that it cannot tell. A value whose dtype is told without categories, or in part, or not at
//!    all, carries none. Where the walk tells no dtype of a value that reads a column, or the
//!    `element` of a `pivot` of one, the value is held to the dtype of that column.
//!
//! The cases are these. An expression stands in a `select` and in the `agg` of a step that groups.
//!
//! - Each method after each column and after the connected list of it, with the parameters that it
//!   must be given and each other one, and each choice, one at a time.
//! - Each function of one and of two of the columns.
//! - Each condition of two values, with `otherwise` and without. No method can follow a chain
//!   without `otherwise`, so it is given to `append` alone, and its dtype is that of the chain
//!   closed by `otherwise` of a column of nulls.
//! - `element` of a `pivot` of each column, alone and followed by each method.
//! - Each step of a table and each call on a group by, given each column. Statement 1 is held of
//!   each step, and statement 2 of each expression that it holds. The walk tells no column that a
//!   step gives. The aggregate of a `pivot` reads no column, so there, as for `element`, the
//!   connected list of a column is appended and `first` follows. The walk judges no value of the
//!   `constraints` of `LazyFrame.filter` and `LazyFrame.remove`, since no context names that
//!   position (#179), so statement 2 cannot fail there.
//!
//! The walk has no class for a list or an array of lists, of arrays or of structs (#237). It judges
//! no `append` of a column of the told dtype to such a value, and says that it cannot tell, which
//! statement 2 allows. It can still refuse a column of other categories there, by the rule
//! `categories-are-the-same`.
//!
//! No case is left out without a word. The test fails on a step that does not read and on a form
//! that the walk refuses, on an expression of a step that the walk refuses alone, and on a walk
//! that fails. Unless a named list here holds it, it also fails on a question with no answer, on
//! an entry that in one of its places has no case of its own that the walk accepts, on a refusal of
//! a case at its start under a name that `REFUSALS` does not hold, and on a step of which the walk
//! judges no `append`: it gives the call no verdict, or refuses a call before it or one in the
//! value given. A chain that holds a call of a condition counts for that call, since `polars.when`
//! and `Then.when` end none. The test also fails on an item of such a list that no case needs.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};

use dageist_catalog::{Applies, Entry, Held, Kind, Parameter, ParameterDefault, Shape, ValueType};
use dageist_editor::allowed::Verdict;
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::polars::{LiteralError, RangeCount};
use dageist_engine_contract::{
    CategoricalPhysical, Categories, DocumentDtype, Dtype, EnumCategories, Field, Inputs,
    ListOrigin, LiteralValue, Location, RefusalSource, Scalar, ScalarValue, Schema, Segment,
    StepId, TimeZonePolicy,
};
use serde_json::{Value, json};

use crate::support::{
    FixtureEngine, RequestContext, call, col_call, column_argument, document, expression_from,
    grouping, many, step,
};

/// The calls that ask the engine a question which the fixture engine does not answer, each with
/// that question.
const UNANSWERED: [(&str, &str); 2] = [
    ("Expr.str.extract_groups", "pattern-groups"),
    ("Expr.str.json_path_match", "json-path"),
];

/// Where a call has no case that the walk accepts, with the reason.
const REFUSED_THROUGHOUT: [(&str, &str, &str); 6] = [
    (
        "agg",
        "polars.element",
        "`element` stands in the aggregate of a `pivot` alone",
    ),
    (
        "agg",
        "polars.field",
        "`field` stands in an item of a struct body alone",
    ),
    (
        "select",
        "polars.field",
        "`field` stands in an item of a struct body alone",
    ),
    (
        "pivot",
        "Expr.exclude",
        "`exclude` follows a selection of columns, and `element` is none",
    ),
    (
        "select",
        "polars.element",
        "`element` stands in the aggregate of a `pivot` alone",
    ),
    (
        "step",
        "LazyFrame.interpolate",
        "it runs over every column, and the table of the cases holds arrays of categories, which \
         `array-interpolate-keeps-its-dtype` refuses",
    ),
];

/// What refuses a case at its start: a table that records a refusal of Polars, or a rule. Each
/// judges a call by the dtypes, the arguments or the place that the case gives it, and the cases
/// give every column and every choice, so that some give what each refuses. A refused call gives
/// no value for statement 2, and statement 1 is held of its walk. A form of a document that the
/// walk refuses is not listed here: it fails the test.
const REFUSALS: [&str; 66] = [
    "Polars at rows",
    "Polars at schema",
    "aggregated-body-is-no-constant",
    "angle-is-not-of-a-struct",
    "array-cut-is-of-a-constant",
    "array-cut-keeps-its-dtype",
    "array-interpolate-keeps-its-dtype",
    "array-eval-body-is-length-preserving",
    "array-width-is-a-literal",
    "arrays-meet-at-one-width",
    "asof-key-is-ordered",
    "asof-keys-are-paired",
    "bin-count-takes-numeric",
    "cast-gives-the-named-dtype",
    "cat-method-takes-categories",
    "cat-to-takes-categories",
    "cat-to-takes-codes",
    "categories-are-the-same",
    "column-in-a-body-meets-the-rows",
    "cumulative-eval-body-is-scalar",
    "cumulative-eval-body-reads-no-column-in-a-group",
    "duration-is-valid",
    "element-dtype-is-implemented",
    "element-only-in-a-body",
    "enum-fill-takes-no-string-literal",
    "enum-literal-is-a-category",
    "ewm-decay-is-valid",
    "exclude-follows-a-selection",
    "explode-takes-lists-and-arrays",
    "field-index-is-in-the-struct",
    "field-names-fit-the-struct",
    "field-stands-in-a-struct-body",
    "fill-null-limit-needs-a-direction",
    "fill-null-takes-a-value-or-a-strategy",
    "flat-number-is-no-list",
    "format-places-are-the-arguments",
    "gather-indices-are-whole-numbers",
    "hist-bins-are-no-string-or-struct",
    "holidays-are-a-list-of-dates",
    "integer-base-is-in-range",
    "is-in-takes-a-list",
    "join-where-takes-a-predicate",
    "list-filter-predicate-is-boolean",
    "matched-column-casts-to-its-dtype",
    "nanosecond-moment-is-held",
    "one-or-zero-fits-the-dtype",
    "parameter-takes-one-value",
    "place-is-not-a-struct",
    "range-is-valid",
    "reinterpret-takes-signed-or-a-dtype",
    "rolling-values-are-not-a-struct",
    "shift-fill-meets-the-shifted-dtype",
    "strptime-dtype-is-a-time",
    "struct-arithmetic-needs-numbers",
    "struct-body-keeps-its-dtype-over-no-group",
    "struct-body-meets-the-rows",
    "time-range-bound-is-no-struct",
    "unique-key-is-not-a-bare-value",
    "unnest-takes-structs",
    "unpivot-values-share-a-dtype",
    "update-keys-are-paired",
    "values-meet-in-count",
    "week-mask-is-seven-flags",
    "weekday-start-needs-a-date",
    "window-input-is-not-counted",
    "window-key-gives-each-row-a-value",
];

/// The steps of a table that take no expression. The walk tells no column that a step gives, so
/// statement 2 has no value of theirs to hold.
const STEPS_WITHOUT_AN_EXPRESSION: [&str; 35] = [
    "LazyFrame.cast",
    "LazyFrame.clear",
    "LazyFrame.count",
    "LazyFrame.drop",
    "LazyFrame.drop_nans",
    "LazyFrame.drop_nulls",
    "LazyFrame.explode",
    "LazyFrame.fill_nan",
    "LazyFrame.first",
    "LazyFrame.gather_every",
    "LazyFrame.head",
    "LazyFrame.interpolate",
    "LazyFrame.last",
    "LazyFrame.limit",
    "LazyFrame.match_to_schema",
    "LazyFrame.max",
    "LazyFrame.mean",
    "LazyFrame.median",
    "LazyFrame.merge_sorted",
    "LazyFrame.min",
    "LazyFrame.null_count",
    "LazyFrame.rename",
    "LazyFrame.reverse",
    "LazyFrame.set_sorted",
    "LazyFrame.slice",
    "LazyFrame.std",
    "LazyFrame.sum",
    "LazyFrame.tail",
    "LazyFrame.unnest",
    "LazyFrame.unpivot",
    "LazyFrame.update",
    "LazyFrame.var",
    "LazyFrame.with_row_index",
    "polars.concat",
    "polars.union",
];

/// The calls that group a table, which a call on the group by finishes.
const GROUPING: [&str; 3] = [
    "LazyFrame.group_by",
    "LazyFrame.group_by_dynamic",
    "LazyFrame.rolling",
];

/// `implode` of a `List` or an `Array` is told as a list of the sibling class of the inner dtype,
/// as for every inner dtype, and carries the categories of the value.
const A_LIST_OF_THE_SIBLING: &str = "a list of the sibling class";

/// Statement 2 of a `Struct` in a `pivot` asks no column of other categories: the aggregate of a
/// `pivot` reads no column, and the walk knows no field of a connected list.
const A_STRUCT_IN_A_PIVOT: &str = "a column of other categories beside a `Struct` in a `pivot`";

/// No column of the told dtype is judged beside a list of lists or of arrays in a `pivot`: the
/// aggregate of a `pivot` reads no column, and the walk takes no connected list of such a dtype.
const A_NESTED_LIST_IN_A_PIVOT: &str = "a column beside a list of lists or of arrays in a `pivot`";

/// The leave-outs of statement 2 that the test checks. One that no case needs fails the test.
const NOT_ASKED: [&str; 3] = [
    A_NESTED_LIST_IN_A_PIVOT,
    A_STRUCT_IN_A_PIVOT,
    A_LIST_OF_THE_SIBLING,
];

/// The columns that are appended to a value of which the walk tells no categories. Every
/// categories clash with one of them, at any depth and in a field `x`.
const CLASHING: [&str; 8] = [
    "c", "other_c", "e", "other_e", "sc", "other_sc", "se", "other_se",
];

/// The categories of the `Enum` that the tables were measured on; the `Categorical` they were
/// measured on is that of the global categories.
const MEASURED_CATEGORIES: [&str; 7] = ["1", "3", "1d", "2d", "a", "b", "c"];

/// The dtypes that a parameter that takes one is given. None names the measured categories, and
/// a document has no word for an `Array`.
const DTYPES: [&str; 5] = [
    "Int64",
    "String",
    "Enum(categories=['b', 'a'])",
    "List(Enum(categories=['b', 'a']))",
    "List(String)",
];

fn categorical(name: &str) -> Dtype {
    Dtype::Categorical(Categories::new(name, "", CategoricalPhysical::UInt32))
}

fn enumeration(categories: &[&str]) -> Dtype {
    Dtype::Enum(EnumCategories::listed_of(
        categories
            .iter()
            .map(|category| (*category).to_owned())
            .collect(),
    ))
}

fn list(dtype: Dtype) -> Dtype {
    Dtype::List(Box::new(dtype))
}

fn array(dtype: Dtype) -> Dtype {
    Dtype::Array(Box::new(dtype), 3)
}

/// The columns that the calls under test read.
fn receivers() -> Vec<(&'static str, Dtype)> {
    let c = || categorical("n");
    let e = || enumeration(&["a", "b"]);
    let held = |dtype| Dtype::Struct(vec![Field::new("x", dtype)]);
    vec![
        ("c", c()),
        ("e", e()),
        ("lc", list(c())),
        ("le", list(e())),
        ("ac", array(c())),
        ("ae", array(e())),
        ("lac", list(array(c()))),
        ("lae", list(array(e()))),
        ("alc", array(list(c()))),
        ("ale", array(list(e()))),
        ("sc", held(c())),
        ("se", held(e())),
    ]
}

/// `dtype` with other categories in every place: what clashes with it.
fn swapped(dtype: &Dtype) -> Dtype {
    match dtype {
        Dtype::Categorical(categories) => {
            categorical(if categories.name() == "n" { "m" } else { "n" })
        }
        Dtype::Enum(categories) => {
            let mut listed = categories
                .listed()
                .map(<[String]>::to_vec)
                .unwrap_or_default();
            listed.reverse();
            Dtype::Enum(EnumCategories::listed_of(listed))
        }
        Dtype::List(inner) => list(swapped(inner)),
        Dtype::Array(inner, width) => Dtype::Array(Box::new(swapped(inner)), *width),
        Dtype::Struct(fields) => Dtype::Struct(
            fields
                .iter()
                .map(|field| Field::new(field.name(), swapped(field.dtype())))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Whether `dtype` holds the categories the tables were measured on, at any depth.
fn holds_the_measured(dtype: &Dtype) -> bool {
    match dtype {
        Dtype::Categorical(categories) => categories.is_global(),
        Dtype::Enum(categories) => categories.listed().is_some_and(|listed| {
            listed.len() == MEASURED_CATEGORIES.len()
                && MEASURED_CATEGORIES
                    .iter()
                    .all(|one| listed.iter().any(|held| held == one))
        }),
        Dtype::List(inner) | Dtype::Array(inner, _) => holds_the_measured(inner),
        Dtype::Struct(fields) => fields.iter().any(|field| holds_the_measured(field.dtype())),
        _ => false,
    }
}

/// Whether `dtype` holds categories, at any depth.
fn holds_categories(dtype: &Dtype) -> bool {
    match dtype {
        Dtype::Categorical(_) | Dtype::Enum(_) => true,
        Dtype::List(inner) | Dtype::Array(inner, _) => holds_categories(inner),
        Dtype::Struct(fields) => fields.iter().any(|field| holds_categories(field.dtype())),
        _ => false,
    }
}

/// Whether the walk says every part of `dtype`.
fn is_told_in_full(dtype: &Dtype) -> bool {
    match dtype {
        Dtype::Unclassified { .. } => false,
        Dtype::List(inner) | Dtype::Array(inner, _) => is_told_in_full(inner),
        Dtype::Struct(fields) => fields.iter().all(|field| is_told_in_full(field.dtype())),
        _ => true,
    }
}

/// The columns of the table, those of [`receivers`], their other categories and `extra`.
fn table(extra: &[(&str, Dtype)]) -> Schema {
    let mut columns: Vec<Field> = Vec::new();
    for (name, dtype) in receivers() {
        columns.push(Field::new(format!("other_{name}"), swapped(&dtype)));
        columns.push(Field::new(name, dtype));
    }
    columns.push(Field::new("s", Dtype::String));
    columns.push(Field::new("i", Dtype::Int64));
    columns.push(Field::new("n", Dtype::Null));
    for (name, dtype) in extra {
        columns.push(Field::new(*name, dtype.clone()));
    }
    Schema::try_from_columns(columns).expect("columns of different names")
}

/// A literal cast to a dtype gives a null of it, which no statement here reads.
fn cast_to_null(_: &LiteralValue, dtype: &DocumentDtype) -> Result<Scalar, LiteralError> {
    Scalar::new(dtype.as_dtype().clone(), ScalarValue::Null)
        .map_err(|error| LiteralError::new(error.to_string()))
}

/// Every dtype the walk tells of the calls and the fields of its expressions.
fn told(walk: &Walk) -> Vec<Dtype> {
    let mut found = Vec::new();
    for expression in walk.expressions() {
        for walked in expression.calls() {
            let Some(allowance) = walked.verdict().and_then(Verdict::allowance) else {
                continue;
            };
            found.extend(
                allowance
                    .result()
                    .and_then(|result| result.dtype())
                    .cloned(),
            );
            found.extend(allowance.fields().map(|fields| fields.dtype()));
            found.extend(allowance.columns().map(|fields| fields.dtype()));
        }
        found.extend(
            expression
                .fields()
                .iter()
                .flatten()
                .map(|fields| fields.dtype()),
        );
    }
    found
}

fn rule_of(walk: &Walk) -> Option<&'static str> {
    walk.refusal().map(|found| match found.refusal().source() {
        RefusalSource::Rule(rule) => rule.name(),
        _ => "not a rule",
    })
}

/// Where an expression under test stands.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Position {
    /// An item of a `select`.
    Select,
    /// An aggregation of a step that groups.
    Aggregate,
    /// The aggregate of a `pivot` of the column that it names.
    Pivot(&'static str),
    /// A step as a whole.
    Step,
}

impl Position {
    fn name(self) -> &'static str {
        match self {
            Self::Select => "select",
            Self::Aggregate => "agg",
            Self::Pivot(_) => "pivot",
            Self::Step => "step",
        }
    }

    /// The step that holds `expression` here.
    fn place(self, expression: Value) -> Value {
        match self {
            Self::Select | Self::Step => selected(expression),
            Self::Aggregate => grouping(
                "s",
                json!({ "by": many(vec![column_argument("i")]) }),
                vec![call(
                    "LazyGroupBy.agg",
                    json!({ "aggs": many(vec![expression]) }),
                )],
            ),
            Self::Pivot(values) => step(
                "s",
                "LazyFrame.pivot",
                json!({
                    "on": { "columns": ["s"] },
                    "on_columns": { "table": "other" },
                    "index": { "columns": ["i"] },
                    "values": { "columns": [values] },
                    "aggregate_function": expression,
                }),
            ),
        }
    }

    /// The way to the expression of the step that [`place`](Self::place) makes.
    fn way(self) -> &'static str {
        match self {
            Self::Select | Self::Step => "/call/arguments/exprs/list/0",
            Self::Aggregate => "/methods/0/arguments/aggs/list/0",
            Self::Pivot(_) => "/call/arguments/aggregate_function",
        }
    }

    /// The root that reads the column `name` here. A `pivot`'s aggregate reads no column, so it
    /// is given the connected list of it.
    fn reading(self, name: &str) -> Value {
        match self {
            Self::Pivot(_) => json!({ "input": format!("list_{name}") }),
            _ => col_call(name),
        }
    }

    /// The expression of `root` and `then` with `other` appended to it. A `pivot`'s aggregate
    /// gives one value, so there `first` follows.
    fn appended(self, root: Value, then: Vec<Value>, other: Value) -> Value {
        let mut all = then;
        all.push(call("Expr.append", json!({ "other": other })));
        if matches!(self, Self::Pivot(_)) {
            all.push(call("Expr.first", json!({})));
        }
        expression_from(root, all)
    }

    /// The step that holds `expression` with another value appended to it, or appended to
    /// another value.
    fn append(self, root: Value, then: Vec<Value>, other: Value) -> Value {
        self.place(self.appended(root, then, other))
    }
}

/// An expression under test.
#[derive(Clone)]
struct Case {
    /// The entry under test.
    entry: &'static str,
    /// The columns and other arguments given to it.
    given: String,
    root: Value,
    methods: Vec<Value>,
    position: Position,
    /// Whether it is a chain without `otherwise`, which no method can follow.
    open: bool,
}

impl Case {
    fn new(entry: &'static str, given: String, root: Value, methods: Vec<Value>) -> Self {
        Self {
            entry,
            given,
            root,
            methods,
            position: Position::Select,
            open: false,
        }
    }

    fn under_test(&self, followers: &[Value]) -> Value {
        let mut all = self.methods.clone();
        all.extend_from_slice(followers);
        expression_from(self.root.clone(), all)
    }

    fn placed(&self, followers: &[Value]) -> Value {
        self.position.place(self.under_test(followers))
    }

    /// The steps that append the column `name` to the case and the case to it.
    fn appends(&self, name: &str) -> Vec<Appended> {
        let position = self.position;
        let other = expression_from(position.reading(name), vec![]);
        let before = position.append(position.reading(name), vec![], self.under_test(&[]));
        if self.open {
            return vec![(1, before)];
        }
        let after = position.append(self.root.clone(), self.methods.clone(), other);
        vec![(self.methods.len() + 1, after), (1, before)]
    }

    /// The case closed by `otherwise` of the column of nulls, whose dtype is that of the chain.
    fn closed(&self) -> Value {
        let last = self.methods.last().and_then(|call| call["entry"].as_str());
        let otherwise = if last == Some("When.then") {
            "Then.otherwise"
        } else {
            "ChainedThen.otherwise"
        };
        let nothing = column_argument("n");
        self.placed(&[call(otherwise, json!({ "statement": nothing }))])
    }
}

/// A step under test.
struct StepCase {
    entry: &'static str,
    given: String,
    /// The column that the step is given.
    column: &'static str,
    step: Value,
}

enum Work {
    Expression(Case),
    Step(StepCase),
}

fn selected(expression: Value) -> Value {
    step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![expression]) }),
    )
}

/// What the walks found.
#[derive(Default)]
struct Found {
    /// What each call found wrong, by the entry and then what it was given.
    wrong: BTreeMap<(&'static str, &'static str), BTreeSet<String>>,
    walked: usize,
    of_categories: usize,
    /// How the walk judged `append` of a column of other categories, by the outcome.
    swapped: BTreeMap<String, usize>,
    /// The position and the entry of every case that the walk accepts.
    accepted: BTreeSet<(&'static str, String)>,
    /// What refused a case at its start.
    refusals: BTreeMap<String, String>,
    /// The entries of [`UNANSWERED`] whose question was asked.
    unanswered: BTreeSet<&'static str>,
    /// The steps of which the walk judged an `append` for the second statement.
    steps_of_expressions: BTreeSet<&'static str>,
    /// The steps that tell a dtype of categories.
    steps_of_categories: BTreeSet<&'static str>,
    /// The leave-outs of the second statement without which a case would fail it.
    needed_leave_outs: BTreeSet<&'static str>,
}

impl Found {
    fn report(&mut self, entry: &'static str, what: &'static str, given: &str) {
        self.wrong
            .entry((entry, what))
            .or_default()
            .insert(given.to_owned());
    }

    /// Holds statement 1 of `walk`.
    fn hold_the_told(&mut self, entry: &'static str, given: &str, walk: &Walk) {
        self.walked += 1;
        let dtypes = told(walk);
        if dtypes.iter().any(holds_the_measured) {
            self.report(entry, "tells the measured categories", given);
        }
        self.of_categories += usize::from(dtypes.iter().any(holds_categories));
        if walk.refusal().is_some_and(|found| {
            found
                .refusal()
                .to_string()
                .contains(&format!("{} categories", MEASURED_CATEGORIES.len()))
        }) {
            self.report(entry, "refuses by the measured categories", given);
        }
    }

    /// Records what `walk` says of the case that `step_of` holds at its start, and whether the
    /// walk accepts it. A refusal at the end of an expression leaves each call of it judged.
    fn start(
        &mut self,
        position: Position,
        entry: &'static str,
        given: &str,
        step_of: &Value,
        walk: &Walk,
    ) -> bool {
        let Some(found) = walk.refusal().filter(|found| !found.at_end()) else {
            let at = position.name();
            self.accepted.insert((at, entry.to_owned()));
            // `polars.when` and `Then.when` end no chain, so a chain that holds a call of a
            // condition counts for it.
            if is_a_condition(entry) {
                let mut calls = Vec::new();
                entries_of(step_of, &mut calls);
                self.accepted.extend(
                    calls
                        .into_iter()
                        .filter(|called| is_a_condition(called))
                        .map(|called| (at, called)),
                );
            }
            return true;
        };
        let source = match found.refusal().source() {
            RefusalSource::Polars(stage) => format!("Polars at {}", stage.name()),
            RefusalSource::Rule(rule) => rule.name().to_owned(),
            RefusalSource::Structure => {
                self.report(entry, "is written in a form that the walk refuses", given);
                return false;
            }
        };
        self.refusals
            .entry(source)
            .or_insert_with(|| format!("{entry}: {given}"));
        false
    }

    fn merge(&mut self, other: Self) {
        for (key, given) in other.wrong {
            self.wrong.entry(key).or_default().extend(given);
        }
        self.walked += other.walked;
        self.of_categories += other.of_categories;
        for (outcome, count) in other.swapped {
            *self.swapped.entry(outcome).or_default() += count;
        }
        self.accepted.extend(other.accepted);
        self.refusals.extend(other.refusals);
        self.unanswered.extend(other.unanswered);
        self.steps_of_expressions.extend(other.steps_of_expressions);
        self.steps_of_categories.extend(other.steps_of_categories);
        self.needed_leave_outs.extend(other.needed_leave_outs);
    }
}

/// Whether the entry `entry` of the catalogue is a part of a condition.
fn is_a_condition(entry: &str) -> bool {
    dageist_catalog::entry(entry).is_some_and(|entry| entry.applies() == Applies::Condition)
}

/// The entry of each call that `step_of` writes.
fn entries_of(step_of: &Value, found: &mut Vec<String>) {
    match step_of {
        Value::Object(object) => {
            if let Some(Value::String(entry)) = object.get("entry") {
                found.push(entry.clone());
            }
            for value in object.values() {
                entries_of(value, found);
            }
        }
        Value::Array(items) => {
            for item in items {
                entries_of(item, found);
            }
        }
        _ => {}
    }
}

struct Walker {
    engine: FixtureEngine,
    request: RequestContext,
}

impl Walker {
    fn new() -> Self {
        Self {
            engine: FixtureEngine::with_range(|_| Ok(RangeCount::Exact(3)))
                .accepting_patterns()
                .matching(|_, _| Ok(Vec::new()))
                .casting(cast_to_null),
            request: RequestContext::within(std::time::Duration::from_secs(3600)),
        }
    }

    /// The walk of the one step `step_of` of a table with the columns `extra` besides, whose
    /// told dtypes are held to the first statement. A step that does not read, or that asks a
    /// question with no answer outside [`UNANSWERED`], is reported and gives `None`.
    fn walk(
        &self,
        entry: &'static str,
        given: &str,
        step_of: &Value,
        extra: &[(&str, Dtype)],
        found: &mut Found,
    ) -> Option<Walk> {
        let text = document(vec![step_of.clone()]);
        let document = match Document::read(&text, TimeZonePolicy::Validate) {
            Ok(document) => document,
            Err(error) => {
                found.report(
                    entry,
                    "writes a document that does not read",
                    &format!("{given} ({error})"),
                );
                return None;
            }
        };
        let context = self.engine.context(&self.request);
        let schema = table(extra);
        let mut inputs = Inputs::new();
        inputs
            .add_frame("other", "Other", &self.engine.frame(schema.clone()))
            .expect("a table");
        for field in schema.iter() {
            inputs
                .add_list(
                    format!("list_{}", field.name()),
                    ListOrigin::Parameter,
                    self.engine.column(field.dtype().clone()),
                )
                .expect("a list");
        }
        let walked = panic::catch_unwind(AssertUnwindSafe(|| {
            document.steps()[0]
                .walk(
                    0,
                    &schema,
                    &inputs.facts(context.engine, context.request),
                    context.questions(),
                )
                .expect("the fixture engine answers")
        }));
        match walked {
            Ok(walk) => {
                found.hold_the_told(entry, given, &walk);
                Some(walk)
            }
            Err(payload) => {
                let said = payload.downcast_ref::<String>().map_or("", String::as_str);
                let listed = UNANSWERED.iter().find(|(listed, question)| {
                    *listed == entry && said.contains(&format!("unexpected {question} question"))
                });
                match listed {
                    Some((listed, _)) => {
                        found.unanswered.insert(listed);
                    }
                    None => found.report(entry, "fails in the walk", &format!("{given} ({said})")),
                }
                None
            }
        }
    }
}

/// The calls that follow a value of categories under test, whose told dtypes are held too.
fn followers() -> Vec<Value> {
    let none = |entry: &str| call(entry, json!({}));
    let mut followers: Vec<Value> = [
        "Expr.first",
        "Expr.implode",
        "Expr.unique",
        "Expr.reverse",
        "Expr.drop_nulls",
        "Expr.list.first",
        "Expr.list.reverse",
        "Expr.list.unique",
        "Expr.arr.first",
        "Expr.arr.reverse",
        "Expr.arr.to_list",
        "Expr.explode",
        "Expr.to_physical",
        "Expr.value_counts",
        "Expr.rle",
    ]
    .iter()
    .map(|entry| none(entry))
    .collect();
    for name in ["x", "value"] {
        followers.push(call(
            "Expr.struct.field",
            json!({ "name": { "field": name } }),
        ));
    }
    followers
}

/// The dtype of the column that `root` reads: a column, a connected list of one, or the
/// `element` of a `pivot` of one. None for another root.
fn read_by(root: &Value, position: Position) -> Option<Dtype> {
    let name = match root["entry"].as_str() {
        Some("polars.element") => match position {
            Position::Pivot(values) => values,
            _ => return None,
        },
        Some("polars.col") => {
            let columns = root["arguments"]["name"]["columns"].as_array()?;
            let more = root["arguments"]["more_names"]["list"].as_array();
            let name = columns.first()?;
            let all_one = columns.iter().all(|other| other == name)
                && more
                    .into_iter()
                    .flatten()
                    .all(|other| other["columns"][0] == *name);
            all_one.then(|| name.as_str()).flatten()?
        }
        _ => root["input"].as_str()?.strip_prefix("list_")?,
    };
    table(&[])
        .iter()
        .find(|field| field.name() == name)
        .map(|field| field.dtype().clone())
}

/// The dtype of the value of the last expression as statement 2 holds it: what its last call
/// says, or, where the walk tells none, that of the column it reads, whose categories the walk
/// carries on where it has no dtype for a list of arrays or an array of lists.
fn told_of_the_value(case: &Case, walk: &Walk) -> Option<Dtype> {
    let allowance = walk
        .expressions()
        .last()?
        .calls()
        .last()?
        .verdict()
        .and_then(Verdict::allowance);
    let said = allowance.and_then(|allowance| {
        allowance
            .result()
            .and_then(|result| result.dtype())
            .cloned()
            .or_else(|| allowance.fields().map(|fields| fields.dtype()))
    });
    said.or_else(|| {
        // The walk knows no field of a connected list, and no dtype of one of no class.
        case.root
            .get("input")
            .is_none()
            .then(|| read_by(&case.root, case.position))
            .flatten()
    })
}

/// A step that puts a value and a column in one, with the number of its `append` among the
/// calls of its expression.
type Appended = (usize, Value);

/// What the walk says of the `append` that is the call numbered `call` of the expression at
/// `expression`. The verdict of the call says it where the step is refused earlier or elsewhere
/// too, which `Walk::refusal` does not.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OfTheAppend {
    /// It is not asked, or the walk stops before it.
    NotJudged,
    Passed,
    RefusedForCategories,
    RefusedOtherwise,
}

fn of_the_append(walk: &Walk, expression: &Location, call: usize) -> OfTheAppend {
    let mut said = OfTheAppend::NotJudged;
    // Where a call before the `append`, or one in a value that it is given, is refused, the
    // `append` is asked of no value.
    let unread = walk
        .expressions()
        .iter()
        .filter(|walked| walked.location().path().starts_with(expression.path()))
        .any(|walked| {
            let calls = walked.calls();
            let before = if walked.location() == expression {
                call.min(calls.len())
            } else {
                calls.len()
            };
            calls[..before]
                .iter()
                .any(|called| matches!(called.verdict(), Some(Verdict::Refused(_))))
        });
    if unread {
        return said;
    }
    for walked in walk.expressions() {
        if walked.location() != expression {
            continue;
        }
        let Some(verdict) = walked.calls().get(call).and_then(|called| called.verdict()) else {
            continue;
        };
        said = match verdict {
            Verdict::Allowed(_) if said == OfTheAppend::NotJudged => OfTheAppend::Passed,
            Verdict::Allowed(_) => said,
            Verdict::Refused(refusal) => match refusal.source() {
                RefusalSource::Rule(rule) if rule.name() == "categories-are-the-same" => {
                    OfTheAppend::RefusedForCategories
                }
                _ => OfTheAppend::RefusedOtherwise,
            },
        };
    }
    said
}

/// Which of the appended walks of a value judge their `append`.
#[derive(Default, Clone, Copy)]
struct Judged {
    /// One of them.
    any: bool,
    /// One with the column of the told dtype.
    of_the_told_dtype: bool,
}

/// Where the expression at `way` of a step under test stands, as the walk locates it.
fn location_of(way: &str) -> Location {
    let mut location = Location::of_step(0, Some(StepId::new("s").expect("an identifier")));
    let mut parts = way.split('/').skip(1);
    let at = |part: Option<&str>| part.and_then(|part| part.parse().ok()).expect("a number");
    while let Some(part) = parts.next() {
        location = match part {
            "call" | "arguments" => location,
            "methods" => location.then(Segment::Method(at(parts.next()))),
            "list" => location.then(Segment::Item(at(parts.next()))),
            "pairs" => {
                let entry = at(parts.next());
                // The value of the pair, which follows its key.
                parts.next();
                location.then(Segment::Value(entry))
            }
            parameter => location.then(Segment::Parameter(parameter.to_owned())),
        };
    }
    location
}

/// A value whose categories statement 2 holds.
struct Carried<'a> {
    entry: &'static str,
    given: &'a str,
    /// Its told dtype.
    dtype: Option<Dtype>,
    /// Whether a column of other categories can be read where the steps stand.
    swaps: bool,
    /// Where its expression stands in the steps.
    expression: &'a Location,
}

/// Holds statement 2 of `value`, where `appends` gives the steps that put it and the column of a
/// name in one, and says which of them judge the `append`.
fn hold_the_carried(
    walker: &Walker,
    value: Carried<'_>,
    appends: &dyn Fn(&str) -> Vec<Appended>,
    found: &mut Found,
) -> Judged {
    let Carried {
        entry,
        given,
        dtype,
        swaps,
        expression,
    } = value;
    let mut judged = Judged::default();
    match dtype {
        Some(dtype) if is_told_in_full(&dtype) && holds_categories(&dtype) => {
            // Statement 1 reports it.
            if holds_the_measured(&dtype) {
                return judged;
            }
            let extra = [("same", dtype.clone()), ("swap", swapped(&dtype))];
            for (at, step_of) in appends("same") {
                if let Some(walk) = walker.walk(entry, given, &step_of, &extra, found) {
                    let said = of_the_append(&walk, expression, at);
                    judged.of_the_told_dtype |= said != OfTheAppend::NotJudged;
                    if said == OfTheAppend::RefusedForCategories {
                        found.report(entry, "carries other categories than told", given);
                    }
                }
            }
            judged.any = judged.of_the_told_dtype;
            if !swaps {
                return judged;
            }
            for (at, step_of) in appends("swap") {
                if let Some(walk) = walker.walk(entry, given, &step_of, &extra, found) {
                    let said = of_the_append(&walk, expression, at);
                    judged.any |= said != OfTheAppend::NotJudged;
                    let outcome = match (rule_of(&walk), walk.not_known()) {
                        (Some(rule), _) => rule.to_owned(),
                        (None, Some(_)) => "not told".to_owned(),
                        (None, None) => "allowed".to_owned(),
                    };
                    *found.swapped.entry(outcome).or_default() += 1;
                    // What a step refuses elsewhere hides no value that the `append` passes.
                    if walk.not_known().is_none()
                        && (walk.refusal().is_none() || said == OfTheAppend::Passed)
                    {
                        found.report(entry, "carries no categories it tells", given);
                    }
                }
            }
        }
        // Where the dtype told holds no categories, or is not told in full, the value carries
        // none, so none clash with those of another value.
        _ => {
            for name in CLASHING {
                for (at, step_of) in appends(name) {
                    if let Some(walk) = walker.walk(entry, given, &step_of, &[], found) {
                        let said = of_the_append(&walk, expression, at);
                        judged.any |= said != OfTheAppend::NotJudged;
                        if said == OfTheAppend::RefusedForCategories {
                            found.report(entry, "carries categories it does not tell", given);
                        }
                    }
                }
            }
        }
    }
    judged
}

/// Whether `dtype` is a list or an array of lists or of arrays.
fn is_a_list_of_lists(dtype: &Dtype) -> bool {
    matches!(
        dtype,
        Dtype::List(inner) | Dtype::Array(inner, _)
            if matches!(**inner, Dtype::List(_) | Dtype::Array(..))
    )
}

/// Whether `dtype` is or holds a `Struct`.
fn holds_a_struct(dtype: &Dtype) -> bool {
    match dtype {
        Dtype::Struct(_) => true,
        Dtype::List(inner) | Dtype::Array(inner, _) => holds_a_struct(inner),
        _ => false,
    }
}

/// Holds both statements of `case`.
fn hold(walker: &Walker, case: &Case, found: &mut Found) {
    let step_of = case.placed(&[]);
    let Some(walk) = walker.walk(case.entry, &case.given, &step_of, &[], found) else {
        return;
    };
    if !found.start(case.position, case.entry, &case.given, &step_of, &walk) {
        return;
    }
    if !case.open {
        for follower in followers() {
            walker.walk(
                case.entry,
                &case.given,
                &case.placed(&[follower]),
                &[],
                found,
            );
        }
    }
    let dtype = if case.open {
        walker
            .walk(case.entry, &case.given, &case.closed(), &[], found)
            .and_then(|walk| told_of_the_value(case, &walk))
    } else {
        told_of_the_value(case, &walk)
    };
    let of_categories = dtype
        .as_ref()
        .is_some_and(|dtype| is_told_in_full(dtype) && holds_categories(dtype));
    // A `pivot`'s aggregate reads no column, and the walk knows no field of a connected list.
    let struct_in_a_pivot = of_categories
        && matches!(case.position, Position::Pivot(_))
        && dtype.as_ref().is_some_and(holds_a_struct);
    let leave_out = if struct_in_a_pivot {
        Some(A_STRUCT_IN_A_PIVOT)
    } else if !of_categories && is_a_list_of_the_sibling(case) {
        Some(A_LIST_OF_THE_SIBLING)
    } else {
        None
    };
    let appends = |name: &str| case.appends(name);
    let expression = location_of(case.position.way());
    let carried = |dtype, swaps| Carried {
        entry: case.entry,
        given: &case.given,
        dtype,
        swaps,
        expression: &expression,
    };
    // The walk takes no connected list of a list of lists or of arrays, which a `pivot`'s
    // aggregate would read the column of.
    let nested_in_a_pivot = of_categories
        && matches!(case.position, Position::Pivot(_))
        && dtype.as_ref().is_some_and(is_a_list_of_lists);
    // A leave-out that no case needs any more fails the test.
    if let Some(leave_out) = leave_out
        && !found.needed_leave_outs.contains(leave_out)
    {
        let mut left = Found::default();
        hold_the_carried(walker, carried(dtype.clone(), true), &appends, &mut left);
        if !left.wrong.is_empty() {
            found.needed_leave_outs.insert(leave_out);
        }
    }
    if leave_out.is_none() || struct_in_a_pivot {
        let value = carried(dtype, !struct_in_a_pivot);
        let judged = hold_the_carried(walker, value, &appends, found);
        if nested_in_a_pivot {
            if judged.of_the_told_dtype {
                found.report(
                    case.entry,
                    "judges the column that `NOT_ASKED` says it does not",
                    &case.given,
                );
            } else {
                found.needed_leave_outs.insert(A_NESTED_LIST_IN_A_PIVOT);
            }
        }
    }
}

/// The expressions that `step_of` holds, none inside another, each as the way to it.
fn expressions_of(step_of: &Value, way: &str, found: &mut Vec<String>) {
    match step_of {
        Value::Object(object) if object.contains_key("expression") => found.push(way.to_owned()),
        Value::Object(object) => {
            for (key, value) in object {
                expressions_of(value, &format!("{way}/{key}"), found);
            }
        }
        Value::Array(items) => {
            for (at, item) in items.iter().enumerate() {
                expressions_of(item, &format!("{way}/{at}"), found);
            }
        }
        _ => {}
    }
}

/// `step_of` with `expression` at `way`.
fn with_expression(step_of: &Value, way: &str, expression: Value) -> Value {
    let mut changed = step_of.clone();
    *changed.pointer_mut(way).expect("a way of the step") = expression;
    changed
}

/// Holds statement 1 of the step `case`, and statement 2 of each expression that it holds.
fn hold_step(walker: &Walker, case: &StepCase, found: &mut Found) {
    let StepCase {
        entry,
        given,
        column,
        step: step_of,
    } = case;
    let Some(walk) = walker.walk(entry, given, step_of, &[], found) else {
        return;
    };
    if told(&walk).iter().any(holds_categories) {
        found.steps_of_categories.insert(entry);
    }
    if !found.start(Position::Step, entry, given, step_of, &walk) {
        return;
    }
    let mut ways = Vec::new();
    expressions_of(step_of, "", &mut ways);
    for way in ways {
        let expression = step_of.pointer(&way).expect("a way of the step");
        let root = expression["expression"]["root"].clone();
        let methods: Vec<Value> = expression["expression"]["methods"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        // What the walk tells of the value is what it tells of it alone.
        let alone = Case::new(entry, given.clone(), root.clone(), methods.clone());
        let Some(walk) = walker.walk(entry, given, &alone.placed(&[]), &[], found) else {
            continue;
        };
        if walk.refusal().is_some() {
            found.report(
                entry,
                "holds an expression that the walk refuses alone",
                given,
            );
            continue;
        }
        let dtype = told_of_the_value(&alone, &walk);
        // The expression of a `pivot` is its aggregate, which reads no column.
        let position = if *entry == "LazyFrame.pivot" {
            Position::Pivot(column)
        } else {
            Position::Step
        };
        let appends = |name: &str| {
            let other = expression_from(position.reading(name), vec![]);
            let after = position.appended(root.clone(), methods.clone(), other);
            let under_test = expression_from(root.clone(), methods.clone());
            let before = position.appended(position.reading(name), vec![], under_test);
            vec![
                (methods.len() + 1, with_expression(step_of, &way, after)),
                (1, with_expression(step_of, &way, before)),
            ]
        };
        let value = Carried {
            entry,
            given,
            dtype,
            swaps: true,
            expression: &location_of(&way),
        };
        let judged = hold_the_carried(walker, value, &appends, found);
        // A step is held where the walk judges an `append` of one of its expressions.
        if judged.any {
            found.steps_of_expressions.insert(entry);
        }
    }
}

/// Whether `case` is `implode` of a `List` or an `Array`, which the walk tells as a list of the
/// sibling class of the inner dtype, as for every inner dtype, and carries as it is.
fn is_a_list_of_the_sibling(case: &Case) -> bool {
    case.entry == "Expr.implode"
        && matches!(
            read_by(&case.root, case.position),
            Some(Dtype::List(_) | Dtype::Array(..))
        )
}

/// The expressions an operand of a call that reads the column `name` is given.
fn operands(name: &str) -> Vec<(String, Value)> {
    let column = |name: &str| expression_from(col_call(name), vec![]);
    let literal =
        |value: Value| expression_from(call("polars.lit", json!({ "value": value })), vec![]);
    vec![
        (name.to_owned(), column(name)),
        (
            format!("{name}.first()"),
            expression_from(col_call(name), vec![call("Expr.first", json!({}))]),
        ),
        (format!("other_{name}"), column(&format!("other_{name}"))),
        ("s".to_owned(), column("s")),
        ("i".to_owned(), column("i")),
        ("n".to_owned(), column("n")),
        ("lit('a')".to_owned(), literal(json!({ "string": "a" }))),
        ("lit(1)".to_owned(), literal(json!({ "integer": 1 }))),
    ]
    .into_iter()
    .chain(receivers().iter().any(|(held, _)| *held == name).then(|| {
        (
            format!("list_{name}"),
            expression_from(json!({ "input": format!("list_{name}") }), vec![]),
        )
    }))
    .collect()
}

/// The arguments that a parameter of the kind `kind`, which holds no expression, is given.
fn values(parameter: &Parameter, kind: Kind, column: &str) -> Vec<Value> {
    // The index of a window grouping is a column of whole numbers or of a time.
    if parameter.name() == "index_column" {
        return vec![json!({ "columns": ["i"] })];
    }
    if parameter.name() == "as_array" {
        return vec![json!({ "boolean": false }), json!({ "boolean": true })];
    }
    // The bins of a binning method are a count or no breakpoint, without labels or with two.
    if parameter.name() == "intervals" {
        return vec![json!({ "integer": 2 }), json!({ "list": [] })];
    }
    if parameter.name() == "labels" {
        return vec![
            json!({ "boolean": false }),
            json!({ "list": [{ "string": "p" }, { "string": "q" }] }),
        ];
    }
    match kind {
        Kind::Expression(_) => operands(column)
            .into_iter()
            .map(|(_, value)| value)
            .collect(),
        Kind::Column => vec![json!({ "columns": [column] })],
        Kind::Field => vec![json!({ "field": "x" })],
        Kind::Value(ValueType::Integer | ValueType::Any | ValueType::AnyOrList) => {
            vec![json!({ "integer": 2 })]
        }
        Kind::Value(ValueType::Float) => vec![json!({ "float": 0.5 })],
        Kind::Value(ValueType::String) => vec![json!({ "string": "a" })],
        Kind::Value(ValueType::Date) => vec![json!({ "string": "2026-03-02" })],
        Kind::Boolean => vec![json!({ "boolean": true }), json!({ "boolean": false })],
        Kind::Choice(words) => words.iter().map(|word| json!({ "choice": word })).collect(),
        Kind::Dtype => DTYPES
            .iter()
            .map(|dtype| json!({ "dtype": dtype }))
            .collect(),
        Kind::Duration => vec![json!({ "duration": "2i" })],
        Kind::Pattern => vec![json!({ "pattern": "a" })],
        Kind::TimeZone => vec![json!({ "time_zone": "UTC" })],
        Kind::Table => vec![json!({ "table": "other" })],
        Kind::Path => vec![json!({ "path": "a.csv" })],
        Kind::Pairs(key, value) => values(parameter, *value, column)
            .into_iter()
            .map(|value| {
                let key = values(parameter, *key, column).swap_remove(0);
                json!({ "pairs": [[key, value]] })
            })
            .collect(),
        // One dtype for every column, and one for the column.
        Kind::ColumnDtypes => DTYPES
            .iter()
            .flat_map(|dtype| {
                let dtype = json!({ "dtype": dtype });
                let pair = json!([{ "columns": [column] }, dtype]);
                [dtype, json!({ "pairs": [pair] })]
            })
            .collect(),
        Kind::Held(Held::NotYetOffered | _) => Vec::new(),
    }
}

fn shaped(parameter: &Parameter, value: Value) -> Value {
    match parameter.shape() {
        Shape::One => value,
        Shape::Many => many(vec![value]),
        Shape::PerItem(_) => {
            if value.get("columns").is_some() {
                value
            } else {
                many(vec![value])
            }
        }
    }
}

fn must_be_given(parameter: &Parameter) -> bool {
    parameter.default() == ParameterDefault::Required || parameter.is_needed()
}

/// The arguments of `entry` for a call that reads the column `column`: the parameters it must be
/// given, with every expression among them the operand numbered `operand`, and then each optional
/// parameter and each other choice of a parameter, one at a time.
fn arguments(entry: &Entry, column: &str) -> Vec<(String, serde_json::Map<String, Value>)> {
    let offered: Vec<&Parameter> = entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.offered())
        .collect();
    let required: Vec<&&Parameter> = offered
        .iter()
        .filter(|parameter| must_be_given(parameter))
        .collect();
    let operand_values = operands(column);
    let mut all = Vec::new();
    for (operand_name, operand) in &operand_values {
        let mut base = serde_json::Map::new();
        for parameter in &required {
            let value = if matches!(parameter.kind(), Kind::Expression(_)) {
                operand.clone()
            } else {
                match values(parameter, parameter.kind(), column)
                    .into_iter()
                    .next()
                {
                    Some(value) => value,
                    None => continue,
                }
            };
            base.insert(parameter.name().to_owned(), shaped(parameter, value));
        }
        all.push((format!("{column}, {operand_name}"), base.clone()));
        for parameter in &offered {
            let choices = if matches!(parameter.kind(), Kind::Expression(_)) {
                if must_be_given(parameter) {
                    continue;
                }
                vec![operand.clone()]
            } else if operand_name == column {
                values(parameter, parameter.kind(), column)
            } else {
                continue;
            };
            for value in choices {
                let mut given = base.clone();
                let written = value.to_string();
                given.insert(parameter.name().to_owned(), shaped(parameter, value));
                let written = if matches!(parameter.kind(), Kind::Expression(_)) {
                    operand_name.clone()
                } else {
                    written
                };
                all.push((format!("{column}, {}={written}", parameter.name()), given));
            }
        }
    }
    all.dedup_by(|one, other| one.1 == other.1);
    all
}

/// Every method after every column of categories and after a connected list of each.
fn method_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for entry in dageist_catalog::entries() {
        let id = entry.id().as_str();
        if entry.applies() != Applies::Expression {
            continue;
        }
        for (column, _) in receivers() {
            for (given, arguments) in arguments(entry, column) {
                cases.push(Case::new(
                    id,
                    given.clone(),
                    col_call(column),
                    vec![call(id, Value::Object(arguments.clone()))],
                ));
                cases.push(Case::new(
                    id,
                    format!("list_{given}"),
                    json!({ "input": format!("list_{column}") }),
                    vec![call(id, Value::Object(arguments))],
                ));
            }
        }
    }
    cases
}

/// `element` of a `pivot` of each column of categories, alone and before every method.
fn element_cases() -> Vec<Case> {
    let element = || call("polars.element", json!({}));
    let mut cases = Vec::new();
    for (column, _) in receivers() {
        let position = Position::Pivot(column);
        let mut alone = Case::new("polars.element", column.to_owned(), element(), Vec::new());
        alone.position = position;
        cases.push(alone);
        for entry in dageist_catalog::entries() {
            let id = entry.id().as_str();
            if entry.applies() != Applies::Expression {
                continue;
            }
            for (given, arguments) in arguments(entry, column) {
                // A `pivot`'s aggregate reads no column, so each column is its connected list.
                let mut arguments = Value::Object(arguments);
                reading_lists(&mut arguments);
                let mut case = Case::new(
                    id,
                    format!("element {given}"),
                    element(),
                    vec![call(id, arguments)],
                );
                case.position = position;
                cases.push(case);
            }
        }
    }
    cases
}

/// Puts the connected list of a column in place of each read of it in `value`.
fn reading_lists(value: &mut Value) {
    match value {
        Value::Object(object) => {
            let column = (object.get("entry").and_then(Value::as_str) == Some("polars.col"))
                .then(|| object["arguments"]["name"]["columns"][0].as_str())
                .flatten()
                .map(|name| format!("list_{name}"));
            match column {
                Some(list) => *value = json!({ "input": list }),
                None => object.values_mut().for_each(reading_lists),
            }
        }
        Value::Array(items) => items.iter_mut().for_each(reading_lists),
        _ => {}
    }
}

/// Every function of one and of two of the columns.
fn function_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    let columns: Vec<&str> = receivers()
        .into_iter()
        .map(|(name, _)| name)
        .chain(["s", "i", "n"])
        .collect();
    for entry in dageist_catalog::entries() {
        let id = entry.id().as_str();
        if entry.applies() != Applies::Function {
            continue;
        }
        let expressions = entry
            .parameters()
            .iter()
            .any(|parameter| matches!(parameter.kind(), Kind::Expression(_)));
        if !expressions {
            for (column, _) in receivers() {
                for (given, arguments) in arguments(entry, column) {
                    let root = call(id, Value::Object(arguments));
                    cases.push(Case::new(id, given, root, Vec::new()));
                }
            }
            continue;
        }
        for (first, _) in receivers() {
            // Each optional parameter and each choice, beside two expressions of one column.
            for (given, arguments) in arguments(entry, first) {
                let root = call(id, Value::Object(arguments));
                cases.push(Case::new(id, given, root, Vec::new()));
            }
            for second in &columns {
                for scalar in [false, true] {
                    let operand = |name: &str| {
                        let methods = if scalar {
                            vec![call("Expr.first", json!({}))]
                        } else {
                            Vec::new()
                        };
                        expression_from(col_call(name), methods)
                    };
                    for (one, other) in [(first, *second), (*second, first)] {
                        let mut given = serde_json::Map::new();
                        let mut held = [one, other].into_iter();
                        for parameter in entry.parameters() {
                            if !parameter.offered() {
                                continue;
                            }
                            if matches!(parameter.kind(), Kind::Expression(_)) {
                                let Some(name) = held.next() else {
                                    continue;
                                };
                                let value = if matches!(parameter.shape(), Shape::One) {
                                    operand(name)
                                } else {
                                    let mut items = vec![operand(name)];
                                    items.extend(held.by_ref().map(&operand));
                                    many(items)
                                };
                                given.insert(parameter.name().to_owned(), value);
                            } else if must_be_given(parameter)
                                && let Some(value) =
                                    values(parameter, parameter.kind(), one).into_iter().next()
                            {
                                given.insert(parameter.name().to_owned(), shaped(parameter, value));
                            }
                        }
                        cases.push(Case::new(
                            id,
                            format!("{one}, {other}, scalar={scalar}"),
                            call(id, Value::Object(given)),
                            Vec::new(),
                        ));
                    }
                }
            }
        }
    }
    // A connected list and a connected value at the root.
    for (name, _) in receivers() {
        cases.push(Case::new(
            "input",
            format!("list_{name}"),
            json!({ "input": format!("list_{name}") }),
            Vec::new(),
        ));
    }
    cases
}

/// A condition of two values, at each place a chain ends: with `otherwise` and without.
fn condition_cases() -> Vec<Case> {
    let predicate = || {
        json!({ "predicates": many(vec![expression_from(
            col_call("s"),
            vec![call("Expr.is_null", json!({}))],
        )]) })
    };
    let mut values: Vec<(String, Value)> = receivers()
        .into_iter()
        .map(|(name, _)| name)
        .chain(["s", "i", "n"])
        .flat_map(|name| {
            [
                (name.to_owned(), expression_from(col_call(name), vec![])),
                (
                    format!("{name}.first()"),
                    expression_from(col_call(name), vec![call("Expr.first", json!({}))]),
                ),
            ]
        })
        .collect();
    for word in ["a", "z"] {
        values.push((
            format!("lit('{word}')"),
            expression_from(
                call("polars.lit", json!({ "value": { "string": word } })),
                vec![],
            ),
        ));
    }
    let mut cases = Vec::new();
    let when = || call("polars.when", predicate());
    let then = |value: &Value| call("When.then", json!({ "statement": value }));
    let chained_then = |value: &Value| call("ChainedWhen.then", json!({ "statement": value }));
    for (first_name, first) in &values {
        for (second_name, second) in &values {
            let given = format!("{first_name}, {second_name}");
            let two = vec![
                then(first),
                call("Then.when", predicate()),
                chained_then(second),
            ];
            let mut three = two.clone();
            three.push(call("ChainedThen.when", predicate()));
            three.push(chained_then(first));
            let mut closed = two.clone();
            closed.push(call("ChainedThen.otherwise", json!({ "statement": first })));
            let otherwise = vec![
                then(first),
                call("Then.otherwise", json!({ "statement": second })),
            ];
            for (entry, methods, open) in [
                ("Then.otherwise", otherwise, false),
                ("ChainedWhen.then", two, true),
                ("ChainedThen.when", three, true),
                ("ChainedThen.otherwise", closed, false),
            ] {
                let mut case = Case::new(entry, given.clone(), when(), methods);
                case.open = open;
                cases.push(case);
            }
        }
        let mut case = Case::new("When.then", first_name.clone(), when(), vec![then(first)]);
        case.open = true;
        cases.push(case);
    }
    cases
}

/// Every step of a table, given each column, and every call on a group by, grouped by one
/// column and grouped by every column but the one.
fn step_cases() -> Vec<StepCase> {
    let agg = |column: &str| {
        call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![column_argument(column)]) }),
        )
    };
    let mut cases = Vec::new();
    for entry in dageist_catalog::entries() {
        let id = entry.id().as_str();
        if !matches!(entry.applies(), Applies::Frame | Applies::Grouped) {
            continue;
        }
        for (column, _) in receivers() {
            for (given, mut arguments) in arguments(entry, column) {
                // A step needs an expression, or a column, where it has no required parameter.
                for parameter in entry.parameters() {
                    if arguments.is_empty()
                        && parameter.offered()
                        && matches!(parameter.kind(), Kind::Expression(_) | Kind::Column)
                        && let Some(value) = values(parameter, parameter.kind(), column)
                            .into_iter()
                            .next()
                    {
                        arguments.insert(parameter.name().to_owned(), shaped(parameter, value));
                    }
                }
                let arguments = Value::Object(arguments);
                let mut case = |given: String, step: Value| {
                    cases.push(StepCase {
                        entry: id,
                        given,
                        column,
                        step,
                    });
                };
                if GROUPING.contains(&id) {
                    let step_of = json!({
                        "id": "s",
                        "call": call(id, arguments),
                        "methods": [agg(column)],
                    });
                    case(given, step_of);
                } else if entry.applies() == Applies::Grouped {
                    let mut methods = vec![call(id, arguments)];
                    // A `having` is followed by the call that finishes the grouping.
                    if id == "LazyGroupBy.having" {
                        methods.push(agg(column));
                    }
                    let others: Vec<Value> = table(&[])
                        .iter()
                        .filter(|field| field.name() != column)
                        .map(|field| column_argument(field.name()))
                        .collect();
                    for (by, said) in [
                        (vec![column_argument("i")], "by i"),
                        (others, "by every other column"),
                    ] {
                        let step_of = grouping("s", json!({ "by": many(by) }), methods.clone());
                        case(format!("{given}, {said}"), step_of);
                    }
                } else {
                    case(given, step("s", id, arguments));
                }
            }
        }
    }
    // A schema names the dtype of each column, and no word of a document names those of the
    // columns of categories.
    let named = json!([{ "columns": ["i"] }, { "dtype": "Int64" }]);
    cases.push(StepCase {
        entry: "LazyFrame.match_to_schema",
        given: "i, extra_columns=ignore".to_owned(),
        column: "i",
        step: step(
            "s",
            "LazyFrame.match_to_schema",
            json!({
                "schema": { "pairs": [named] },
                "extra_columns": { "choice": "ignore" },
            }),
        ),
    });
    cases
}

/// Every case: each expression in a `select` and in an aggregation, `element` in a `pivot`, and
/// each step.
fn work() -> Vec<Work> {
    let expressions: Vec<Case> = method_cases()
        .into_iter()
        .chain(function_cases())
        .chain(condition_cases())
        .collect();
    let aggregated = expressions.iter().cloned().map(|mut case| {
        case.position = Position::Aggregate;
        case
    });
    aggregated
        .collect::<Vec<_>>()
        .into_iter()
        .chain(expressions)
        .chain(element_cases())
        .map(Work::Expression)
        .chain(step_cases().into_iter().map(Work::Step))
        .collect()
}

/// Holds every case, on as many threads as the machine runs at once.
fn hold_all(work: &[Work]) -> Found {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let mut found = Found::default();
    std::thread::scope(|scope| {
        let held: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let walker = Walker::new();
                    let mut found = Found::default();
                    while let Some(one) = work.get(next.fetch_add(1, Ordering::Relaxed)) {
                        match one {
                            Work::Expression(case) => hold(&walker, case, &mut found),
                            Work::Step(case) => hold_step(&walker, case, &mut found),
                        }
                    }
                    found
                })
            })
            .collect();
        for thread in held {
            found.merge(
                thread
                    .join()
                    .unwrap_or_else(|payload| panic::resume_unwind(payload)),
            );
        }
    });
    found
}

/// The positions in which a case of an entry of `applies` stands.
fn positions(applies: Applies) -> &'static [&'static str] {
    match applies {
        Applies::Expression => &["select", "agg", "pivot"],
        Applies::Function | Applies::Condition => &["select", "agg"],
        Applies::Frame | Applies::Grouped => &["step"],
        // A reader starts a document and a writer ends it: the walk walks its steps alone.
        Applies::Reader | Applies::Writer => &[],
    }
}

#[test]
fn every_told_dtype_holds_the_categories_that_the_value_carries() {
    let found = hold_all(&work());
    let listed: Vec<String> = found
        .wrong
        .iter()
        .map(|((entry, what), given)| {
            let shown: Vec<&str> = given.iter().take(6).map(String::as_str).collect();
            format!("{entry} {what} ({}): {}", given.len(), shown.join("; "))
        })
        .collect();
    assert!(
        listed.is_empty(),
        "{} entries of {} walks:\n{}",
        listed.len(),
        found.walked,
        listed.join("\n")
    );
    each_named_list_is_what_the_walks_found(&found);
    // The walks reach dtypes that hold categories, and a column of other categories is refused.
    assert!(found.of_categories > 100_000, "{}", found.of_categories);
    let refused = found.swapped.get("categories-are-the-same");
    assert!(refused > Some(&1_000), "{:?}", found.swapped);
}

/// Fails where a case is lost that no named list holds, and where a list names what no case
/// needs.
fn each_named_list_is_what_the_walks_found(found: &Found) {
    let asked: Vec<&str> = UNANSWERED.iter().map(|(entry, _)| *entry).collect();
    assert_eq!(
        found.unanswered.iter().copied().collect::<Vec<_>>(),
        asked,
        "the entries whose question has no answer"
    );
    let never: BTreeSet<(&str, &str)> = dageist_catalog::entries()
        .iter()
        .flat_map(|entry| {
            let id = entry.id().as_str();
            positions(entry.applies()).iter().map(move |at| (*at, id))
        })
        .filter(|(at, id)| !found.accepted.contains(&(*at, (*id).to_owned())))
        .collect();
    let listed: BTreeSet<(&str, &str)> = REFUSED_THROUGHOUT
        .iter()
        .map(|(at, entry, _)| (*at, *entry))
        .collect();
    assert_eq!(
        never, listed,
        "the calls with no case that the walk accepts"
    );
    let refusals: Vec<&str> = found.refusals.keys().map(String::as_str).collect();
    let mut named = REFUSALS.to_vec();
    named.sort_unstable();
    assert_eq!(
        refusals, named,
        "what refuses a case at its start, with a case of each: {:?}",
        found.refusals
    );
    let without: Vec<&str> = dageist_catalog::entries()
        .iter()
        .filter(|entry| matches!(entry.applies(), Applies::Frame | Applies::Grouped))
        .map(|entry| entry.id().as_str())
        .filter(|id| !found.steps_of_expressions.contains(id))
        .collect();
    assert_eq!(
        without,
        STEPS_WITHOUT_AN_EXPRESSION.to_vec(),
        "the steps whose expressions are not held to the second statement"
    );
    assert!(
        STEPS_WITHOUT_AN_EXPRESSION
            .iter()
            .all(|step| !found.steps_of_categories.contains(step)),
        "a step without an expression tells categories: {:?}",
        found.steps_of_categories
    );
    assert_eq!(
        found.needed_leave_outs.iter().copied().collect::<Vec<_>>(),
        NOT_ASKED,
        "the leave-outs that a case needs"
    );
}
