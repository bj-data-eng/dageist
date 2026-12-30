//! The columns that a selection takes of a table, and their order. A selection is an expression
//! that picks columns of the table: its root, `polars.col` of names, a `^...$` pattern or `*`,
//! `polars.all()`, `polars.exclude`, or `first()`, `last()` or `nth(*indices, strict)`, which pick
//! by the index in the table, and the `Expr.exclude` calls that follow the root before any other
//! method. The walk works the columns out here, once for each reader: the dtype of the root, the
//! names of the columns, `name.keep`, the names of the keys and the calls that give no expression.
//!
//! `first`, `last` and `all` given names are `col(*names).first()`, `col(*names).last()` and
//! `col(*names).all(ignore_nulls)`: one value for each column that `col` of the names takes. The
//! catalogue has `Expr.first`, `Expr.last` and `Expr.all` for these. The parameters `columns` of
//! `first` and `last` and `names` of `all` are in the signature and are built as Python builds
//! them, but they are not offered. Such a root is an aggregation and no selection that `exclude`
//! follows.
//!
//! # What the walk reads
//!
//! Polars resolves a selection against the table that a step starts from. For the `right_on` of a
//! join it resolves it against the other table. The walk reads it against the schema it is given.
//!
//! - `col` of names alone takes them in the order written, once each. It takes a name whether or
//!   not the table has it, and Polars refuses a name that the table lacks.
//! - `col` of a name that is `*` or a `^...$` pattern, alone or beside names, takes its columns in
//!   the order of the table: every column for `*`, and the columns a pattern matches, which the
//!   engine is asked. A name beside them is taken as well. `all()` is `col("*")`.
//! - `exclude` takes the columns of the selection it follows but the ones named, in the order of
//!   the table. A name that the table lacks is ignored, a `^...$` name is a pattern and `*` is
//!   every column. `polars.exclude` is `col("*").exclude`.
//! - `nth` takes the columns at the indices in the order written. `first()` takes the first column
//!   and `last()` the last.
//! - In `agg` and `having` of a grouping, `*` and a pattern leave out each column that an output
//!   name of a key names, and in a window grouping the index column too. A column given by its name
//!   or its index stays. This holds for the names that `exclude` is given as well: `*` and a
//!   pattern there match no key, so a key that the selection holds by its name or its index stays.
//!
//! If a selection picks one column, the walk gives the name and the dtype in full, as `col` of
//! that column does. If it picks several columns, the walk gives each its name and leaves the dtype
//! of each column open. If the walk cannot tell the columns, it says so.
//!
//! A selection can pick zero columns. `nth()` does so, and so does a pattern that matches no name,
//! and an index that `strict`, set to false, leaves out. Polars makes no expression of it. The walk
//! records that such a root gives no expression.
//!
//! A call that is given such a root gives no expression either, and so does each call that follows
//! it. Some calls take the columns of all their inputs as their inputs, and these calls leave such
//! an input out. `gives_none_given` in `expressions.rs` states which calls do so.
//!
//! Polars refuses two indices that pick one column, such as `1` and `1` or `0` and `-3` of three
//! columns, with "duplicate column name". The walk leaves the dtype of the two columns open and
//! leaves the refusal to Polars. The walk does not look up a name that `col`, `first` or `last` is
//! given.
//!
//! # Rules
//!
//! - `column-place-is-in-the-table`: `first` and `last` need a column. For a table of `n` columns,
//!   `nth` takes indices from `-n` to `n - 1`. If `strict` is false, it leaves out the other
//!   indices. Polars refuses an index that the table lacks, and `first()` of a table with no
//!   column, whatever the rows.
//! - `pivot-aggregate-reads-no-column`: a `pivot` aggregate reads its values with `pl.element()`,
//!   `first()` or `nth(0)`. Polars takes `first()` and `nth(0)` there as it takes `element()`,
//!   whether `strict` is set or not. It refuses each other form of `first`, `last` and `nth`. The
//!   walk gives `first()` and `nth(0)` the dtype of the column that the pivot takes its values
//!   from.
//! - `pattern-is-valid`: a pattern is a regular expression that Polars can compile.
//! - `exclude-follows-a-selection`: `exclude` follows a selection, which the walk holds in
//!   `expressions.rs`.
//!
//! The grids of `selections.rs` and `named_and_indexed.rs` hold each selection to the names and
//! dtypes that Polars resolves. Their `Known` lines name each difference between the walk and
//! Polars.

use std::collections::{HashMap, HashSet};

use crate::allowed::column_at;

use dageist_catalog::allowed::{
    is_a_pattern, rule_forbids_a_column_index_the_table_lacks, rule_refusal_because,
};
use dageist_engine_contract::polars::{QueryError, QuestionContext};
use dageist_engine_contract::{Call, EngineError, Refusal, Rule, Schema, Value};

/// The columns a selection takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Picked {
    /// These columns, in the order Polars gives them. A column two indices pick is named twice,
    /// which Polars refuses.
    Columns(Vec<String>),
    /// No column, for this reason: Polars refuses it whatever the rows.
    Refused(Refusal),
    /// In a body, an element: Polars takes `first()` and `nth(0)`, `strict` set or not, there as
    /// it takes `element()`.
    Element,
    /// In a pivot's aggregate, a column selected by its index or by its name, which Polars refuses.
    ReadsAColumn,
    /// The columns are not known: the table is not, a name is not chosen yet or is not one the
    /// table has beside `*` or a pattern, or the names of the keys of a group by are not known.
    Unknown,
}

/// The names that each pattern of a step matches, among the columns of the tables it reads.
#[derive(Debug, Clone, Default)]
pub(super) struct Patterns {
    matched: HashMap<String, Result<HashSet<String>, Refusal>>,
}

impl Patterns {
    /// Asks the engine which columns of `tables` each pattern that a selection or the key of a
    /// constraint of `calls` names matches, once for each pattern.
    pub(super) fn ask<'a>(
        calls: impl IntoIterator<Item = &'a Call>,
        tables: [Option<&Schema>; 2],
        questions: QuestionContext<'_>,
    ) -> Result<Self, EngineError> {
        let mut found = Vec::new();
        for call in calls {
            patterns_in_call(call, &mut found);
        }
        if found.is_empty() {
            return Ok(Self::default());
        }
        let mut seen = HashSet::new();
        let names: Vec<String> = tables
            .into_iter()
            .flatten()
            .flat_map(Schema::iter)
            .map(|field| field.name().to_owned())
            .filter(|name| seen.insert(name.clone()))
            .collect();
        let mut matched = HashMap::new();
        for pattern in found {
            if matched.contains_key(&pattern) {
                continue;
            }
            let answer = match questions
                .engine
                .matching_names(questions.request, &pattern, &names)
            {
                Ok(names) => Ok(names.into_iter().collect()),
                Err(QueryError::Rejected(said)) => {
                    Err(rule_refusal_because(Rule::PatternIsValid, &said))
                }
                Err(QueryError::Engine(error)) => return Err(error),
            };
            matched.insert(pattern, answer);
        }
        Ok(Self { matched })
    }
}

/// The patterns that the selections and the keys of the constraints of `call` name, and those of
/// the calls it is given.
fn patterns_in_call(call: &Call, found: &mut Vec<String>) {
    let names = names_given(call).into_iter().chain(excluded_names(call));
    for name in names.flatten() {
        if is_a_pattern(&name) {
            found.push(name);
        }
    }
    if let Some(Value::Pairs(pairs)) = call.argument("constraints") {
        for (key, _) in pairs {
            if let Value::Columns(names) = key {
                found.extend(names.iter().filter(|name| is_a_pattern(name)).cloned());
            }
        }
    }
    for given in call.arguments() {
        patterns_in_value(given.value(), found);
    }
}

fn patterns_in_value(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Expression(expression) => {
            if let dageist_engine_contract::Root::Call(root) = expression.root() {
                patterns_in_call(root, found);
            }
            for method in expression.methods() {
                patterns_in_call(method, found);
            }
        }
        Value::List(items) => {
            for item in items {
                patterns_in_value(item, found);
            }
        }
        Value::Pairs(pairs) => {
            for (key, value) in pairs {
                patterns_in_value(key, found);
                patterns_in_value(value, found);
            }
        }
        _ => {}
    }
}

/// What a selection is read against.
#[derive(Clone, Copy)]
pub(super) struct Against<'a> {
    /// The table that the expression reads, where it is known.
    pub(super) schema: Option<&'a Schema>,
    /// The output names of the keys of the group by that the expression aggregates, which `*` and
    /// a pattern leave out: empty outside `agg` and `having`, and `None` where they are not known.
    pub(super) keys: Option<&'a [String]>,
    /// Whether the expression stands in a body, where Polars reads `first()` and `nth(0)` as
    /// `element()`.
    pub(super) in_a_body: bool,
    /// Whether the innermost body around the expression is one over the elements, where
    /// `col("")` is the element too, and the element is no column that names what reads it.
    pub(super) in_a_body_of_elements: bool,
    /// Whether the expression stands in the aggregate of a pivot, which reads no column.
    pub(super) in_a_pivot: bool,
    pub(super) patterns: &'a Patterns,
}

/// Whether `entry` selects columns by index: `first`, `last` and `nth`.
pub(super) fn is_by_index(entry: &str) -> bool {
    matches!(entry, "polars.first" | "polars.last" | "polars.nth")
}

/// Whether the root `root` picks columns of the table: `col`, `all`, `exclude`, `first`, `last`
/// and `nth`, `first`, `last` and `all` of names among them.
pub(super) fn is_a_selection(root: &Call) -> bool {
    matches!(
        root.entry_id(),
        "polars.col" | "polars.all" | "polars.exclude"
    ) || is_by_index(root.entry_id())
}

/// Whether `exclude` may follow the root `root`: a selection that Python holds as a column or a
/// selector, which `first`, `last` and `all` of names are not.
pub(super) fn may_be_excluded_from(root: &Call) -> bool {
    is_a_selection(root) && !is_a_value_of_named_columns(root)
}

/// The `Expr.exclude` calls that follow the root of an expression before any other call.
pub(super) fn leading_excludes(methods: &[Call]) -> &[Call] {
    let count = methods
        .iter()
        .take_while(|method| method.entry_id() == "Expr.exclude")
        .count();
    &methods[..count]
}

/// The names the call gives for columns: those of `col`, or those of `first`, `last` and `all`, in
/// the order written, and `None` for a name that is not written out.
fn names_given(root: &Call) -> Vec<Option<String>> {
    match root.entry_id() {
        "polars.col" => names_of(root, &["name", "more_names"]),
        "polars.first" | "polars.last" => names_of(root, &["columns"]),
        "polars.all" => names_of(root, &["names"]),
        _ => Vec::new(),
    }
}

/// Whether the selection `root` reads one column that it names, as `col("a")`, `first("a")` and
/// `col("")` do: no selection by index or dtype, of several names or by a pattern.
pub(super) fn names_one_column(root: &Call) -> bool {
    matches!(
        names_given(root).as_slice(),
        [Some(name)] if name != "*" && !(name.starts_with('^') && name.ends_with('$'))
    )
}

/// The names that `exclude`, as a root or a method, is given.
fn excluded_names(call: &Call) -> Vec<Option<String>> {
    match call.entry_id() {
        "polars.exclude" | "Expr.exclude" => names_of(call, &["columns", "more_columns"]),
        _ => Vec::new(),
    }
}

/// The names that the parameters of `call` give, in order, and `None` for one not written out.
fn names_of(call: &Call, parameters: &[&str]) -> Vec<Option<String>> {
    let mut names = Vec::new();
    for parameter in parameters {
        match call.argument(parameter) {
            None => {}
            Some(Value::Columns(given)) => names.extend(given.iter().cloned().map(Some)),
            Some(Value::List(items)) => {
                for item in items {
                    match item {
                        Value::Columns(given) => names.extend(given.iter().cloned().map(Some)),
                        _ => names.push(None),
                    }
                }
            }
            Some(_) => names.push(None),
        }
    }
    names
}

/// The columns that `col` of `names` takes.
fn named(names: Vec<Option<String>>, against: Against<'_>) -> Picked {
    let Some(mut names) = names.into_iter().collect::<Option<Vec<_>>>() else {
        return Picked::Unknown;
    };
    if names.is_empty() {
        return Picked::Unknown;
    }
    let mut seen = HashSet::new();
    names.retain(|name| seen.insert(name.clone()));
    let is_a_group = |name: &str| name == "*" || is_a_pattern(name);
    if !names.iter().any(|name| is_a_group(name)) {
        return Picked::Columns(names);
    }
    // Polars compiles each pattern as it reads the selection, before it looks up a name.
    for pattern in names.iter().filter(|name| is_a_pattern(name)) {
        match against.patterns.matched.get(pattern) {
            Some(Err(refusal)) => return Picked::Refused(refusal.clone()),
            Some(Ok(_)) => {}
            None => return Picked::Unknown,
        }
    }
    let (Some(schema), Some(keys)) = (against.schema, against.keys) else {
        return Picked::Unknown;
    };
    let (groups, written): (Vec<_>, Vec<_>) = names.into_iter().partition(|name| is_a_group(name));
    if written.iter().any(|name| schema.get(name).is_none()) {
        return Picked::Unknown;
    }
    let matched = |name: &str| {
        groups.iter().any(|group| {
            group == "*"
                || against
                    .patterns
                    .matched
                    .get(group)
                    .is_some_and(|found| found.as_ref().is_ok_and(|found| found.contains(name)))
        })
    };
    Picked::Columns(
        schema
            .iter()
            .map(|field| field.name())
            .filter(|name| {
                written.iter().any(|written| written == name)
                    || (matched(name) && !keys.iter().any(|key| key == name))
            })
            .map(str::to_owned)
            .collect(),
    )
}

/// Whether `key`, the key of a constraint, is known to pick no column, so that its comparison
/// gives no expression: it names no column, and its patterns match no column of the table,
/// whatever the group keys are, or only group keys, which the walk knows.
pub(super) fn picks_no_column(key: &Value, against: Against<'_>) -> bool {
    let Value::Columns(names) = key else {
        return false;
    };
    let picks_none = |keys| {
        let names = names.iter().cloned().map(Some).collect();
        let picked = named(names, Against { keys, ..against });
        matches!(picked, Picked::Columns(found) if found.is_empty())
    };
    picks_none(Some(&[])) || picks_none(against.keys)
}

/// Every column of the table but those the keys leave out, as `col("*")` takes them.
fn wildcard(against: Against<'_>) -> Picked {
    named(vec![Some("*".to_owned())], against)
}

/// The columns of `base` but those that `call`, an `exclude`, names, in the order of the table.
pub(super) fn without(base: Picked, call: &Call, against: Against<'_>) -> Picked {
    let columns = match base {
        Picked::Columns(columns) => columns,
        Picked::Refused(refusal) => return Picked::Refused(refusal),
        Picked::Element | Picked::ReadsAColumn => return Picked::ReadsAColumn,
        Picked::Unknown => return Picked::Unknown,
    };
    let Some(names) = excluded_names(call).into_iter().collect::<Option<Vec<_>>>() else {
        return Picked::Unknown;
    };
    for pattern in names.iter().filter(|name| is_a_pattern(name)) {
        match against.patterns.matched.get(pattern) {
            Some(Err(refusal)) => return Picked::Refused(refusal.clone()),
            Some(Ok(_)) => {}
            None => return Picked::Unknown,
        }
    }
    let Some(schema) = against.schema else {
        return Picked::Unknown;
    };
    let mut taken = HashSet::new();
    // Polars refuses a column it lacks and a column taken twice before it leaves any out.
    if !columns
        .iter()
        .all(|column| schema.get(column).is_some() && taken.insert(column.as_str()))
    {
        return Picked::Unknown;
    }
    // In `agg` and `having`, `*` and a pattern match no key, so what they leave out is known only
    // where the names of the keys are known.
    let a_group = |name: &String| name == "*" || is_a_pattern(name);
    let keys = match against.keys {
        Some(keys) => keys,
        None if names.iter().any(a_group) => return Picked::Unknown,
        None => &[],
    };
    let excluded = |name: &str| {
        let is_a_key = keys.iter().any(|key| key == name);
        names.iter().any(|excluded| {
            if !a_group(excluded) {
                return excluded == name;
            }
            !is_a_key
                && (excluded == "*"
                    || against.patterns.matched.get(excluded).is_some_and(|found| {
                        found.as_ref().is_ok_and(|found| found.contains(name))
                    }))
        })
    };
    Picked::Columns(
        schema
            .iter()
            .map(|field| field.name())
            .filter(|name| taken.contains(name) && !excluded(name))
            .map(str::to_owned)
            .collect(),
    )
}

/// What the selection of the root `root` and the `excludes` that follow it takes of the table.
pub(super) fn selected(root: &Call, excludes: &[Call], against: Against<'_>) -> Option<Picked> {
    // In a body over the elements, an `exclude` after `first()` or `nth(0)` leaves out names of the
    // column of the table that they pick, which it then reads in place of the element.
    let read = if against.in_a_body_of_elements && !excludes.is_empty() {
        Against {
            in_a_body: false,
            in_a_body_of_elements: false,
            ..against
        }
    } else {
        against
    };
    excludes.iter().try_fold(picked(root, read)?, |base, call| {
        Some(without(base, call, read))
    })
}

/// Whether Polars reads the root `root` as `element()` in a body: `first()` and `nth(0)`.
fn is_read_as_the_element(root: &Call) -> bool {
    match root.entry_id() {
        "polars.first" => names_given(root).is_empty(),
        "polars.nth" => {
            matches!(root.argument("indices"), Some(Value::List(items))
                if matches!(items.as_slice(), [Value::Integer(0)]))
        }
        _ => false,
    }
}

/// Whether Polars reads the root `root` as `element()` in a body over the elements: `first()`,
/// `nth(0)` and `col("")`.
pub(super) fn is_read_as_the_element_of_elements(root: &Call) -> bool {
    is_read_as_the_element(root)
        || root.entry_id() == "polars.col"
            && matches!(names_given(root).as_slice(), [Some(name)] if name.is_empty())
}

/// What the root `root` picks of the table, where it is a selection, and `None` where it is another
/// call. In a body, Polars takes `first()` and `nth(0)`, `strict` set or not, as it takes
/// `element()`. A pivot's aggregate reads no column: Polars refuses every other form of `first`,
/// `last` and `nth` there, and `all` and `exclude`.
pub(super) fn picked(root: &Call, against: Against<'_>) -> Option<Picked> {
    if against.in_a_body && is_read_as_the_element(root)
        || against.in_a_body_of_elements && is_read_as_the_element_of_elements(root)
    {
        return Some(Picked::Element);
    }
    if against.in_a_pivot
        && (is_by_index(root.entry_id())
            || matches!(root.entry_id(), "polars.all" | "polars.exclude"))
    {
        return Some(Picked::ReadsAColumn);
    }
    let indices: Vec<i64> = match root.entry_id() {
        "polars.col" => return Some(named(names_given(root), against)),
        "polars.all" => {
            let names = names_given(root);
            return Some(if names.is_empty() {
                wildcard(against)
            } else {
                named(names, against)
            });
        }
        "polars.exclude" => return Some(without(wildcard(against), root, against)),
        "polars.first" | "polars.last" => {
            let names = names_given(root);
            if !names.is_empty() {
                // The first or the last value of the columns named, which `col` reads.
                return Some(named(names, against));
            }
            vec![if root.entry_id() == "polars.first" {
                0
            } else {
                -1
            }]
        }
        // The indices are integers, as admission holds them to be.
        "polars.nth" => match root.argument("indices") {
            Some(Value::List(items)) => items
                .iter()
                .filter_map(|item| match item {
                    Value::Integer(index) => Some(*index),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        },
        _ => return None,
    };
    let strict = !matches!(root.argument("strict"), Some(Value::Boolean(Some(false))));
    let Some(schema) = against.schema else {
        return Some(Picked::Unknown);
    };
    let mut columns = Vec::with_capacity(indices.len());
    for index in indices {
        match column_at(index, schema.len()) {
            Some(found) => columns.push(schema.columns()[found].name().to_owned()),
            None if strict => {
                let said = format!(
                    "cannot get the {index}-th column when schema has {} columns",
                    schema.len()
                );
                return Some(match rule_forbids_a_column_index_the_table_lacks(&said) {
                    Err(refusal) => Picked::Refused(refusal),
                    Ok(()) => Picked::Unknown,
                });
            }
            None => {}
        }
    }
    Some(Picked::Columns(columns))
}

/// Whether the root reads the first or the last value of the columns it names, which is one
/// value for each and not the column.
pub(super) fn is_a_value_of_named_columns(root: &Call) -> bool {
    matches!(
        root.entry_id(),
        "polars.first" | "polars.last" | "polars.all"
    ) && !names_given(root).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dageist_engine_contract::{Dtype, Field, NamedArgument};

    fn table() -> Schema {
        Schema::try_from_columns(
            ["a", "b", "c"]
                .map(|name| Field::new(name, Dtype::Int64))
                .to_vec(),
        )
        .expect("three names")
    }

    fn call(entry: &str, arguments: Vec<(&str, Value)>) -> Call {
        let given = arguments
            .into_iter()
            .map(|(name, value)| NamedArgument::new(name, value))
            .collect();
        Call::from_parts(entry.to_owned(), given)
    }

    fn indices(indices: &[i64]) -> Value {
        Value::List(indices.iter().copied().map(Value::Integer).collect())
    }

    fn nth(indices_given: &[i64], strict: Option<bool>) -> Call {
        let mut arguments = vec![("indices", indices(indices_given))];
        if let Some(strict) = strict {
            arguments.push(("strict", Value::Boolean(Some(strict))));
        }
        call("polars.nth", arguments)
    }

    fn column(name: &str) -> Value {
        Value::Columns(vec![name.to_owned()])
    }

    fn col(names: &[&str]) -> Call {
        let (first, more) = names.split_first().expect("a name at least");
        call(
            "polars.col",
            vec![
                ("name", column(first)),
                (
                    "more_names",
                    Value::List(more.iter().map(|name| column(name)).collect()),
                ),
            ],
        )
    }

    /// Patterns that match the names the pairs hold.
    fn patterns(held: &[(&str, &[&str])]) -> Patterns {
        Patterns {
            matched: held
                .iter()
                .map(|(pattern, names)| {
                    let names = names.iter().map(|name| (*name).to_owned()).collect();
                    ((*pattern).to_owned(), Ok(names))
                })
                .collect(),
        }
    }

    fn against<'a>(schema: Option<&'a Schema>, patterns: &'a Patterns) -> Against<'a> {
        Against {
            schema,
            keys: Some(&[]),
            in_a_body: false,
            in_a_body_of_elements: false,
            in_a_pivot: false,
            patterns,
        }
    }

    fn in_a_pivot<'a>(schema: &'a Schema, patterns: &'a Patterns) -> Against<'a> {
        Against {
            in_a_body: true,
            in_a_body_of_elements: false,
            in_a_pivot: true,
            ..against(Some(schema), patterns)
        }
    }

    fn names(picked: Option<Picked>) -> Vec<String> {
        match picked {
            Some(Picked::Columns(names)) => names,
            other => panic!("{other:?}"),
        }
    }

    fn refused_by(picked: Option<Picked>) -> (Rule, String) {
        match picked {
            Some(Picked::Refused(refusal)) => match refusal.source() {
                dageist_engine_contract::RefusalSource::Rule(rule) => {
                    (rule, refusal.reason().to_owned())
                }
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_index_counts_from_the_front_and_from_the_back() {
        let table = table();
        let none = Patterns::default();
        for (index, name) in [
            (0, "a"),
            (1, "b"),
            (2, "c"),
            (-1, "c"),
            (-2, "b"),
            (-3, "a"),
        ] {
            assert_eq!(
                names(picked(&nth(&[index], None), against(Some(&table), &none))),
                [name],
                "{index}"
            );
        }
        assert_eq!(
            names(picked(
                &nth(&[-1, 0, 1], None),
                against(Some(&table), &none)
            )),
            ["c", "a", "b"]
        );
    }

    #[test]
    fn an_index_the_table_lacks_is_refused_where_strict_and_left_out_where_it_is_not() {
        let table = table();
        let none = Patterns::default();
        let read = against(Some(&table), &none);
        for index in [3, -4, i64::MAX, i64::MIN] {
            let refused = picked(&nth(&[0, index], None), read);
            let (rule, said) = refused_by(refused.clone());
            assert_eq!(rule, Rule::ColumnPlaceIsInTheTable, "{index}");
            assert!(
                said.ends_with(&format!(
                    "cannot get the {index}-th column when schema has 3 columns"
                )),
                "{said}"
            );
            assert_eq!(picked(&nth(&[0, index], Some(true)), read), refused);
            assert_eq!(names(picked(&nth(&[index, 1], Some(false)), read)), ["b"]);
        }
        // The first index that fails is the one said, in the order written.
        let (_, said) = refused_by(picked(&nth(&[7, 9], None), read));
        assert!(said.contains("the 7-th column"), "{said}");
    }

    #[test]
    fn first_and_last_are_the_two_ends_and_a_table_of_no_column_has_none() {
        let table = table();
        let none = Patterns::default();
        let first = call("polars.first", vec![]);
        let last = call("polars.last", vec![]);
        assert_eq!(names(picked(&first, against(Some(&table), &none))), ["a"]);
        assert_eq!(names(picked(&last, against(Some(&table), &none))), ["c"]);
        let empty = Schema::default();
        for root in [&first, &last] {
            assert_eq!(
                refused_by(picked(root, against(Some(&empty), &none))).0,
                Rule::ColumnPlaceIsInTheTable
            );
        }
        assert_eq!(picked(&first, against(None, &none)), Some(Picked::Unknown));
        assert_eq!(
            picked(&nth(&[], None), against(None, &none)),
            Some(Picked::Unknown)
        );
        assert_eq!(
            names(picked(&nth(&[], None), against(Some(&table), &none))),
            Vec::<String>::new()
        );
    }

    #[test]
    fn first_and_last_given_names_take_the_columns_that_col_of_the_names_takes() {
        let table = table();
        let none = Patterns::default();
        let named = |entry: &str, names: &[&str]| {
            call(
                entry,
                vec![(
                    "columns",
                    Value::List(names.iter().map(|name| column(name)).collect()),
                )],
            )
        };
        assert_eq!(
            names(picked(
                &named("polars.first", &["b", "a", "b"]),
                against(Some(&table), &none)
            )),
            ["b", "a"]
        );
        let ab = patterns(&[("^[ab]$", &["a", "b"])]);
        assert_eq!(
            names(picked(
                &named("polars.last", &["^[ab]$"]),
                against(Some(&table), &ab)
            )),
            ["a", "b"]
        );
        assert!(is_a_value_of_named_columns(&named("polars.last", &["a"])));
        assert!(!is_a_value_of_named_columns(&call("polars.last", vec![])));
        assert!(!is_a_value_of_named_columns(&nth(&[0], None)));
    }

    #[test]
    fn col_of_names_alone_takes_them_in_the_order_written_once_each() {
        let table = table();
        let none = Patterns::default();
        assert_eq!(
            names(picked(&col(&["c", "a", "c"]), against(Some(&table), &none))),
            ["c", "a"]
        );
        // A name the table lacks is taken as written, which Polars then refuses.
        assert_eq!(names(picked(&col(&["zz"]), against(None, &none))), ["zz"]);
    }

    #[test]
    fn col_of_a_wildcard_or_a_pattern_takes_its_columns_in_the_order_of_the_table() {
        let table = table();
        let held = patterns(&[("^[ca]$", &["a", "c"]), ("^z$", &[])]);
        let read = against(Some(&table), &held);
        assert_eq!(names(picked(&col(&["*"]), read)), ["a", "b", "c"]);
        assert_eq!(names(picked(&col(&["b", "*"]), read)), ["a", "b", "c"]);
        assert_eq!(names(picked(&col(&["^[ca]$"]), read)), ["a", "c"]);
        assert_eq!(names(picked(&col(&["c", "^[ca]$"]), read)), ["a", "c"]);
        assert_eq!(names(picked(&col(&["b", "^[ca]$"]), read)), ["a", "b", "c"]);
        assert_eq!(names(picked(&col(&["^z$"]), read)), Vec::<String>::new());
        // A name the table lacks beside them is one Polars refuses, so the columns are not told.
        assert_eq!(picked(&col(&["*", "zz"]), read), Some(Picked::Unknown));
        assert_eq!(
            picked(&col(&["*"]), against(None, &held)),
            Some(Picked::Unknown)
        );
    }

    #[test]
    fn the_keys_of_a_group_are_left_out_of_a_wildcard_and_a_pattern_alone() {
        let table = table();
        let held = patterns(&[("^[ab]$", &["a", "b"])]);
        let keys = vec!["a".to_owned()];
        let read = Against {
            keys: Some(&keys),
            ..against(Some(&table), &held)
        };
        assert_eq!(names(picked(&col(&["*"]), read)), ["b", "c"]);
        assert_eq!(names(picked(&col(&["^[ab]$"]), read)), ["b"]);
        assert_eq!(names(picked(&col(&["a", "^[ab]$"]), read)), ["a", "b"]);
        assert_eq!(names(picked(&col(&["a"]), read)), ["a"]);
        assert_eq!(names(picked(&nth(&[0], None), read)), ["a"]);
        let unknown = Against { keys: None, ..read };
        assert_eq!(picked(&col(&["*"]), unknown), Some(Picked::Unknown));
        assert_eq!(names(picked(&col(&["a"]), unknown)), ["a"]);
    }

    #[test]
    fn col_with_no_name_is_not_known() {
        let table = table();
        let none = Patterns::default();
        let unnamed = call("polars.col", vec![]);
        assert_eq!(
            picked(&unnamed, against(Some(&table), &none)),
            Some(Picked::Unknown)
        );
    }

    #[test]
    fn a_pivots_aggregate_reads_first_and_the_zeroth_index_as_the_element_and_no_other_column() {
        let table = table();
        let none = Patterns::default();
        let read = in_a_pivot(&table, &none);
        for root in [
            call("polars.first", vec![]),
            nth(&[0], None),
            nth(&[0], Some(false)),
        ] {
            assert_eq!(picked(&root, read), Some(Picked::Element), "{root:?}");
        }
        for root in [
            call("polars.last", vec![]),
            nth(&[1], None),
            nth(&[0, 1], None),
            nth(&[-3], None),
            nth(&[], None),
        ] {
            assert_eq!(picked(&root, read), Some(Picked::ReadsAColumn), "{root:?}");
        }
        assert_eq!(picked(&call("polars.lit", vec![]), read), None);
    }
}
