//! The constant bodies of `list.agg`, `arr.agg`, `arr.eval` and `cumulative_eval`, which Polars is
//! not asked of in a group or a window.
//!
//! Polars evaluates a scalar elementwise body that reads no column, such as `lit(1)`, once for
//! each element and not once for each row. For `list.agg`, in a group whose lists are all empty or
//! null, the values then come from memory that nothing wrote, and `lit(1).implode()` there ends the
//! process. For `arr.agg` and `arr.eval`, Polars panics on the body where an array is not null. For
//! `cumulative_eval` at `min_samples=0`, Polars gives one value of a constant body for the whole
//! column, and on groups it can then read past the end of a buffer. So a document is held back
//! where a group or a window evaluates one of these methods with such a body: in the aggregates and
//! the predicates of a grouping, in an expression that has `over` or `Expr.rolling`, in the
//! aggregate of a `pivot` and in another body, whose sub-lists, sub-arrays or prefixes Polars
//! evaluates as groups. The guard holds `arr.eval` whatever its `as_list` is, and `cumulative_eval`
//! whatever its `min_samples` is: that Polars is right at `min_samples >= 1` is known by reading
//! its source alone.
//!
//! An item of `struct.eval` or `struct.with_fields` makes no body vary: Polars computes what such
//! a call gives from the struct that it follows.
//!
//! An aggregation of a constant gives one value for each sub-list or sub-array, and still one value
//! for the whole column in `cumulative_eval`. So in a body of `cumulative_eval` an aggregation
//! varies only where the value that it follows does, `corr` and `cov` only where an operand does,
//! and the partitions of a window make no body vary.
//!
//! # A scalar before `cumulative_eval`
//!
//! The guard also holds a document where a group or a window evaluates `cumulative_eval` after what
//! may be a scalar. Polars computes a `List` for each group there against the scalar that it plans,
//! and a call after it can read past the end of a buffer. The guard takes a receiver as one that
//! may be a scalar where its root is no column, element or range, or a column in a body, where an
//! aggregation stands after its last `over`, `Expr.rolling` or arithmetic with a column, and for a
//! condition where a value of it may be a scalar.
//!
//! # A body of `cumulative_eval` that can lose its dtype
//!
//! Where no prefix of a group holds `min_samples` values, Polars evaluates the body of
//! `cumulative_eval` on no group, and a body that runs a call on each group, such as `cum_sum` or
//! `rank`, then gives a `Null` column where the plan says another dtype. On groups Polars then
//! panics or reads past the end of a buffer, and what reads the column may too. The guard holds
//! such a call where a group or a window evaluates it, where a call follows it, where it stands in
//! the argument of a call and where another step than a `select` or `with_columns` reads it, unless
//! its body is made of the element, columns, literals and `len()`, of aggregations, arithmetic,
//! comparisons, `sort`, `shift`, casts and names, of conditions and of other such bodies.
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
//! - an aggregation makes it vary, `implode` apart, which Polars folds with a literal, and but in a
//!   body of `cumulative_eval`, as above;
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

/// The method whose body gives one value for the whole column where it is constant, and not one for
/// each prefix.
const CUMULATIVE: &str = "Expr.cumulative_eval";

/// The methods whose bodies the guard reads.
const METHODS: [&str; 4] = ["Expr.arr.agg", "Expr.arr.eval", CUMULATIVE, "Expr.list.agg"];

/// The functions that aggregate whatever they are given, which do not make a body of
/// `cumulative_eval` vary by themselves.
const AGGREGATING_FUNCTIONS: [&str; 2] = ["polars.corr", "polars.cov"];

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

/// The `arguments` of a call of `entry` but its keys that only order a value, and, where an
/// aggregation of a constant gives one value for the column, the partitions of a window.
fn without_order_keys(entry: &str, arguments: &Value, aggregated: Aggregated) -> Value {
    let mut held = arguments.clone();
    let keys = ORDER_KEYS
        .iter()
        .find(|(ordered, _)| *ordered == entry)
        .map_or(&[][..], |(_, keys)| *keys);
    let partitions = aggregated == Aggregated::ForTheColumn && entry == "Expr.over";
    if let Some(given) = held.as_object_mut() {
        given.retain(|name, _| {
            !(keys.contains(&name.as_str())
                || partitions && matches!(name.as_str(), "partition_by" | "more_exprs"))
        });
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

/// What an aggregation of a constant gives in a body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aggregated {
    /// One value for each part, as in a body of a list or an array.
    ForEachPart,
    /// One value for the whole column, as in a body of `cumulative_eval`.
    ForTheColumn,
}

impl Aggregated {
    /// What it gives in the body of the method `entry`.
    fn in_a_body_of(entry: &str) -> Self {
        if entry == CUMULATIVE {
            Self::ForTheColumn
        } else {
            Self::ForEachPart
        }
    }
}

/// Whether each expression that `value` gives surely varies.
fn vary(value: &Value, aggregated: Aggregated) -> Vec<bool> {
    let mut found = Vec::new();
    expressions(value, &mut found);
    found
        .into_iter()
        .map(|expression| varies(expression, aggregated))
        .collect()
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

/// Whether the expression `expression` surely is not constant, where an aggregation of a constant
/// gives `aggregated`.
fn varies(expression: &Value, aggregated: Aggregated) -> bool {
    // What a call that is left would read is not known from the names, whatever aggregates.
    if can_drop_a_part(expression) {
        return false;
    }
    let root = expression.get("root").unwrap_or(&Value::Null);
    let varying_root = VARYING_ROOTS.contains(&entry_of(root))
        && !(aggregated == Aggregated::ForTheColumn
            && AGGREGATING_FUNCTIONS.contains(&entry_of(root)));
    let mut known = varying_root || vary(arguments_of(root), aggregated).contains(&true);
    let methods = expression
        .get("methods")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for method in methods {
        let entry = entry_of(method);
        // The number of values of a call with a body is that of what it follows. Its body reads
        // the elements of those values, so it says nothing of whether the call varies.
        // Polars computes what a struct body gives from the struct that the call follows, and
        // drops an item that no later call reads, so no item makes the value vary.
        let given = if BodyKind::of(entry).is_some() || bodies::STRUCT_BODIES.contains(&entry) {
            Vec::new()
        } else {
            let held = without_order_keys(entry, arguments_of(method), aggregated);
            vary(&held, aggregated)
        };
        known = if BOUNDS.contains(&entry) {
            false
        } else if AGGREGATIONS.contains(&entry) {
            known || aggregated == Aggregated::ForEachPart
        } else if COMPARISONS.contains(&entry) {
            known && !given.contains(&false)
        } else {
            known || given.contains(&true)
        };
    }
    known
}

/// Whether the call of `entry`, one of [`METHODS`], given `arguments` has a body that can be
/// constant.
fn can_be_constant(entry: &str, arguments: &Value) -> bool {
    !vary(arguments, Aggregated::in_a_body_of(entry)).contains(&true)
}

/// Where a value stands for the scan.
#[derive(Debug, Clone, Copy, Default)]
struct Around {
    /// A group or a window evaluates it.
    grouped: bool,
    /// It stands in a body, where a column of the table is the one value of a row.
    in_a_body: bool,
    /// A call reads it, as an argument of an expression or of a step other than `select` and
    /// `with_columns`.
    read: bool,
}

impl Around {
    const fn grouped(self) -> Self {
        Self {
            grouped: true,
            ..self
        }
    }
}

/// The roots that give one value for each row outside a body, `first` and `last` only where
/// they name no column.
const OF_EACH_ROW: [&str; 4] = ["polars.col", "polars.first", "polars.last", "polars.nth"];

/// The roots that give a value for each element or row wherever they stand.
const OF_EACH_VALUE: [&str; 2] = ["polars.element", "polars.int_range"];

/// The calls, beside the aggregations, that keep a body of `cumulative_eval` of its dtype where
/// no prefix is selected.
const KEEPS_ITS_DTYPE: [&str; 33] = [
    "Expr.add",
    "Expr.alias",
    "Expr.and_",
    "Expr.cast",
    "Expr.cumulative_eval",
    "Expr.eq",
    "Expr.eq_missing",
    "Expr.floordiv",
    "Expr.ge",
    "Expr.gt",
    "Expr.implode",
    "Expr.is_not_null",
    "Expr.is_null",
    "Expr.le",
    "Expr.lt",
    "Expr.mod",
    "Expr.mul",
    "Expr.ne",
    "Expr.ne_missing",
    "Expr.not_",
    "Expr.or_",
    "Expr.shift",
    "Expr.sort",
    "Expr.sub",
    "Expr.truediv",
    "Then.otherwise",
    "When.then",
    "polars.col",
    "polars.element",
    "polars.first",
    "polars.len",
    "polars.lit",
    "polars.when",
];

/// The aggregations that give a `Null` column where no prefix of a group is selected, or panic
/// there.
const AGGREGATIONS_THAT_LOSE_A_DTYPE: [&str; 6] = [
    "Expr.approx_n_unique",
    "Expr.approx_quantile",
    "Expr.entropy",
    "Expr.is_sorted",
    "Expr.product",
    "Expr.str.join",
];

/// Whether the body of `cumulative_eval` given `arguments` keeps its dtype where no prefix is
/// selected. A condition keeps it only where its parts are plainly of one kind, as
/// [`are_plainly_of_one_kind`] says. `fill_nan` is a condition, and is none of the calls that keep
/// a dtype.
fn keeps_its_dtype(arguments: &Value) -> bool {
    let mut found = Vec::new();
    range_size::calls(arguments, &mut found);
    found.iter().all(|(entry, _)| {
        KEEPS_ITS_DTYPE.contains(entry)
            || AGGREGATIONS.contains(entry) && !AGGREGATIONS_THAT_LOSE_A_DTYPE.contains(entry)
    }) && !holds_another_condition(arguments)
}

/// Whether `value` holds, at any depth, a condition whose parts are not plainly of one kind, or
/// one with constraints.
fn holds_another_condition(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            let calls = condition_of(value);
            let mut parts = Vec::new();
            for call in &calls {
                expressions(arguments_of(call), &mut parts);
            }
            let constrained = calls
                .iter()
                .any(|call| arguments_of(call).get("constraints").is_some());
            constrained
                || !are_plainly_of_one_kind(&parts)
                || map.values().any(holds_another_condition)
        }
        Value::Array(items) => items.iter().any(holds_another_condition),
        _ => false,
    }
}

/// Whether each of the `parts` of a condition is a bare literal or gives a value for each element,
/// or each is a bare literal or one aggregation of the element.
fn are_plainly_of_one_kind(parts: &[&Value]) -> bool {
    parts
        .iter()
        .all(|part| is_a_bare_literal(part) || is_of_each_element(part))
        || parts
            .iter()
            .all(|part| is_a_bare_literal(part) || is_one_aggregation_of_the_element(part))
}

/// The methods of the expression `value`.
fn methods_of(expression: &Value) -> &[Value] {
    expression
        .get("methods")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
}

/// Whether `expression` is `lit` with no method after it.
fn is_a_bare_literal(expression: &Value) -> bool {
    expression
        .get("root")
        .is_some_and(|root| entry_of(root) == "polars.lit")
        && methods_of(expression).is_empty()
}

/// The methods that give one value for each element of the value that they follow, where each of
/// their arguments does.
const OF_EACH_ELEMENT: [&str; 14] = [
    "Expr.add",
    "Expr.alias",
    "Expr.cast",
    "Expr.eq",
    "Expr.ge",
    "Expr.gt",
    "Expr.is_not_null",
    "Expr.is_null",
    "Expr.le",
    "Expr.lt",
    "Expr.mul",
    "Expr.ne",
    "Expr.sub",
    "Expr.truediv",
];

/// Whether `expression` is the element, followed by methods of [`OF_EACH_ELEMENT`] alone, with
/// arguments that are bare literals or such expressions.
fn is_of_each_element(expression: &Value) -> bool {
    expression.get("root").is_some_and(is_the_element)
        && methods_of(expression).iter().all(|method| {
            let mut given = Vec::new();
            expressions(arguments_of(method), &mut given);
            OF_EACH_ELEMENT.contains(&entry_of(method))
                && given
                    .into_iter()
                    .all(|part| is_a_bare_literal(part) || is_of_each_element(part))
        })
}

/// Whether `expression` is one aggregation of the element, with no argument but bare literals.
fn is_one_aggregation_of_the_element(expression: &Value) -> bool {
    let [method] = methods_of(expression) else {
        return false;
    };
    let mut given = Vec::new();
    expressions(arguments_of(method), &mut given);
    expression.get("root").is_some_and(is_the_element)
        && AGGREGATIONS.contains(&entry_of(method))
        && given.into_iter().all(is_a_bare_literal)
}

/// The calls of the condition at the root of the expression `value`, none where it is none.
fn condition_of(value: &Value) -> Vec<&Value> {
    let Some(root) = value
        .get("root")
        .filter(|root| entry_of(root) == "polars.when")
    else {
        return Vec::new();
    };
    let then = value
        .get("methods")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .take_while(|method| OF_A_CONDITION.contains(&entry_of(method)));
    std::iter::once(root).chain(then).collect()
}

/// The calls that follow `polars.when` in a condition.
const OF_A_CONDITION: [&str; 6] = [
    "ChainedThen.otherwise",
    "ChainedThen.when",
    "ChainedWhen.then",
    "Then.otherwise",
    "Then.when",
    "When.then",
];

/// The methods of arithmetic, which give a value for each row beside a column.
const ARITHMETIC: [&str; 3] = ["Expr.add", "Expr.mul", "Expr.sub"];

/// The names of columns that `call` is given, at any depth of its arguments.
fn names_given(call: &Value) -> Vec<&str> {
    let mut lists = Vec::new();
    bodies::lists_of_names(arguments_of(call), &mut lists);
    lists
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// Whether `call`, a root, is the element of a body: `element()`, `first()`, `nth(0)` or
/// `col("")`.
fn is_the_element(call: &Value) -> bool {
    match entry_of(call) {
        "polars.element" => true,
        "polars.first" => names_given(call).is_empty(),
        "polars.col" => names_given(call) == [""],
        "polars.nth" => {
            arguments_of(call)["indices"]["list"] == serde_json::json!([{ "integer": 0 }])
        }
        _ => false,
    }
}

/// Whether `call`, a root, is `first` or `last` of names, which gives one value of each column
/// that it names and not one for each row.
fn gives_one_value_of_named_columns(call: &Value) -> bool {
    matches!(entry_of(call), "polars.first" | "polars.last") && !names_given(call).is_empty()
}

/// Whether the expression of `root` followed by `methods` may give a scalar, `in_a_body` or not.
/// It reads names alone, and takes what it does not know for one.
fn may_be_a_scalar(root: &Value, methods: &[Value], in_a_body: bool) -> bool {
    let entry = entry_of(root);
    let of_the_root = if entry == "polars.when" {
        methods
            .iter()
            .filter_map(|method| arguments_of(method).get("statement"))
            .any(|statement| may_give_a_scalar(statement, in_a_body))
    } else if OF_EACH_VALUE.contains(&entry) {
        false
    } else if OF_EACH_ROW.contains(&entry) && !gives_one_value_of_named_columns(root) {
        in_a_body && !is_the_element(root)
    } else {
        true
    };
    methods.iter().fold(of_the_root, |scalar, method| {
        let entry = entry_of(method);
        let beside_a_column = ARITHMETIC.contains(&entry)
            && arguments_of(method)
                .get("other")
                .is_some_and(|other| !may_give_a_scalar(other, in_a_body));
        if WINDOWS.contains(&entry) || beside_a_column {
            false
        } else {
            // In a group, `implode` gives a scalar too, a `List` for each group.
            scalar
                || AGGREGATIONS.contains(&entry)
                || BOUNDS.contains(&entry)
                || entry == "Expr.implode"
        }
    })
}

/// Whether the argument `value`, an expression, may give a scalar.
fn may_give_a_scalar(value: &Value, in_a_body: bool) -> bool {
    value.get("expression").is_none_or(|expression| {
        let methods = expression
            .get("methods")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        may_be_a_scalar(
            expression.get("root").unwrap_or(&Value::Null),
            methods,
            in_a_body,
        )
    })
}

/// Whether `value`, which stands `around`, holds a constant body or a scalar before
/// `cumulative_eval` that a group or a window evaluates.
fn scan(value: &Value, around: Around) -> bool {
    match value {
        Value::Object(map) => {
            if let (Some(root), Some(methods)) = (
                map.get("root"),
                map.get("methods").and_then(Value::as_array),
            ) {
                let last_window = methods
                    .iter()
                    .rposition(|method| WINDOWS.contains(&entry_of(method)));
                let outside = around;
                let around = if last_window.is_some() {
                    around.grouped()
                } else {
                    around
                };
                scan(
                    root,
                    Around {
                        read: true,
                        ..around
                    },
                ) || methods.iter().enumerate().any(|(at, method)| {
                    let entry = entry_of(method);
                    // A group evaluates `cumulative_eval` where it holds the expression, or where a
                    // window follows the call.
                    let grouped = outside.grouped || last_window.is_some_and(|last| at < last);
                    let held = if entry == CUMULATIVE {
                        grouped
                            && (can_be_constant(entry, arguments_of(method))
                                || may_be_a_scalar(root, &methods[..at], around.in_a_body))
                    } else {
                        around.grouped
                            && METHODS.contains(&entry)
                            && can_be_constant(entry, arguments_of(method))
                    };
                    let can_lose_its_dtype = entry == CUMULATIVE
                        && (grouped || around.read || at + 1 < methods.len())
                        && !keeps_its_dtype(arguments_of(method));
                    let inside = if BodyKind::of(entry).is_some() {
                        Around {
                            grouped: true,
                            in_a_body: true,
                            read: true,
                        }
                    } else {
                        Around {
                            read: true,
                            ..around
                        }
                    };
                    held || can_lose_its_dtype || scan(method, inside)
                })
            } else if let (Some(call), Some(methods)) = (
                map.get("call"),
                map.get("methods").and_then(Value::as_array),
            ) {
                // A step that groups: what follows the call that groups is evaluated on groups.
                scan(call, around) || methods.iter().any(|method| scan(method, around.grouped()))
            } else if entry_of(value) == PIVOT {
                arguments_of(value).as_object().is_some_and(|given| {
                    given.iter().any(|(name, argument)| {
                        let inside = if name == "aggregate_function" {
                            around.grouped()
                        } else {
                            around
                        };
                        scan(argument, inside)
                    })
                })
            } else {
                // What another step than these reads of an expression, it reads as its argument.
                let entry = entry_of(value);
                let around = Around {
                    read: around.read
                        || entry.starts_with("LazyFrame.")
                            && !matches!(entry, "LazyFrame.select" | "LazyFrame.with_columns"),
                    ..around
                };
                map.values().any(|item| scan(item, around))
            }
        }
        Value::Array(items) => items.iter().any(|item| scan(item, around)),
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

/// Whether a group or a window evaluates a constant body of one of [`METHODS`], or
/// `cumulative_eval` after what may be a scalar, in the document `text`. It asks no Polars.
#[must_use]
pub fn is_in_a_group(text: &str) -> bool {
    let (read, unread) = fragments(text);
    (unread && may_name_it(text)) || read.iter().any(|parsed| scan(parsed, Around::default()))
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
