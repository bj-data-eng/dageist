//! The grid of this file asks about `is_in`, which looks up a value in a list gathered from integer
//! literals without an explicit dtype. It asks in every context, on tables of zero rows and of
//! three rows.
//!
//! Polars leaves the dtype of an integer literal without an explicit dtype unresolved until what it
//! ends in resolves it. A value made of literals, looked up in a list that gathers such a literal,
//! makes the set to look in as a series of the unresolved dtype, which Polars cannot make, so that
//! it panics in both the in-memory and the streaming engine. The value as a column, the list of a
//! column, a literal with an explicit dtype and a string look up as they should. The list is read
//! from the arguments alone, so that no cell makes more than a few values.

use dageist_catalog::Entry;
use dageist_catalog::allowed::{Context, Inner, Representative};
use dageist_fuzz::grid::{Choices, Judged, Known, Pattern, Scale};
use dageist_polars_fuzz::axes::{self, Does, Effect};
use dageist_polars_fuzz::contexts::contexts;
use dageist_polars_fuzz::doc::{
    call, column, column_then, dtype, expression_from, float_literal, integer_literal, many,
    string_literal, then,
};
use dageist_polars_fuzz::literals;
use serde_json::{Value, json};

use super::panic_support::{
    Cell, Kind, Verdict, asked_at, polars_of_every_engine, ran, sort, tables, with_worker,
};
use super::support;

#[derive(Default)]
struct Point {
    context: Option<Context>,
    value: Option<Value>,
    list: Option<Value>,
    then: Option<Option<Value>>,
    rows: Option<usize>,
}

fn literal_with_dtype(literal: i64, word: &str) -> Value {
    expression_from(
        call(
            "polars.lit",
            json!({ "value": { "integer": literal }, "dtype": dtype(word) }),
        ),
        vec![],
    )
}

/// Calls written for an axis, each with its entry, and the calls the axis leaves out with why.
struct Called {
    calls: Vec<(String, Value, &'static Entry)>,
    left_out: Vec<(String, String)>,
}

impl Called {
    /// The calls of the entries of `axis`, each given what a grid gives it, and what the axis
    /// leaves out, with the entries whose call cannot be written.
    fn of<E>(axis: &Choices<E>, entry_of: impl Fn(&E) -> &'static Entry) -> Self {
        let mut calls = Vec::new();
        let mut left_out: Vec<(String, String)> = axis
            .left_out()
            .iter()
            .map(|left| (left.label.clone(), left.reason.clone()))
            .collect();
        for (label, item) in axis.iter() {
            let entry = entry_of(item);
            match axes::call_of(entry, None) {
                Ok(called) => calls.push((label.to_owned(), called, entry)),
                Err(why) => left_out.push((
                    label.to_owned(),
                    format!("its call cannot be written: {why}"),
                )),
            }
        }
        Self { calls, left_out }
    }

    /// `axis` with what the calls leave out named as `name` says.
    fn leave_out(&self, mut axis: Choices<Value>, name: impl Fn(&str) -> String) -> Choices<Value> {
        for (label, reason) in &self.left_out {
            axis = axis.leave_out(name(label), reason.clone());
        }
        axis
    }
}

/// The forms an axis writes of each call, by the label of the choice, which a quick run keeps one
/// call of each behaviour of.
#[derive(Default)]
struct Forms(std::collections::BTreeMap<String, (&'static str, &'static Entry)>);

impl Forms {
    /// `label` writes `entry` in the form `form`.
    fn add(&mut self, label: &str, form: &'static str, entry: &'static Entry) {
        self.0.insert(label.to_owned(), (form, entry));
    }

    /// `axis` at the run's [`Scale`]: a quick run keeps one call of each family and behaviour the
    /// tables measure within each form, and every choice that writes no call.
    fn of_run(self, axis: Choices<Value>) -> Choices<Value> {
        axis.one_of_each(
            Scale::of_run(),
            "call family and table behaviour within each form, and every choice that writes no call",
            move |label, _| match self.0.get(label) {
                Some((form, entry)) => Ok((*form, axes::behaviour(entry))),
                None => Err(label.to_owned()),
            },
        )
    }
}

/// The calls that keep what they follow, or aggregate it to a scalar, with no argument given.
fn kept() -> Called {
    Called::of(
        &axes::calls_that_do("call", Does::Keeps, &literals::FALLBACKS)
            .and(axes::calls_that_do("call", Does::Aggregates, &literals::FALLBACKS).named("call")),
        |entry| *entry,
    )
}

fn values() -> Choices<Value> {
    let add = |other: Value| call("Expr.add", json!({ "other": other }));
    let mut axis = Choices::of(
        "value",
        [
            ("an integer literal", integer_literal(1)),
            ("an integer given Int64", literal_with_dtype(1, "Int64")),
            (
                "an integer literal, cast to Int32",
                then(
                    integer_literal(1),
                    [call("Expr.cast", json!({ "dtype": dtype("Int32") }))],
                ),
            ),
            ("a float literal", float_literal(1.5)),
            (
                "a sum of two integer literals",
                then(integer_literal(1), [add(integer_literal(1))]),
            ),
            (
                "the absolute value of an integer literal",
                then(integer_literal(1), [call("Expr.abs", json!({}))]),
            ),
            (
                "the sum of an integer literal",
                then(integer_literal(1), [call("Expr.sum", json!({}))]),
            ),
            (
                "an integer literal, cast twice",
                then(
                    integer_literal(1),
                    [
                        call("Expr.cast", json!({ "dtype": dtype("Int64") })),
                        call("Expr.cast", json!({ "dtype": dtype("Int32") })),
                    ],
                ),
            ),
            (
                "a sum of three integer literals",
                then(
                    integer_literal(1),
                    [add(integer_literal(1)), add(integer_literal(1))],
                ),
            ),
            ("a string literal", string_literal("a")),
            ("a column of integers", column("n")),
            (
                "a column of integers, cast to Int32",
                column_then(
                    "n",
                    vec![call("Expr.cast", json!({ "dtype": dtype("Int32") }))],
                ),
            ),
        ],
    );
    let mut forms = Forms::default();
    let kept = kept();
    for (label, called, entry) in &kept.calls {
        let label = format!("an integer literal, then {label}");
        forms.add(&label, "a numeric literal, then", entry);
        axis = axis.with(label, then(integer_literal(1), [called.clone()]));
    }
    axis = kept.leave_out(axis, |label| format!("an integer literal, then {label}"));
    let aggregates = aggregates();
    for (label, called, entry) in &aggregates.calls {
        let label = format!("a column of integers, then {label}");
        forms.add(&label, "a column, then", entry);
        axis = axis.with(label, column_then("n", vec![called.clone()]));
    }
    forms.of_run(aggregates.leave_out(axis, |label| format!("a column of integers, then {label}")))
}

/// The calls that aggregate a column of integers to a numeric scalar: what the column is
/// aggregated to, which a lookup in a list may be asked for in a group by. The others, which give
/// another number of values or a dtype that is not numeric, are left out with what they do.
fn aggregates() -> Called {
    let is_numeric = |class: Representative| {
        matches!(
            class,
            Representative::Int8
                | Representative::Int16
                | Representative::Int32
                | Representative::Int64
                | Representative::Int128
                | Representative::UInt8
                | Representative::UInt16
                | Representative::UInt32
                | Representative::UInt64
                | Representative::UInt128
                | Representative::Float16
                | Representative::Float32
                | Representative::Float64
        )
    };
    Called::of(
        &axes::calls_on("call", Representative::Int64).keep_unless(
            |_, (entry, effect)| match effect {
                Effect::Aggregates => None,
                Effect::ChangesToOne => match axes::gives_after(entry, Representative::Int64) {
                    Some(class) if is_numeric(class) => None,
                    given => Some(format!(
                        "after a column of integers it gives a scalar of {given:?}, not numeric"
                    )),
                },
                _ => Some(format!(
                    "after a column of integers the tables say it {effect:?}"
                )),
            },
        ),
        |(entry, _)| *entry,
    )
}

fn repeat(value: Value, dtype_given: Option<&str>) -> Value {
    let mut arguments = json!({ "value": value, "n": integer_literal(3) });
    if let Some(word) = dtype_given {
        arguments["dtype"] = dtype(word);
    }
    expression_from(call("polars.repeat", arguments), vec![])
}

fn gathered(expression: Value) -> Value {
    then(expression, [call("Expr.implode", json!({}))])
}

/// `value` repeated by `by`, which gives a list for each row.
fn repeated_by(value: Value, by: Value) -> Value {
    then(value, [call("Expr.repeat_by", json!({ "by": by }))])
}

/// A condition that gives `first` or `second` for each row, or a null where there is no `second`.
fn condition(first: Value, second: Option<Value>) -> Value {
    let predicate = then(
        column("n"),
        [call("Expr.gt", json!({ "other": integer_literal(1) }))],
    );
    let otherwise = second.map(|second| call("Then.otherwise", json!({ "statement": second })));
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![predicate]) }),
        ),
        [call("When.then", json!({ "statement": first }))]
            .into_iter()
            .chain(otherwise)
            .collect(),
    )
}

/// `polars.list` of `expressions`, which collects a value of each into a list.
fn listed(expressions: Vec<Value>) -> Value {
    let mut expressions = expressions.into_iter();
    let first = expressions.next().expect("a first expression");
    let more: Vec<Value> = expressions.collect();
    let mut arguments = json!({ "exprs": first });
    if !more.is_empty() {
        arguments["more_exprs"] = many(more);
    }
    expression_from(call("polars.list", arguments), vec![])
}

fn lists() -> Choices<Value> {
    let add = |other: Value| call("Expr.add", json!({ "other": other }));
    let mut axis = Choices::of(
        "list",
        [
            (
                "an integer repeated, gathered",
                gathered(repeat(integer_literal(1), None)),
            ),
            (
                "an integer repeated as Int64, gathered",
                gathered(repeat(integer_literal(1), Some("Int64"))),
            ),
            (
                "the first 2 of an integer repeated, gathered",
                gathered(then(
                    repeat(integer_literal(1), None),
                    [call("Expr.head", json!({ "n": integer_literal(2) }))],
                )),
            ),
            (
                "an integer repeated, added to another, gathered",
                gathered(then(
                    repeat(integer_literal(1), None),
                    [add(integer_literal(1))],
                )),
            ),
            (
                "the sum of an integer repeated, gathered",
                gathered(then(
                    repeat(integer_literal(1), None),
                    [call("Expr.sum", json!({}))],
                )),
            ),
            (
                "a float repeated, gathered",
                gathered(repeat(float_literal(1.5), None)),
            ),
            (
                "a string repeated, gathered",
                gathered(repeat(string_literal("a"), None)),
            ),
            (
                "the first of a column repeated, gathered",
                gathered(repeat(
                    column_then("n", vec![call("Expr.first", json!({}))]),
                    None,
                )),
            ),
            (
                "a list of two integer literals",
                listed(vec![integer_literal(1), integer_literal(2)]),
            ),
            (
                "a list of an integer literal and a column",
                listed(vec![integer_literal(1), column("n")]),
            ),
            (
                "a list of a list of two integer literals",
                listed(vec![listed(vec![integer_literal(1), integer_literal(2)])]),
            ),
            (
                "an integer literal repeated by a count",
                repeated_by(integer_literal(1), integer_literal(3)),
            ),
            (
                "an integer literal repeated by a count for each row",
                repeated_by(integer_literal(1), column("n")),
            ),
            (
                "a column of integers repeated by a count",
                repeated_by(column("n"), integer_literal(3)),
            ),
            ("an integer literal, gathered", gathered(integer_literal(1))),
            (
                "an integer literal, added to another, gathered",
                gathered(then(integer_literal(1), [add(integer_literal(1))])),
            ),
            (
                "the absolute value of an integer literal, gathered",
                gathered(then(integer_literal(1), [call("Expr.abs", json!({}))])),
            ),
            (
                "a condition of two integer literals, gathered",
                gathered(condition(integer_literal(1), Some(integer_literal(2)))),
            ),
            (
                "a list of a condition of an integer literal with no otherwise",
                listed(vec![condition(integer_literal(1), None)]),
            ),
            ("a column of integers, gathered", gathered(column("n"))),
        ],
    );
    let mut forms = Forms::default();
    let kept = kept();
    for (label, called, entry) in &kept.calls {
        let repeated = format!("an integer repeated, then {label}, gathered");
        let without_dtype_label = format!("an integer literal, then {label}, gathered");
        forms.add(&repeated, "repeated, then, gathered", entry);
        forms.add(&without_dtype_label, "a literal, then, gathered", entry);
        axis = axis
            .with(
                repeated,
                gathered(then(repeat(integer_literal(1), None), [called.clone()])),
            )
            .with(
                without_dtype_label,
                gathered(then(integer_literal(1), [called.clone()])),
            );
    }
    axis = kept.leave_out(axis, |label| {
        format!("an integer repeated, then {label}, gathered")
    });
    axis = kept.leave_out(axis, |label| {
        format!("an integer literal, then {label}, gathered")
    });
    let after = after_a_list();
    for (label, called, entry) in &after.calls {
        let repeated = format!("an integer repeated, gathered, then {label}");
        let without_dtype_label = format!("an integer literal, gathered, then {label}");
        let repeated_with_dtype_label =
            format!("an integer repeated as Int64, gathered, then {label}");
        forms.add(&repeated, "repeated, gathered, then", entry);
        forms.add(&without_dtype_label, "a literal, gathered, then", entry);
        forms.add(
            &repeated_with_dtype_label,
            "repeated as Int64, gathered, then",
            entry,
        );
        axis = axis
            .with(
                repeated,
                then(gathered(repeat(integer_literal(1), None)), [called.clone()]),
            )
            .with(
                without_dtype_label,
                then(gathered(integer_literal(1)), [called.clone()]),
            )
            .with(
                repeated_with_dtype_label,
                then(
                    gathered(repeat(integer_literal(1), Some("Int64"))),
                    [called.clone()],
                ),
            );
    }
    for root in [
        "an integer repeated, gathered",
        "an integer literal, gathered",
        "an integer repeated as Int64, gathered",
    ] {
        axis = after.leave_out(axis, |label| format!("{root}, then {label}"));
    }
    forms.of_run(axis)
}

/// The calls the tables say keep a list of integers, or take one of the lists they follow, with no
/// argument given: the lists a lookup may be made in after the integers are gathered. The others,
/// which give another dtype, a number of values the data decide or what the tables cannot tell, are
/// left out of the axis with what they do.
fn after_a_list() -> Called {
    Called::of(
        &axes::calls_on("after", Representative::List(Inner::Int64)).keep_unless(
            |_, (_, effect)| {
                (!matches!(effect, Effect::Keeps | Effect::Aggregates))
                    .then(|| format!("after a list of integers the tables say it {effect:?}"))
            },
        ),
        |(entry, _)| *entry,
    )
}

/// What a lookup is followed by: no method (the choice `nothing`), or the window it stands in the
/// body of. A window is held here, for Polars evaluates a lookup there for each partition. It is
/// one window shape: a window partitioned by one column, with the default options; its order, its
/// mapping strategy and its exploding are not crossed, since the rule is decided before `over`, at
/// the lookup. The other methods that follow a Boolean are left out: the tables measure each of
/// them after a Boolean, and since the rule is decided at the `is_in` call, a later method cannot
/// change what the engine refuses.
fn following() -> Choices<Option<Value>> {
    let window = Called::of(
        &axes::calls_on("then", Representative::Boolean).keep_unless(|_, (entry, _)| {
            (entry.id().as_str() != "Expr.over").then(|| {
                "the tables measure each method after a Boolean, and the rule is decided at the \
                 is_in call, so that a later method cannot change what the engine refuses; this \
                 grid holds only the window, in whose body Polars evaluates the lookup for each \
                 partition"
                    .to_owned()
            })
        }),
        |(entry, _)| *entry,
    );
    let mut axis = Choices::of("then", [("nothing", None)]);
    // The window is partitioned by a column of the table, the one that groups it, for a literal
    // that a grid gives it alone would give one partition of the whole table.
    for (label, _, _) in window.calls {
        axis = axis.with(
            format!("then {label}"),
            Some(call(
                "Expr.over",
                json!({ "partition_by": many(vec![column("k")]) }),
            )),
        );
    }
    for (label, reason) in window.left_out {
        axis = axis.leave_out(format!("then {label}"), reason);
    }
    axis
}

fn rows() -> Choices<usize> {
    Choices::of("table", [("no rows", 0), ("3 rows", 3)])
}

fn cell(point: &Point) -> Result<Cell, String> {
    let context = point.context.expect("a context");
    let value = point.value.clone().expect("a value");
    let list = point.list.clone().expect("a list");
    let rows = point.rows.expect("a table");
    let (table, other) = tables(&[], &[], rows);
    let mut methods = vec![call("Expr.is_in", json!({ "other": list }))];
    methods.extend(point.then.clone().flatten());
    let looked = then(value, methods);
    asked_at(context, looked, table, other)
}

fn judged(point: &Point) -> Judged<Verdict> {
    let context = point.context.expect("a context");
    let cell = match cell(point) {
        Ok(cell) => cell,
        Err(reason) => return Judged::new(Verdict(Kind::Unbuildable, reason)),
    };
    let engine = ran(&cell);
    let polars = polars_of_every_engine(&cell);
    let judged = Judged::new(sort(&cell, context, &engine, Some(&polars))).decided_by("the rows");
    with_worker(&cell, &engine, judged)
}

/// The lists of the axis that gather integer literals without an explicit dtype, which the rule
/// holds a lookup in: every list but those of a literal with an explicit dtype, of a float, of a
/// string and of a column, which Polars makes the set of as it should.
fn lists_without_dtype() -> Vec<String> {
    lists()
        .iter()
        .map(|(label, _)| label.to_owned())
        .filter(|label| {
            !["Int64", "a float", "a string", "column"]
                .iter()
                .any(|listed| label.contains(listed))
        })
        .collect()
}

/// The unresolved lists that no `shift` moves: a list that shift moves is a list of a null, which
/// neither the in-memory nor the streaming engine makes a set of, at any number of rows.
fn lists_without_dtype_not_shifted() -> Vec<String> {
    let shifted = lists_after(&["Expr.shift"], true);
    lists_without_dtype()
        .into_iter()
        .filter(|label| !shifted.contains(label))
        .collect()
}

/// The lists of the axis that are followed by one of `calls`: those that gather integer literals
/// without an explicit dtype where `only_without_dtype` is set, and all of them where it is not.
fn lists_after(calls: &[&str], only_without_dtype: bool) -> Vec<String> {
    let without_dtype = lists_without_dtype();
    lists()
        .iter()
        .map(|(label, _)| label.to_owned())
        .filter(|label| !only_without_dtype || without_dtype.contains(label))
        .filter(|label| {
            label
                .rsplit_once(", then ")
                .is_some_and(|(_, call)| calls.contains(&call))
        })
        .collect()
}

/// The line for a value given `Int32` beside a list that is given to each row, which Polars takes
/// where a group by evaluates it.
fn repeated_for_each_row_known() -> Known<Kind> {
    Known::new(
        Kind::Stricter,
        Pattern::new()
            .is("value", "an integer literal, cast to Int32")
            .one_of(
                "list",
                [
                    "an integer literal repeated by a count for each row",
                    "a list of a condition of an integer literal with no otherwise",
                ],
            )
            .one_of("context", of_groups()),
        "in the aggregation of a group by and in a `having`, Polars looks a value of `Int32` up in \
         the list that `repeat_by`, or `polars.list` of a condition, gives each row, which it \
         evaluates as a list of `Int32`, where \
         the walk refuses every value made of literals alone beside a list of such a literal: \
         stricter by design",
    )
    .saying("lookup-list-is-typed")
}

/// The line for the rule that holds the lookup: the values of the axis that Polars does not always
/// fold into a literal, which it takes where it does not, beside a list gathered from integer
/// literals without an explicit dtype.
fn lookup_known() -> Known<Kind> {
    const ALWAYS_FOLDED: [&str; 3] = [
        "an integer literal",
        "an integer given Int64",
        "an integer literal, cast to Int32",
    ];
    Known::new(
        Kind::Stricter,
        Pattern::new()
            .one_of(
                "value",
                values()
                    .iter()
                    .map(|(label, _)| label.to_owned())
                    .filter(|label| !ALWAYS_FOLDED.contains(&label.as_str()))
                    .filter(|label| !label.contains("column")),
            )
            .one_of("list", lists_without_dtype()),
        "Polars folds an integer literal, a cast of one and the sum of two into a literal before \
         it looks the value up, which is what makes the set of the unresolved dtype and panics, \
         and takes a value that another method made, a second sum or a second cast, and the sum of \
         two inside the key of a window or a condition, which it evaluates as a column; whether it \
         folds a value is its optimizer's and no fact of the document, so the walk refuses every \
         value made of literals alone beside such a list: stricter by design",
    )
    .saying("lookup-list-is-typed")
}

/// The values of the axis that read a column of integers of a dtype other than `Int32`, which the
/// rule holds a lookup in a list of unresolved integers of: the column and the values it is
/// aggregated to.
fn another_integer() -> Vec<String> {
    values()
        .iter()
        .map(|(label, _)| label.to_owned())
        .filter(|label| label.starts_with("a column of integers"))
        .filter(|label| !label.contains("Int32"))
        .collect()
}

/// The contexts whose order is one expression: the key a table is sorted by and the order of a
/// window.
fn ordering_contexts() -> Vec<String> {
    contexts("context")
        .iter()
        .map(|(label, _)| label.to_owned())
        .filter(|label| label == "sort" || label.ends_with("over.order_by"))
        .collect()
}

/// The contexts of a group by that evaluate for each group, and of a window, which evaluates for
/// each partition: a table of zero rows has no group and no partition.
fn of_groups_and_windows() -> Vec<String> {
    contexts("context")
        .iter()
        .map(|(label, _)| label.to_owned())
        .filter(|label| {
            label.starts_with("aggregate") || label.starts_with("having") || label.contains("over.")
        })
        .collect()
}

/// The aggregation of a group by and its `having`, with what stands within them.
fn of_groups() -> Vec<String> {
    contexts("context")
        .iter()
        .map(|(label, _)| label.to_owned())
        .filter(|label| label.starts_with("aggregate") || label.starts_with("having"))
        .collect()
}

/// The contexts of a value a condition takes, which a table of zero rows has no row to take.
fn of_a_value_a_condition_takes() -> Vec<String> {
    contexts("context")
        .iter()
        .map(|(label, _)| label.to_owned())
        .filter(|label| {
            label.ends_with("condition.value") && !of_groups_and_windows().contains(label)
        })
        .collect()
}

/// The contexts that evaluate for each row.
fn of_rows() -> Vec<String> {
    let (groups, values) = (of_groups_and_windows(), of_a_value_a_condition_takes());
    contexts("context")
        .iter()
        .map(|(label, _)| label.to_owned())
        .filter(|label| !groups.contains(label) && !values.contains(label))
        .collect()
}

/// The lines for the rule that holds the lookup of a column in such a list: the cells it refuses
/// where Polars does not make the set to look in, or does not look the value up.
fn column_known() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of("value", another_integer())
                .one_of("list", lists_without_dtype())
                .one_of("context", of_groups_and_windows())
                .is("table", "no rows"),
            "a table of zero rows has no group or partition to evaluate the lookup for, so that \
             Polars makes no set to look in and accepts the query, and the walk refuses an integer \
             other than an Int32 beside such a list in every context: stricter by design, where \
             Polars skips a part. The in-memory engine, which Polars falls back to for some \
             queries, does evaluate an aggregation of a column in the aggregation of a group by, \
             and panics: a cell where it does is one that both refuse, and falls outside this line",
        )
        .saying("lookup-list-is-typed"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of("value", another_integer())
                .one_of("list", lists_without_dtype())
                .one_of("context", of_a_value_a_condition_takes())
                .is("table", "no rows"),
            "a table of zero rows has no row for a condition to take its value for, so that Polars \
             never evaluates the lookup in the in-memory or the streaming engine, and the walk \
             refuses an integer other than an Int32 beside such a list in every context: stricter \
             by design, where Polars skips a part",
        )
        .saying("lookup-list-is-typed"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of("value", another_integer())
                .one_of("list", lists_without_dtype_not_shifted())
                .one_of("context", of_rows())
                .is("table", "no rows"),
            "a table of zero rows has no row to look a value up for, which Polars' streaming \
             engine answers without making the set to look in, where its in-memory engine refuses \
             the lookup of a column wherever a row is evaluated, as in a select, a column added, a \
             filter, a sort by a column, the key of a group by or of a join and the predicate of a \
             condition. The in-memory engine accepts a sort by a scalar, which orders no row in \
             either engine. Which engine Polars picks is no fact of the document, so the walk \
             refuses an integer other than an Int32 beside such a list in every context: stricter \
             by design. A list that \
             shift moves is not held here, for neither engine refuses it, and the line for it \
             follows",
        )
        .saying("lookup-list-is-typed"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of("value", another_integer())
                .one_of("list", lists_after(&["Expr.shift"], true))
                .is("table", "3 rows"),
            "a list of one list that shift moves by one is a list of a null, which Polars looks a \
             value up in as a null without making the set to look in: the walk refuses an integer \
             other than an Int32 beside every list that keeps the unresolved integers, stricter by \
             design where Polars skips a part",
        )
        .saying("lookup-list-is-typed"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of("value", another_integer())
                .one_of("list", lists_after(&["Expr.shift"], true))
                .one_of("context", of_rows())
                .is("table", "no rows"),
            "a list of one list that shift moves by one is a list of a null, which neither the \
             in-memory nor the streaming engine makes a set of, at zero rows as at three, wherever \
             a row is evaluated: the walk refuses an integer other than an Int32 beside every list \
             that keeps the unresolved integers, stricter by design where Polars skips a part",
        )
        .saying("lookup-list-is-typed"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of(
                    "value",
                    another_integer()
                        .into_iter()
                        .filter(|label| label.contains(", then ")),
                )
                .one_of("list", lists_without_dtype())
                .one_of("context", ordering_contexts())
                .is("table", "3 rows"),
            "the value a column is aggregated to is a scalar, which as the key a table is sorted \
             by or as the order of a window orders no row, so that Polars accepts it without \
             making the set to look in: the walk refuses an integer other than an Int32 beside \
             such a list in every context, stricter by design where Polars skips a part",
        )
        .saying("lookup-list-is-typed"),
    ]
}

fn known() -> Vec<Known<Kind>> {
    let mut lines = known_elsewhere();
    lines.push(lookup_known());
    lines.push(repeated_for_each_row_known());
    lines.extend(column_known());
    lines.push(known_two_gathers_fail());
    lines
}

/// A value and a list that are both gathered by an index out of bounds of the table, which fail
/// both, so that the expression Polars names in the error is either.
fn known_two_gathers_fail() -> Known<Kind> {
    Known::new(
        Kind::WorkerDiffers,
        Pattern::new()
            .is("value", "a column of integers, then Expr.gather")
            .is(
                "list",
                "an integer repeated as Int64, gathered, then Expr.gather",
            )
            .is("table", "3 rows"),
        "the value and the list are both gathered by an index out of bounds of the three rows, so \
         that both fail with the same error of the same count, and which of the two expressions \
         Polars names depends on the order its streaming engine evaluates them in, so that the \
         worker names the list's in some runs and the value's in others",
    )
    .saying("the failure of a count")
    .shared()
}

/// What the engine's own query of a step is refused for where Polars accepts the query the
/// harness's asker builds of the same step: not what the lookup rule decides, which the grids of
/// those rules hold.
fn known_elsewhere() -> Vec<Known<Kind>> {
    vec![
        Known::new(
            Kind::Stricter,
            Pattern::new().one_of(
                "context",
                [
                    "aggregate > over.partition_by",
                    "aggregate > over.order_by",
                    "having > over.partition_by",
                    "having > over.order_by",
                ],
            ),
            "the engine's own execution refuses the key of a window in what a group by evaluates \
             as not elementwise where it gathers values, and Polars accepts the query the asker \
             builds of the same window; the refusal is the engine's rule of the key, not the \
             lookup's",
        )
        .saying("window expression with non-elementwise"),
        Known::new(
            Kind::Stricter,
            Pattern::new().is("context", "join_left"),
            "the engine's own schema resolution refuses a join's key that gathers values as not \
             elementwise, and Polars accepts the join the asker builds of it; the refusal is the \
             engine's rule of the key, not the lookup's",
        )
        .saying("all join key expressions must be elementwise"),
        Known::new(
            Kind::Stricter,
            Pattern::new().is("context", "filter > condition.value"),
            "the walk refuses a condition that gives the predicate of a filter and a null for the \
             other rows by the rule filter-predicate-is-boolean, whatever the method is: Polars \
             accepts the condition as a Boolean, and the lookup is not why it is refused",
        )
        .saying("filter-predicate-is-boolean"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .starts("context", "having")
                .is("table", "no rows"),
            "a table of zero rows has no group to evaluate a having's predicate for, so that \
             Polars accepts a predicate that gives a list for each group, and the walk refuses it \
             by the rule having-gives-one-value, whatever it holds: stricter by design, where \
             Polars skips a part",
        )
        .saying("having-gives-one-value"),
        Known::new(
            Kind::Stricter,
            Pattern::new().is("table", "no rows"),
            "a table of zero rows has no group to evaluate the key of a window for, so that Polars \
             accepts the window, and the walk refuses a key that is not elementwise: stricter by \
             design, where Polars skips a part",
        )
        .saying("key-is-elementwise"),
        Known::new(
            Kind::Stricter,
            Pattern::new().one_of(
                "list",
                lists_after(
                    &[
                        "Expr.approx_quantile",
                        "Expr.diff",
                        "Expr.replace",
                        "Expr.reverse",
                        "Expr.to_physical",
                    ],
                    true,
                ),
            ),
            "the tables measure a method after a list of a dtype, and the inner dtype of a list \
             gathered from literals without an explicit dtype is not measured, so that the walk \
             refuses the method by element-dtype-is-measured where Polars accepts it: the refusal \
             is the method's, not the lookup's, and stricter by design where the dtype is not \
             known",
        )
        .saying("element-dtype-is-measured"),
        Known::new(
            Kind::Stricter,
            Pattern::new().one_of("list", lists_after(&["Expr.replace"], false)),
            "the engine's own execution refuses the arguments of the method cast to a list, and \
             Polars accepts the query the asker builds of the same method: the refusal is the \
             method's, not the lookup's",
        )
        .saying("to list type is not supported"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of("list", lists_after(&["Expr.gather"], false))
                .one_of(
                    "context",
                    [
                        "filter > over.order_by",
                        "group_key > over.order_by",
                        "select > over.order_by",
                        "sort > over.order_by",
                    ],
                )
                .is("table", "no rows"),
            "the engine's own execution refuses the order of a window of a table of zero rows, \
             which it evaluates to a length other than the table's, and Polars accepts the query \
             the asker builds of the same window: the refusal is the window's, not the lookup's",
        )
        .saying("lengths don't match"),
        Known::new(
            Kind::Stricter,
            Pattern::new().one_of(
                "list",
                lists_after(&["Expr.drop_nans", "Expr.drop_nulls"], false),
            ),
            "the walk refuses a method that drops values from a list that a lookup of a column's \
             values is made in, as it counts the values each side gives, and Polars accepts it: \
             the refusal is the method's, not the lookup's",
        )
        .saying("values-meet-in-count"),
        Known::new(
            Kind::Stricter,
            Pattern::new().one_of(
                "list",
                lists_after(&["Expr.list.reverse", "Expr.list.unique"], true),
            ),
            "Polars accepts an integer looked up in the list that a method that reverses or \
             deduplicates its values gives back, which it evaluates as a list of the dtype the \
             literal falls back to, where the other methods on it leave the dtype unresolved; \
             which method resolves it is its evaluator's and no fact of the document, so that the \
             walk refuses every method that keeps the list: stricter by design",
        )
        .saying("lookup-list-is-typed"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .one_of(
                    "list",
                    lists_after(&["Expr.drop_nans", "Expr.drop_nulls", "Expr.gather"], true),
                )
                .is("value", "an integer literal, cast to Int32")
                .one_of(
                    "context",
                    [
                        "aggregate",
                        "aggregate > condition.predicate",
                        "aggregate > condition.value",
                        "having",
                        "having > condition.predicate",
                        "having > condition.value",
                    ],
                ),
            "Polars accepts an integer cast to a dtype that it looks up in the values such a \
             method drops or takes from a list, in the contexts of a group by, as it folds the \
             value into a literal with a dtype first: whether it folds a value is its optimizer's \
             and no fact of the document, so the walk refuses every method that keeps the list: \
             stricter by design",
        )
        .saying("lookup-list-is-typed"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("then", "then Expr.over")
                .is("table", "no rows"),
            "a table of zero rows has no partition to size the input of a window by, so that \
             Polars accepts a window of values whose count the data decide, and the walk refuses \
             it by the rule window-input-is-not-counted: the refusal is the window's, not the \
             lookup's, stricter by design where Polars skips a part",
        )
        .saying("window-input-is-not-counted"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("value", "a column of integers, cast to Int32")
                .is("list", "an integer literal, added to another, gathered")
                .one_of(
                    "context",
                    [
                        "aggregate > over.order_by",
                        "aggregate > over.partition_by",
                        "join_left",
                        "join_left > condition.predicate",
                        "join_left > condition.value",
                    ],
                )
                .is("table", "3 rows"),
            "Polars folds the sum of two literals into a literal, so that the list is no \
             aggregation beside a column and the key is elementwise, and the walk reads the list \
             as one that gathers values: the refusal is the rule of the key, not the lookup's",
        )
        .saying("key-is-elementwise"),
        Known::new(
            Kind::Stricter,
            Pattern::new()
                .is("value", "a column of integers, then Expr.gather")
                .one_of(
                    "context",
                    [
                        "filter > over.order_by",
                        "group_key > over.order_by",
                        "select > over.order_by",
                        "sort > over.order_by",
                    ],
                )
                .is("table", "no rows"),
            "the engine's own execution refuses the order of a window of a table of zero rows, \
             which it evaluates to a length other than the table's, and Polars accepts the query \
             the asker builds of the same window: the refusal is the window's, not the lookup's",
        )
        .saying("lengths don't match"),
    ]
}

#[test]
fn a_value_looked_up_in_a_list_of_unresolved_integer_literals_is_held_to_polars_in_every_context() {
    const TEST: &str = "lookup_without_dtype::a_value_looked_up_in_a_list_of_unresolved_integer_literals_is_held_to_polars_in_every_context";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let verdicts =
            super::panic_support::grid_in_a_process_of_its_own::<Point>("lookup-without-dtype")
                .axis(contexts("context"), |point, context| {
                    point.context = Some(*context)
                })
                .axis(values(), |point, value| point.value = Some(value.clone()))
                .axis(lists(), |point, list| point.list = Some(list.clone()))
                .axis(following(), |point, then| point.then = Some(then.clone()))
                .axis(rows(), |point, rows| point.rows = Some(*rows))
                .judge(judged);
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known(), 100);
    });
}
