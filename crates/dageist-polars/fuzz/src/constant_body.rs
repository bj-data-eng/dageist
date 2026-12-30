//! The constant bodies of `list.agg`, `arr.agg` and `arr.eval`, which Polars is not asked of in a
//! group or a window.
//!
//! Polars evaluates a scalar elementwise body that reads no column, such as `lit(1)`, once for
//! each element and not once for each row. For `list.agg`, in a group whose lists are all empty or
//! null, the values then come from memory that nothing wrote, and `lit(1).implode()` there ends the
//! process. For `arr.agg` and `arr.eval`, Polars panics on the body where an array is not null. So
//! a document is held back where a group or a window evaluates one of these methods with such a
//! body: in the aggregates and the predicates of a grouping, in an expression that has `over` or
//! `Expr.rolling`, in the aggregate of a `pivot` and in another body, whose sub-lists or
//! sub-arrays Polars evaluates as groups. The guard holds `arr.eval` whatever its `as_list` is.
//!
//! # What the guard takes as constant
//!
//! The guard reads names. It takes a body as constant where Polars can drop a part of it, and
//! otherwise unless a part that Polars evaluates reads the element, a column or `len`, or
//! aggregates.
//!
//! Polars drops a part where a selector leaves no column, so that a body can lose what it reads or
//! aggregates: `coalesce(lit(1), element().sum() + exclude("^.*$"))` is left with `lit(1)`. So a
//! body that holds such a call at any depth is constant: `all`, `exclude`, `Expr.exclude`, `col`
//! of anything but one plain name, `nth` unless it names indices and is strict, another call that
//! is given a pattern for a name, `struct.unnest` and `struct.field` of anything but one name.
//!
//! Of the other bodies:
//!
//! - a root `element`, `col`, `first`, `last`, `nth`, `len`, `corr` or `cov`, and any other
//!   function that is given such an expression, make a body vary, and so does a method that is
//!   given one;
//! - a key that only orders a value, as that of `sort_by` does, makes no body vary;
//! - an aggregation makes it vary, `implode` apart, which Polars folds with a literal;
//! - `lower_bound` and `upper_bound` drop what they follow;
//! - a comparison and `is_between` vary only where the value they follow and each operand do;
//! - the expression of a body of a list or an array, such as that of `list.eval`, reads the
//!   elements of its own lists and leaves the value that the call follows as it is: `lit([1, 2])`
//!   followed by `list.eval(element())` is constant.
//!
//! Polars puts a literal in the place of some comparisons of a scalar, such as an aggregation or
//! `len`: with a null literal or one out of the range of the dtype, and of a count that no
//! comparison can fail, such as `element().len() >= 0`. The rule of comparisons holds back more
//! than those, whatever the literal is, and `element() > 1` too. It also holds back some bodies
//! that Polars evaluates for each row, such as `lit(1).sort()` and `int_range(0, 3)`.

use dageist_editor::document::{Document, Step};
use serde_json::Value;

use crate::bodies::{self, BodyKind};
use crate::range_size;
use crate::sample::fragments;

/// The methods whose bodies the guard reads.
const METHODS: [&str; 3] = ["Expr.arr.agg", "Expr.arr.eval", "Expr.list.agg"];

/// The entry whose aggregate a group evaluates.
const PIVOT: &str = "LazyFrame.pivot";

/// The methods that make the expression they stand in a window.
const WINDOWS: [&str; 2] = ["Expr.over", "Expr.rolling"];

/// The calls that can leave no column whatever they are given: the selectors of every column, and
/// of every column but some.
const SELECTS_BY_WHAT_IT_LEAVES: [&str; 3] = ["Expr.exclude", "polars.all", "polars.exclude"];

/// The roots that read the element, a column or the number of values, and the functions that
/// aggregate whatever they are given.
const VARYING_ROOTS: [&str; 8] = [
    "polars.col",
    "polars.corr",
    "polars.cov",
    "polars.element",
    "polars.first",
    "polars.last",
    "polars.len",
    "polars.nth",
];

/// The methods that give one value of what they follow, `implode`, `lower_bound` and
/// `upper_bound` apart.
const AGGREGATIONS: [&str; 39] = [
    "Expr.all",
    "Expr.any",
    "Expr.approx_n_unique",
    "Expr.approx_quantile",
    "Expr.arg_max",
    "Expr.arg_min",
    "Expr.bitwise_and",
    "Expr.bitwise_or",
    "Expr.bitwise_xor",
    "Expr.count",
    "Expr.dot",
    "Expr.entropy",
    "Expr.first",
    "Expr.get",
    "Expr.has_nulls",
    "Expr.index_of",
    "Expr.is_empty",
    "Expr.is_sorted",
    "Expr.item",
    "Expr.kurtosis",
    "Expr.last",
    "Expr.len",
    "Expr.max",
    "Expr.max_by",
    "Expr.mean",
    "Expr.median",
    "Expr.min",
    "Expr.min_by",
    "Expr.n_unique",
    "Expr.nan_max",
    "Expr.nan_min",
    "Expr.null_count",
    "Expr.product",
    "Expr.quantile",
    "Expr.skew",
    "Expr.std",
    "Expr.str.join",
    "Expr.sum",
    "Expr.var",
];

/// The methods that drop what they follow.
const BOUNDS: [&str; 2] = ["Expr.lower_bound", "Expr.upper_bound"];

/// The calls that vary only where what they follow and each operand do.
const COMPARISONS: [&str; 9] = [
    "Expr.eq",
    "Expr.eq_missing",
    "Expr.ge",
    "Expr.gt",
    "Expr.is_between",
    "Expr.le",
    "Expr.lt",
    "Expr.ne",
    "Expr.ne_missing",
];

/// The parameters of each call that order a value by expressions, which are no part of the value:
/// Polars takes out a key of one value as it optimizes a plan.
const ORDER_KEYS: [(&str, &[&str]); 4] = [
    ("Expr.bottom_k_by", &["by"]),
    ("Expr.over", &["order_by"]),
    ("Expr.sort_by", &["by", "more_by"]),
    ("Expr.top_k_by", &["by"]),
];

/// The `arguments` of a call of `entry` but its keys that only order a value.
fn without_order_keys(entry: &str, arguments: &Value) -> Value {
    let mut held = arguments.clone();
    let keys = ORDER_KEYS
        .iter()
        .find(|(ordered, _)| *ordered == entry)
        .map_or(&[][..], |(_, keys)| *keys);
    if let Some(given) = held.as_object_mut() {
        given.retain(|name, _| !keys.contains(&name.as_str()));
    }
    held
}

/// Each expression that `value` gives, alone, in a list or in pairs.
fn expressions<'a>(value: &'a Value, found: &mut Vec<&'a Value>) {
    match value {
        Value::Object(map) => match map.get("expression") {
            Some(expression) => found.push(expression),
            None => map.values().for_each(|item| expressions(item, found)),
        },
        Value::Array(items) => items.iter().for_each(|item| expressions(item, found)),
        _ => {}
    }
}

/// Whether each expression that `value` gives surely varies.
fn vary(value: &Value) -> Vec<bool> {
    let mut found = Vec::new();
    expressions(value, &mut found);
    found.into_iter().map(varies).collect()
}

fn entry_of(call: &Value) -> &str {
    call.get("entry")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn arguments_of(call: &Value) -> &Value {
    call.get("arguments").unwrap_or(&Value::Null)
}

/// Whether `arguments` of `polars.nth` name at least one index, each of which Polars refuses
/// where the columns do not have it.
fn names_indices_strictly(arguments: &Value) -> bool {
    let strict = arguments
        .get("strict")
        .and_then(|strict| strict.get("boolean"))
        .and_then(Value::as_bool);
    let indices = arguments
        .get("indices")
        .and_then(|indices| indices.get("list"))
        .and_then(Value::as_array);
    strict != Some(false) && indices.is_some_and(|indices| !indices.is_empty())
}

/// Whether the call of `entry` given `arguments` can leave no column.
fn can_leave_no_column(entry: &str, arguments: &Value) -> bool {
    if SELECTS_BY_WHAT_IT_LEAVES.contains(&entry) {
        return true;
    }
    match entry {
        "polars.nth" => !names_indices_strictly(arguments),
        // Anything but one plain name, several among them.
        "polars.col" => {
            let mut lists = Vec::new();
            bodies::lists_of_names(arguments, &mut lists);
            lists.iter().all(|names| names.is_empty()) || bodies::names_several(arguments)
        }
        // Another call that is given names of columns, as `polars.first` is.
        _ => {
            let mut lists = Vec::new();
            bodies::lists_of_names(arguments, &mut lists);
            lists
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .any(bodies::is_a_pattern)
        }
    }
}

/// Whether Polars can drop a part of `expression` before it evaluates it. A selector that leaves
/// no column, and so a `struct.field` that does not name one field or a `struct.unnest`, takes
/// with it each call that it stands in, up to a function that takes any number of inputs, which
/// is left with the others.
fn can_drop_a_part(expression: &Value) -> bool {
    let mut found = Vec::new();
    range_size::calls(expression, &mut found);
    bodies::reads_unread_fields(expression)
        || found
            .iter()
            .any(|(entry, arguments)| can_leave_no_column(entry, arguments))
}

/// Whether the expression `expression` surely is not constant.
fn varies(expression: &Value) -> bool {
    // What a call that is left would read is not known from the names, whatever aggregates.
    if can_drop_a_part(expression) {
        return false;
    }
    let root = expression.get("root").unwrap_or(&Value::Null);
    let mut known =
        VARYING_ROOTS.contains(&entry_of(root)) || vary(arguments_of(root)).contains(&true);
    let methods = expression
        .get("methods")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for method in methods {
        let entry = entry_of(method);
        // The number of values of a call with a body is that of what it follows. Its body reads
        // the elements of those values, so it says nothing of whether the call varies.
        let given = if BodyKind::of(entry).is_some() {
            Vec::new()
        } else {
            vary(&without_order_keys(entry, arguments_of(method)))
        };
        known = if BOUNDS.contains(&entry) {
            false
        } else if AGGREGATIONS.contains(&entry) {
            true
        } else if COMPARISONS.contains(&entry) {
            known && !given.contains(&false)
        } else {
            known || given.contains(&true)
        };
    }
    known
}

/// Whether the call of one of [`METHODS`] given `arguments` has a body that can be constant.
fn can_be_constant(arguments: &Value) -> bool {
    !vary(arguments).contains(&true)
}

/// Whether `value`, which a group or a window evaluates where `grouped`, holds a constant body
/// that a group or a window evaluates.
fn scan(value: &Value, grouped: bool) -> bool {
    match value {
        Value::Object(map) => {
            if let (Some(root), Some(methods)) = (
                map.get("root"),
                map.get("methods").and_then(Value::as_array),
            ) {
                let grouped = grouped
                    || methods
                        .iter()
                        .any(|method| WINDOWS.contains(&entry_of(method)));
                scan(root, grouped)
                    || methods.iter().any(|method| {
                        let entry = entry_of(method);
                        (grouped
                            && METHODS.contains(&entry)
                            && can_be_constant(arguments_of(method)))
                            || scan(method, grouped || BodyKind::of(entry).is_some())
                    })
            } else if let (Some(call), Some(methods)) = (
                map.get("call"),
                map.get("methods").and_then(Value::as_array),
            ) {
                // A step that groups: what follows the call that groups is evaluated on groups.
                scan(call, grouped) || methods.iter().any(|method| scan(method, true))
            } else if entry_of(value) == PIVOT {
                arguments_of(value).as_object().is_some_and(|given| {
                    given.iter().any(|(name, argument)| {
                        scan(argument, grouped || name == "aggregate_function")
                    })
                })
            } else {
                map.values().any(|item| scan(item, grouped))
            }
        }
        Value::Array(items) => items.iter().any(|item| scan(item, grouped)),
        _ => false,
    }
}

/// Whether `text` may name one of [`METHODS`], which a string that cannot be read is held back
/// for: it holds a name, or a backslash followed by `u`, with which the document reader decodes the
/// name of an entry that this scan cannot.
fn may_name_it(text: &str) -> bool {
    METHODS
        .iter()
        .any(|method| text.contains(method.trim_start_matches("Expr.")))
        || text.contains("\\u")
}

/// Whether a group or a window evaluates a constant body of one of [`METHODS`] in the document
/// `text`. It asks no Polars.
#[must_use]
pub fn is_in_a_group(text: &str) -> bool {
    let (read, unread) = fragments(text);
    (unread && may_name_it(text)) || read.iter().any(|parsed| scan(parsed, false))
}

/// The same for the one step `step`.
#[must_use]
pub fn is_in_a_group_of_step(step: &Step) -> bool {
    match Document::new(vec![step.clone()]) {
        Ok(document) => is_in_a_group(&document.write()),
        Err(_) => may_name_it(&format!("{step:?}")),
    }
}

#[cfg(test)]
#[path = "constant_body/tests.rs"]
mod tests;
