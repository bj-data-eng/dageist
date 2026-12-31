//! The JSON of a step document, so a grid says what a step does and not how it is spelled.

use serde_json::{Value, json};

use crate::bodies::BodyKind;

/// A call of the catalogue entry `entry`.
#[must_use]
pub fn call(entry: &str, arguments: Value) -> Value {
    json!({ "entry": entry, "arguments": arguments })
}

/// An expression argument of `root` and the methods `then` that follow it.
#[must_use]
pub fn expression_from(root: Value, then: Vec<Value>) -> Value {
    json!({ "expression": { "root": root, "methods": then } })
}

/// The expression argument `root` continued with `more` methods after its own.
///
/// # Panics
///
/// When `expression` is not an expression argument.
#[must_use]
pub fn then(mut expression: Value, more: impl IntoIterator<Item = Value>) -> Value {
    let methods = expression["expression"]["methods"]
        .as_array_mut()
        .expect("an expression argument");
    methods.extend(more);
    expression
}

/// The root `polars.col(name)` of an expression.
#[must_use]
pub fn column_call(name: &str) -> Value {
    call("polars.col", json!({ "name": { "columns": [name] } }))
}

/// The expression argument `polars.col(name)`.
#[must_use]
pub fn column(name: &str) -> Value {
    expression_from(column_call(name), Vec::new())
}

/// The expression argument `polars.col(name)` followed by `then`.
#[must_use]
pub fn column_then(name: &str, then: Vec<Value>) -> Value {
    expression_from(column_call(name), then)
}

/// The expression argument `polars.lit(number)`, an integer literal without an explicit dtype.
#[must_use]
pub fn integer_literal(number: i64) -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "integer": number } })),
        Vec::new(),
    )
}

/// The expression argument `polars.lit(number)`, a float literal without an explicit dtype.
#[must_use]
pub fn float_literal(number: f64) -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "float": number } })),
        Vec::new(),
    )
}

/// The expression argument `polars.lit(string)`.
#[must_use]
pub fn string_literal(string: &str) -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "string": string } })),
        Vec::new(),
    )
}

/// The Boolean argument `boolean`.
#[must_use]
pub fn boolean(boolean: bool) -> Value {
    json!({ "boolean": boolean })
}

/// The argument that is the integer `number`, given to a parameter that takes no expression.
#[must_use]
pub fn integer(number: i64) -> Value {
    json!({ "integer": number })
}

/// The argument that is the float `number`, given to a parameter that takes no expression.
#[must_use]
pub fn float(number: f64) -> Value {
    json!({ "float": number })
}

/// The string argument `string`, given to a parameter that takes no expression.
#[must_use]
pub fn string(string: &str) -> Value {
    json!({ "string": string })
}

/// The argument that is one word of a choice.
#[must_use]
pub fn choice(word: &str) -> Value {
    json!({ "choice": word })
}

/// The argument that is the dtype a document writes as `word`.
#[must_use]
pub fn dtype(word: &str) -> Value {
    json!({ "dtype": word })
}

/// The argument that is the pattern `text`.
#[must_use]
pub fn pattern(text: &str) -> Value {
    json!({ "pattern": text })
}

/// The argument that names the columns `names`.
#[must_use]
pub fn columns(names: &[&str]) -> Value {
    json!({ "columns": names })
}

/// A list argument.
#[must_use]
pub fn many(items: Vec<Value>) -> Value {
    json!({ "list": items })
}

/// The `**named_exprs` argument of a step: each name with its expression.
#[must_use]
pub fn named(entries: Vec<(&str, Value)>) -> Value {
    json!({ "pairs": entries
        .into_iter()
        .map(|(name, expression)| json!([{ "columns": [name] }, expression]))
        .collect::<Vec<_>>() })
}

/// The call of `Expr.rolling` over the column `index` with the duration `period`.
#[cfg(test)]
pub(crate) fn rolled(index: &str, period: &str) -> Value {
    call(
        "Expr.rolling",
        json!({ "index_column": columns(&[index]), "period": { "duration": period } }),
    )
}

/// The expression argument `receiver` followed by the call of `entry`, which evaluates `body`, an
/// expression argument, over its elements.
#[cfg(test)]
pub(crate) fn evaluating(receiver: Value, entry: &str, body: Value) -> Value {
    let parameter = if entry == "Expr.list.filter" {
        "predicate"
    } else {
        "expr"
    };
    let mut arguments = json!({});
    arguments[parameter] = body;
    then(receiver, [call(entry, arguments)])
}

/// The call of `Expr.str.split`, whose elements no guard counts.
#[cfg(test)]
pub(crate) fn split() -> Value {
    call("Expr.str.split", json!({ "by": string_literal(",") }))
}

/// The root `polars.element` of an expression, as an expression argument.
#[must_use]
pub fn element() -> Value {
    expression_from(call("polars.element", json!({})), Vec::new())
}

/// A step that calls `entry`.
#[must_use]
pub fn step(id: &str, entry: &str, arguments: Value) -> Value {
    json!({ "id": id, "call": call(entry, arguments) })
}

/// A step that groups by `arguments` and goes on with the calls `then`, the last of which
/// finishes the grouping.
#[must_use]
pub fn grouping(id: &str, arguments: Value, then: Vec<Value>) -> Value {
    json!({ "id": id, "call": call("LazyFrame.group_by", arguments), "methods": then })
}

/// A step that groups by windows: the call of `entry` with `arguments`, and the calls `then`, the
/// last of which finishes the grouping.
#[must_use]
pub fn window_grouping(id: &str, entry: &str, arguments: Value, then: Vec<Value>) -> Value {
    json!({ "id": id, "call": call(entry, arguments), "methods": then })
}

/// The JSON of a document of `steps`.
#[must_use]
pub fn document(steps: Vec<Value>) -> String {
    json!({ "version": 1, "steps": steps }).to_string()
}

/// The most values `extend_constant` is asked to add: Polars builds the column of its count at once
/// and refuses no size first, so a count it can read of more than this asks it for memory that the
/// worker's settings bound and no grid or campaign asks.
pub const MOST_EXTENSION: f64 = 70_000.0;

/// The largest fraction a sample with replacement may be asked.
pub const MOST_SAMPLED_FRACTION: f64 = 3.0;

/// The most samples with replacement one document may hold.
pub const MOST_SAMPLES_WITH_REPLACEMENT: usize = 2;

/// The most times the values they follow that the samples with replacement of one document may
/// draw together: the product of their sizes, each at least 1. It is also the largest value the
/// guard reads as a size.
pub const MOST_GROWTH_OF_SAMPLES: f64 = 16.0;

/// The most values that the product of the sizes of the samples with replacement times the windows
/// of a grouping may come to, which a window samples the values it holds.
pub const MOST_SAMPLED_IN_WINDOWS: f64 = 100_000.0;

/// The words of why a case is not asked: it holds samples with replacement that can draw more than
/// [`MOST_GROWTH_OF_SAMPLES`] times the values they follow, a fraction above
/// [`MOST_SAMPLED_FRACTION`], a size the guard cannot read, or more than
/// [`MOST_SAMPLES_WITH_REPLACEMENT`] of them; or one in a body that runs it too often, or whose
/// runs the guard cannot count.
pub const SAMPLE_NOT_ASKED: &str = "Polars draws a sample with replacement of as many values as it is told at once and refuses no size first, so a document whose samples with replacement can draw more than 16 times the values they follow, a fraction above 3, a size the guard cannot read or a third such sample, or with such a sample in a body that runs too often, follows a receiver that the guard cannot count or stands in a document of several steps, is no cell to run";

/// The most values the ranges for each row of one document, and its ranges and repeats in bodies,
/// may make together, on every row, group, window or run of a body that evaluates them, with the
/// elements that its calls of `cumulative_eval` read.
pub const MOST_RANGE_VALUES: u128 = 100_000;

/// The words of why a case is not asked: it holds a range for each row, a range or a repeat in a
/// body, or a `cumulative_eval`, that can make or read more than [`MOST_RANGE_VALUES`] values, or
/// one whose size the guard cannot read.
pub const RANGE_NOT_ASKED: &str = "Polars makes the list of each row of a range for each row, and reads every prefix of the values for `cumulative_eval`, and refuses no size first, so a document whose ranges for each row can make more than 100,000 values, counted with the ranges and repeats in its bodies and the elements that `cumulative_eval` reads, or have a size the guard cannot read, is no cell to run";

/// The most values, characters or fields that the calls of `repeat_by` of one case may make, as
/// [`repeat_size`](crate::repeat_size) counts them.
pub const MOST_REPEATED_VALUES: u128 = 1_000_000;
/// Why a case that holds a `repeat_by` of more than [`MOST_REPEATED_VALUES`], or that the guard
/// cannot bound, is not asked of Polars.
pub const REPEAT_NOT_ASKED: &str = "Polars makes the list that `repeat_by` gives each row and refuses no size first, so a document whose calls of `repeat_by` can make more than 1,000,000 values, characters or fields, or have a size the guard cannot read, is no cell to run";

/// The most values that the calls of `reshape` with a zero dimension and of `hist` of one case may
/// make, as [`shape_size`](crate::shape_size) counts them: each makes rows that no table holds.
pub const MOST_SHAPED_VALUES: u128 = 10_000;
/// Why a case that holds a `reshape` or a `hist` of more than [`MOST_SHAPED_VALUES`], or that the
/// guard cannot bound, is not asked of Polars.
pub const SHAPE_NOT_ASKED: &str = "Polars makes the rows of a `reshape` with a zero dimension and the bins of a `hist` before it refuses anything, so a document whose calls of them can make more than 10,000 values, or have a size the guard cannot read, is no cell to run";

/// The most windows that `group_by_dynamic` may make in one group, as
/// [`window_size`](crate::window_size) counts them: its in-memory engine reserves memory for that
/// many before it makes the first.
pub const MOST_WINDOWS: u128 = 10_000;

/// The most rows that the windows of one `rolling` or `group_by_dynamic` of a table, or of the
/// calls of `Expr.rolling` of a document, may hold together.
pub const MOST_ROWS_IN_WINDOWS: u128 = 100_000;

/// Why a case that holds a window grouping of more, or one that the guard cannot bound, is not
/// asked of Polars.
pub const WINDOW_NOT_ASKED: &str = "Polars makes the windows of `rolling` and `group_by_dynamic` and reserves memory for them before it refuses anything, and on groups it checks no period of `Expr.rolling`, so a document whose windows can be more than 10,000 in a group, hold more than 100,000 rows together, wrap, have no end or have a size the guard cannot read is no cell to run";

/// The words of why a case is not asked: a group or a window evaluates a constant body of
/// `list.agg`, `arr.agg`, `arr.eval` or `cumulative_eval`, or `cumulative_eval` after what may be a
/// scalar.
pub const CONSTANT_BODY_NOT_ASKED: &str = "Polars evaluates a constant body of `list.agg`, `arr.agg` or `arr.eval` once for each element, and one of `cumulative_eval` once for the whole column, and in a group or a window it can read memory that nothing wrote, panic or end the process, as it can after `cumulative_eval` of a scalar there and of a body that loses its dtype where no prefix is selected, so a document where a group or a window evaluates one, or a call reads such a body, is no cell to run";

/// The first integer that no count of `extend_constant` reads: 2^64, which is cast to null.
pub const PAST_COUNTS: f64 = 18_446_744_073_709_551_616.0;

/// The words of why a case is not asked: it holds a count of `extend_constant` that Polars casts
/// to more than [`MOST_EXTENSION`], written or calculated, over the runs of a body and the groups
/// of a pivot; one that calculates in a group or a window, or holds a body, which no count is
/// worked out for; or one in a body whose runs the guard cannot count.
pub const EXTENSION_NOT_ASKED: &str = "Polars builds a column of the count `extend_constant` adds at once, so a count it reads, or calculates, of more than 70,000 values, added up over the runs of a body and the groups of a pivot, one that calculates in a group or a window or holds a body, or one in a body that follows a receiver that the guard cannot count or stands in a document of several steps, is no cell to run";

/// Whether Polars casts `count` to a count of more than [`MOST_EXTENSION`]. It does for a `count`
/// above that limit and below 2^64, where a float is truncated toward zero. A value of 2^64 or more
/// is cast to null. A negative or NaN `count` is refused before any value is made.
#[must_use]
pub fn is_past_what_is_asked(count: f64) -> bool {
    count > MOST_EXTENSION && count < PAST_COUNTS
}

/// The count of each call of `extend_constant` outside the bodies of lists and arrays in the
/// document `text`, or in the lines of a case, as the argument the document gives it. A call that
/// is inside a count comes before the call whose count it is in, so that each count can be read
/// once those inside it are known to be asked.
#[must_use]
pub fn counts_of_extension(text: &str) -> Vec<Value> {
    fn scan(value: &Value, found: &mut Vec<Value>) {
        match value {
            Value::Object(map) => {
                let entry = map.get("entry").and_then(Value::as_str);
                if entry.is_some_and(|entry| BodyKind::of(entry).is_some()) {
                    return;
                }
                map.values().for_each(|item| scan(item, found));
                if entry == Some("Expr.extend_constant")
                    && let Some(count) = map.get("arguments").and_then(|given| given.get("n"))
                {
                    found.push(count.clone());
                }
            }
            Value::Array(items) => items.iter().for_each(|item| scan(item, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    if text.contains("Expr.extend_constant") {
        for line in text.lines() {
            if let Ok(parsed) = serde_json::from_str::<Value>(line) {
                scan(&parsed, &mut found);
            }
        }
    }
    found
}

/// Every numeric value that `value` writes, a string of one included.
#[must_use]
pub fn numeric_values_written(value: &Value) -> Vec<f64> {
    fn values(value: &Value, found: &mut Vec<f64>) {
        match value {
            Value::Number(number) => found.extend(number.as_f64()),
            Value::String(string) => found.extend(string.trim().parse::<f64>().ok()),
            Value::Array(items) => items.iter().for_each(|item| values(item, found)),
            Value::Object(map) => map.values().for_each(|item| values(item, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    values(value, &mut found);
    found
}

/// Whether the document `text` has a call for which `is` holds of its entry.
fn calls_any(text: &str, is: fn(&str) -> bool) -> bool {
    fn scan(value: &Value, is: fn(&str) -> bool) -> bool {
        match value {
            Value::Object(map) => {
                map.get("entry").and_then(Value::as_str).is_some_and(is)
                    || map.values().any(|item| scan(item, is))
            }
            Value::Array(items) => items.iter().any(|item| scan(item, is)),
            _ => false,
        }
    }
    text.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .any(|parsed| scan(&parsed, is))
}

/// Whether `entry` makes the expressions after it read the rows of a group.
fn is_a_group_by(entry: &str) -> bool {
    entry == "LazyFrame.group_by" || entry.starts_with("LazyGroupBy.")
}

/// Whether `entry` makes an expression read other rows than a `select` does, and than the rows of
/// the groups of a group by: a `pivot`, an `over`, the `element` of a list, a rolling or dynamic
/// group, the windows of `Expr.rolling`.
fn is_another_context(entry: &str) -> bool {
    matches!(
        entry,
        "Expr.over" | "Expr.rolling" | "LazyFrame.pivot" | "polars.element"
    ) || (entry.starts_with("LazyFrame.group_by") && entry != "LazyFrame.group_by")
        || entry.starts_with("LazyFrame.rolling")
}

/// Whether the document `text` calls something that makes an expression read other rows than a
/// `select` does: a group by or a rolling step and the aggregates after it, a `pivot`, an `over`,
/// an `Expr.rolling` or the `element` of a list. A count of `extend_constant` that calls more than
/// a literal is as large as those rows make it.
#[must_use]
pub fn changes_what_a_count_reads(text: &str) -> bool {
    calls_any(text, |entry| {
        is_a_group_by(entry) || is_another_context(entry)
    })
}

/// Whether the document `text` calls something that makes an expression read other rows than a
/// `select` does and than the groups of a group by do.
#[must_use]
pub fn changes_it_beyond_a_group_by(text: &str) -> bool {
    calls_any(text, is_another_context)
}

/// Whether the document `text` calls `join_where`, whose predicates are evaluated on the pairs of
/// rows of two tables, so that a column there is that of either table.
#[must_use]
pub fn reads_two_tables(text: &str) -> bool {
    calls_any(text, |entry| entry == "LazyFrame.join_where")
}

/// Whether the document `text` has more than one step. A count of `extend_constant` is read over
/// the table the document starts from, which only its first step reads: a step after it reads what
/// the steps before it leave, rows filtered or a column changed.
#[must_use]
pub fn has_several_steps(text: &str) -> bool {
    text.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|parsed| parsed.get("steps")?.as_array().map(Vec::len))
        .is_some_and(|steps| steps > 1)
}

/// Whether `value` calls only `polars.lit`, `polars.col` and `Expr.cast`: what it is worth is then
/// a literal it writes or a value of a column, and a cast keeps the size of both, so it is worth
/// the same wherever it stands, in a group or in a window as in a `select`.
#[must_use]
pub fn is_worth_the_same_in_every_context(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get("entry")
                .and_then(Value::as_str)
                .is_none_or(|entry| matches!(entry, "polars.lit" | "polars.col" | "Expr.cast"))
                && map.values().all(is_worth_the_same_in_every_context)
        }
        Value::Array(items) => items.iter().all(is_worth_the_same_in_every_context),
        _ => true,
    }
}

/// Whether `value` calls only `polars.lit`: what it is worth is then what it writes, and no Polars
/// is needed to read it.
#[must_use]
pub fn calls_only_literals(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get("entry")
                .and_then(Value::as_str)
                .is_none_or(|entry| entry == "polars.lit")
                && map.values().all(calls_only_literals)
        }
        Value::Array(items) => items.iter().all(calls_only_literals),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extended_by(count: &Value) -> String {
        let step = json!({ "entry": "Expr.extend_constant", "arguments": { "value": integer_literal(1), "n": count } });
        json!({ "version": 1, "steps": [{ "id": "s", "call": expression_from(column_call("a"), vec![step]) }] })
            .to_string()
    }

    #[test]
    fn the_counts_of_extension_come_inner_first_and_a_literal_elsewhere_is_not_a_count() {
        let inner = extended_by(&integer_literal(3));
        let inner_call = json!({ "entry": "Expr.extend_constant", "arguments": { "value": integer_literal(1), "n": integer_literal(3) } });
        let outer = json!({ "entry": "Expr.extend_constant", "arguments": {
            "value": integer_literal(2), "n": expression_from(column_call("a"), vec![inner_call]) } });
        let text = json!({ "steps": [{ "call": expression_from(column_call("a"), vec![outer]) }] })
            .to_string();
        let counts = counts_of_extension(&text);
        assert_eq!(counts.len(), 2);
        assert_eq!(counts[0], integer_literal(3));
        assert_ne!(counts[1], integer_literal(3));
        assert_eq!(counts_of_extension(&inner), vec![integer_literal(3)]);
        let elsewhere =
            json!({ "entry": "Expr.shift", "arguments": { "n": integer_literal(9_000_000) } });
        let text =
            json!({ "steps": [{ "call": expression_from(column_call("a"), vec![elsewhere]) }] })
                .to_string();
        assert!(counts_of_extension(&text).is_empty());
    }

    #[test]
    fn a_count_is_past_what_is_asked_from_70001_to_below_2_to_the_64() {
        assert!(is_past_what_is_asked(70_001.0));
        assert!(is_past_what_is_asked(i64::MAX as f64));
        assert!(is_past_what_is_asked(4_294_967_295.5));
        assert!(!is_past_what_is_asked(70_000.0));
        assert!(!is_past_what_is_asked(0.0));
        // What Polars cannot cast to a count is refused before any value is made.
        assert!(!is_past_what_is_asked(-9_000_000.0));
        assert!(!is_past_what_is_asked(18_446_744_073_709_551_616.0));
        assert!(!is_past_what_is_asked(f64::MAX));
        assert!(!is_past_what_is_asked(f64::NAN));
    }

    #[test]
    fn a_count_of_literals_columns_and_casts_is_worth_the_same_in_every_context() {
        assert!(is_worth_the_same_in_every_context(&integer_literal(5)));
        assert!(is_worth_the_same_in_every_context(&column("a")));
        assert!(is_worth_the_same_in_every_context(&then(
            column("a"),
            [call("Expr.cast", json!({ "dtype": dtype("Int64") }))]
        )));
        for entry in ["Expr.sum", "Expr.len", "Expr.mul", "Expr.first"] {
            assert!(
                !is_worth_the_same_in_every_context(&then(column("a"), [call(entry, json!({}))])),
                "{entry}"
            );
        }
    }

    #[test]
    fn what_a_count_writes_is_read_without_polars_only_where_it_calls_a_literal_alone() {
        assert!(calls_only_literals(&integer_literal(5)));
        assert!(calls_only_literals(&integer(5)));
        assert!(calls_only_literals(&float_literal(1e19)));
        assert!(!calls_only_literals(&column("a")));
        assert!(!calls_only_literals(&then(
            integer_literal(5),
            [call("Expr.cast", json!({ "dtype": dtype("Int64") }))]
        )));
        assert_eq!(
            numeric_values_written(&string("4294967295")),
            vec![4_294_967_295.0]
        );
        assert_eq!(numeric_values_written(&string("many")), Vec::<f64>::new());
        assert_eq!(
            numeric_values_written(&integer_literal(70_001)),
            vec![70_001.0]
        );
    }
}
