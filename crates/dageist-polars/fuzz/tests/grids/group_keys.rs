//! The grid of this file asks about the keys of a group by. Each key stands with every finish that
//! reads a column, a literal or no column. The table has zero rows or three rows.
//!
//! A key is a call that makes values of its literal arguments, in one of these forms:
//!
//! - alone;
//! - beside a column or a literal;
//! - as an operand or an argument of a literal;
//! - in a condition;
//! - read per sub-list;
//! - reduced to a scalar;
//! - made of what is reduced.
//!
//! Other keys make no values: a literal, a method of a literal that takes some of its values, a
//! connected list, a `Struct`, a string or a condition of literals.
//!
//! At schema resolution, in its query plan, Polars' streaming engine sizes the groups of a group by
//! from a column of the table. The query plan panics where all of these are true: no key depends on
//! the table, one key is not a scalar, and every aggregate reads no column either, as the count of
//! the groups does. The projection has then pruned the table to no column. The engine asks Polars'
//! own analysis of each key where it builds a group by that counts its groups: whether it depends
//! on the table, as a column, the rows or a window over them does, and whether it is a scalar.
//! Where every key is independent of the table and one key is not a scalar, the engine refuses the
//! group by before Polars is asked. It refuses by the rule `group-keys-depend-on-the-table`. Polars
//! is asked of the document by the harness's asker, which builds through the catalogue's functions
//! and holds no check of the keys, and of a query plan written by hand for the keys that read a
//! connected list. Every call makes three values. A key that is a window over a literal of the
//! values of a call is held in `window_keys`, in a process of its own: Polars gives such a key
//! values it never wrote, and may read memory it does not hold.

use std::sync::LazyLock;

use dageist_catalog::allowed::{Context, Outer};
use dageist_catalog::{Counting, Entry};
use dageist_editor::document::Document;
use dageist_fuzz::grid::{Choices, Judged, Known, Pattern};
use dageist_polars_fuzz::doc::{
    call, choice, column, column_then, document, dtype, expression_from, float_literal, grouping,
    integer_literal, many, named, pattern, string_literal,
};
use polars::prelude::{Expr, IntoLazy, col, len, lit};
use serde_json::{Value, json};

use super::panic_support::{Cell, Kind, Verdict, items, polars_of, ran, sort, tables, with_worker};
use super::support;

const CUM_SUM_OVER_LITERAL: &str = "the running sum of a literal over a literal";
const CUM_SUM_CALLS: [&str; 8] = [
    "polars.date_range",
    "polars.datetime_range",
    "polars.int_range",
    "polars.linear_space",
    "polars.ones",
    "polars.repeat",
    "polars.time_range",
    "polars.zeros",
];

/// What finishes the group by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Finish {
    /// The count of the groups, which reads no column.
    Len,
    /// The sum of a column of the table.
    OfAColumn,
    /// A literal, which reads no column.
    OfALiteral,
    /// No aggregate.
    OfNone,
}

#[derive(Default)]
struct Point {
    call: Option<&'static Entry>,
    keys: Option<usize>,
    finish: Option<Finish>,
    rows: Option<usize>,
}

/// The keys of a group by: those given by position, those given by name, and, where Polars is asked
/// of a query plan written by hand, the keys as that plan has them.
struct KeySet {
    positional: Vec<Value>,
    named: Vec<(&'static str, Value)>,
    native: Option<Vec<Expr>>,
}

/// How the keys are made of the call that makes values, which the shapes that make no values
/// ignore.
struct Shape {
    label: String,
    build: Box<dyn Fn(&Value) -> KeySet + Send + Sync>,
}

/// The entries of the catalogue that make a count of values of their arguments: a range, a repeat
/// and a linear space.
pub(super) fn calls() -> Choices<&'static Entry> {
    Choices::of(
        "call",
        dageist_catalog::entries()
            .iter()
            .map(|entry| (entry.id().as_str(), entry)),
    )
    .keep_unless(|_, entry| {
        (Counting::of(entry, &[]) != Some(Counting::TheArguments))
            .then(|| "it makes no count of values of its arguments".to_owned())
    })
}

fn finishes() -> Choices<Finish> {
    Choices::of(
        "finish",
        [
            ("len", Finish::Len),
            ("an aggregate of a column", Finish::OfAColumn),
            ("an aggregate of a literal", Finish::OfALiteral),
            ("no aggregate", Finish::OfNone),
        ],
    )
}

fn rows() -> Choices<usize> {
    Choices::of("table", [("no rows", 0), ("3 rows", 3)])
}

/// A date literal of the year 2000, as the document says it.
fn date(day: i64) -> Value {
    expression_from(
        call(
            "polars.date",
            json!({ "year": integer_literal(2000), "month": integer_literal(1), "day": integer_literal(day) }),
        ),
        vec![],
    )
}

/// A datetime of the first of January 2000, a number of microseconds after its midnight.
fn datetime(microseconds: i64) -> Value {
    expression_from(
        call(
            "polars.datetime",
            json!({
                "year": integer_literal(2000),
                "month": integer_literal(1),
                "day": integer_literal(1),
                "microsecond": integer_literal(microseconds),
            }),
        ),
        vec![],
    )
}

/// A time, a number of microseconds after midnight.
fn time(microseconds: i64) -> Value {
    expression_from(
        call(
            "polars.time",
            json!({ "microsecond": integer_literal(microseconds) }),
        ),
        vec![],
    )
}

fn interval(text: &str) -> Value {
    json!({ "duration": text })
}

/// The call of `entry` that makes three values, as the document says it.
pub(super) fn made(entry: &Entry) -> Result<Value, String> {
    let calls = |id: &str, arguments: Value| expression_from(call(id, arguments), vec![]);
    Ok(match entry.id().as_str() {
        "polars.int_range" => calls(
            "polars.int_range",
            json!({ "start": integer_literal(0), "end": integer_literal(3) }),
        ),
        // The value is given its dtype. A literal looked up in an imploded repeat without an
        // explicit dtype panics Polars where it makes the series of the value
        // (`scalar/mod.rs:101`). This happens in a select as in a group by, and is independent of
        // the keys of a group by.
        "polars.repeat" => calls(
            "polars.repeat",
            json!({ "value": integer_literal(1), "n": integer_literal(3), "dtype": dtype("Int64") }),
        ),
        // The ones and the zeros are a repeat of the value, whose dtype Python gives.
        "polars.ones" | "polars.zeros" => {
            calls(entry.id().as_str(), json!({ "n": integer_literal(3) }))
        }
        "polars.linear_space" => calls(
            "polars.linear_space",
            json!({ "start": integer_literal(0), "end": integer_literal(1), "num_samples": integer_literal(3) }),
        ),
        "polars.date_range" => calls(
            "polars.date_range",
            json!({ "start": date(1), "end": date(3), "interval": interval("1d") }),
        ),
        "polars.datetime_range" => calls(
            "polars.datetime_range",
            json!({ "start": datetime(0), "end": datetime(2_000), "interval": interval("1ms") }),
        ),
        "polars.time_range" => calls(
            "polars.time_range",
            json!({
                "start": time(0),
                "end": time(2),
                "interval": interval("1us"),
            }),
        ),
        other => return Err(format!("the grid writes no call of {other} for Polars")),
    })
}

/// The expression `expression` followed by the call `entry` given `arguments`.
pub(super) fn with_method(expression: &Value, entry: &str, arguments: Value) -> Value {
    let mut methods = expression["expression"]["methods"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    methods.push(call(entry, arguments));
    expression_from(expression["expression"]["root"].clone(), methods)
}

/// The literal 1.
fn one() -> Value {
    integer_literal(1)
}

/// The literal 1, followed by the call `entry` given `arguments`.
fn on_literal(entry: &str, arguments: Value) -> Value {
    with_method(&one(), entry, arguments)
}

/// The condition of `predicate`, which gives `then` where it holds and `otherwise` where it does
/// not.
fn when_json(predicate: Value, then: Value, otherwise: Value) -> Value {
    expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![predicate]) }),
        ),
        vec![
            call("When.then", json!({ "statement": then })),
            call("Then.otherwise", json!({ "statement": otherwise })),
        ],
    )
}

fn boolean(boolean: bool) -> Value {
    expression_from(
        call("polars.lit", json!({ "value": { "boolean": boolean } })),
        vec![],
    )
}

/// The connected list `items`.
fn list() -> Value {
    expression_from(json!({ "input": "items" }), vec![])
}

/// The struct of `expression` named `x`, and its field `x`.
fn field_of_struct(expression: Value) -> Value {
    expression_from(
        call(
            "polars.struct",
            json!({ "named_exprs": named(vec![("x", expression)]) }),
        ),
        vec![call(
            "Expr.struct.field",
            json!({ "name": { "field": "x" } }),
        )],
    )
}

/// One key, named `made`.
fn alone(key: Value) -> KeySet {
    KeySet {
        positional: vec![],
        named: vec![("made", key)],
        native: None,
    }
}

/// The shapes a key takes. The first are made of the call that makes values; the others are not.
fn shapes() -> Vec<Shape> {
    let mut shapes: Vec<Shape> = Vec::new();
    let mut add = |label: &str, build: Box<dyn Fn(&Value) -> KeySet + Send + Sync>| {
        shapes.push(Shape {
            label: label.to_owned(),
            build,
        });
    };
    let sum = |expression: &Value| with_method(expression, "Expr.sum", json!({}));
    add("the call alone", Box::new(|c| alone(c.clone())));
    add(
        "a literal and the call",
        Box::new(|c| KeySet {
            positional: vec![],
            named: vec![("typed", one()), ("made", c.clone())],
            native: None,
        }),
    );
    add(
        "a column and the call",
        Box::new(|c| KeySet {
            positional: vec![column("n")],
            named: vec![("made", c.clone())],
            native: None,
        }),
    );
    add(
        "a literal that the call is added to",
        Box::new(|c| alone(on_literal("Expr.add", json!({ "other": c })))),
    );
    add(
        "the call, a literal added to it",
        Box::new(|c| {
            alone(with_method(
                c,
                "Expr.add",
                json!({ "other": integer_literal(1) }),
            ))
        }),
    );
    add(
        "a literal filled by the call",
        Box::new(|c| alone(on_literal("Expr.fill_null", json!({ "value": c })))),
    );
    add(
        "a literal gathered by the call",
        Box::new(|c| alone(on_literal("Expr.gather", json!({ "indices": c })))),
    );
    add(
        "a literal clipped by the call",
        Box::new(|c| alone(on_literal("Expr.clip", json!({ "upper_bound": c })))),
    );
    add(
        "a literal clipped below by the call",
        Box::new(|c| {
            alone(on_literal(
                "Expr.clip",
                json!({ "lower_bound": c, "upper_bound": integer_literal(5) }),
            ))
        }),
    );
    add(
        "a literal clipped above by the call",
        Box::new(|c| {
            alone(on_literal(
                "Expr.clip",
                json!({ "lower_bound": integer_literal(0), "upper_bound": c }),
            ))
        }),
    );
    add(
        "a literal between a literal and the call",
        Box::new(|c| {
            alone(on_literal(
                "Expr.is_between",
                json!({ "lower_bound": integer_literal(1), "upper_bound": c }),
            ))
        }),
    );
    add(
        "a literal between the call and a literal",
        Box::new(|c| {
            alone(on_literal(
                "Expr.is_between",
                json!({ "lower_bound": c, "upper_bound": integer_literal(1) }),
            ))
        }),
    );
    add(
        "the head of the call",
        Box::new(|c| {
            alone(with_method(
                c,
                "Expr.head",
                json!({ "n": integer_literal(1) }),
            ))
        }),
    );
    add("the sum of the call", Box::new(move |c| alone(sum(c))));
    add(
        "the first of the call",
        Box::new(|c| alone(with_method(c, "Expr.first", json!({})))),
    );
    add(
        "a literal added to the sum of the call",
        Box::new(|c| {
            alone(on_literal(
                "Expr.add",
                json!({ "other": with_method(c, "Expr.sum", json!({})) }),
            ))
        }),
    );
    add(
        "a column added to the call",
        Box::new(|c| {
            alone(expression_from(
                call("polars.col", json!({ "name": { "columns": ["n"] } })),
                vec![call("Expr.add", json!({ "other": c }))],
            ))
        }),
    );
    for (label, last) in [
        (
            "the length of the lists of the call's strings",
            "Expr.list.len",
        ),
        (
            "the largest of the lists of the call's strings",
            "Expr.list.max",
        ),
    ] {
        add(
            label,
            Box::new(move |c| {
                let cast_to_string =
                    with_method(c, "Expr.cast", json!({ "dtype": dtype("String") }));
                let split = with_method(
                    &cast_to_string,
                    "Expr.str.split",
                    json!({ "by": string_literal(" ") }),
                );
                alone(with_method(&split, last, json!({})))
            }),
        );
    }
    add(
        "a condition the call is compared in",
        Box::new(|c| {
            alone(when_json(
                with_method(c, "Expr.gt", json!({ "other": integer_literal(1) })),
                integer_literal(1),
                integer_literal(2),
            ))
        }),
    );
    add(
        "a condition of the call",
        Box::new(|c| alone(when_json(boolean(true), c.clone(), integer_literal(2)))),
    );
    add(
        "a condition of a scalar or the call",
        Box::new(|c| alone(when_json(boolean(true), integer_literal(1), c.clone()))),
    );
    add(
        "a condition the sum of the call is compared in",
        Box::new(|c| {
            alone(when_json(
                with_method(
                    &with_method(c, "Expr.sum", json!({})),
                    "Expr.gt",
                    json!({ "other": integer_literal(1) }),
                ),
                integer_literal(1),
                integer_literal(2),
            ))
        }),
    );
    add(
        "a condition of the sum of the call",
        Box::new(|c| {
            alone(when_json(
                boolean(true),
                with_method(c, "Expr.sum", json!({})),
                integer_literal(2),
            ))
        }),
    );
    add(
        "a condition of a scalar or the sum of the call",
        Box::new(|c| {
            alone(when_json(
                boolean(true),
                integer_literal(1),
                with_method(c, "Expr.sum", json!({})),
            ))
        }),
    );
    add(
        "the absolute value of the sum of the call",
        Box::new(|c| {
            alone(with_method(
                &with_method(c, "Expr.sum", json!({})),
                "Expr.abs",
                json!({}),
            ))
        }),
    );
    add(
        "the sum of the call and a literal",
        Box::new(|c| {
            alone(with_method(
                &with_method(c, "Expr.sum", json!({})),
                "Expr.add",
                json!({ "other": integer_literal(1) }),
            ))
        }),
    );
    add(
        "the largest of the call and a literal",
        Box::new(|c| {
            alone(with_method(
                &with_method(c, "Expr.max", json!({})),
                "Expr.add",
                json!({ "other": integer_literal(1) }),
            ))
        }),
    );
    add(
        "the first of the call and a literal",
        Box::new(|c| {
            alone(with_method(
                &with_method(c, "Expr.first", json!({})),
                "Expr.add",
                json!({ "other": integer_literal(1) }),
            ))
        }),
    );
    add(
        "the sum of the call and the sum of the call",
        Box::new(|c| {
            alone(with_method(
                &with_method(c, "Expr.sum", json!({})),
                "Expr.add",
                json!({ "other": with_method(c, "Expr.sum", json!({})) }),
            ))
        }),
    );
    add(
        "the sum of the call and the call",
        Box::new(|c| {
            alone(with_method(
                &with_method(c, "Expr.sum", json!({})),
                "Expr.add",
                json!({ "other": c }),
            ))
        }),
    );
    add(
        "a literal replaced by the call",
        Box::new(|c| alone(on_literal("Expr.replace", json!({ "old": c, "new": c })))),
    );
    add(
        "a literal looked up in the call imploded",
        Box::new(|c| {
            alone(expression_from(
                call(
                    "polars.lit",
                    json!({ "value": { "integer": 1 }, "dtype": dtype("Int64") }),
                ),
                vec![call(
                    "Expr.is_in",
                    json!({ "other": with_method(c, "Expr.implode", json!({})) }),
                )],
            ))
        }),
    );
    add(
        "the field of a struct of the call",
        Box::new(|c| alone(field_of_struct(c.clone()))),
    );
    // The keys that unnest a struct into columns, which Polars can resolve only against a table.
    let unnested = |expression: &Value| KeySet {
        positional: vec![with_method(expression, "Expr.struct.unnest", json!({}))],
        named: vec![],
        native: None,
    };
    add(
        "the unnested value counts of a literal",
        Box::new(move |_| unnested(&with_method(&one(), "Expr.value_counts", json!({})))),
    );
    add(
        "the unnested value counts of the call",
        Box::new(move |c| unnested(&with_method(c, "Expr.value_counts", json!({})))),
    );
    add(
        "the unnested groups of a string literal",
        Box::new(move |_| {
            unnested(&with_method(
                &string_literal("ab"),
                "Expr.str.extract_groups",
                json!({ "pattern": pattern("(a)(b)") }),
            ))
        }),
    );
    add(
        "the unnested groups of the call's strings",
        Box::new(move |c| {
            let cast_to_string = with_method(c, "Expr.cast", json!({ "dtype": dtype("String") }));
            unnested(&with_method(
                &cast_to_string,
                "Expr.str.extract_groups",
                json!({ "pattern": pattern("(.)") }),
            ))
        }),
    );
    // The keys that stand in a window, which Polars resolves as it resolves the input they are
    // given.
    let over = |expression: &Value, arguments: Value| {
        alone(with_method(expression, "Expr.over", arguments))
    };
    add(
        "a literal over a literal",
        Box::new(move |_| {
            over(
                &one(),
                json!({ "partition_by": many(vec![integer_literal(2)]) }),
            )
        }),
    );
    add(
        "a literal over the call",
        Box::new(move |c| over(&one(), json!({ "partition_by": many(vec![c.clone()]) }))),
    );
    add(
        "the sum of a literal over the call",
        Box::new(move |c| {
            over(
                &with_method(&one(), "Expr.sum", json!({})),
                json!({ "partition_by": many(vec![c.clone()]) }),
            )
        }),
    );
    add(
        CUM_SUM_OVER_LITERAL,
        Box::new(move |_| {
            over(
                &with_method(&one(), "Expr.cum_sum", json!({})),
                json!({ "partition_by": many(vec![integer_literal(2)]) }),
            )
        }),
    );
    add(
        "the head of a literal over a literal",
        Box::new(move |_| {
            over(
                &with_method(&one(), "Expr.head", json!({ "n": integer_literal(1) })),
                json!({ "partition_by": many(vec![integer_literal(2)]) }),
            )
        }),
    );
    add(
        "a literal over a literal, ordered by a literal",
        Box::new(move |_| {
            over(
                &one(),
                json!({ "partition_by": many(vec![integer_literal(2)]), "order_by": many(vec![integer_literal(3)]) }),
            )
        }),
    );
    add(
        "a literal ordered by a literal",
        Box::new(move |_| {
            over(
                &one(),
                json!({ "order_by": many(vec![integer_literal(3)]) }),
            )
        }),
    );
    add(
        "a literal over a literal, joined",
        Box::new(move |_| {
            over(
                &one(),
                json!({ "partition_by": many(vec![integer_literal(2)]), "mapping_strategy": choice("join") }),
            )
        }),
    );
    // The keys that make no values.
    add(
        "a column alone",
        Box::new(|_| KeySet {
            positional: vec![column("n")],
            named: vec![],
            native: None,
        }),
    );
    add(
        "a literal alone",
        Box::new(|_| KeySet {
            positional: vec![],
            named: vec![("typed", one())],
            native: None,
        }),
    );
    for (label, entry, arguments) in [
        ("head", "Expr.head", json!({ "n": integer_literal(1) })),
        ("tail", "Expr.tail", json!({ "n": integer_literal(1) })),
        (
            "slice",
            "Expr.slice",
            json!({ "offset": integer_literal(0), "length": integer_literal(1) }),
        ),
        ("limit", "Expr.limit", json!({ "n": integer_literal(1) })),
        ("unique", "Expr.unique", json!({})),
        ("arg_unique", "Expr.arg_unique", json!({})),
        (
            "bottom_k",
            "Expr.bottom_k",
            json!({ "k": integer_literal(1) }),
        ),
        ("top_k", "Expr.top_k", json!({ "k": integer_literal(1) })),
        ("mode", "Expr.mode", json!({})),
        ("unique_counts", "Expr.unique_counts", json!({})),
        ("value_counts", "Expr.value_counts", json!({})),
    ] {
        let alone_args = arguments.clone();
        add(
            &format!("a literal's {label}"),
            Box::new(move |_| alone(on_literal(entry, alone_args.clone()))),
        );
        add(
            &format!("the sum of a literal's {label}"),
            Box::new(move |_| {
                alone(with_method(
                    &on_literal(entry, arguments.clone()),
                    "Expr.sum",
                    json!({}),
                ))
            }),
        );
    }
    for (label, receiver, entry, arguments) in [
        (
            "a literal added to a literal",
            one(),
            "Expr.add",
            json!({ "other": integer_literal(2) }),
        ),
        (
            "a literal to a power",
            one(),
            "Expr.pow",
            json!({ "exponent": integer_literal(2) }),
        ),
        (
            "a literal compared with a literal",
            one(),
            "Expr.gt",
            json!({ "other": integer_literal(0) }),
        ),
        (
            "a literal with its nulls filled",
            one(),
            "Expr.fill_null",
            json!({ "value": integer_literal(0) }),
        ),
        (
            "the log of a literal",
            one(),
            "Expr.log",
            json!({ "base": float_literal(2.0) }),
        ),
        (
            "a literal shifted",
            one(),
            "Expr.shift",
            json!({ "n": integer_literal(1) }),
        ),
        (
            "a literal clipped by literals",
            one(),
            "Expr.clip",
            json!({ "lower_bound": integer_literal(0), "upper_bound": integer_literal(5) }),
        ),
        (
            "a literal cast to String",
            one(),
            "Expr.cast",
            json!({ "dtype": dtype("String") }),
        ),
        (
            "the characters of a string",
            string_literal("ab"),
            "Expr.str.len_chars",
            json!({}),
        ),
        (
            "a string that starts with a literal",
            string_literal("ab"),
            "Expr.str.starts_with",
            json!({ "prefix": string_literal("a") }),
        ),
    ] {
        let (receiver_alone, arguments_alone) = (receiver.clone(), arguments.clone());
        add(
            label,
            Box::new(move |_| alone(with_method(&receiver_alone, entry, arguments_alone.clone()))),
        );
        add(
            &format!("the sum of {label}"),
            Box::new(move |_| {
                alone(with_method(
                    &with_method(&receiver, entry, arguments.clone()),
                    "Expr.sum",
                    json!({}),
                ))
            }),
        );
    }
    add(
        "the field of a struct of a literal",
        Box::new(|_| alone(field_of_struct(one()))),
    );
    add(
        "the sum of the field of a struct of a literal",
        Box::new(|_| alone(with_method(&field_of_struct(one()), "Expr.sum", json!({})))),
    );
    add(
        "a condition of literals",
        Box::new(|_| {
            alone(when_json(
                boolean(true),
                integer_literal(1),
                integer_literal(2),
            ))
        }),
    );
    add(
        "the sum of a condition of literals",
        Box::new(|_| {
            alone(with_method(
                &when_json(boolean(true), integer_literal(1), integer_literal(2)),
                "Expr.sum",
                json!({}),
            ))
        }),
    );
    // A connected list: the engine reads it as a literal of its values, a series of three.
    let items_expr = || lit(items());
    add(
        "a connected list",
        Box::new(move |_| KeySet {
            positional: vec![],
            named: vec![("made", list())],
            native: Some(vec![lit(items()).alias("made")]),
        }),
    );
    add(
        "the head of a connected list",
        Box::new(move |_| KeySet {
            positional: vec![],
            named: vec![(
                "made",
                with_method(&list(), "Expr.head", json!({ "n": integer_literal(1) })),
            )],
            native: Some(vec![items_expr().head(Some(1)).alias("made")]),
        }),
    );
    add(
        "the sum of a connected list",
        Box::new(move |_| KeySet {
            positional: vec![],
            named: vec![("made", with_method(&list(), "Expr.sum", json!({})))],
            native: Some(vec![items_expr().sum().alias("made")]),
        }),
    );
    add(
        "a literal looked up in a connected list",
        Box::new(move |_| KeySet {
            positional: vec![],
            named: vec![("made", on_literal("Expr.is_in", json!({ "other": list() })))],
            native: Some(vec![
                lit(1)
                    .is_in(items_expr().implode(true), false)
                    .alias("made"),
            ]),
        }),
    );
    shapes
}

static SHAPES: LazyLock<Vec<Shape>> = LazyLock::new(shapes);

fn keys() -> Choices<usize> {
    Choices::of(
        "keys",
        SHAPES
            .iter()
            .enumerate()
            .map(|(at, shape)| (shape.label.clone(), at)),
    )
}

/// What finishes the group by, as the document says it, and as a query plan written for Polars has
/// it.
fn finish_of(finish: Finish) -> (Vec<Value>, Vec<Expr>) {
    match finish {
        Finish::Len => (vec![call("LazyGroupBy.len", json!({}))], vec![len()]),
        Finish::OfAColumn => (
            vec![call(
                "LazyGroupBy.agg",
                json!({ "aggs": many(vec![column_then("m", vec![call("Expr.sum", json!({}))])]) }),
            )],
            vec![col("m").sum()],
        ),
        Finish::OfALiteral => (
            vec![call(
                "LazyGroupBy.agg",
                json!({ "named_aggs": named(vec![("out", integer_literal(1))]) }),
            )],
            vec![lit(1).alias("out")],
        ),
        Finish::OfNone => (vec![call("LazyGroupBy.agg", json!({}))], Vec::new()),
    }
}

fn cell(point: &Point) -> Result<Cell, String> {
    let entry = point.call.expect("a call");
    let shape = &SHAPES[point.keys.expect("keys")];
    let keys = (shape.build)(&made(entry)?);
    let (then, aggregates) = finish_of(point.finish.expect("a finish"));
    let (table, other) = tables(&[], &[], point.rows.expect("a table"));
    let mut arguments = serde_json::Map::new();
    if !keys.positional.is_empty() {
        arguments.insert("by".to_owned(), many(keys.positional));
    }
    if !keys.named.is_empty() {
        arguments.insert("named_by".to_owned(), named(keys.named));
    }
    let written = document(vec![grouping("s", Value::Object(arguments), then)]);
    let document = Document::read(&written, dageist_polars_fuzz::asked_policy())
        .map_err(|error| format!("not a document: {error}"))?;
    let native = keys
        .native
        .map(|keys| table.clone().lazy().group_by(keys).agg(aggregates));
    let by_hand = native.is_some();
    Ok(Cell {
        document,
        table,
        other,
        native,
        compares_values: !by_hand,
        reference: None,
    })
}

/// What the judge says of the cell, and what it says where Polars panics where the judge asks it of
/// the rows the engine and Polars both gave: the cell differs.
fn judged(point: &Point) -> Judged<Verdict> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| judged_cell(point))).unwrap_or_else(
        |payload| {
            let said = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| {
                    payload
                        .downcast_ref::<&str>()
                        .map(|text| (*text).to_owned())
                })
                .unwrap_or_default();
            Judged::new(Verdict(
                Kind::Differs,
                format!(
                    "the judge panicked: {}",
                    said.lines().next().unwrap_or_default()
                ),
            ))
        },
    )
}

fn judged_cell(point: &Point) -> Judged<Verdict> {
    let cell = match cell(point) {
        Ok(cell) => cell,
        Err(reason) => return Judged::new(Verdict(Kind::Unbuildable, reason)),
    };
    let engine = ran(&cell);
    let polars = polars_of(&cell);
    let judged = Judged::new(sort(
        &cell,
        Context::step(Outer::GroupKey),
        &engine,
        Some(&polars),
    ))
    .decided_by("the rows");
    with_worker(&cell, &engine, judged)
}

/// What two runs of one engine give differently, so the worker's first values are not the
/// in-process engine's: a window over a literal that sums or accumulates its values reads memory
/// Polars did not write.
fn known_values_polars_does_not_write() -> [Known<Kind>; 2] {
    [
        (CUM_SUM_OVER_LITERAL, CUM_SUM_CALLS.as_slice()),
        (
            "the sum of the call over a literal",
            ["polars.int_range", "polars.linear_space", "polars.repeat"].as_slice(),
        ),
    ]
    .map(|(keys, calls)| {
        Known::new(
            Kind::WorkerDiffers,
            Pattern::new()
                .is("keys", keys)
                .one_of("call", calls.iter().copied())
                .is("table", "3 rows"),
            "Polars gives the key of a window over a literal that sums or accumulates a count of \
             values the bytes of memory it did not write, so the values it gives the worker are \
             not those it gives the engine in process, nor those it gives either the next time, \
             though the groups are as many (#345)",
        )
        .saying("the first values of the columns")
        .shared()
    })
}

fn known() -> Vec<Known<Kind>> {
    let mut known = vec![
    Known::new(
        Kind::Stricter,
        Pattern::new().one_of(
            "keys",
            ["a literal over the call", "the sum of a literal over the call"],
        ),
        "the tables of allowed combinations refuse a count of values that the data or the \
         arguments decide in the partition of a window, as Polars does where its rows are not that \
         count. The walk applies the table to a key of a group by. Polars takes such a key where \
         no column of the table is beside the count: stricter by design",
    )
    .saying("over.partition_by"),
    Known::new(
        Kind::Stricter,
        Pattern::new().is("keys", "the head of a literal over a literal"),
        "the walk refuses a window whose input is a count of values that the arguments decide, by \
         the rule window-input-is-not-counted, whatever the partition is: stricter by design",
    )
    .saying("window-input-is-not-counted"),
    Known::new(
        Kind::Stricter,
        Pattern::new()
            .one_of("keys", ["a column and the call", "a column added to the call"])
            .is("table", "3 rows"),
        "the call makes as many values as the table has rows, which Polars takes beside a column or \
         added to one, and the walk refuses a count of values that the data or the arguments decide \
         beside a column by the rule values-meet-in-count, whatever the count is: stricter by design",
    )
    .saying("values-meet-in-count"),
    Known::new(
        Kind::Stricter,
        Pattern::new().one_of(
            "keys",
            [
                "the field of a struct of the call",
                "the field of a struct of a literal",
                "the sum of the field of a struct of a literal",
            ],
        ),
        "the tables of allowed combinations hold no entry for polars.struct as the first call of a \
         key, so the walk refuses the key by its structure, whatever it makes: stricter by design, \
         where Polars takes a struct of values that are a scalar or of a count that a finish \
         other than the count of the groups gives something to read",
    )
    .saying("`polars.struct` is not supported"),
    ];
    known.extend(known_values_polars_does_not_write());
    known.push(
        Known::new(
            Kind::Differs,
            Pattern::new()
                .is("keys", CUM_SUM_OVER_LITERAL)
                .one_of("call", CUM_SUM_CALLS)
                .one_of("finish", ["len", "an aggregate of a literal", "no aggregate"])
                .is("table", "3 rows"),
            "the Polars window reads key values it did not write, bytes of memory that differ from one \
             process to the next, where the build of Polars main gives one key for every row. On \
             Windows, two in-process runs can return different keys and numbers of groups when the \
             finish reads no column; elsewhere two in-process runs most often return the same keys \
             and by chance do not (#292)",
        )
        .saying_one_of(&["the engine's values are not those of Polars", "the engine keeps"])
        .shared(),
    );
    known
}

#[test]
fn a_group_by_of_literal_keys_is_held_to_polars_beside_every_finish() {
    const TEST: &str =
        "group_keys::a_group_by_of_literal_keys_is_held_to_polars_beside_every_finish";
    support::in_fresh_process(TEST, Vec::new, || {
        std::panic::set_hook(Box::new(|_| {}));
        let verdicts =
            super::panic_support::grid_in_a_process_of_its_own::<Point>("group-keys-literals")
                .axis(calls(), |point, entry| point.call = Some(*entry))
                .axis(keys(), |point, keys| point.keys = Some(*keys))
                .axis(finishes(), |point, finish| point.finish = Some(*finish))
                .axis(rows(), |point, rows| point.rows = Some(*rows))
                .judge(judged);
        drop(std::panic::take_hook());
        verdicts.assert_agree(&known(), 100);
    });
}
