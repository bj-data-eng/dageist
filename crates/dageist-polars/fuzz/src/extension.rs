//! The count of `extend_constant`, read before Polars is asked of a case that holds it.
//!
//! Polars builds the column that `extend_constant` gives at once, from the count it is given, and
//! asks no size of it first: a count of billions asks for memory the machine does not have. The
//! count is an expression, so each count of a document is read here, before the case is asked, and
//! the case is held back where any of these holds:
//!
//! - the document has windows that [`window_size`](crate::window_size) cannot count, whatever the
//!   count is;
//! - a call stands in a body of a list, an array or a cumulative evaluation, or in the aggregate of
//!   a `pivot`, which each group evaluates, and, times the runs of the body
//!   ([`bodies`](crate::bodies)), the evaluations of [`range_size::evaluations`] and the windows,
//!   its count is more than [`doc::MOST_EXTENSION`];
//! - such a call has a count that writes no number and that the guard of `repeat_by` does not read,
//!   or one of more than literals in a document of several steps, or stands in a body behind a
//!   receiver that the guards cannot count or in a body of a document of several steps;
//! - a count holds such a body, which Polars is not asked of;
//! - the count writes a numeric value that Polars reads as a count `n`, where
//!   [`doc::MOST_EXTENSION`] `< n < 2^64`, or where `n` times the windows of a grouping and of the
//!   calls of `Expr.rolling` of the document is past [`doc::MOST_EXTENSION`], whatever else the
//!   count does with the value. The written value holds the case back, both in a count that calls
//!   only `polars.lit` and in one that calls more;
//! - the count calls more than `polars.lit`, and the step is a `join_where`
//!   ([`doc::reads_two_tables`]), whose predicates are evaluated on the pairs of rows of two
//!   tables, which no count is worked out for;
//! - the count calls more than `polars.lit`, and the document has more than one step
//!   ([`doc::has_several_steps`]). The count is read over the table the document starts from, which
//!   only its first step reads: a step after it reads what the steps before it leave, rows filtered
//!   or a column changed, which no count is worked out for, so the case is held back, whatever the
//!   value of the count would be. The harness asks documents of one step; this holds the guard
//!   where it is asked of more;
//! - the count calls more than `polars.lit`, `polars.col` and `Expr.cast`, and the document has a
//!   call that makes an expression read other rows than a `select` does
//!   ([`doc::changes_what_a_count_reads`]). Its value is that of the rows of a group or a window,
//!   as a sum or a length is, which a `select` does not give. Where the document is a group by
//!   alone, and the keys call no `extend_constant`, the count is read where it stands: Polars is
//!   asked what it is in the aggregate of the same group by, one value per group, and the case is
//!   held back if one is past the bound. Anywhere else, in an `over`, a `pivot`, the `element` of a
//!   list, a rolling or dynamic group, beside an `Expr.rolling`, or beside keys that call
//!   `extend_constant`, no count is worked out and the case is held back, whatever the value of the
//!   count would be. A count of a literal, a column and a cast is worth the same wherever it stands
//!   ([`doc::is_worth_the_same_in_every_context`]) and is read as the next item says;
//! - the count calls more than `polars.lit`, is held back by no item above, and Polars, asked what
//!   it is alone in a `select` of the same rows, gives a value of more than that.
//!
//! Where the count itself holds a call of `extend_constant`, that call is read first, so that no
//! count is asked beyond what is already known to be asked. A count that Polars refuses, or panics
//! on, alone in a `select` is no count it can read: it stops before the column is made, as it does
//! in the case, and the case is asked. A count that is held back is no cell to run, and `Case`
//! makes it unbuildable.
//!
//! A count in the join keys of another table, one that a connection gives the step, is read by no
//! item above: it is safe only because the walk refuses an `extend_constant` in a join key.

use std::panic::{AssertUnwindSafe, catch_unwind};

use dageist_editor::document::Document;
use polars::chunked_array::cast::CastOptions;
use polars::prelude::{DataFrame, DataType, Series};
use serde_json::{Value, json};

use crate::ask::{self, Connected, Named};
use crate::bodies::{self, BodyKind};
use crate::doc::{
    MOST_EXTENSION, PAST_COUNTS, calls_only_literals, changes_it_beyond_a_group_by,
    changes_what_a_count_reads, counts_of_extension, has_several_steps, is_past_what_is_asked,
    is_worth_the_same_in_every_context, many, numeric_values_written, reads_two_tables, step,
};
use crate::range_size::{self, DYNAMIC_GROUPS, MANY_EVALUATIONS, Tables};
use crate::sample::{connected_names, fragments};
use crate::{doc, panics, window_size};

/// Why a case is held back for the count of an `extend_constant` it holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Held {
    /// The count is a numeric value, written or calculated, that Polars reads as more than
    /// [`doc::MOST_EXTENSION`] values.
    Past(f64),
    /// The count calls more than a literal where the rows it reads are those of a window or a
    /// pivot, or of a group by whose keys call `extend_constant`, or those a step leaves after the
    /// first of a document of several, which no count is worked out for.
    InAContext,
}

/// Why the first count of `extend_constant` in the document `text` holds the case back, where one
/// does, reading the rows of `working` with `connected` as what the step is given; `None` where
/// none does and the case is asked. It is exact for a document of one step: in a document of
/// several, a count that calls more than `polars.lit` reads the rows that the steps before it
/// leave, which are not `working`, and holds the case back.
#[must_use]
pub fn past_what_is_asked(
    text: &str,
    working: &DataFrame,
    connected: Connected<'_>,
) -> Option<Held> {
    let windows = windows_of(text, working, connected);
    if let Some(held) = past_over_runs(text, working, connected, windows) {
        return Some(held);
    }
    counts_of_extension(text).into_iter().find_map(|count| {
        // A count that holds a body is not asked of Polars: it can hold a constant body of
        // `list.agg`, and ranges that no other guard has read yet.
        if holds_a_body(&count) {
            return Some(Held::InAContext);
        }
        // The count is asked once in each window of a grouping.
        let Some(windows) = windows else {
            return Some(Held::InAContext);
        };
        if let Some(number) = numeric_values_written(&count)
            .into_iter()
            .find(|number| is_past_in_windows(*number, windows))
        {
            Some(Held::Past(number))
        } else if calls_only_literals(&count) {
            None
        } else if has_several_steps(text) || reads_two_tables(text) {
            Some(Held::InAContext)
        } else if !changes_what_a_count_reads(text) || is_worth_the_same_in_every_context(&count) {
            calculated(&select_of(&count), working, connected).map(Held::Past)
        } else if let Some(group) = a_group_by_of_counts(text) {
            calculated(&aggregate_of(&group, &count), working, connected).map(Held::Past)
        } else {
            Some(Held::InAContext)
        }
    })
}

/// Why a count of an `extend_constant` in a body of the document `text`, or in the aggregate of
/// a `pivot`, holds the case back, where one does. The count is read from the document and the
/// tables, as the count of `repeat_by` is, and Polars is not asked of it: it is added once for
/// each evaluation in each run of the body and each window, as [`bodies`](crate::bodies) and
/// [`range_size::evaluations`] count them.
fn past_over_runs(
    text: &str,
    working: &DataFrame,
    connected: Connected<'_>,
    windows: Option<f64>,
) -> Option<Held> {
    let (read, _) = fragments(text);
    let mut others = Vec::new();
    let mut lists = Vec::new();
    for name in connected_names(text) {
        match catch_unwind(AssertUnwindSafe(|| connected.named(&name))) {
            Ok(Some(Named::Table(table))) => others.push(table),
            Ok(Some(Named::List(list))) => lists.push(list),
            _ => {}
        }
    }
    let tables: Vec<&DataFrame> = std::iter::once(working).chain(&others).collect();
    let lists: Vec<&Series> = lists.iter().collect();
    let mut found = Vec::new();
    read.iter()
        .for_each(|parsed| range_size::calls(parsed, &mut found));
    let sizes = Tables::of(&tables, &lists).paired(&found);
    let evaluations =
        range_size::evaluations(&found, &sizes, &[&MANY_EVALUATIONS, &DYNAMIC_GROUPS]);
    bodies::placed(&read, sizes)
        .iter()
        .filter(|call| {
            (call.in_a_body || call.in_an_aggregate_of_a_pivot)
                && call.entry == "Expr.extend_constant"
        })
        .find_map(|call| {
            let made = call.arguments.get("n").and_then(|n| {
                // What the calls before a body leave is not what the tables hold.
                let runs = call
                    .runs
                    .filter(|_| !(call.in_a_body && has_several_steps(text)))?;
                let literals = calls_only_literals(n);
                let read = range_size::count(n, &call.tables(sizes))
                    .filter(|_| literals || !has_several_steps(text));
                // A string that writes a number is a count to Polars, which the tables give no
                // size for.
                let written = literals.then(|| largest_written(n)).flatten();
                let count = read.into_iter().chain(written).max()?;
                Some(count.saturating_mul(evaluations).saturating_mul(runs.times))
            });
            let (Some(made), Some(windows)) = (made, windows) else {
                return Some(Held::InAContext);
            };
            let made = made as f64 * windows;
            (made > MOST_EXTENSION).then_some(Held::Past(made))
        })
}

/// The largest number that `count`, which calls only literals, writes, a string of one included,
/// or `None` where it writes none.
fn largest_written(count: &Value) -> Option<u128> {
    numeric_values_written(count)
        .into_iter()
        .reduce(f64::max)
        .map(|number| number as u128)
}

/// Whether `value` holds a body of a list, an array or a cumulative evaluation.
fn holds_a_body(value: &Value) -> bool {
    let mut found = Vec::new();
    range_size::calls(value, &mut found);
    found.iter().any(|(entry, _)| BodyKind::of(entry).is_some())
}

/// The windows of the document `text` on `working` and on the tables that `connected` gives it, as
/// [`window_size`](crate::window_size) counts them: 1 where it has none.
fn windows_of(text: &str, working: &DataFrame, connected: Connected<'_>) -> Option<f64> {
    let (read, _) = fragments(text);
    // The windows of an `Expr.rolling` in a predicate or a key can be those of another table.
    let others: Vec<DataFrame> = connected_names(text)
        .iter()
        .filter_map(
            |name| match catch_unwind(AssertUnwindSafe(|| connected.named(name))) {
                Ok(Some(Named::Table(table))) => Some(table),
                _ => None,
            },
        )
        .collect();
    let tables: Vec<&DataFrame> = std::iter::once(working).chain(&others).collect();
    window_size::windows(&read, &tables).map(|windows| windows as f64)
}

/// Whether the count `number`, asked once in each of `windows` windows, is past what is asked.
fn is_past_in_windows(number: f64, windows: f64) -> bool {
    is_past_what_is_asked(number) || (number < PAST_COUNTS && number * windows > MOST_EXTENSION)
}

/// The document that asks what `count` is alone in a `select`.
fn select_of(count: &Value) -> String {
    doc::document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "exprs": many(vec![count.clone()]) }),
    )])
}

/// The arguments of the group by that the document `text` is, where its step is a group by and it
/// calls no other method that makes an expression read other rows, and the keys call no
/// `extend_constant`, so that the group by can be asked without one: the one context in which a
/// count that stands in the aggregates can be resolved as the aggregates read it.
fn a_group_by_of_counts(text: &str) -> Option<Value> {
    if changes_it_beyond_a_group_by(text) {
        return None;
    }
    let parsed: Value = text.lines().find_map(|line| {
        serde_json::from_str::<Value>(line)
            .ok()
            .filter(|v| v.get("steps").is_some())
    })?;
    let call = parsed.get("steps")?.get(0)?.get("call")?;
    if call.get("entry")?.as_str()? != "LazyFrame.group_by" {
        return None;
    }
    let arguments = call.get("arguments")?;
    (!arguments.to_string().contains("Expr.extend_constant")).then(|| arguments.clone())
}

/// The document that asks what `count` is in the aggregate of the group by `group`, once for each
/// group.
fn aggregate_of(group: &Value, count: &Value) -> String {
    doc::document(vec![doc::grouping(
        "s",
        group.clone(),
        vec![doc::call(
            "LazyGroupBy.agg",
            json!({ "named_aggs": doc::named(vec![("count", count.clone())]) }),
        )],
    )])
}

/// The first value that Polars gives to the document `text`, which asks what a count is, that it
/// reads as more than the count that is asked, where it runs on `working`.
fn calculated(text: &str, working: &DataFrame, connected: Connected<'_>) -> Option<f64> {
    let document = Document::read(text, crate::asked_policy()).ok()?;
    let rows = panics::watch(|| ask::collect(&document.steps()[0], 0, working, connected, 100))
        .ok()?
        .ok()?;
    let series = rows.columns().last()?.as_materialized_series().clone();
    let values: Vec<f64> = if series.dtype() == &DataType::String {
        series
            .str()
            .ok()?
            .iter()
            .flatten()
            .filter_map(|text| text.trim().parse::<f64>().ok())
            .collect()
    } else {
        let floats = series
            .cast_with_options(&DataType::Float64, CastOptions::NonStrict)
            .ok()?;
        floats.f64().ok()?.iter().flatten().collect()
    };
    values
        .into_iter()
        .find(|value| is_past_what_is_asked(*value))
}

#[cfg(test)]
mod tests {
    use polars::prelude::{IntoLazy, NamedFrom, df, lit};

    use super::*;
    use crate::doc::{
        call, column, column_call, dtype, element, evaluating, expression_from, float_literal,
        integer_literal, named, rolled, split, string, then,
    };

    /// `a.extend_constant(value, n = count)` in a `select`.
    fn extended(value: Value, count: Value) -> Value {
        call(
            "Expr.extend_constant",
            json!({ "value": value, "n": count }),
        )
    }

    fn selecting(method: Value) -> String {
        doc::document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(column_call("a"), vec![method])]) }),
        )])
    }

    /// The same, in the aggregate of a group by the column `n`.
    fn grouping(method: Value) -> String {
        doc::document(vec![doc::grouping(
            "s",
            json!({ "by": many(vec![column("n")]) }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "named_aggs": named(vec![(
                    "out",
                    expression_from(column_call("a"), vec![method]),
                )]) }),
            )],
        )])
    }

    /// `number` cast to `Int64`, times `by`: a count that calculates.
    fn product(number: i64, by: i64) -> Value {
        expression_from(
            call("polars.lit", json!({ "value": { "integer": number } })),
            vec![
                call("Expr.cast", json!({ "dtype": dtype("Int64") })),
                call("Expr.mul", json!({ "other": integer_literal(by) })),
            ],
        )
    }

    /// `1` cast to `Int64`, the value that a call of `extend_constant` adds.
    fn one() -> Value {
        expression_from(
            call("polars.lit", json!({ "value": { "integer": 1 } })),
            vec![call("Expr.cast", json!({ "dtype": dtype("Int64") }))],
        )
    }

    /// `((a - 2) * by).sum()`: `0` in a plain `select` of the table below, whose `a` is 1, 2 and 3,
    /// and `-by`, `0` and `by` in the three groups of a group by its `n`.
    fn sum_of_the_difference(by: i64) -> Value {
        expression_from(
            column_call("a"),
            vec![
                call("Expr.sub", json!({ "other": integer_literal(2) })),
                call("Expr.mul", json!({ "other": integer_literal(by) })),
                call("Expr.sum", json!({})),
            ],
        )
    }

    /// `(((a - 2) * 300).sum()).pow(2)`, which writes no numeric value past 70,000: `0` in a
    /// `select` and 90,000 in a group.
    fn square_of_the_sum() -> Value {
        then_pow(sum_of_the_difference(300))
    }

    fn then_pow(count: Value) -> Value {
        doc::then(
            count,
            [call("Expr.pow", json!({ "exponent": integer_literal(2) }))],
        )
    }

    fn table() -> DataFrame {
        df!("a" => [1_i64, 2, 3], "n" => ["x", "y", "z"]).expect("a table")
    }

    fn asked(text: &str) -> Option<Held> {
        past_what_is_asked(text, &table(), Connected::tables(&|_| None))
    }

    #[test]
    fn a_count_that_calculates_is_read_before_polars_is_asked_for_the_values() {
        // 60,000 times 60,000 is 3.6 billion values, which no numeric value written in the count
        // shows.
        let text = selecting(extended(one(), product(60_000, 60_000)));
        assert_eq!(asked(&text), Some(Held::Past(3.6e9)));
        // The same count made of numeric values that are no more than the count that is asked.
        assert_eq!(
            asked(&selecting(extended(integer_literal(1), product(300, 200)))),
            None
        );
        // A count that calculates a string of digits, which Polars reads as a count: "6" padded
        // with zeros to eight characters is "60000000", and no numeric value written in it is past
        // the bound.
        let digits = expression_from(
            call("polars.lit", json!({ "value": { "string": "6" } })),
            vec![call(
                "Expr.str.pad_end",
                json!({ "length": integer_literal(8), "fill_char": string("0") }),
            )],
        );
        assert_eq!(
            asked(&selecting(extended(one(), digits))),
            Some(Held::Past(60_000_000.0))
        );
        // A count written plainly, with no Polars to read it, and one that cannot be a count.
        assert_eq!(
            asked(&selecting(extended(
                integer_literal(1),
                integer_literal(70_001)
            ))),
            Some(Held::Past(70_001.0))
        );
        assert_eq!(
            asked(&selecting(extended(
                integer_literal(1),
                integer_literal(70_000)
            ))),
            None
        );
        assert_eq!(
            asked(&selecting(extended(
                integer_literal(1),
                product(-60_000, 60_000)
            ))),
            None
        );
    }

    #[test]
    fn a_count_that_depends_on_its_group_or_window_is_read_in_its_context_or_held_back() {
        // A count that writes a numeric value past the bound is held back where it stands: `a - 2`
        // is `-1`, `0` and `1` in a `select` and one of the two groups' sums times a
        // billion.
        let writes = grouping(extended(one(), sum_of_the_difference(1_000_000_000)));
        assert_eq!(asked(&writes), Some(Held::Past(1e9)));
        // One that writes no such value is read where it stands: it is `0` in a `select` of the
        // table, and 90,000 values in each of two groups, which the group by is asked for.
        assert_eq!(
            asked(&selecting(extended(one(), square_of_the_sum()))),
            None
        );
        let in_a_group = grouping(extended(one(), square_of_the_sum()));
        assert_eq!(asked(&in_a_group), Some(Held::Past(90_000.0)));
        // Beside keys that call `extend_constant` the group by cannot be asked without one, so the
        // count is held back.
        let by_a_key_that_extends = doc::document(vec![doc::grouping(
            "s",
            json!({ "by": many(vec![expression_from(
                column_call("n"),
                vec![extended(one(), integer_literal(2))],
            )]) }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "named_aggs": named(vec![(
                    "out",
                    expression_from(column_call("a"), vec![extended(one(), square_of_the_sum())]),
                )]) }),
            )],
        )]);
        assert_eq!(asked(&by_a_key_that_extends), Some(Held::InAContext));
        // So is a count in a window.
        let over = doc::document(vec![doc::step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(
                column_call("a"),
                vec![
                    extended(one(), square_of_the_sum()),
                    call("Expr.over", json!({ "partition_by": many(vec![column("n")]) })),
                ],
            )]) }),
        )]);
        assert_eq!(asked(&over), Some(Held::InAContext));
        // A count that calls only a literal needs no rows, and is read where it stands; a count of
        // a column and a cast is worth what the column's values are in any group.
        assert_eq!(
            asked(&grouping(extended(one(), integer_literal(60_000)))),
            None
        );
        let cast_column = doc::then(
            column("a"),
            [call("Expr.cast", json!({ "dtype": dtype("Int64") }))],
        );
        assert_eq!(asked(&grouping(extended(one(), cast_column))), None);
    }

    #[test]
    fn a_count_in_a_document_of_several_steps_is_held_back_where_it_is_read_over_the_table() {
        // Keep the rows that `a` is 3 in, then the same count as above: the square of the sum is
        // `0` over the table in a `select` and 90,000 over the one row the first step leaves.
        let keeping = doc::step(
            "k",
            "LazyFrame.filter",
            json!({ "predicates": many(vec![doc::then(
                column("a"),
                [call("Expr.gt", json!({ "other": integer_literal(2) }))],
            )]) }),
        );
        let selected = |count: Value| {
            doc::step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![expression_from(column_call("a"), vec![extended(one(), count)])]) }),
            )
        };
        let after_a_filter = |count: Value| doc::document(vec![keeping.clone(), selected(count)]);
        assert_eq!(
            asked(&doc::document(vec![selected(square_of_the_sum())])),
            None
        );
        assert_eq!(
            asked(&after_a_filter(square_of_the_sum())),
            Some(Held::InAContext)
        );
        // A count of a literal is worth what it writes after any step, and one it writes past the
        // bound is held back for the written value.
        assert_eq!(asked(&after_a_filter(integer_literal(60_000))), None);
        assert_eq!(
            asked(&after_a_filter(integer_literal(70_001))),
            Some(Held::Past(70_001.0))
        );
        // A column is what an earlier step leaves of it, so it is held back too.
        assert_eq!(asked(&after_a_filter(column("a"))), Some(Held::InAContext));
    }

    #[test]
    fn a_count_in_a_predicate_of_join_where_is_read_over_neither_table_alone() {
        // A predicate is evaluated on the pairs of rows of two tables, so a count that reads a
        // column, of either table, or sums one is not what a `select` of the first table gives.
        let joining = |count: Value| {
            doc::document(vec![doc::step(
                "s",
                "LazyFrame.join_where",
                json!({
                    "other": { "table": "other" },
                    "predicates": many(vec![expression_from(column_call("a"), vec![extended(one(), count)])]),
                }),
            )])
        };
        assert_eq!(
            asked(&joining(sum_of_the_difference(300))),
            Some(Held::InAContext)
        );
        assert_eq!(asked(&joining(column("b"))), Some(Held::InAContext));
        // A count of literals alone is worth what it writes wherever it stands.
        assert_eq!(asked(&joining(integer_literal(60_000))), None);
        assert_eq!(
            asked(&joining(integer_literal(70_001))),
            Some(Held::Past(70_001.0))
        );
    }

    #[test]
    fn what_changes_what_a_count_reads_is_a_group_a_pivot_a_window_or_an_element() {
        assert!(changes_what_a_count_reads(&grouping(extended(
            one(),
            integer_literal(1)
        ))));
        for entry in [
            "Expr.over",
            "LazyFrame.pivot",
            "polars.element",
            "LazyFrame.rolling",
        ] {
            let text = doc::document(vec![doc::step("s", entry, json!({}))]);
            assert!(changes_what_a_count_reads(&text), "{entry}");
        }
        assert!(!changes_what_a_count_reads(&selecting(extended(
            one(),
            integer_literal(1)
        ))));
    }

    #[test]
    fn a_count_that_holds_a_call_of_extend_constant_is_read_after_that_call() {
        // The count of the outer call is the last value of a column that the inner call extends,
        // and the inner call extends it by 90,000: that is the count that is past what is asked,
        // and the outer count, which is 80,000,000, is never worked out.
        let inner = expression_from(
            column_call("a"),
            vec![
                extended(
                    expression_from(
                        call("polars.lit", json!({ "value": { "integer": 80_000_000 } })),
                        Vec::new(),
                    ),
                    product(300, 300),
                ),
                call("Expr.last", json!({})),
            ],
        );
        assert_eq!(
            asked(&selecting(extended(integer_literal(1), inner))),
            Some(Held::Past(90_000.0))
        );
        // An inner call that is asked, and an outer count that its value makes past what is asked,
        // which the count calculates and no numeric value written in it shows.
        let inner = expression_from(
            column_call("a"),
            vec![
                extended(product(300, 400), integer_literal(3)),
                call("Expr.last", json!({})),
            ],
        );
        assert_eq!(
            asked(&selecting(extended(integer_literal(1), inner))),
            Some(Held::Past(120_000.0))
        );
    }

    #[test]
    fn the_walk_allows_a_count_that_depends_on_its_group_and_the_case_is_not_made() {
        use dageist_engine_contract::Inputs;
        use dageist_polars::polars_types::from_polars_schema;

        use crate::judge::{Case, Connections};
        for count in [sum_of_the_difference(1_000_000_000), square_of_the_sum()] {
            let text = grouping(extended(one(), count.clone()));
            let document = Document::read(&text, crate::asked_policy()).expect("a document");
            let walked = crate::with_engine(|context| {
                document.steps()[0].walk(
                    0,
                    &from_polars_schema(table().schema()),
                    &Inputs::new().facts(context.engine, context.request),
                    context.questions(),
                )
            })
            .expect("a walk");
            assert!(walked.refusal().is_none(), "the walk allows {text}");
            let made = Case::of_grouping(
                json!({ "by": many(vec![column("n")]) }),
                vec![call(
                    "LazyGroupBy.agg",
                    json!({ "named_aggs": named(vec![(
                        "out",
                        expression_from(column_call("a"), vec![extended(one(), count)]),
                    )]) }),
                )],
                table(),
                Connections::new(),
            );
            assert_eq!(made.err().as_deref(), Some(doc::EXTENSION_NOT_ASKED));
        }
    }

    #[test]
    fn a_count_in_a_window_grouping_is_read_once_for_each_window() {
        let asked = |table: &DataFrame, entry: &str, length: (&str, &str), count: i64| {
            let item = expression_from(
                column_call("i"),
                vec![extended(one(), integer_literal(count))],
            );
            let mut arguments = json!({ "index_column": { "columns": ["i"] } });
            arguments[length.0] = json!({ "duration": length.1 });
            let then = vec![call("LazyGroupBy.agg", json!({ "aggs": many(vec![item]) }))];
            let text = doc::document(vec![
                json!({ "id": "s", "call": call(entry, arguments), "methods": then }),
            ]);
            past_what_is_asked(&text, table, Connected::tables(&|_| None))
        };
        // `i` spans 100, so `every` of 10i makes 13 windows: 5,384 values in each are 69,992, and
        // 5,385 are 70,005.
        let spread = df!("i" => [0_i64, 1, 100]).expect("a table");
        let dynamic = "LazyFrame.group_by_dynamic";
        assert_eq!(asked(&spread, dynamic, ("every", "10i"), 5_384), None);
        assert_eq!(
            asked(&spread, dynamic, ("every", "10i"), 5_385),
            Some(Held::Past(5_385.0))
        );
        assert_eq!(
            asked(&spread, dynamic, ("every", "0i"), 1),
            Some(Held::InAContext)
        );
        // `rolling` has a window for each row: 316 rows of 221 values are 69,836, and of 222 are
        // 70,152.
        let rows = df!("i" => (0..316_i64).collect::<Vec<_>>()).expect("a table");
        let rolling = "LazyFrame.rolling";
        assert_eq!(asked(&rows, rolling, ("period", "1i"), 221), None);
        assert_eq!(
            asked(&rows, rolling, ("period", "1i"), 222),
            Some(Held::Past(222.0))
        );
    }

    /// `rows` rows of the column `a`, which counts them.
    fn counting(rows: i64) -> DataFrame {
        df!("a" => (0..rows).collect::<Vec<_>>()).expect("a table")
    }

    /// Whether the guard holds the items on `rows` rows: `a.extend_constant(1, n=count)` followed
    /// by `methods`, and each of `beside`.
    fn held_in_windows(count: Value, methods: Vec<Value>, beside: Vec<Value>, rows: i64) -> bool {
        let mut extending = vec![extended(one(), count)];
        extending.extend(methods);
        let mut items = vec![expression_from(column_call("a"), extending)];
        items.extend(beside);
        let text = doc::document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(items) }),
        )]);
        past_what_is_asked(&text, &counting(rows), Connected::tables(&|_| None)).is_some()
    }

    #[test]
    fn a_count_in_the_receiver_of_an_expression_rolling_is_read_once_for_each_window() {
        // 1,000 values in each of 70 windows are 70,000.
        let once = |rows| {
            held_in_windows(
                integer_literal(1_000),
                vec![rolled("a", "1i")],
                Vec::new(),
                rows,
            )
        };
        assert!(!once(70));
        assert!(once(71));
        // Nested windows multiply: 100 values in 25 + 25^2 = 650 windows, and in 702 of 26 rows.
        let nested = |rows| {
            let methods = vec![rolled("a", "1i"), rolled("a", "1i")];
            held_in_windows(integer_literal(100), methods, Vec::new(), rows)
        };
        assert!(!nested(25));
        assert!(nested(26));
        // Windows beside each other add.
        let beside = |rows| {
            let other = expression_from(column_call("a"), vec![rolled("a", "1i")]);
            held_in_windows(
                integer_literal(1_000),
                vec![rolled("a", "1i")],
                vec![other],
                rows,
            )
        };
        assert!(!beside(35));
        assert!(beside(36));
    }

    #[test]
    fn a_count_in_an_expression_rolling_in_a_rolling_step_is_read_in_both_windows() {
        // 100 values in 26^2 = 676 windows are 67,600, and in 729 of 27 rows are 72,900.
        let text = doc::document(vec![doc::window_grouping(
            "s",
            "LazyFrame.rolling",
            json!({ "index_column": { "columns": ["a"] }, "period": { "duration": "1i" } }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "aggs": many(vec![expression_from(
                    column_call("a"),
                    vec![extended(one(), integer_literal(100)), rolled("a", "1i")],
                )]) }),
            )],
        )]);
        let asked = |rows| past_what_is_asked(&text, &counting(rows), Connected::tables(&|_| None));
        assert_eq!(asked(26), None);
        assert_eq!(asked(27), Some(Held::Past(100.0)));
    }

    #[test]
    fn a_count_in_a_predicate_of_join_where_is_read_in_the_windows_of_the_pairs_of_rows() {
        // The windows of an expression in a predicate are those of the pairs of rows: 2 rows beside
        // 35 are 70, and beside 36 are 72.
        let predicate = expression_from(
            column_call("a"),
            vec![extended(one(), integer_literal(1_000)), rolled("a", "1i")],
        );
        let text = doc::document(vec![step(
            "s",
            "LazyFrame.join_where",
            json!({ "other": { "table": "other" }, "predicates": many(vec![predicate]) }),
        )]);
        let asked = |other: i64| {
            let other = counting(other);
            let tables = move |name: &str| (name == "other").then(|| other.clone().lazy());
            past_what_is_asked(&text, &counting(2), Connected::tables(&tables))
        };
        assert_eq!(asked(35), None);
        assert_eq!(asked(36), Some(Held::Past(1_000.0)));
    }

    #[test]
    fn a_count_in_the_receiver_of_an_expression_rolling_that_calculates_is_held_back() {
        // A sum is that of the rows of each window, which a `select` does not give.
        let sum = sum_of_the_difference(300);
        assert!(!held_in_windows(sum.clone(), Vec::new(), Vec::new(), 3));
        assert!(held_in_windows(sum, vec![rolled("a", "1i")], Vec::new(), 3));
        // A count beside windows that cannot be read is held back.
        let unread = call(
            "Expr.rolling",
            json!({ "index_column": { "columns": ["a"] }, "period": { "string": "1i" } }),
        );
        assert!(held_in_windows(
            integer_literal(1),
            vec![unread],
            Vec::new(),
            3
        ));
    }

    /// Five rows: `a` of the integers 1 to 5, and `b` of the counts 1 to 3,000.
    fn five() -> DataFrame {
        df!("a" => [1_i64, 2, 3, 4, 5], "b" => [1_i64, 2, 3, 4, 3_000]).expect("a table")
    }

    /// `element().extend_constant(1, n=count)`.
    fn extending_elements(count: Value) -> Value {
        then(element(), [extended(integer_literal(1), count)])
    }

    /// What the guard says of `receiver.list.eval(body)` on the table of five rows.
    fn in_a_body(receiver: Value, body: Value) -> Option<Held> {
        let item = evaluating(receiver, "Expr.list.eval", body);
        let text = doc::document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![item]) }),
        )]);
        past_what_is_asked(&text, &five(), Connected::tables(&|_| None))
    }

    #[test]
    fn a_count_in_a_body_is_counted_over_its_runs() {
        // 5 evaluations of at most 5 elements: 25 times 2,800 values are 70,000.
        let once =
            |count| in_a_body(column("l"), extending_elements(integer_literal(count))).is_some();
        assert!(!once(2_800));
        assert!(once(2_801));
        // A body in a body: 125 times 560.
        let twice = |count| {
            let inner = evaluating(
                element(),
                "Expr.list.eval",
                extending_elements(integer_literal(count)),
            );
            in_a_body(column("l"), inner).is_some()
        };
        assert!(!twice(560));
        assert!(twice(561));
        // A column of counts is read from the tables: its greatest is 3,000.
        assert!(in_a_body(column("l"), extending_elements(column("b"))).is_some());
        assert!(in_a_body(column("l"), extending_elements(column("a"))).is_none());
        // And the length of a list is that of the receiver: at most 5 times `k` values, so that
        // 5 evaluations of as many runs, each of as many values, are 125 times `k` squared,
        // which is past at 24.
        let length = |k: i64| {
            let receiver = then(
                column("a"),
                [call("Expr.repeat_by", json!({ "by": integer_literal(k) }))],
            );
            let count = expression_from(call("polars.len", json!({})), Vec::new());
            in_a_body(receiver, extending_elements(count)).is_some()
        };
        assert!(!length(23));
        assert!(length(24));
    }

    #[test]
    fn a_count_in_a_body_in_a_dynamic_grouping_is_counted_once_for_each_window() {
        // `a` spans 4, so `every` of 1i makes 7 windows. 25 evaluations of the pairs of rows, 5
        // runs each and 7 windows are 875, which 80 values make 70,000.
        let held = |count: i64| {
            let item = evaluating(
                column("l"),
                "Expr.list.eval",
                extending_elements(integer_literal(count)),
            );
            let text = doc::document(vec![doc::window_grouping(
                "s",
                "LazyFrame.group_by_dynamic",
                json!({ "index_column": { "columns": ["a"] }, "every": { "duration": "1i" } }),
                vec![call("LazyGroupBy.agg", json!({ "aggs": many(vec![item]) }))],
            )]);
            past_what_is_asked(&text, &five(), Connected::tables(&|_| None)).is_some()
        };
        assert!(!held(80));
        assert!(held(81));
    }

    #[test]
    fn the_bins_and_the_rows_of_no_value_that_a_receiver_makes_multiply_the_runs() {
        // Lists of at most 500 values: 5 evaluations of 500 runs are 2,500, and 28 times that is
        // 70,000.
        for (label, entry, arguments) in [
            (
                "hist",
                "Expr.hist",
                json!({ "bin_count": { "integer": 100 } }),
            ),
            (
                "reshape",
                "Expr.reshape",
                json!({ "dimensions": { "list": [{ "integer": 100 }, { "integer": 0 }] } }),
            ),
        ] {
            let held = |count| {
                let receiver = then(column("a"), [call(entry, arguments.clone())]);
                in_a_body(receiver, extending_elements(integer_literal(count))).is_some()
            };
            assert!(!held(28), "{label}");
            assert!(held(29), "{label}");
        }
    }

    /// The document of a pivot of the column `a` with `aggregate` as its aggregate.
    fn pivoting(aggregate: Value) -> String {
        doc::document(vec![step(
            "s",
            "LazyFrame.pivot",
            json!({
                "on": { "columns": ["a"] },
                "on_columns": { "table": "on" },
                "index": { "columns": ["b"] },
                "values": { "columns": ["a"] },
                "aggregate_function": aggregate,
            }),
        )])
    }

    /// What the guard says of `text` on the table of five rows, with the table `name` of `rows`
    /// rows connected.
    fn connecting(text: &str, name: &str, rows: i64) -> Option<Held> {
        let table = move |given: &str| {
            (given == name).then(|| {
                df!("a" => (0..rows).collect::<Vec<_>>())
                    .expect("a table")
                    .lazy()
            })
        };
        past_what_is_asked(text, &five(), Connected::tables(&table))
    }

    #[test]
    fn a_count_in_the_aggregate_of_a_pivot_is_counted_once_for_each_group() {
        // 50 evaluations, of the pairs of rows for each of the two columns: 1,400 values each
        // are 70,000.
        let held = |count: Value| {
            let aggregate = then(extending_elements(count), [call("Expr.sum", json!({}))]);
            connecting(&pivoting(aggregate), "on", 2)
        };
        assert_eq!(held(integer_literal(1_400)), None);
        assert_eq!(held(integer_literal(1_401)), Some(Held::Past(70_050.0)));
        // A count that only literals write and the guard of `repeat_by` does not read.
        assert_eq!(held(float_literal(1_400.0)), None);
        assert_eq!(held(float_literal(1_401.0)), Some(Held::Past(70_050.0)));
        // A column of counts is read from the tables: its greatest is 3,000.
        assert_eq!(held(column("b")), Some(Held::Past(150_000.0)));
        assert_eq!(held(column("a")), None);
        // A count that neither reading gives.
        assert_eq!(held(product(2, 2)), Some(Held::InAContext));
        assert_eq!(held(string("many")), Some(Held::InAContext));
        // A string that writes a number is a count too.
        assert_eq!(held(string("1401")), Some(Held::Past(70_050.0)));
        assert_eq!(held(string("1400")), None);
    }

    #[test]
    fn a_count_in_a_pivot_after_another_step_is_read_from_literals_alone() {
        let held = |count: Value| {
            let first = step(
                "a",
                "LazyFrame.with_columns",
                json!({ "exprs": many(vec![column("a")]) }),
            );
            let second = step(
                "s",
                "LazyFrame.pivot",
                json!({
                    "on": { "columns": ["a"] },
                    "on_columns": { "table": "on" },
                    "aggregate_function": extending_elements(count),
                }),
            );
            connecting(&doc::document(vec![first, second]), "on", 2)
        };
        assert_eq!(held(integer_literal(1_400)), None);
        assert!(held(integer_literal(1_401)).is_some());
        // The step before can leave other values than the column holds.
        assert_eq!(held(column("a")), Some(Held::InAContext));
        // So a column is not read, one whose greatest, 3,000, is past the 1,400 values that each
        // evaluation of this pivot may add included.
        assert_eq!(held(column("b")), Some(Held::InAContext));
    }

    #[test]
    fn the_count_over_the_runs_reads_the_tables_and_the_lists_that_are_connected() {
        // A connected table of 10 rows: 200 evaluations, 350 values each.
        let pivoted = |count: i64| {
            let aggregate = extending_elements(integer_literal(count));
            connecting(&pivoting(aggregate), "on", 10).is_some()
        };
        assert!(!pivoted(350));
        assert!(pivoted(351));
        // A connected list of 10 values: 10 evaluations and, in a body, 10 runs.
        let listed = |count: i64| {
            let body = evaluating(
                column("l"),
                "Expr.list.eval",
                extending_elements(integer_literal(count)),
            );
            let contained = then(
                column("a"),
                [call(
                    "Expr.is_in",
                    json!({ "other": { "expression": { "root": { "input": "x" }, "methods": [] } } }),
                )],
            );
            let text = doc::document(vec![step(
                "s",
                "LazyFrame.select",
                json!({ "exprs": many(vec![body, contained]) }),
            )]);
            let tables = |_: &str| None;
            let list = |name: &str| {
                (name == "x").then(|| lit(Series::new("x".into(), [0_i64; 10].to_vec())))
            };
            past_what_is_asked(&text, &five(), Connected::new(&tables, &list)).is_some()
        };
        assert!(!listed(700));
        assert!(listed(701));
    }

    #[test]
    fn a_count_in_a_body_in_a_predicate_of_join_where_runs_over_the_pairs_of_rows() {
        // Five rows beside four make 20 pairs, so 20 evaluations of 20 runs: 175 values each are
        // 70,000.
        let held = |count: i64| {
            let predicate = evaluating(
                column("a"),
                "Expr.list.eval",
                extending_elements(integer_literal(count)),
            );
            let text = doc::document(vec![step(
                "s",
                "LazyFrame.join_where",
                json!({ "other": { "table": "other" }, "predicates": many(vec![predicate]) }),
            )]);
            connecting(&text, "other", 4).is_some()
        };
        assert!(!held(175));
        assert!(held(176));
    }

    #[test]
    fn a_count_behind_a_body_that_the_guard_cannot_count_is_held_back() {
        let unread = || then(column("s"), [split()]);
        assert!(in_a_body(unread(), extending_elements(integer_literal(1))).is_some());
        let inner = evaluating(
            element(),
            "Expr.list.eval",
            extending_elements(integer_literal(1)),
        );
        assert!(in_a_body(unread(), inner).is_some());
        // A count that the guard does not read, which Polars is not asked in a select either.
        let length = then(element(), [call("Expr.len", json!({}))]);
        assert!(in_a_body(column("l"), extending_elements(length)).is_some());
        assert!(in_a_body(column("l"), extending_elements(product(2, 2))).is_some());
    }

    #[test]
    fn a_count_that_holds_a_body_is_never_asked_of_polars() {
        let count = then(
            evaluating(column("a"), "Expr.list.eval", column("a")),
            [
                call("Expr.list.len", json!({})),
                call("Expr.first", json!({})),
            ],
        );
        assert_eq!(
            asked(&selecting(extended(one(), count))),
            Some(Held::InAContext)
        );
    }

    #[test]
    fn a_count_in_a_body_of_a_document_of_several_steps_is_held_back() {
        let first = step(
            "a",
            "LazyFrame.with_columns",
            json!({ "exprs": many(vec![column("a")]) }),
        );
        let item = evaluating(
            column("l"),
            "Expr.list.eval",
            extending_elements(integer_literal(1)),
        );
        let second = step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![item]) }),
        );
        let text = doc::document(vec![first, second]);
        assert_eq!(
            past_what_is_asked(&text, &five(), Connected::tables(&|_| None)),
            Some(Held::InAContext)
        );
    }
}
