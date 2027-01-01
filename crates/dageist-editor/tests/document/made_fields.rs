//! The dtype of a field that a call makes of a value: the one the walk follows exactly, or none,
//! and never the one the tables measured the class of the value on. The rule
//! `struct-arithmetic-needs-numbers` reads it: beside a null it refuses a `Decimal` field of a
//! precision below 38, which Polars gives as one of 38, and takes one of 38.

use crate::support::{
    RequestContext, call, col_call, document, engine_context, enumeration, expression_from, many,
    schema, step,
};
use dageist_catalog::allowed::dtype_name;
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{
    Dtype, Inputs, RefusalSource, Rule, Schema, Segment, TimeUnit, TimeZonePolicy,
};
use serde_json::{Value, json};

fn source() -> Schema {
    let list = |dtype: Dtype| Dtype::List(Box::new(dtype));
    let array = |dtype: Dtype| Dtype::Array(Box::new(dtype), 1);
    schema([
        ("below", Dtype::Decimal(10, 2)),
        ("widest", Dtype::Decimal(38, 2)),
        ("list_below", list(Dtype::Decimal(10, 2))),
        ("list_widest", list(Dtype::Decimal(38, 2))),
        ("array_below", array(Dtype::Decimal(10, 2))),
        ("array_widest", array(Dtype::Decimal(38, 2))),
        ("at", Dtype::Datetime(TimeUnit::Milliseconds, None)),
        (
            "list_at",
            list(Dtype::Datetime(TimeUnit::Milliseconds, None)),
        ),
        ("span", Dtype::Duration(TimeUnit::Milliseconds)),
        ("span_us", Dtype::Duration(TimeUnit::Microseconds)),
        (
            "in_utc",
            Dtype::Datetime(TimeUnit::Microseconds, Some("UTC".to_owned())),
        ),
        (
            "in_tokyo",
            Dtype::Datetime(TimeUnit::Milliseconds, Some("Asia/Tokyo".to_owned())),
        ),
        ("number", Dtype::Int64),
        ("small", Dtype::Int8),
        ("flag", Dtype::Boolean),
        ("list_flag", list(Dtype::Boolean)),
        ("named", enumeration()),
    ])
}

/// The walk of a `select` of `held` followed by `operator` with a null literal.
fn beside_a_null(held: Value, operator: &str) -> Walk {
    let nothing = expression_from(
        call("polars.lit", json!({ "value": { "boolean": null } })),
        Vec::new(),
    );
    walked(after(held, call(operator, json!({ "other": nothing }))))
}

/// `held` with `method` after its methods.
fn after(mut held: Value, method: Value) -> Value {
    held["expression"]["methods"]
        .as_array_mut()
        .expect("the methods")
        .push(method);
    held
}

/// The walk of a `select` of `expression`.
fn walked(expression: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let document = Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression]) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let inputs = Inputs::new();
    document.steps()[0]
        .walk(
            0,
            &source(),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("a walk")
}

/// Whether the rule refuses `operator` of `held` and a null; it refuses nothing else.
fn refused(held: Value, operator: &str) -> bool {
    match beside_a_null(held, operator).refusal() {
        None => false,
        Some(refusal) => {
            assert_eq!(
                refusal.refusal().source(),
                RefusalSource::Rule(Rule::StructArithmeticNeedsNumbers)
            );
            true
        }
    }
}

/// `col(column)` followed by `methods`.
fn read(column: &str, methods: Vec<Value>) -> Value {
    expression_from(col_call(column), methods)
}

/// `polars.struct` of `col(column)` followed by `methods`.
fn structs(column: &str, methods: Vec<Value>) -> Value {
    expression_from(
        call(
            "polars.struct",
            json!({ "exprs": many(vec![read(column, methods)]) }),
        ),
        Vec::new(),
    )
}

fn bare(method: &str) -> Value {
    call(method, json!({}))
}

fn to_struct(method: &str) -> Value {
    call(
        method,
        json!({ "fields": many(vec![json!({ "string": "f" })]) }),
    )
}

#[test]
fn a_field_made_of_a_decimal_is_of_the_precision_of_the_value() {
    let below = [
        structs("below", Vec::new()),
        // A call that gives the dtype it follows keeps it.
        structs("below", vec![bare("Expr.first")]),
        read("below", vec![bare("Expr.rle")]),
        read("below", vec![bare("Expr.value_counts")]),
        read("list_below", vec![to_struct("Expr.list.to_struct")]),
        read("array_below", vec![to_struct("Expr.arr.to_struct")]),
    ];
    for held in below {
        assert!(refused(held.clone(), "Expr.add"), "{held}");
    }
    let widest = [
        structs("widest", Vec::new()),
        structs("widest", vec![bare("Expr.first")]),
        read("widest", vec![bare("Expr.rle")]),
        read("widest", vec![bare("Expr.value_counts")]),
        read("list_widest", vec![to_struct("Expr.list.to_struct")]),
        read("array_widest", vec![to_struct("Expr.arr.to_struct")]),
    ];
    for held in widest {
        assert!(!refused(held.clone(), "Expr.add"), "{held}");
    }
}

/// The walk does not follow the precision of a `Decimal` after a sort, so the field is of no
/// dtype, which the rule does not refuse (#425).
#[test]
fn a_field_made_of_a_decimal_of_no_known_precision_has_no_dtype() {
    for column in ["below", "widest"] {
        assert!(!refused(
            structs(column, vec![bare("Expr.sort")]),
            "Expr.add"
        ));
    }
}

/// The class of a `Datetime` decides what `sub` gives, whatever the time unit.
#[test]
fn a_field_made_of_a_datetime_after_a_sort_is_a_datetime() {
    assert!(refused(structs("at", vec![bare("Expr.sort")]), "Expr.sub"));
}

fn cast(dtype: &str) -> Value {
    call("Expr.cast", json!({ "dtype": { "dtype": dtype } }))
}

fn field(name: &str) -> Value {
    call(
        "Expr.struct.field",
        json!({ "name": { "field": name }, "more_names": many(Vec::new()) }),
    )
}

fn alias(name: &str) -> Value {
    call("Expr.alias", json!({ "name": { "string": name } }))
}

/// `held` shifted by one, filled with the first value of `col(column)`.
fn filled(held: Value, column: &str) -> Value {
    let one = expression_from(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        Vec::new(),
    );
    after(
        held,
        call(
            "Expr.shift",
            json!({ "n": one, "fill_value": read(column, vec![bare("Expr.first")]) }),
        ),
    )
}

#[test]
fn a_field_made_after_a_cast_or_a_new_name_is_of_the_dtype_that_the_call_keeps() {
    for held in [
        structs("below", vec![alias("x")]),
        structs(
            "number",
            vec![cast("Datetime(time_unit='ms', time_zone=None)")],
        ),
        structs(
            "list_flag",
            vec![call(
                "Expr.list.to_array",
                json!({ "width": { "integer": 2 } }),
            )],
        ),
    ] {
        let operator = if held.to_string().contains("Datetime") {
            "Expr.sub"
        } else {
            "Expr.add"
        };
        assert!(refused(held.clone(), operator), "{held}");
    }
    assert!(!refused(structs("widest", vec![alias("x")]), "Expr.add"));
}

/// The walk follows no precision after a sort and no unit after a cast, and the field keeps its
/// class, which decides what the rule refuses of it, and is named by it.
#[test]
fn a_field_of_no_dtype_in_full_keeps_its_class() {
    let sorted = || vec![bare("Expr.sort")];
    assert!(refused(structs("below", sorted()), "Expr.truediv"));
    let cast_and_sorted = structs(
        "number",
        vec![
            cast("Datetime(time_unit='ms', time_zone=None)"),
            bare("Expr.sort"),
        ],
    );
    let walk = beside_a_null(cast_and_sorted, "Expr.sub");
    let refusal = walk.refusal().expect("a refusal").refusal().to_string();
    assert!(
        refusal.contains("(field: number, dtype: Datetime)"),
        "{refusal}"
    );
    let listed = read(
        "list_at",
        vec![bare("Expr.list.sort"), to_struct("Expr.list.to_struct")],
    );
    assert!(refused(listed, "Expr.sub"));
}

/// A call after a field read is judged by the class of the field, where the walk does not follow
/// its dtype in full.
#[test]
fn a_call_after_a_field_read_is_judged_by_the_class_of_the_field() {
    for (held, fill) in [
        (
            after(structs("below", vec![alias("x")]), field("x")),
            "flag",
        ),
        (
            after(structs("below", vec![bare("Expr.sort")]), field("below")),
            "flag",
        ),
        (
            after(
                read("span", vec![bare("Expr.sort"), bare("Expr.value_counts")]),
                field("span"),
            ),
            "small",
        ),
        (
            after(
                read(
                    "list_at",
                    vec![bare("Expr.list.sort"), to_struct("Expr.list.to_struct")],
                ),
                field("f"),
            ),
            "small",
        ),
    ] {
        let expression = filled(held, fill);
        assert!(
            walked(expression.clone()).refusal().is_some(),
            "{expression}"
        );
    }
}

/// The dtype that the walk claims of the struct that `held` is.
fn claimed(held: Value) -> String {
    claimed_at(held, &[])
}

/// The dtype that the walk claims of the expression at `inside` the item of the `select`, which
/// is `held`.
fn claimed_at(held: Value, inside: &[Segment]) -> String {
    let walk = walked(held);
    assert_eq!(walk.refusal(), None);
    let mut at = vec![Segment::Parameter("exprs".to_owned()), Segment::Item(0)];
    at.extend_from_slice(inside);
    let dtype = walk
        .expressions()
        .iter()
        .find(|expression| expression.location().path() == at)
        .expect("the expression")
        .calls()
        .last()
        .expect("a call")
        .verdict()
        .expect("a judged call")
        .allowance()
        .expect("allowed")
        .result()
        .and_then(|result| result.dtype());
    dtype.map(dtype_name).expect("a struct")
}

/// A field holds the dtype that the walk follows exactly: that of a column, through a cast that
/// names it, a new name, a call that gives the first value and `dt.cast_time_unit`.
#[test]
fn a_made_field_is_claimed_in_the_dtype_that_the_walk_follows_exactly() {
    let milliseconds = || cast("Datetime(time_unit='ms', time_zone=None)");
    assert_eq!(
        claimed(structs("number", vec![milliseconds()])),
        "Struct(number: Datetime(ms))"
    );
    assert_eq!(
        claimed(structs("below", vec![alias("x")])),
        "Struct(x: Decimal(10, 2))"
    );
    assert_eq!(
        claimed(structs("at", vec![bare("Expr.first")])),
        "Struct(at: Datetime(ms))"
    );
    let in_microseconds = call(
        "Expr.dt.cast_time_unit",
        json!({ "time_unit": { "choice": "us" } }),
    );
    assert_eq!(
        claimed(structs("in_tokyo", vec![in_microseconds.clone()])),
        "Struct(in_tokyo: Datetime(us, Asia/Tokyo))"
    );
    assert_eq!(
        claimed(structs("span", vec![in_microseconds])),
        "Struct(span: Duration(us))"
    );
}

/// After any other call the field has its class and no dtype: the unit or the zone that the walk
/// holds can be that of one value where Polars gives that of another.
#[test]
fn a_made_field_is_claimed_in_no_unit_and_no_zone_that_the_walk_does_not_follow_exactly() {
    let value = |column: &str| json!({ "expression": { "root": col_call(column), "methods": [] } });
    let added = call("Expr.add", json!({ "other": value("span") }));
    let filled = call("Expr.fill_null", json!({ "value": value("span") }));
    let replaced = call(
        "Expr.replace_strict",
        json!({ "old": value("in_utc"), "new": value("in_tokyo") }),
    );
    for (column, method) in [
        ("at", bare("Expr.sort")),
        ("span_us", added),
        ("span_us", filled),
        ("in_utc", replaced),
    ] {
        let held = structs(column, vec![method]);
        assert_eq!(
            claimed(held.clone()),
            format!("Struct({column}: ?)"),
            "{held}"
        );
    }
}

/// An element whose dtype the walk puts together of the unit it follows is not followed exactly.
#[test]
fn a_field_made_of_an_element_of_no_dtype_followed_exactly_has_none() {
    let element = expression_from(call("polars.element", json!({})), vec![alias("x")]);
    let body = expression_from(
        call("polars.struct", json!({ "exprs": many(vec![element]) })),
        vec![bare("Expr.last")],
    );
    let prefixes = call("Expr.cumulative_eval", json!({ "expr": body }));
    let in_the_body = |method: usize| {
        [
            Segment::Method(method),
            Segment::Parameter("expr".to_owned()),
        ]
    };
    assert_eq!(
        claimed_at(read("span_us", vec![prefixes.clone()]), &in_the_body(0)),
        "Struct(x: Duration(us))"
    );
    // The body follows the dtype through a call that gives the dtype it follows.
    assert_eq!(
        claimed_at(
            read("span_us", vec![bare("Expr.head"), prefixes.clone()]),
            &in_the_body(1)
        ),
        "Struct(x: Duration(us))"
    );
    let value = json!({ "expression": { "root": col_call("span"), "methods": [] } });
    let added = call("Expr.add", json!({ "other": value }));
    assert_eq!(
        claimed_at(read("span_us", vec![added, prefixes]), &in_the_body(1)),
        "Struct(x: ?)"
    );
}

/// `cumulative_eval` of `polars.struct` of `element()`, which gives its last value.
fn last_element_in_a_struct() -> Value {
    let element = expression_from(call("polars.element", json!({})), vec![alias("x")]);
    let body = expression_from(
        call("polars.struct", json!({ "exprs": many(vec![element]) })),
        vec![bare("Expr.last")],
    );
    call("Expr.cumulative_eval", json!({ "expr": body }))
}

/// The element of a body is of the dtype that the walk follows exactly, not of a dtype it holds
/// from before a cast or puts together of parts.
#[test]
fn a_field_made_of_an_element_is_of_the_dtype_followed_exactly() {
    let of_the_body = |method: usize| {
        [
            Segment::Method(method),
            Segment::Parameter("expr".to_owned()),
        ]
    };
    // A cast and then a new name: the dtype of the column is held from before the cast.
    for (column, dtype, said) in [
        (
            "at",
            "Datetime(time_unit='us', time_zone=None)",
            "Struct(x: Datetime(us))",
        ),
        (
            "span",
            "Duration(time_unit='us')",
            "Struct(x: Duration(us))",
        ),
        (
            "in_tokyo",
            "Datetime(time_unit='ms', time_zone='UTC')",
            "Struct(x: Datetime(ms, UTC))",
        ),
    ] {
        let held = read(
            column,
            vec![cast(dtype), alias("y"), last_element_in_a_struct()],
        );
        assert_eq!(claimed_at(held, &of_the_body(2)), said, "{column}");
        // The element itself is said in the same dtype.
        let element = expression_from(call("polars.element", json!({})), vec![bare("Expr.last")]);
        let prefixes = call("Expr.cumulative_eval", json!({ "expr": element }));
        let held = read(column, vec![cast(dtype), alias("y"), prefixes]);
        let walk = walked(held);
        let mut at = vec![Segment::Parameter("exprs".to_owned()), Segment::Item(0)];
        at.extend(of_the_body(2));
        let root = walk
            .expressions()
            .iter()
            .find(|expression| expression.location().path() == at)
            .and_then(|expression| expression.calls().first()?.verdict()?.allowance()?.result())
            .and_then(|result| result.dtype())
            .map(dtype_name);
        assert_eq!(
            root.map(|dtype| format!("Struct(x: {dtype})")).as_deref(),
            Some(said),
            "{column}"
        );
    }
    // The element of the element of a sum, whose unit the walk puts together.
    let added = call(
        "Expr.add",
        json!({ "other": { "expression": { "root": col_call("span"), "methods": [] } } }),
    );
    let inner = expression_from(
        call("polars.element", json!({})),
        vec![last_element_in_a_struct(), bare("Expr.last")],
    );
    let outer = call("Expr.cumulative_eval", json!({ "expr": inner }));
    let inside = [
        Segment::Method(1),
        Segment::Parameter("expr".to_owned()),
        Segment::Method(0),
        Segment::Parameter("expr".to_owned()),
    ];
    assert_eq!(
        claimed_at(read("span_us", vec![added, outer]), &inside),
        "Struct(x: ?)"
    );
}

/// `first()` with an `exclude` after it reads a column, in a body over the elements too, and not
/// the element.
#[test]
fn a_field_made_of_first_with_an_exclude_in_a_body_is_of_the_column() {
    let exclude = call(
        "Expr.exclude",
        json!({ "columns": { "columns": ["number"] } }),
    );
    for root in [
        call("polars.first", json!({})),
        call(
            "polars.nth",
            json!({ "indices": many(vec![json!({ "integer": 0 })]) }),
        ),
    ] {
        let column = expression_from(root, vec![exclude.clone()]);
        let body = expression_from(
            call("polars.struct", json!({ "exprs": many(vec![column]) })),
            Vec::new(),
        );
        let held = read(
            "list_at",
            vec![call("Expr.list.eval", json!({ "expr": body }))],
        );
        let inside = [Segment::Method(0), Segment::Parameter("expr".to_owned())];
        assert_eq!(claimed_at(held, &inside), "Struct(below: Decimal(10, 2))");
    }
}

/// `polars.struct` of the expression `root` with the name `x`.
fn struct_of_root(root: Value) -> Value {
    expression_from(
        call(
            "polars.struct",
            json!({ "exprs": many(vec![expression_from(root, vec![alias("x")])]) }),
        ),
        Vec::new(),
    )
}

/// A literal of a dtype, what a function makes of the dtype its arguments name and a field of a
/// `Struct` give their dtype by themselves.
#[test]
fn a_field_made_of_a_root_is_of_the_dtype_that_the_root_gives() {
    let dtype = json!({ "dtype": "Datetime(time_unit='ms', time_zone=None)" });
    let literal = |value: Value| call("polars.lit", json!({ "value": value, "dtype": dtype }));
    assert_eq!(
        claimed(struct_of_root(literal(json!({ "integer": 1 })))),
        "Struct(x: Datetime(ms))"
    );
    let from_epoch = call(
        "polars.from_epoch",
        json!({
            "column": { "expression": { "root": col_call("number"), "methods": [] } },
            "time_unit": { "choice": "ms" },
        }),
    );
    assert_eq!(
        claimed(struct_of_root(from_epoch)),
        "Struct(x: Datetime(us))"
    );
    let field = call(
        "polars.field",
        json!({ "name": many(vec![json!({ "field": "at" })]) }),
    );
    let item = expression_from(field, vec![alias("y")]);
    let with_fields = call(
        "Expr.struct.with_fields",
        json!({ "exprs": many(vec![item]) }),
    );
    assert_eq!(
        claimed(after(structs("at", Vec::new()), with_fields)),
        "Struct(at: Datetime(ms), y: Datetime(ms))"
    );
}

/// `first()` alone in a body over the elements is the element, in a sub-list and in a sub-array,
/// and `implode` gives a `List` of the dtype it follows.
#[test]
fn a_field_made_of_the_element_of_a_list_or_an_array_is_of_its_dtype() {
    let inside = [Segment::Method(0), Segment::Parameter("expr".to_owned())];
    for (column, method, root, said) in [
        (
            "list_at",
            "Expr.list.eval",
            "polars.first",
            "Struct(x: Datetime(ms))",
        ),
        (
            "array_below",
            "Expr.arr.eval",
            "polars.element",
            "Struct(x: Decimal(10, 2))",
        ),
    ] {
        let body = struct_of_root(call(root, json!({})));
        let held = read(column, vec![call(method, json!({ "expr": body }))]);
        assert_eq!(claimed_at(held, &inside), said, "{column}");
    }
    assert_eq!(
        claimed(structs("at", vec![bare("Expr.implode")])),
        "Struct(at: List(Datetime(ms)))"
    );
}

/// In the aggregate of a `pivot`, `element()` is a value of the column that gives the values.
#[test]
fn a_field_made_of_the_element_of_a_pivot_is_of_the_dtype_of_its_values() {
    let element = call("polars.element", json!({}));
    let aggregate = expression_from(
        call(
            "polars.struct",
            json!({ "exprs": many(vec![expression_from(element, vec![alias("x")])]) }),
        ),
        vec![bare("Expr.first")],
    );
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let pivot = step(
        "s",
        "LazyFrame.pivot",
        json!({
            "on": { "columns": ["number"] },
            "on_columns": { "table": "other" },
            "index": { "columns": ["flag"] },
            "values": { "columns": ["at"] },
            "aggregate_function": aggregate,
        }),
    );
    let document =
        Document::read(&document(vec![pivot]), TimeZonePolicy::Validate).expect("a document");
    let walk = document.steps()[0]
        .walk(
            0,
            &source(),
            &Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("a walk");
    let at = [Segment::Parameter("aggregate_function".to_owned())];
    let claimed = walk
        .expressions()
        .iter()
        .find(|expression| expression.location().path() == at)
        .and_then(|expression| expression.calls().last()?.verdict()?.allowance()?.result())
        .and_then(|result| result.dtype())
        .map(dtype_name);
    assert_eq!(claimed.as_deref(), Some("Struct(x: Datetime(ms))"));
}

/// A value of no class takes a dtype from what the walk follows exactly alone, not from what it
/// carries, which can be the dtype that the tables measured.
#[test]
fn a_field_made_of_a_value_of_no_class_has_no_dtype_that_is_not_followed_exactly() {
    let twice = || vec![bare("Expr.implode"), bare("Expr.implode")];
    assert_eq!(
        claimed(structs("at", twice())),
        "Struct(at: List(List(Datetime(ms))))"
    );
    let mut sorted = twice();
    sorted.insert(0, bare("Expr.sort"));
    assert_eq!(claimed(structs("at", sorted)), "Struct(at: ?)");
    let mut added = twice();
    added.insert(
        0,
        call(
            "Expr.add",
            json!({ "other": { "expression": { "root": col_call("span"), "methods": [] } } }),
        ),
    );
    assert_eq!(claimed(structs("span_us", added)), "Struct(span_us: ?)");
}

/// The categories that the walk knows of a value are written into a field, through a call after
/// which the walk does not follow the dtype exactly.
#[test]
fn a_field_made_of_categories_holds_them_after_a_sort() {
    let said = format!("Struct(named: {})", dtype_name(&enumeration()));
    assert_eq!(claimed(structs("named", vec![bare("Expr.sort")])), said);
}

/// The breakpoints of bins are written in the dtype that the walk follows exactly alone.
#[test]
fn a_field_of_bins_is_claimed_in_no_unit_that_the_walk_does_not_follow_exactly() {
    let bins = || {
        call(
            "Expr.bin_intervals",
            json!({
                "intervals": { "list": [] },
                "labels": { "boolean": false },
                "include_intervals": { "boolean": true },
            }),
        )
    };
    assert_eq!(
        claimed(read("at", vec![bins()])),
        "Struct(bin: UInt32, left: Datetime(ms), right: Datetime(ms))"
    );
    assert_eq!(
        claimed(read("at", vec![bare("Expr.sort"), bins()])),
        "Struct(bin: UInt32, left: ?, right: ?)"
    );
    // A dtype that its class says in full stays, as do the categories that the walk knows.
    for (column, said) in [("number", "Int64"), ("named", "Enum")] {
        assert_eq!(
            claimed(read(column, vec![bare("Expr.sort"), bins()])),
            format!("Struct(bin: UInt32, left: {said}, right: {said})")
        );
    }
    // A cast gives the dtype that it names.
    let microseconds = cast("Datetime(time_unit='us', time_zone=None)");
    assert_eq!(
        claimed(read("at", vec![microseconds, bins()])),
        "Struct(bin: UInt32, left: Datetime(us), right: Datetime(us))"
    );
}

/// A `polars.struct` of the field `x` made of the first of an array of arrays of `column`, which
/// has no class, and whose dtype the walk does not follow.
fn struct_of_no_class(column: &str) -> Value {
    let dimensions = many([-1, 1, 1].map(|size| json!({ "integer": size })).to_vec());
    structs(
        column,
        vec![
            call("Expr.reshape", json!({ "dimensions": dimensions })),
            bare("Expr.first"),
            alias("x"),
        ],
    )
}

/// The walk neither refuses nor judges such a `Struct` beside a null, so that a run of the step
/// judges it by the dtypes Polars resolves.
#[test]
fn a_struct_of_a_field_of_nothing_beside_a_null_is_not_told() {
    let nothing = expression_from(
        call("polars.lit", json!({ "value": { "boolean": null } })),
        Vec::new(),
    );
    let walk = walked(after(
        struct_of_no_class("flag"),
        call("Expr.add", json!({ "other": nothing })),
    ));
    assert_eq!(walk.refusal(), None);
    assert!(walk.not_known().is_some(), "{walk:?}");
}

/// A `reshape` of an `Array` gives an `Array` of the width of its dimensions, not of the one it
/// follows.
#[test]
fn an_array_that_reshape_gives_is_of_the_width_of_its_dimensions() {
    let dimensions = many([-1, 2].map(|size| json!({ "integer": size })).to_vec());
    let held = read(
        "list_flag",
        vec![
            call("Expr.list.to_array", json!({ "width": { "integer": 3 } })),
            call("Expr.reshape", json!({ "dimensions": dimensions })),
        ],
    );
    assert_eq!(claimed(held), "Array(Boolean, 2)");
}

/// The `Struct` that `cum_sum_horizontal` makes of a number without an explicit dtype holds a field
/// of which the walk knows nothing.
fn struct_of_an_untold_field() -> Value {
    let one = expression_from(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        Vec::new(),
    );
    expression_from(
        call(
            "polars.cum_sum_horizontal",
            json!({ "exprs": many(vec![one]) }),
        ),
        Vec::new(),
    )
}

/// Whether the walk says a value after the last call of the expression.
fn says_a_value_after(expression: Value) -> bool {
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(0)];
    walked(expression)
        .expressions()
        .iter()
        .find(|walked| walked.location().path() == path)
        .and_then(|walked| walked.insertion_points().last().copied().flatten())
        .is_some()
}

/// Two `Struct` values with a field of which the walk knows nothing are not shown to be of the same
/// fields, by a condition and by a function of several expressions.
#[test]
fn two_structs_of_a_field_of_nothing_are_not_taken_as_of_the_same_fields() {
    let condition = |value: fn() -> Value| {
        expression_from(
            call(
                "polars.when",
                json!({ "predicates": many(vec![read("flag", Vec::new())]) }),
            ),
            vec![
                call("When.then", json!({ "statement": value() })),
                call("Then.otherwise", json!({ "statement": value() })),
            ],
        )
    };
    let function = |value: fn() -> Value| {
        expression_from(
            call(
                "polars.coalesce",
                json!({ "exprs": value(), "more_exprs": many(vec![value()]) }),
            ),
            Vec::new(),
        )
    };
    let stored = || structs("number", Vec::new());
    for gathered in [condition, function] {
        assert!(says_a_value_after(gathered(stored)));
        assert!(!says_a_value_after(gathered(struct_of_an_untold_field)));
    }
}

/// A line of the tables for a method given a value of other fields does not judge one of a field
/// of which the walk knows nothing: Polars runs this fill of a shift.
#[test]
fn a_fill_of_a_struct_of_a_field_of_nothing_is_not_refused_as_of_other_fields() {
    let amount = expression_from(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        Vec::new(),
    );
    let held = after(
        struct_of_an_untold_field(),
        call(
            "Expr.shift",
            json!({ "n": amount, "fill_value": struct_of_an_untold_field() }),
        ),
    );
    assert_eq!(walked(held).refusal(), None);
}
