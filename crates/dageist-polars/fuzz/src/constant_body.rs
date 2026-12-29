//! The constant bodies of `list.agg`, which Polars is not asked of in a group or a window.
//!
//! Polars evaluates a scalar elementwise body that reads no column, such as `lit(1)`, once for
//! each element and not once for each row. In a group whose lists are all empty or null, the
//! values then come from memory that nothing wrote, and `lit(1).implode()` there ends the process.
//! So a document is held back where a group or a window evaluates a `list.agg` of such a body:
//! in the aggregates and the predicates of a grouping, in an expression that has `over` or
//! `Expr.rolling`, in the aggregate of a `pivot` and in another body, whose sub-lists or
//! sub-arrays Polars evaluates as groups.
//!
//! # What the guard takes as constant
//!
//! The guard reads names, and takes a body as constant unless it surely is not. A body surely is
//! not where a part that Polars evaluates reads the element, a column or `len`, or aggregates:
//!
//! - a root `element`, `col`, `first`, `last`, `nth`, `all`, `exclude`, `len`, `corr` or `cov`, and
//!   any other function that is given such an expression, make a body vary, and so does a method
//!   that is given one;
//! - an aggregation makes it vary, `implode` apart, which Polars folds with a literal;
//! - `lower_bound` and `upper_bound` drop what they follow;
//! - `and_` and `or_` vary only where each operand does, for Polars folds `x & False` and `x |
//!   True` of a scalar `x` into the literal;
//! - so does a comparison beside `Expr.len` or `Expr.null_count`, which Polars folds where no count
//!   can fail it;
//! - a condition varies where the value of each branch does, and either it has an `otherwise` or
//!   each predicate varies, for Polars drops a branch or a predicate that decides nothing.
//!
//! So the guard holds back some bodies that Polars evaluates for each row, such as `lit(1).sort()`
//! and `int_range(0, 3)`.

use dageist_editor::document::{Document, Step};
use serde_json::Value;

use crate::bodies::BodyKind;
use crate::sample::fragments;

/// The method whose body the guard reads.
const METHOD: &str = "Expr.list.agg";

/// The entry whose aggregate a group evaluates.
const PIVOT: &str = "LazyFrame.pivot";

/// The methods that make the expression they stand in a window.
const WINDOWS: [&str; 2] = ["Expr.over", "Expr.rolling"];

/// The roots that read the element, a column or the number of values, and the functions that
/// aggregate whatever they are given.
const VARYING_ROOTS: [&str; 10] = [
    "polars.all",
    "polars.col",
    "polars.corr",
    "polars.cov",
    "polars.element",
    "polars.exclude",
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

/// The counts whose comparisons Polars folds.
const COUNTS: [&str; 2] = ["Expr.len", "Expr.null_count"];

/// The operators whose result a literal operand can decide.
const BOOLEAN_OPERATORS: [&str; 2] = ["Expr.and_", "Expr.or_"];

const COMPARISONS: [&str; 8] = [
    "Expr.eq",
    "Expr.eq_missing",
    "Expr.ge",
    "Expr.gt",
    "Expr.le",
    "Expr.lt",
    "Expr.ne",
    "Expr.ne_missing",
];

/// What the guard knows of an expression.
#[derive(Debug, Clone, Copy)]
struct Read {
    /// Whether it surely is not constant.
    varies: bool,
    /// Whether it ends in a count of [`COUNTS`], a name apart.
    counts: bool,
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

/// What the guard knows of each expression that `value` gives.
fn read_each(value: &Value) -> Vec<Read> {
    let mut found = Vec::new();
    expressions(value, &mut found);
    found.into_iter().map(read).collect()
}

fn entry_of(call: &Value) -> &str {
    call.get("entry")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn arguments_of(call: &Value) -> &Value {
    call.get("arguments").unwrap_or(&Value::Null)
}

/// What the guard knows of the expression `expression`.
fn read(expression: &Value) -> Read {
    let root = expression.get("root").unwrap_or(&Value::Null);
    let mut methods = expression
        .get("methods")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let entry = entry_of(root);
    let varies = if entry == "polars.when" {
        let (varies, rest) = condition(root, methods);
        methods = rest;
        varies
    } else {
        VARYING_ROOTS.contains(&entry)
            || read_each(arguments_of(root))
                .iter()
                .any(|given| given.varies)
    };
    let mut known = Read {
        varies,
        counts: false,
    };
    for method in methods {
        let entry = entry_of(method);
        let given = read_each(arguments_of(method));
        let each = known.varies && given.iter().all(|given| given.varies);
        let any = known.varies || given.iter().any(|given| given.varies);
        let beside_a_count = known.counts || given.iter().any(|given| given.counts);
        known = if BOUNDS.contains(&entry) {
            Read {
                varies: false,
                counts: false,
            }
        } else if AGGREGATIONS.contains(&entry) {
            Read {
                varies: true,
                counts: COUNTS.contains(&entry),
            }
        } else if BOOLEAN_OPERATORS.contains(&entry)
            || (COMPARISONS.contains(&entry) && beside_a_count)
        {
            Read {
                varies: each,
                counts: false,
            }
        } else {
            Read {
                varies: any,
                counts: known.counts && (entry == "Expr.alias" || entry.starts_with("Expr.name.")),
            }
        };
    }
    known
}

/// Whether the condition of the root `root` and the first of `methods` surely varies, and the
/// methods that follow it.
fn condition<'a>(root: &Value, methods: &'a [Value]) -> (bool, &'a [Value]) {
    let varies = |value: &Value| read_each(value).iter().all(|given| given.varies);
    let mut predicates = varies(arguments_of(root));
    let mut statements = true;
    let mut otherwise = false;
    let mut rest = methods;
    while let Some((method, after)) = rest.split_first() {
        let entry = entry_of(method);
        let of_a_condition = ["When.", "Then.", "ChainedWhen.", "ChainedThen."]
            .iter()
            .any(|of| entry.starts_with(of));
        if !of_a_condition {
            break;
        }
        match arguments_of(method).get("statement") {
            Some(statement) => statements &= varies(statement),
            None => predicates &= varies(arguments_of(method)),
        }
        otherwise |= entry.ends_with(".otherwise");
        rest = after;
    }
    (statements && (otherwise || predicates), rest)
}

/// Whether the call of [`METHOD`] given `arguments` has a body that can be constant.
fn can_be_constant(arguments: &Value) -> bool {
    !read_each(arguments).iter().any(|body| body.varies)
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
                        (grouped && entry == METHOD && can_be_constant(arguments_of(method)))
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

/// Whether `text` may name `list.agg`, which a string that cannot be read is held back for: it
/// holds its name, or a backslash followed by `u`, with which the document reader decodes the name
/// of an entry that this scan cannot.
fn may_name_it(text: &str) -> bool {
    text.contains("list.agg") || text.contains("\\u")
}

/// Whether a group or a window evaluates a constant body of `list.agg` in the document `text`. It
/// asks no Polars.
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
