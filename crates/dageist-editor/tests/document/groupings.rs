//! A step that groups a table: `group_by`, the calls on the group by that follow it, and the
//! reasons an expression that does not end as Python's does is refused before Polars is asked.

use dageist_editor::document::{Cause, Document, ReadError};
use dageist_engine_contract::{Dtype, Location, Segment, StepId, TimeZonePolicy};
use serde_json::{Value, json};

use crate::support::{
    RequestContext, call, col_then, column_argument, document, engine_context, expression_from,
    grouping, many, schema,
};

fn parameter(name: &str) -> Segment {
    Segment::Parameter(name.to_owned())
}

/// The key `k` of a group by.
fn by_k() -> Value {
    json!({ "list": [column_argument("k")] })
}

fn finish(entry: &str, arguments: Value) -> Value {
    call(entry, arguments)
}

fn len() -> Value {
    finish("LazyGroupBy.len", json!({}))
}

/// A `having` that keeps the groups in which every Boolean `b` is true.
fn having() -> Value {
    finish(
        "LazyGroupBy.having",
        json!({ "predicates": many(vec![col_then("b", vec![call("Expr.all", json!({}))])]) }),
    )
}

fn refused(steps: Vec<Value>) -> dageist_editor::document::DocumentRefusal {
    match Document::read(&document(steps), TimeZonePolicy::Validate) {
        Err(ReadError::Refused(refusal)) => refusal,
        other => panic!("not refused: {other:?}"),
    }
}

fn location_of(id: &str, way: Vec<Segment>) -> Location {
    way.into_iter().fold(
        Location::of_step(0, Some(StepId::new(id).expect("an id"))),
        Location::then,
    )
}

#[test]
fn a_step_that_groups_is_written_back_exactly() {
    let text = concat!(
        r#"{"version":1,"steps":[{"id":"g","call":{"entry":"LazyFrame.group_by","arguments":{"by":{"list":["#,
        r#"{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["k"]}}},"methods":[]}}]},"maintain_order":{"boolean":true}}},"#,
        r#""methods":[{"entry":"LazyGroupBy.having","arguments":{"predicates":{"list":["#,
        r#"{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[]}}]}}},"#,
        r#"{"entry":"LazyGroupBy.len","arguments":{"name":{"string":"rows"}}}]},"#,
        r#"{"id":"s","call":{"entry":"LazyFrame.head","arguments":{}}}]}"#,
    );
    let document = Document::read(text, TimeZonePolicy::Validate).expect("a document");
    assert_eq!(document.steps().len(), 2);
    assert_eq!(document.write(), text);
    // A step that does not group holds no `then`.
    let written: Value = serde_json::from_str(&document.write()).expect("JSON");
    assert!(written["steps"][1].get("methods").is_none());
}

#[test]
fn an_expression_that_stops_before_a_finishing_call_is_refused_with_the_reason() {
    for then in [vec![], vec![having()]] {
        let refusal = refused(vec![grouping("g", json!({ "by": by_k() }), then)]);
        assert!(
            refusal.to_string().contains("finish `group_by` with `agg`"),
            "{refusal}"
        );
    }
    // Where it stops is the step, or the last call it has.
    let refusal = refused(vec![grouping("g", json!({ "by": by_k() }), vec![])]);
    assert_eq!(refusal.location(), &location_of("g", vec![]));
    let refusal = refused(vec![grouping("g", json!({ "by": by_k() }), vec![having()])]);
    assert_eq!(
        refusal.location(),
        &location_of("g", vec![Segment::Method(0)])
    );
}

#[test]
fn a_call_that_cannot_follow_the_one_before_it_is_refused_at_its_location() {
    let cases: [(Vec<Value>, usize, &str); 4] = [
        (vec![len(), len()], 1, "a finished `group_by`"),
        (vec![len(), having()], 1, "a finished `group_by`"),
        (
            vec![having(), having(), len()],
            1,
            "`group_by` with `having`",
        ),
        (
            vec![having(), len(), finish("LazyGroupBy.sum", json!({}))],
            2,
            "a finished `group_by`",
        ),
    ];
    for (then, at, found) in cases {
        let refusal = refused(vec![grouping("g", json!({ "by": by_k() }), then)]);
        assert_eq!(
            refusal.location(),
            &location_of("g", vec![Segment::Method(at)])
        );
        let words = refusal.to_string();
        assert!(words.contains(found), "{words}");
        assert!(words.contains("must follow"), "{words}");
    }
}

#[test]
fn only_a_step_that_groups_holds_calls_after_its_own() {
    // The calls of a group by follow `group_by` and no other call.
    let sorted = json!({
        "id": "s",
        "call": call("LazyFrame.sort", json!({ "by": json!({ "list": [column_argument("k")] }) })),
        "methods": [len()],
    });
    let refusal = refused(vec![sorted]);
    assert_eq!(
        refusal.location(),
        &location_of("s", vec![Segment::Method(0)])
    );
    assert!(
        refusal.to_string().contains("a step without `group_by`"),
        "{refusal}"
    );
    // A method of an expression is no call of a group by.
    let refusal = refused(vec![grouping(
        "g",
        json!({ "by": by_k() }),
        vec![finish("Expr.sum", json!({}))],
    )]);
    assert_eq!(
        refusal.location(),
        &location_of("g", vec![Segment::Method(0)])
    );
    assert!(
        matches!(refusal.cause(), Cause::WrongPosition { .. }),
        "{refusal}"
    );
    // A `then` that is not an array of calls is a document that is not read.
    let text = document(vec![
        json!({ "id": "g", "call": call("LazyFrame.group_by", json!({ "by": by_k() })), "methods": {} }),
    ]);
    assert!(Document::read(&text, TimeZonePolicy::Validate).is_err());
}

fn walk_of(then: Vec<Value>) -> dageist_editor::document::Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine_context(&request);
    let document = Document::read(
        &document(vec![grouping("g", json!({ "by": by_k() }), then)]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    document.steps()[0]
        .walk(
            0,
            &schema([
                ("k", Dtype::String),
                ("x", Dtype::Int64),
                ("y", Dtype::Float64),
                ("b", Dtype::Boolean),
            ]),
            &dageist_engine_contract::Inputs::new().facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

#[test]
fn a_numeric_literal_stands_alone_in_a_having_and_must_be_a_boolean_beside_another() {
    let literal = || crate::support::integer_literal(1);
    let having = |predicates: Vec<Value>| {
        finish(
            "LazyGroupBy.having",
            json!({ "predicates": many(predicates) }),
        )
    };
    // Alone, Polars casts a numeric literal to a Boolean to keep the group or not.
    let walk = walk_of(vec![having(vec![literal()]), len()]);
    assert!(walk.refusal().is_none(), "{:?}", walk.refusal());
    // Beside another predicate, which Polars combines it with, it must be a Boolean.
    let walk = walk_of(vec![having(vec![literal(), literal()]), len()]);
    let refusal = walk
        .refusal()
        .expect("a numeric literal beside another predicate");
    assert_eq!(
        refusal.location(),
        &location_of(
            "g",
            vec![
                Segment::Method(0),
                parameter("predicates"),
                Segment::Item(0)
            ]
        )
    );
    assert!(refusal.at_end());
}

#[test]
fn the_refusal_of_an_integer_literal_in_a_having_says_how_many_predicates_stand_beside_it() {
    let having = |predicates: Vec<Value>| {
        finish(
            "LazyGroupBy.having",
            json!({ "predicates": many(predicates) }),
        )
    };
    let integer = || crate::support::integer_literal(1);
    let clause = |predicates: Vec<Value>| {
        let walk = walk_of(vec![having(predicates), len()]);
        let refusal = walk
            .refusal()
            .expect("an integer literal beside other predicates");
        dageist_catalog::allowed::reason_parts(refusal.refusal())
            .detail()
            .map(str::to_owned)
    };
    assert_eq!(
        clause(vec![integer(), integer()]).as_deref(),
        Some("beside 1 other predicate")
    );
    assert_eq!(
        clause(vec![integer(), integer(), integer()]).as_deref(),
        Some("beside 2 other predicates")
    );
}

#[test]
fn item_of_a_null_literal_of_a_dtype_stands_alone_in_a_having_as_the_literal_does() {
    // A null literal alone is cast to a `Boolean` by a `having`, also one of a dtype such as
    // `String`, and `item` of it is that null.
    let null = || {
        call(
            "polars.lit",
            json!({ "value": { "boolean": null }, "dtype": { "dtype": "String" } }),
        )
    };
    let held = expression_from(null(), vec![call("Expr.item", json!({}))]);
    let having = finish(
        "LazyGroupBy.having",
        json!({ "predicates": many(vec![held]) }),
    );
    let walk = walk_of(vec![having, len()]);
    assert!(walk.refusal().is_none(), "{:?}", walk.refusal());
}
