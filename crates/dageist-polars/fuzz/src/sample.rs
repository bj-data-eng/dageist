//! The size of a sample with replacement, read before Polars is asked of a case that holds one.
//!
//! With replacement Polars draws all the values of a sample at once, from the count it is given,
//! and refuses no size first: `n` is cast to an unsigned 32-bit integer, so a count of billions
//! asks it for gigabytes, and a `fraction` makes the length times the fraction. Without replacement
//! it refuses a size past what it follows before it makes anything, so no size without it is held
//! back.
//!
//! # The rule
//!
//! A sample with replacement draws at most `g` times the values of what it is called on: `n` values
//! for each column, group, window or sub-list it samples and none from an empty one, or `fraction`
//! times its length. So the values the samples of a document draw are at most the product of their
//! `g` times the values they are called on, whatever else the document does: another step, and
//! lists or rows the document makes itself, do not change it. (A count that another call reads from
//! the values a sample drew is bounded by that call's own guard and by the largest integer the
//! tables hold, not by this rule.) The guard holds the product to [`doc::MOST_GROWTH_OF_SAMPLES`],
//! and reads a size only where the reading cannot be wrong. It asks Polars only to read the
//! connected tables of a step ([`past_what_is_asked_of_step`], through [`Connected`]). The case is
//! held back where any of these holds:
//!
//! - a sample with replacement stands in a body behind a receiver that the guards cannot count, or
//!   in a body of a document of several steps, or `g` times the runs of the body
//!   ([`bodies`](crate::bodies)), each evaluation of it counted as [`range_size::evaluations`]
//!   counts them and once for each window, is more than [`doc::MOST_SAMPLED_IN_WINDOWS`];
//! - the document has more than [`doc::MOST_SAMPLES_WITH_REPLACEMENT`] samples with replacement
//!   (`Expr.sample` and `Expr.list.sample` whose `with_replacement` is not absent and not exactly
//!   `false`: an argument it cannot read counts as set);
//! - the size of one (its `n` or its `fraction`, the larger where both are given, 1 where neither
//!   is) cannot be read, or its `fraction` is read above [`doc::MOST_SAMPLED_FRACTION`], which the
//!   check of the builders under `test-util` holds too;
//! - the product, over the samples with replacement, of the greater of 1 and the size is more than
//!   [`doc::MOST_GROWTH_OF_SAMPLES`];
//! - the document groups a table by windows or calls `Expr.rolling`, and that product times the
//!   windows that [`window_size`](crate::window_size) counts is more than
//!   [`doc::MOST_SAMPLED_IN_WINDOWS`], or it cannot count them.
//!
//! A size is read only as one of these two forms, and every other expression is a size the guard
//! cannot read:
//!
//! 1. `polars.lit` with a `value` and at most a `dtype` and no method after it, where the `value`
//!    is an integer, a float, a Boolean or null and the `dtype` is absent or an integer, float,
//!    Boolean, `Date`, `Time`, `Datetime` or `Duration` dtype. The size is the `value` itself where
//!    its absolute value is at most [`doc::MOST_GROWTH_OF_SAMPLES`] (a Boolean and a null count as
//!    1). A larger value, a value that is not finite and any other dtype (`String`, `Null`, a
//!    `List`) are unread. No cast is read, because a cast can change a unit: `lit(1000)` cast to
//!    `Datetime("ms")` and then to `Datetime("ns")` is read by Polars as 1,000,000,000. Nor is a
//!    string, whatever it holds, or arithmetic or an aggregation. A strict cast of a finite value
//!    past what a float dtype holds gives an infinity (`-1e300` as `Float32` is minus infinity),
//!    which is one more reason a value past 16 is unread; the check of the builders holds it.
//! 2. In a document of exactly one step, `polars.len()` with no method after it, read as the most
//!    the tables, the connected lists and the sub-lists and sub-arrays of their columns hold, or in
//!    a `join_where` at least the pairs of a row of each of its two tables, and `polars.col` of
//!    exactly one name that is neither `*` nor a regular expression, alone or followed by exactly
//!    one of `Expr.first`, `Expr.last`, `Expr.min` and `Expr.max`, read as the largest numeric
//!    value any column of the tables and lists holds (an infinity included, which holds the
//!    document). In a document of several steps a size that is not a literal is unread, because a
//!    step before it can make any column and any length.
//!
//! The string is read as one JSON value, indented or not, and only where it is not one value, line
//! by line (a string of several JSON values, one to a line); a string that parses whole holds every
//! fragment a line of it would. Where a line cannot be read, the string is held back if it contains
//! `sample` or a backslash followed by `u`, since the document reader decodes `\u` escapes and
//! takes deeper nesting than `serde_json` does, so the string may name a sample in a way the guard
//! cannot see: the guard fails closed. A case that is held back is no cell to run, and `Case` makes
//! it unbuildable.

use std::panic::{AssertUnwindSafe, catch_unwind};

use dageist_editor::document::{Document, Step};
use polars::chunked_array::cast::CastOptions;
use polars::prelude::{AnyValue, ChunkAgg, DataFrame, DataType, Series};
use serde_json::Value;

use crate::ask::{Connected, Named};
use crate::bodies::{self, Runs};
use crate::doc::{
    self, MOST_GROWTH_OF_SAMPLES, MOST_SAMPLED_FRACTION, MOST_SAMPLED_IN_WINDOWS,
    MOST_SAMPLES_WITH_REPLACEMENT,
};
use crate::judge::{Case, Connections};
use crate::range_size::{self, DYNAMIC_GROUPS, MANY_EVALUATIONS, Tables};
use crate::window_size;

/// The entries that sample.
const SAMPLES: [&str; 2] = ["Expr.sample", "Expr.list.sample"];

/// The dtypes with no parameter that a literal may have where the guard reads its size: the
/// integers, the floats, `Boolean`, `Date` and `Time`. A `Datetime` and a `Duration` of any time
/// unit are read too.
const READ_DTYPES: [&str; 16] = [
    "Boolean", "Date", "Time", "Float16", "Float32", "Float64", "Int8", "Int16", "Int32", "Int64",
    "Int128", "UInt8", "UInt16", "UInt32", "UInt64", "UInt128",
];

/// The entries that end an expression with one of its values, which a size reads through.
const ENDS: [&str; 4] = ["Expr.first", "Expr.last", "Expr.min", "Expr.max"];

/// Whether `text` may name a call of a sample, which a string that cannot be read is held back for:
/// it contains `sample`, or a backslash followed by `u`, with which the document reader decodes
/// the name of an entry that this scan cannot.
fn may_name_a_sample(text: &str) -> bool {
    text.contains("sample") || text.contains("\\u")
}

/// The fragments of JSON that `text` holds: the whole of it as one JSON value, or, where it is not
/// one, each of its lines that is not blank and can be read. Whether a line could not be read is
/// the second of the pair.
pub(crate) fn fragments(text: &str) -> (Vec<Value>, bool) {
    if let Ok(whole) = serde_json::from_str::<Value>(text) {
        return (vec![whole], false);
    }
    let mut read = Vec::new();
    let mut unread = false;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        match serde_json::from_str::<Value>(line) {
            Ok(parsed) => read.push(parsed),
            Err(_) => unread = true,
        }
    }
    (read, unread)
}

/// Whether the call of a sample given `arguments` draws with replacement: its `with_replacement`
/// is given and is not the Boolean `false`. Arguments that are no object are not read, so they are
/// held as drawing with replacement.
pub(crate) fn replaces(arguments: &Value) -> bool {
    arguments
        .get("with_replacement")
        .is_some_and(|boolean| *boolean != doc::boolean(false))
        || !arguments.is_object()
}

/// The arguments of each call of a sample in `text` that gives `with_replacement` another word than
/// false, or `None` where `text` may name a sample and cannot be read as JSON.
fn samples_that_replace(text: &str) -> Option<Vec<Value>> {
    fn scan(value: &Value, found: &mut Vec<Value>) {
        match value {
            Value::Object(map) => {
                map.values().for_each(|item| scan(item, found));
                let entry = map.get("entry").and_then(Value::as_str);
                if entry.is_some_and(|entry| SAMPLES.contains(&entry)) {
                    let arguments = map.get("arguments").cloned().unwrap_or(Value::Null);
                    if replaces(&arguments) {
                        found.push(arguments);
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|item| scan(item, found)),
            _ => {}
        }
    }
    let (read, unread) = fragments(text);
    if unread && may_name_a_sample(text) {
        return None;
    }
    let mut found = Vec::new();
    read.iter().for_each(|parsed| scan(parsed, &mut found));
    Some(found)
}

/// Whether the document `text` has exactly one step. A string whose steps cannot be read has not.
pub(crate) fn is_one_step(text: &str) -> bool {
    fragments(text)
        .0
        .iter()
        .find_map(|parsed| parsed.get("steps")?.as_array().map(Vec::len))
        == Some(1)
}

/// What the tables a case runs on say of a size: the most elements one holds and its largest
/// numeric value.
struct Sizes {
    elements: usize,
    largest: f64,
}

impl Sizes {
    fn of(tables: &[&DataFrame], lists: &[&Series]) -> Self {
        let mut sizes = Self {
            elements: 0,
            largest: 0.0,
        };
        for table in tables {
            sizes.elements = sizes.elements.max(table.height());
            for column in table.columns() {
                sizes.add(column.as_materialized_series());
            }
        }
        for list in lists {
            sizes.add(list);
        }
        sizes
    }

    /// Adds `series`: its length, and its numeric values, those of a `List`, `Array` or `Struct`
    /// column by their elements and fields. A column that does not cast to a float is not counted:
    /// Polars refuses it as a size before it draws.
    fn add(&mut self, series: &Series) {
        self.elements = self.elements.max(series.len());
        match series.dtype() {
            DataType::List(_) | DataType::Array(..) => {
                for value in series.iter() {
                    if let AnyValue::List(inner) | AnyValue::Array(inner, _) = value {
                        self.add(&inner);
                    }
                }
            }
            DataType::Struct(_) => {
                if let Ok(held) = series.struct_() {
                    for field in held.fields_as_series() {
                        self.add(&field);
                    }
                }
            }
            _ => {
                if let Ok(floats) =
                    series.cast_with_options(&DataType::Float64, CastOptions::NonStrict)
                    && let Ok(floats) = floats.f64()
                    && let Some(most) = floats.max()
                {
                    self.largest = self.largest.max(most);
                }
            }
        }
    }

    /// The size the argument `argument` (the `n` or the `fraction`) of a sample gives, or `None`
    /// where it is none of the forms the guard reads. `one_step` is whether the document has one
    /// step.
    fn read(&self, argument: &Value, one_step: bool) -> Option<f64> {
        let has_only = |value: &Value, keys: &[&str]| {
            value
                .as_object()
                .is_some_and(|map| map.keys().all(|key| keys.contains(&key.as_str())))
        };
        if !has_only(argument, &["expression"]) {
            return None;
        }
        let expression = argument.get("expression")?;
        if !has_only(expression, &["root", "methods"]) {
            return None;
        }
        let root = expression.get("root")?;
        if !has_only(root, &["entry", "arguments"]) {
            return None;
        }
        let methods = expression.get("methods")?.as_array()?;
        let arguments = root.get("arguments")?;
        match root.get("entry")?.as_str()? {
            "polars.lit" if methods.is_empty() => literal_size(arguments),
            // In a body `len()` is the number of values of a list of its receiver, and in a
            // predicate of `join_where` it is the pairs of rows, both of which the caller counts
            // into `elements`.
            "polars.len" if one_step && methods.is_empty() && is_empty_object(arguments) => {
                Some(self.elements as f64)
            }
            "polars.col" if one_step && reads_one_column(arguments) => match methods.as_slice() {
                [] => Some(self.largest),
                [method] if has_only(method, &["entry", "arguments"]) => {
                    let entry = method.get("entry")?.as_str()?;
                    (ENDS.contains(&entry) && is_empty_object(method.get("arguments")?))
                        .then_some(self.largest)
                }
                _ => None,
            },
            _ => None,
        }
    }
}

/// Whether `value` is an object with no field.
fn is_empty_object(value: &Value) -> bool {
    value.as_object().is_some_and(serde_json::Map::is_empty)
}

/// Whether the arguments of a `polars.col` give exactly one name that builds no selector: not `*`
/// and not a regular expression, which starts with `^` and ends with `$`.
pub(crate) fn reads_one_column(arguments: &Value) -> bool {
    let Some(map) = arguments.as_object() else {
        return false;
    };
    let names = map
        .get("name")
        .and_then(|name| name.get("columns"))
        .and_then(Value::as_array);
    map.len() == 1
        && names.is_some_and(|names| {
            matches!(names.as_slice(), [Value::String(name)]
                if name != "*" && !(name.starts_with('^') && name.ends_with('$')))
        })
}

/// The size of a `polars.lit` given `arguments`: its numeric value where that is at most
/// [`MOST_GROWTH_OF_SAMPLES`] in absolute value, and `None` otherwise.
fn literal_size(arguments: &Value) -> Option<f64> {
    let map = arguments.as_object()?;
    if !map.keys().all(|key| key == "value" || key == "dtype") {
        return None;
    }
    if let Some(dtype) = map.get("dtype") {
        let word = dtype.as_object()?.get("dtype")?.as_str()?;
        let read = READ_DTYPES.contains(&word)
            || word.starts_with("Datetime(")
            || word.starts_with("Duration(");
        if !read {
            return None;
        }
    }
    let value = map.get("value")?.as_object()?;
    let mut fields = value.iter();
    let (Some((kind, inner)), None) = (fields.next(), fields.next()) else {
        return None;
    };
    let number = match (kind.as_str(), inner) {
        ("integer" | "float", Value::Number(number)) => number.as_f64()?,
        ("boolean", Value::Bool(_) | Value::Null) => 1.0,
        _ => return None,
    };
    (number.is_finite() && number.abs() <= MOST_GROWTH_OF_SAMPLES).then_some(number)
}

/// Whether the document `text`, run on `tables` and with `lists` connected, holds samples with
/// replacement that can draw more than the grids and the campaigns ask of Polars. It asks no
/// Polars.
#[must_use]
pub fn past_what_is_asked(text: &str, tables: &[&DataFrame], lists: &[&Series]) -> bool {
    let Some(calls) = samples_that_replace(text) else {
        return true;
    };
    if calls.is_empty() {
        return false;
    }
    if calls.len() > MOST_SAMPLES_WITH_REPLACEMENT {
        return true;
    }
    let mut sizes = Sizes::of(tables, lists);
    let (read, _) = fragments(text);
    let mut found = Vec::new();
    read.iter()
        .for_each(|parsed| range_size::calls(parsed, &mut found));
    if let Some(pairs) = range_size::pairs_of_rows(&found, tables) {
        sizes.elements = sizes
            .elements
            .max(usize::try_from(pairs).unwrap_or(usize::MAX));
    }
    let one_step = is_one_step(text);
    let Some(runs) = runs_in_bodies(&read, &found, tables, lists, one_step) else {
        return true;
    };
    if let Some(runs) = runs {
        // `len()` in a body is the number of values of a list of its receiver.
        sizes.elements = sizes
            .elements
            .max(usize::try_from(runs.values).unwrap_or(usize::MAX));
    }
    let mut growth = 1.0_f64;
    for arguments in &calls {
        if !arguments.is_object() {
            return true;
        }
        let mut size: Option<f64> = None;
        for name in ["n", "fraction"] {
            let Some(argument) = arguments.get(name) else {
                continue;
            };
            let Some(value) = sizes.read(argument, one_step) else {
                return true;
            };
            if name == "fraction" && value > MOST_SAMPLED_FRACTION {
                return true;
            }
            size = Some(size.map_or(value, |held| held.max(value)));
        }
        growth *= size.unwrap_or(1.0).max(1.0);
    }
    // In the windows of a grouping or of an expression, a row is sampled once for each window that
    // holds it.
    let Some(windows) = window_size::windows(&read, tables) else {
        return true;
    };
    // In a body, a value is sampled once for each run.
    let times = runs.map_or(1, |runs| runs.times).saturating_mul(windows);
    growth > MOST_GROWTH_OF_SAMPLES
        || (times > 1 && growth * times as f64 > MOST_SAMPLED_IN_WINDOWS)
}

/// How often the samples with replacement in the bodies of the fragments `read`, whose calls are
/// `found`, draw: `Some(None)` where none stands in a body, and `None` where it cannot be counted,
/// behind a receiver that the guards cannot count or in a document of several steps. The times are
/// for each element of the tables, as [`range_size::evaluations`] counts them.
fn runs_in_bodies(
    read: &[Value],
    found: &[(&str, &Value)],
    tables: &[&DataFrame],
    lists: &[&Series],
    one_step: bool,
) -> Option<Option<Runs>> {
    let sizes = Tables::of(tables, lists).paired(found);
    let mut most: Option<Runs> = None;
    for call in bodies::placed(read, sizes) {
        if !(call.in_a_body && SAMPLES.contains(&call.entry) && replaces(call.arguments)) {
            continue;
        }
        let runs = call.runs.filter(|_| one_step)?;
        most = Some(most.map_or(runs, |held| held.most(runs)));
    }
    let evaluations = range_size::evaluations(found, &sizes, &[&MANY_EVALUATIONS, &DYNAMIC_GROUPS]);
    Some(most.map(|runs| Runs {
        times: runs.times.saturating_mul(evaluations),
        ..runs
    }))
}

/// The same for the document `text` of a case: the tables are the working one and each connected
/// one, and the lists those connected.
#[must_use]
pub fn of_connections(text: &str, working: &DataFrame, connections: &Connections) -> bool {
    let tables: Vec<&DataFrame> = std::iter::once(working)
        .chain(connections.tables().map(|(_, table)| table))
        .collect();
    let lists: Vec<&Series> = connections.lists().map(|(_, list)| list).collect();
    past_what_is_asked(text, &tables, &lists)
}

/// The same for the document of `case`.
#[must_use]
pub fn of_case(case: &Case) -> bool {
    of_connections(&case.document.write(), &case.working, &case.connections)
}

/// The same for the one step `step`, run on `working` with `connected` as what it names: the
/// step is written as a one-step document, and the tables and lists it names are read through
/// `connected`. What the step names that `connected` cannot give, or that cannot be read, holds it.
#[must_use]
pub fn past_what_is_asked_of_step(
    step: &Step,
    working: &DataFrame,
    connected: Connected<'_>,
) -> bool {
    let text = match Document::new(vec![step.clone()]) {
        Ok(document) => document.write(),
        Err(_) => return may_name_a_sample(&format!("{step:?}")),
    };
    match samples_that_replace(&text) {
        Some(calls) if calls.is_empty() => return false,
        Some(_) => {}
        None => return true,
    }
    let mut tables = vec![working.clone()];
    let mut lists = Vec::new();
    for name in connected_names(&text) {
        let read = catch_unwind(AssertUnwindSafe(|| connected.named(&name)));
        match read {
            Ok(Some(Named::Table(table))) => tables.push(table),
            Ok(Some(Named::List(list))) => lists.push(list),
            _ => return true,
        }
    }
    let tables: Vec<&DataFrame> = tables.iter().collect();
    let lists: Vec<&Series> = lists.iter().collect();
    past_what_is_asked(&text, &tables, &lists)
}

/// The names of the tables and of the values and lists that `text` connects.
pub(crate) fn connected_names(text: &str) -> Vec<String> {
    fn scan(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (key, item) in map {
                    match (key.as_str(), item) {
                        ("input" | "table", Value::String(name)) => found.push(name.clone()),
                        _ => scan(item, found),
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|item| scan(item, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    fragments(text)
        .0
        .iter()
        .for_each(|parsed| scan(parsed, &mut found));
    found
}

#[cfg(test)]
mod tests {
    use polars::prelude::{NamedFrom, df};
    use serde_json::json;

    use super::*;
    use crate::doc::{
        call, column, column_call, document, element, evaluating, expression_from, integer_literal,
        many, rolled, split, step, then,
    };

    /// A table of three rows.
    fn three() -> DataFrame {
        df!("a" => [1_i64, 2, 3], "b" => [1_i64, 3, 2]).expect("a table")
    }

    /// A select of `a` and a call of `entry` given `arguments`.
    fn sampled(entry: &str, arguments: Value) -> String {
        document(vec![sample_step(entry, arguments)])
    }

    fn sample_step(entry: &str, arguments: Value) -> Value {
        step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(column_call("a"), vec![call(entry, arguments)])]) }),
        )
    }

    fn replacing(arguments: Value) -> Value {
        let mut arguments = arguments;
        arguments["with_replacement"] = doc::boolean(true);
        arguments
    }

    /// What the guard says of `text` over `table`.
    fn held(text: &str, table: &DataFrame) -> bool {
        past_what_is_asked(text, &[table], &[])
    }

    /// What the guard says of a sample with replacement of `entry` given `arguments`, over three
    /// rows.
    fn asked_with_replacement(entry: &str, arguments: Value) -> bool {
        held(&sampled(entry, replacing(arguments)), &three())
    }

    /// The expression argument `polars.lit(value, dtype)`.
    fn literal(value: Value, dtype: &str) -> Value {
        expression_from(
            call(
                "polars.lit",
                json!({ "value": value, "dtype": doc::dtype(dtype) }),
            ),
            Vec::new(),
        )
    }

    fn cast(to: &str) -> Value {
        call("Expr.cast", json!({ "dtype": doc::dtype(to) }))
    }

    fn end(entry: &str) -> Value {
        call(entry, json!({}))
    }

    fn length() -> Value {
        expression_from(call("polars.len", json!({})), Vec::new())
    }

    #[test]
    fn a_size_past_what_a_literal_is_read_for_holds_the_document() {
        for entry in SAMPLES {
            let held = |n: Value| asked_with_replacement(entry, json!({ "n": n }));
            assert!(held(integer_literal(17)), "{entry}");
            assert!(held(integer_literal(4_294_967_295)), "{entry}");
            assert!(held(integer_literal(-17)), "{entry}");
            assert!(held(doc::float_literal(1e300)), "{entry}");
            assert!(!held(integer_literal(16)), "{entry}");
            assert!(!held(integer_literal(-1)), "{entry}");
            assert!(!held(doc::float_literal(-1.0)), "{entry}");
            assert!(!held(doc::float_literal(16.0)), "{entry}");
        }
    }

    #[test]
    fn the_length_in_a_predicate_of_join_where_is_read_as_the_pairs_of_rows() {
        // Polars evaluates a predicate on the rows that it crosses the two tables into, so `len()`
        // there is the product of the rows: three beside five are 15, and four beside five are 20,
        // which is past the growth that a sample is asked of. A select reads the four rows.
        let joining = |first: &DataFrame, second: &DataFrame| {
            let predicate = expression_from(
                column_call("a"),
                vec![call("Expr.sample", replacing(json!({ "n": length() })))],
            );
            let text = document(vec![step(
                "s",
                "LazyFrame.join_where",
                json!({ "other": { "table": "other" }, "predicates": many(vec![predicate]) }),
            )]);
            past_what_is_asked(&text, &[first, second], &[])
        };
        let rows = |height: i64| df!("a" => (0..height).collect::<Vec<_>>()).expect("a table");
        assert!(!joining(&rows(3), &rows(5)));
        assert!(joining(&rows(4), &rows(5)));
        assert!(!asked_with_replacement(
            "Expr.sample",
            json!({ "n": length() })
        ));
        assert!(!held(
            &sampled("Expr.sample", replacing(json!({ "n": length() }))),
            &rows(4)
        ));
    }

    #[test]
    fn a_sample_without_replacement_is_never_held() {
        for entry in SAMPLES {
            for arguments in [
                json!({ "n": integer_literal(4_294_967_295) }),
                json!({ "n": integer_literal(1_001) }),
                json!({ "fraction": doc::float_literal(3.5) }),
                json!({ "fraction": doc::float_literal(1e300) }),
                json!({ "n": integer_literal(1_001), "with_replacement": doc::boolean(false) }),
                json!({ "n": doc::string_literal("abc") }),
                json!({ "n": then_cast(integer_literal(1_000)) }),
            ] {
                assert!(!held(&sampled(entry, arguments), &three()), "{entry}");
            }
        }
        assert!(
            !(held(
                &document(vec![
                    sample_step("Expr.sample", json!({ "n": integer_literal(1_001) })),
                    sample_step("Expr.list.sample", json!({ "n": integer_literal(1_001) })),
                    sample_step("Expr.sample", json!({ "n": integer_literal(1_001) })),
                ]),
                &three()
            ))
        );
    }

    fn then_cast(expression: Value) -> Value {
        doc::then(expression, [cast("Int32")])
    }

    #[test]
    fn a_cast_is_never_read_in_a_size() {
        for entry in SAMPLES {
            let held = |n: Value| asked_with_replacement(entry, json!({ "n": n }));
            // A cast of a literal, whatever it is cast to.
            assert!(held(then_cast(integer_literal(5))), "{entry}");
            // A cast of a cast, which changes the unit: Polars reads 1,000 milliseconds in
            // nanoseconds as 1,000,000,000.
            let unit = doc::then(
                integer_literal(1_000),
                [
                    cast("Datetime(time_unit='ms', time_zone=None)"),
                    cast("Datetime(time_unit='ns', time_zone=None)"),
                ],
            );
            assert!(held(unit), "{entry}");
            let duration = doc::then(
                integer_literal(1),
                [
                    cast("Duration(time_unit='ms')"),
                    cast("Duration(time_unit='ns')"),
                ],
            );
            assert!(held(duration), "{entry}");
            // A cast of a column, in a document of one step.
            let column_cast = doc::then(column("b"), [cast("Float64")]);
            assert!(held(column_cast), "{entry}");
            let end_cast = doc::then(column("b"), [end("Expr.first"), cast("Float64")]);
            assert!(held(end_cast), "{entry}");
            // A cast of a fraction.
            let fraction = expression_from(
                call("polars.lit", json!({ "value": doc::float(0.5) })),
                vec![cast("Float32")],
            );
            assert!(
                asked_with_replacement(entry, json!({ "fraction": fraction })),
                "{entry}"
            );
        }
    }

    #[test]
    fn a_string_a_dtype_the_guard_does_not_read_and_a_value_a_dtype_changes_are_unread() {
        for entry in SAMPLES {
            let held = |n: Value| asked_with_replacement(entry, json!({ "n": n }));
            for string in ["3", "abc", " 1", "NaN", "1e300", ""] {
                assert!(held(doc::string_literal(string)), "{entry} {string:?}");
            }
            let three = json!({ "integer": 3 });
            for dtype in ["String", "Null", "List(Int64)"] {
                assert!(held(literal(three.clone(), dtype)), "{entry} {dtype}");
            }
            // A finite value past what `Float32` holds is an infinity once it is cast.
            assert!(held(literal(doc::float(-1e300), "Float32")), "{entry}");
            assert!(held(literal(doc::integer(i64::MIN), "Float16")), "{entry}");
            // The arguments of a literal that are no value and dtype, and a value that is not
            // numeric.
            for arguments in [
                json!({ "value": doc::string("3") }),
                json!({ "value": {"integer": 3}, "allow_object": doc::boolean(true) }),
                json!({ "dtype": doc::dtype("Int64") }),
                json!({ "value": {"list": [{"integer": 3}]} }),
            ] {
                let size = expression_from(call("polars.lit", arguments), Vec::new());
                assert!(held(size), "{entry}");
            }
        }
    }

    #[test]
    fn an_integer_literal_of_a_dtype_the_guard_reads_is_the_value_it_writes() {
        for entry in SAMPLES {
            let held = |n: Value| asked_with_replacement(entry, json!({ "n": n }));
            for dtype in [
                "Int8",
                "Int128",
                "UInt8",
                "UInt64",
                "Float16",
                "Float32",
                "Float64",
                "Boolean",
                "Date",
                "Time",
                "Datetime(time_unit='ms', time_zone=None)",
                "Duration(time_unit='ns')",
            ] {
                assert!(
                    !(held(literal(json!({ "integer": 16 }), dtype))),
                    "{entry} {dtype}"
                );
                assert!(
                    held(literal(json!({ "integer": 17 }), dtype)),
                    "{entry} {dtype}"
                );
            }
        }
    }

    #[test]
    fn a_null_and_a_boolean_are_the_size_1() {
        for entry in SAMPLES {
            for size in [
                expression_from(
                    call("polars.lit", json!({ "value": { "boolean": null } })),
                    Vec::new(),
                ),
                expression_from(
                    call("polars.lit", json!({ "value": doc::boolean(true) })),
                    Vec::new(),
                ),
                literal(doc::boolean(true), "Float32"),
            ] {
                assert!(
                    !(asked_with_replacement(entry, json!({ "n": size }))),
                    "{entry}"
                );
            }
        }
        // Three samples of the size 1 are held, being a third sample, and so is a product past 16.
        let samples = |count: usize, n: i64| {
            let methods = (0..count)
                .map(|_| call("Expr.sample", replacing(json!({ "n": integer_literal(n) }))))
                .collect();
            let text = document(vec![step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![expression_from(column_call("a"), methods)]) }),
            )]);
            held(&text, &three())
        };
        assert!(samples(3, 1));
        assert!(!samples(2, 1));
        assert!(!samples(1, 0));
        // Two samples that give no size draw one value of each.
        let neither = json!({ "with_replacement": doc::boolean(true) });
        let two = (0..2)
            .map(|_| call("Expr.sample", neither.clone()))
            .collect();
        assert!(
            !(held(
                &document(vec![step(
                    "s",
                    "LazyFrame.select",
                    json!({ "exprs": many(vec![expression_from(column_call("a"), two)]) })
                )]),
                &three()
            ))
        );
    }

    #[test]
    fn the_sizes_of_the_samples_of_a_document_multiply_to_16_at_most() {
        let two = |first: i64, second: i64| {
            held(
                &document(vec![step(
                    "s",
                    "LazyFrame.select",
                    json!({ "exprs": many(vec![expression_from(column_call("a"), vec![
                        call("Expr.sample", replacing(json!({ "n": integer_literal(first) }))),
                        call("Expr.list.sample", replacing(json!({ "n": integer_literal(second) }))),
                    ])]) }),
                )]),
                &three(),
            )
        };
        assert!(!two(4, 4));
        assert!(two(5, 4));
        assert!(!two(16, 1));
        assert!(two(16, 2));
        // Each sample is a fraction or a count, and the larger of the two where it gives both.
        let both = |n: i64, fraction: f64| {
            asked_with_replacement(
                "Expr.sample",
                json!({ "n": integer_literal(n), "fraction": doc::float_literal(fraction) }),
            )
        };
        assert!(!both(16, 3.0));
        assert!(both(17, 0.5));
        assert!(both(1, 3.5));
    }

    #[test]
    fn a_fraction_is_held_above_3() {
        for entry in SAMPLES {
            let held =
                |fraction: Value| asked_with_replacement(entry, json!({ "fraction": fraction }));
            assert!(held(doc::float_literal(3.5)), "{entry}");
            assert!(!held(doc::float_literal(3.0)), "{entry}");
            assert!(!held(doc::float_literal(-1.0)), "{entry}");
            assert!(!held(doc::float_literal(0.5)), "{entry}");
            assert!(held(integer_literal(4)), "{entry}");
            assert!(!held(integer_literal(3)), "{entry}");
        }
    }

    #[test]
    fn a_size_of_arithmetic_or_an_aggregation_is_unread() {
        let sum = doc::then(column("a"), [end("Expr.sum")]);
        let add = doc::then(
            integer_literal(1),
            [call("Expr.add", json!({ "other": integer_literal(1) }))],
        );
        let head = doc::then(
            column("a"),
            [call("Expr.head", json!({ "n": integer_literal(1) }))],
        );
        let first_of_sum = doc::then(column("a"), [end("Expr.first"), end("Expr.sum")]);
        for entry in SAMPLES {
            for size in [&sum, &add, &head, &first_of_sum] {
                assert!(
                    asked_with_replacement(entry, json!({ "n": size })),
                    "{entry}"
                );
            }
        }
    }

    #[test]
    fn the_length_and_a_column_are_read_in_a_document_of_one_step_only() {
        for entry in SAMPLES {
            let held = |n: Value| asked_with_replacement(entry, json!({ "n": n }));
            // The length of three rows, and a column or one of its ends of 1, 3 and 2.
            assert!(!held(length()), "{entry}");
            assert!(!held(column("b")), "{entry}");
            for end_of in ["Expr.first", "Expr.last", "Expr.min", "Expr.max"] {
                assert!(
                    !(held(doc::then(column("b"), [end(end_of)]))),
                    "{entry} {end_of}"
                );
            }
            // What is no length and no column of one name, or has another method after it.
            assert!(held(doc::then(length(), [end("Expr.first")])), "{entry}");
            assert!(
                held(doc::then(
                    column("b"),
                    [end("Expr.first"), end("Expr.last")]
                )),
                "{entry}"
            );
            assert!(
                !(held(doc::then(column("b"), [end("Expr.last")]))),
                "{entry}"
            );
        }
    }

    #[test]
    fn a_column_of_many_names_and_a_selector_are_unread() {
        for entry in SAMPLES {
            let held = |name: Value| {
                let size = expression_from(call("polars.col", name), Vec::new());
                asked_with_replacement(entry, json!({ "n": size }))
            };
            assert!(!held(json!({ "name": doc::columns(&["b"]) })));
            assert!(held(json!({ "name": doc::columns(&["a", "b"]) })));
            assert!(held(
                json!({ "name": doc::columns(&["a"]), "more_names": doc::columns(&["b"]) })
            ));
            assert!(held(json!({ "name": doc::columns(&["*"]) })));
            assert!(held(json!({ "name": doc::columns(&["^b$"]) })));
            assert!(!held(json!({ "name": doc::columns(&["^b"]) })));
            assert!(held(json!({ "name": { "field": "b" } })));
            assert!(held(json!({})));
        }
    }

    #[test]
    fn a_size_that_reads_a_column_is_the_largest_numeric_value_the_tables_hold() {
        let big = df!("a" => [1_i64, 2, 3], "b" => [1_i64, 3, 3_000_000_000]).expect("a table");
        let size = |n: Value, table: &DataFrame| {
            held(
                &sampled("Expr.list.sample", replacing(json!({ "n": n }))),
                table,
            )
        };
        assert!(!size(column("b"), &three()));
        assert!(size(column("b"), &big));
        let first = doc::then(column("b"), [end("Expr.first")]);
        assert!(!size(first.clone(), &three()));
        assert!(size(first, &big));
        // The largest numeric value of any column of the tables counts, whichever column is read.
        assert!(size(column("a"), &big));
        let long = DataFrame::new(17, vec![Series::new("a".into(), vec![1_i64; 17]).into()])
            .expect("a table");
        assert!(size(length(), &long));
        assert!(!size(length(), &three()));
        // A column that holds an infinity is read as a fraction of 2^64 - 1.
        let infinite = df!("a" => [1.0_f64, f64::INFINITY]).expect("a table");
        let fraction = |table: &DataFrame| {
            held(
                &sampled("Expr.sample", replacing(json!({ "fraction": column("a") }))),
                table,
            )
        };
        assert!(fraction(&infinite));
        assert!(!fraction(&three()));
    }

    #[test]
    fn a_size_that_is_not_a_literal_is_unread_in_a_document_of_several_steps() {
        let before = step(
            "t",
            "LazyFrame.with_columns",
            json!({ "exprs": many(vec![column("a")]) }),
        );
        for size in [column("a"), length()] {
            let after = sample_step("Expr.sample", replacing(json!({ "n": size })));
            assert!(held(
                &document(vec![before.clone(), after.clone()]),
                &three()
            ));
            assert!(!held(&document(vec![after]), &three()));
        }
        // A literal is read wherever it stands.
        let literal = sample_step("Expr.sample", replacing(json!({ "n": integer_literal(2) })));
        assert!(!held(&document(vec![before.clone(), literal]), &three()));
        let past = sample_step(
            "Expr.sample",
            replacing(json!({ "n": integer_literal(17) })),
        );
        assert!(held(&document(vec![before, past]), &three()));
    }

    /// The document of a select with a sample with replacement given `n`, written over lines the
    /// way a person indents it.
    fn indented(n: i64) -> String {
        let text = sampled("Expr.sample", replacing(json!({ "n": integer_literal(n) })));
        let parsed: Value = serde_json::from_str(&text).expect("JSON");
        serde_json::to_string_pretty(&parsed).expect("a string")
    }

    #[test]
    fn an_indented_document_is_read_whole_and_held_by_the_size_of_its_sample() {
        // A string of several lines that parses as one JSON value holds what a compact one does:
        // the size decides, and not that the lines do not parse alone.
        assert!(indented(17).lines().count() > 10);
        assert!(held(&indented(17), &three()));
        assert!(!held(&indented(2), &three()));
        // The same document is one step, so a column is read in it.
        let text = sampled("Expr.sample", replacing(json!({ "n": column("a") })));
        let parsed: Value = serde_json::from_str(&text).expect("JSON");
        let indented = serde_json::to_string_pretty(&parsed).expect("a string");
        let big = df!("a" => [1_i64, 3_000_000_000]).expect("a table");
        assert!(held(&indented, &big));
        assert!(!held(&indented, &three()));
    }

    #[test]
    fn an_entry_written_with_an_escape_is_parsed_as_the_sample_it_names() {
        // `\u0061` is an `a`: the string parses, and the entry is `Expr.sample`.
        let escaped = |n: i64| {
            sampled("Expr.sample", replacing(json!({ "n": integer_literal(n) })))
                .replace("Expr.sample", "Expr.s\\u0061mple")
        };
        assert!(escaped(2).contains("\\u0061"));
        assert!(held(&escaped(17), &three()));
        assert!(!held(&escaped(2), &three()));
        let pretty = |n: i64| {
            let parsed: Value = serde_json::from_str(&escaped(n)).expect("JSON");
            serde_json::to_string_pretty(&parsed)
                .expect("a string")
                .replace("Expr.sample", "Expr.s\\u0061mple")
        };
        assert!(held(&pretty(17), &three()));
        assert!(!held(&pretty(2), &three()));
    }

    #[test]
    fn an_indented_string_that_does_not_parse_and_names_a_sample_is_held() {
        // A trailing comma, which the guard cannot read: the string is held whatever it asks.
        let broken = |n: i64| indented(n).replacen("\n  ]", ",\n  ]", 1);
        let text = broken(2);
        assert!(serde_json::from_str::<Value>(&text).is_err());
        assert!(held(&text, &three()));
        assert!(held(&broken(17), &three()));
        // The name written with an escape, which a scan of the words cannot find.
        let escaped = text.replace("Expr.sample", "Expr.s\\u0061mple");
        assert!(!escaped.contains("Expr.sample"));
        assert!(held(&escaped, &three()));
        // No sample and no escape: nothing to hold.
        assert!(!held("{\n  \"steps\": [],\n}", &three()));
    }

    #[test]
    fn a_string_that_cannot_be_read_and_names_a_sample_is_held() {
        assert!(past_what_is_asked("Expr.sample {", &[&three()], &[]));
        assert!(past_what_is_asked(
            "{\"steps\": [] \nnot json Expr.list.sample",
            &[&three()],
            &[]
        ));
        assert!(!past_what_is_asked("not json at all", &[&three()], &[]));
        // A Boolean it cannot read counts as set, and so does arguments that are no object.
        let unreadable = sampled(
            "Expr.sample",
            json!({ "n": integer_literal(17), "with_replacement": { "boolean": null } }),
        );
        assert!(held(&unreadable, &three()));
        let no_object = sampled("Expr.sample", json!([1]));
        assert!(held(&no_object, &three()));
    }

    #[test]
    fn a_string_of_several_json_values_is_read_by_its_lines() {
        // Two valid JSON lines are no one value, so the guard reads each: the second is a one-step
        // document with a sample with replacement, which the size decides.
        let lines = |n: i64| {
            let second = sampled("Expr.sample", replacing(json!({ "n": integer_literal(n) })));
            format!("{{\"classes\": [\"a\", \"b\"]}}\n{second}")
        };
        assert!(serde_json::from_str::<Value>(&lines(2)).is_err());
        assert!(
            lines(2)
                .lines()
                .all(|line| serde_json::from_str::<Value>(line).is_ok())
        );
        assert!(held(&lines(17), &three()));
        assert!(!held(&lines(2), &three()));
    }

    #[test]
    fn the_elements_of_a_list_connected_or_in_a_column_are_what_a_length_asks() {
        let list = Series::new("l".into(), vec![1_i64; 17]);
        let text = sampled("Expr.sample", replacing(json!({ "n": length() })));
        assert!(past_what_is_asked(&text, &[&three()], &[&list]));
        assert!(!past_what_is_asked(&text, &[&three()], &[]));
    }

    #[test]
    fn a_case_of_a_sample_past_what_is_asked_is_unbuildable_with_the_reason_of_the_guard() {
        use crate::judge::{Case, Connections};
        for entry in SAMPLES {
            for arguments in [
                replacing(json!({ "n": integer_literal(1_001) })),
                replacing(json!({ "fraction": doc::float_literal(3.5) })),
            ] {
                let made = Case::of_step(entry, arguments, three(), Connections::new());
                assert_eq!(
                    made.err().as_deref(),
                    Some(doc::SAMPLE_NOT_ASKED),
                    "{entry}"
                );
            }
        }
    }

    #[test]
    fn a_list_connected_to_a_case_is_read_for_its_length_through_the_connections() {
        use crate::judge::Connections;
        let list = Series::new("l".into(), vec![1_i64; 17]);
        let text = sampled("Expr.sample", replacing(json!({ "n": length() })));
        let alone = Connections::new();
        let with_list = Connections::new().list("l", list);
        assert!(!of_connections(&text, &three(), &alone));
        assert!(of_connections(&text, &three(), &with_list));
    }

    /// A size that reads the column `k` of the tables, given as the `n` of a sample with
    /// replacement of `entry`.
    fn sized_by_k(entry: &str) -> String {
        sampled(entry, replacing(json!({ "n": column("k") })))
    }

    #[test]
    fn a_numeric_value_in_a_connected_table_is_read_for_a_size_that_reads_a_column() {
        let big = df!("k" => [1_i64, 3_000_000_000]).expect("a table");
        let small = df!("k" => [1_i64, 3]).expect("a table");
        for entry in SAMPLES {
            let text = sized_by_k(entry);
            let connected = |table: DataFrame| Connections::new().table("other", table);
            assert!(of_connections(&text, &three(), &connected(big.clone())));
            assert!(!of_connections(&text, &three(), &connected(small.clone())));
            assert!(!(of_connections(&text, &three(), &Connections::new())));
        }
    }

    #[test]
    fn a_step_that_names_a_connected_table_is_read_through_what_is_connected() {
        use polars::prelude::IntoLazy;
        let big = df!("k" => [1_i64, 3_000_000_000]).expect("a table");
        let small = df!("k" => [1_i64, 3]).expect("a table");
        let joined = |entry: &str| {
            let key = expression_from(
                column_call("a"),
                vec![call(entry, replacing(json!({ "n": column("k") })))],
            );
            let text = document(vec![step(
                "j",
                "LazyFrame.join",
                json!({
                    "other": { "table": "other" },
                    "left_on": many(vec![key]),
                    "right_on": many(vec![expression_from(column_call("k"), Vec::new())]),
                }),
            )]);
            Document::read(&text, crate::asked_policy()).expect("a document")
        };
        for entry in SAMPLES {
            let document = joined(entry);
            let step = &document.steps()[0];
            let with = |table: &DataFrame| {
                let table = table.clone();
                let tables = move |name: &str| (name == "other").then(|| table.clone().lazy());
                past_what_is_asked_of_step(step, &three(), Connected::tables(&tables))
            };
            assert!(with(&big), "{entry}");
            assert!(!(with(&small)), "{entry}");
            // A name that no table, value or list is connected as holds the step, which cannot be
            // read.
            let none = |_: &str| None;
            assert!(
                past_what_is_asked_of_step(step, &three(), Connected::tables(&none)),
                "{entry}"
            );
        }
    }

    #[test]
    fn a_numeric_value_in_a_list_array_or_struct_column_is_read_for_a_size_that_reads_a_column() {
        use polars::prelude::{IntoSeries, PlSmallStr};
        let inner = || Series::new(PlSmallStr::EMPTY, vec![1_i64, 3_000_000_000]);
        let list = Series::new("k".into(), vec![inner()]);
        let array = list
            .cast(&DataType::Array(Box::new(DataType::Int64), 2))
            .expect("an array column");
        let record = df!("x" => [1_i64], "y" => [3_000_000_000_i64])
            .expect("a table")
            .into_struct("k".into())
            .into_series();
        for (class, column_of_it) in [("List", list), ("Array", array), ("Struct", record)] {
            let table = DataFrame::new(1, vec![column_of_it.into()]).expect("a table");
            for entry in SAMPLES {
                assert!(
                    held(&sized_by_k(entry), &table),
                    "{entry} of a {class} column"
                );
            }
        }
    }

    #[test]
    fn a_with_replacement_given_as_an_expression_is_taken_as_set() {
        let boolean_as_literal = |set: bool| {
            expression_from(
                call("polars.lit", json!({ "value": doc::boolean(set) })),
                Vec::new(),
            )
        };
        for entry in SAMPLES {
            let given = |boolean: Value| {
                let arguments = json!({ "n": integer_literal(17), "with_replacement": boolean });
                held(&sampled(entry, arguments), &three())
            };
            // An expression that happens to be false is taken as set, so the size is held; only the
            // literal `false` says that the sample does not replace.
            assert!(given(boolean_as_literal(false)), "{entry}");
            assert!(!(given(doc::boolean(false))), "{entry}");
            assert!(given(doc::boolean(true)), "{entry}");
        }
    }

    #[test]
    fn a_step_written_as_a_one_step_document_reads_back_as_the_step_it_is() {
        // The form of the guard for a step reads the document the step is written as, so it holds
        // only where that document is the step: here the step of an entry that exists.
        let text = document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(column_call("a"), vec![call("Expr.shuffle", json!({ "seed": doc::integer(1) }))])]) }),
        )]);
        let read = Document::read(&text, crate::asked_policy()).expect("a document");
        let once = &read.steps()[0];
        let written = Document::new(vec![once.clone()])
            .expect("a document")
            .write();
        let again = Document::read(&written, crate::asked_policy()).expect("a document");
        assert_eq!(&again.steps()[0], once);
        assert!(!past_what_is_asked_of_step(
            once,
            &three(),
            Connected::tables(&|_| None)
        ));
    }

    #[test]
    fn a_sample_in_a_window_grouping_is_counted_once_for_each_window() {
        // One row at 0, so `period` of 6,248i at `every` of 1i makes 6,250 windows: a sample of 16
        // values in each is 100,000 values, and one more window is 100,016.
        let held = |table: &DataFrame, entry: &str, length: (&str, &str)| {
            let item = expression_from(
                column_call("i"),
                vec![call(
                    "Expr.sample",
                    replacing(json!({ "n": integer_literal(16) })),
                )],
            );
            let mut arguments = json!({ "index_column": { "columns": ["i"] } });
            arguments[length.0] = json!({ "duration": length.1 });
            if length.0 == "period" && entry == "LazyFrame.group_by_dynamic" {
                arguments["every"] = json!({ "duration": "1i" });
            }
            let then = vec![call("LazyGroupBy.agg", json!({ "aggs": many(vec![item]) }))];
            let text = document(vec![
                json!({ "id": "s", "call": call(entry, arguments), "methods": then }),
            ]);
            past_what_is_asked(&text, &[table], &[])
        };
        let one = df!("i" => [0_i64]).expect("a table");
        let dynamic = "LazyFrame.group_by_dynamic";
        assert!(!held(&one, dynamic, ("period", "6248i")));
        assert!(held(&one, dynamic, ("period", "6249i")));
        assert!(held(&one, dynamic, ("every", "0i")));
        // `rolling` has a window for each row, and past 316 rows they cannot be bounded.
        let rows = df!("i" => (0..317_i64).collect::<Vec<_>>()).expect("a table");
        assert!(held(&rows, "LazyFrame.rolling", ("period", "1i")));
    }

    /// `rows` rows of the column `a`, which counts them.
    fn counting(rows: i64) -> DataFrame {
        df!("a" => (0..rows).collect::<Vec<_>>()).expect("a table")
    }

    /// Whether the guard holds the items on `rows` rows: `a.sample(16)` with replacement followed
    /// by `methods`, and each of `beside`.
    fn held_in_windows(methods: Vec<Value>, beside: Vec<Value>, rows: i64) -> bool {
        let mut sampled = vec![call(
            "Expr.sample",
            replacing(json!({ "n": integer_literal(16) })),
        )];
        sampled.extend(methods);
        let mut items = vec![expression_from(column_call("a"), sampled)];
        items.extend(beside);
        let text = document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(items) }),
        )]);
        held(&text, &counting(rows))
    }

    #[test]
    fn a_sample_in_the_receiver_of_an_expression_rolling_is_counted_once_for_each_window() {
        // 16 values in each window: 6,250 windows are 100,000 values.
        let once = |rows| held_in_windows(vec![rolled("a", "1i")], Vec::new(), rows);
        assert!(!once(6_250));
        assert!(once(6_251));
        // Nested windows multiply: 78 rows make 78 + 78^2 = 6,162 windows, and 79 make 6,320.
        let nested =
            |rows| held_in_windows(vec![rolled("a", "1i"), rolled("a", "1i")], Vec::new(), rows);
        assert!(!nested(78));
        assert!(nested(79));
        // Windows beside each other add.
        let beside = |rows| {
            let other = expression_from(column_call("a"), vec![rolled("a", "1i")]);
            held_in_windows(vec![rolled("a", "1i")], vec![other], rows)
        };
        assert!(!beside(3_125));
        assert!(beside(3_126));
    }

    #[test]
    fn a_sample_beside_windows_that_cannot_be_read_is_held_back() {
        let unread = call(
            "Expr.rolling",
            json!({ "index_column": { "columns": ["a"] }, "period": { "string": "1i" } }),
        );
        assert!(held_in_windows(vec![unread], Vec::new(), 3));
        assert!(!held_in_windows(vec![rolled("a", "1i")], Vec::new(), 3));
    }

    /// Five rows: `a` of the integers 1 to 5.
    fn five() -> DataFrame {
        df!("a" => [1_i64, 2, 3, 4, 5]).expect("a table")
    }

    /// `element().sample(n=size, with_replacement=True)`.
    fn sampling_elements(size: Value) -> Value {
        then(
            element(),
            [call("Expr.sample", replacing(json!({ "n": size })))],
        )
    }

    /// Whether the guard holds `receiver` followed by `entry` of `body` on the table of five rows.
    fn held_in_a_body(receiver: Value, entry: &str, body: Value) -> bool {
        let item = evaluating(receiver, entry, body);
        let text = document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![item]) }),
        )]);
        held(&text, &five())
    }

    /// The column `a` repeated into lists of `times` values each.
    fn lists_of(times: i64) -> Value {
        then(
            column("a"),
            [call(
                "Expr.repeat_by",
                json!({ "by": integer_literal(times) }),
            )],
        )
    }

    #[test]
    fn a_sample_in_a_body_is_counted_once_for_each_run() {
        // Lists of at most `5 k` values: 5 evaluations of as many runs, 16 values each, are 400
        // times `k`, which is 100,000 at 250.
        let once = |k| {
            held_in_a_body(
                lists_of(k),
                "Expr.list.eval",
                sampling_elements(integer_literal(16)),
            )
        };
        assert!(!once(250));
        assert!(once(251));
        // A body in a body over lists twice as long: 4,000 times `k` squared, which is 100,000 at
        // 5.
        let twice = |k| {
            let doubled = then(
                element(),
                [call("Expr.repeat_by", json!({ "by": integer_literal(2) }))],
            );
            let inner = evaluating(
                doubled,
                "Expr.list.eval",
                sampling_elements(integer_literal(16)),
            );
            held_in_a_body(lists_of(k), "Expr.list.eval", inner)
        };
        assert!(!twice(5));
        assert!(twice(6));
        // An array of the width 1,250 runs 1,250 times for each of 5 rows.
        let arrays = |width: i64| {
            let receiver = then(
                column("l"),
                [call(
                    "Expr.list.to_array",
                    json!({ "width": doc::integer(width) }),
                )],
            );
            held_in_a_body(
                receiver,
                "Expr.arr.eval",
                sampling_elements(integer_literal(16)),
            )
        };
        assert!(!arrays(1_250));
        assert!(arrays(1_251));
    }

    #[test]
    fn the_runs_of_two_samples_in_bodies_are_those_of_the_one_that_runs_more() {
        // Sizes of 4 and 4 are a growth of 16. Lists of at most 1,255 values make 5 evaluations of
        // as many runs, which is past; a name that no column has gives 5 values, 25 runs, which is
        // not.
        let sampled = |receiver| {
            evaluating(
                receiver,
                "Expr.list.eval",
                sampling_elements(integer_literal(4)),
            )
        };
        let both = |first, second| {
            let text = document(vec![step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![sampled(first), sampled(second)]) }),
            )]);
            held(&text, &five())
        };
        assert!(!both(column("l"), column("l")));
        assert!(both(lists_of(251), column("l")));
        assert!(both(column("l"), lists_of(251)));
    }

    #[test]
    fn a_sample_in_a_body_in_a_predicate_of_join_where_runs_over_the_pairs_of_rows() {
        // The predicate is evaluated on the pairs of rows: a list of them holds as many values,
        // so 77 pairs make 77 evaluations of 77 runs, 16 values each, which are 94,864.
        let joining = |first: i64, second: i64| {
            let predicate = evaluating(
                column("a"),
                "Expr.list.eval",
                sampling_elements(integer_literal(16)),
            );
            let text = document(vec![step(
                "s",
                "LazyFrame.join_where",
                json!({ "other": { "table": "other" }, "predicates": many(vec![predicate]) }),
            )]);
            let rows = |height: i64| df!("a" => (0..height).collect::<Vec<_>>()).expect("a table");
            past_what_is_asked(&text, &[&rows(first), &rows(second)], &[])
        };
        assert!(!joining(7, 11));
        assert!(joining(8, 10));
    }

    #[test]
    fn the_length_that_sizes_a_sample_in_a_body_is_that_of_its_receiver() {
        let held = |k| held_in_a_body(lists_of(k), "Expr.list.eval", sampling_elements(length()));
        // At most 15 values, which is a size of 15; at most 20, past 16.
        assert!(!held(3));
        assert!(held(4));
    }

    #[test]
    fn a_sample_behind_a_receiver_that_the_guard_cannot_count_is_held_back() {
        let unread = || then(column("s"), [split()]);
        let sample = || sampling_elements(integer_literal(1));
        assert!(held_in_a_body(unread(), "Expr.list.eval", sample()));
        let inner = evaluating(element(), "Expr.list.eval", sample());
        assert!(held_in_a_body(unread(), "Expr.list.eval", inner));
        // A sample without replacement is never held.
        let without = then(
            element(),
            [call("Expr.sample", json!({ "n": integer_literal(1) }))],
        );
        assert!(!held_in_a_body(unread(), "Expr.list.eval", without.clone()));
        // Nor beside one with replacement, the one sample whose runs are counted.
        let beside = document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![
                expression_from(
                    column_call("a"),
                    vec![call("Expr.sample", replacing(json!({ "n": integer_literal(1) })))],
                ),
                evaluating(unread(), "Expr.list.eval", without),
            ]) }),
        )]);
        assert!(!held(&beside, &five()));
    }

    #[test]
    fn a_sample_in_a_body_of_a_document_of_several_steps_is_held_back() {
        let item = evaluating(
            column("l"),
            "Expr.list.eval",
            sampling_elements(integer_literal(1)),
        );
        let text = document(vec![
            sample_step("Expr.sample", json!({ "n": integer_literal(1) })),
            step(
                "t",
                "LazyFrame.select",
                json!({ "exprs": many(vec![item]) }),
            ),
        ]);
        assert!(held(&text, &five()));
    }
}
