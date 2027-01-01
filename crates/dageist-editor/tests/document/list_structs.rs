//! What the walk says of the calls after a `List` or an `Array` of `Struct`, and after what makes
//! one: the fields that it gives, which are those of the values and never those that the tables of
//! allowed combinations measured, and what it says where it does not know them.
//!
//! The table holds `dated` (a `List` of structs of a `Date` field `d`), `counted` (a `List` of
//! structs of an `Int64` field `n`), `pairs` (an `Array` of width 2 of structs of a `Date`) and
//! `one` (a `Struct` of a `Date`). Every expected value is worked out by hand from what Python
//! Polars 2.2.0 plans for such a table.

use crate::support::{
    FixtureEngine, RequestContext, call, col_call, column_argument, document, expression_from,
    many, schema, step,
};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{
    Dtype, Field, Inputs, RefusalSource, Rule, Schema, Segment, TimeZonePolicy, polars::RangeCount,
};
use serde_json::{Value, json};

fn dated() -> Dtype {
    Dtype::Struct(vec![Field::new("d", Dtype::Date)])
}

fn counted() -> Dtype {
    Dtype::Struct(vec![Field::new("n", Dtype::Int64)])
}

fn list(inner: Dtype) -> Dtype {
    Dtype::List(Box::new(inner))
}

fn source() -> Schema {
    schema([
        ("dated", list(dated())),
        ("counted", list(counted())),
        ("pairs", Dtype::Array(Box::new(dated()), 2)),
        ("one", dated()),
        ("below", Dtype::Decimal(10, 2)),
        ("flag", Dtype::Boolean),
        ("nulls", list(Dtype::Null)),
        ("strings", Dtype::Array(Box::new(Dtype::String), 2)),
    ])
}

/// The walk of a `select` of `col(column)` followed by `methods`.
fn walk(column: &str, methods: Vec<Value>) -> Walk {
    walk_of(expression_from(col_call(column), methods))
}

/// The walk of a `select` of the expression `held`.
fn walk_of(held: Value) -> Walk {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let document = Document::read(
        &document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![held]) }),
        )]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let engine = FixtureEngine::with_range(|_| Ok(RangeCount::Exact(2)));
    let context = engine.context(&request);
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

/// The dtype that the walk gives after the last call of the item, where it tells one.
fn told(walk: &Walk) -> Option<Dtype> {
    assert_eq!(walk.refusal(), None);
    let path = [Segment::Parameter("exprs".to_owned()), Segment::Item(0)];
    walk.expressions()
        .iter()
        .find(|expression| expression.location().path() == path)
        .expect("the item")
        .calls()
        .last()
        .and_then(|call| call.verdict()?.allowance()?.result()?.dtype())
        .cloned()
}

fn bare(method: &str) -> Value {
    call(method, json!({}))
}

#[test]
fn each_call_that_takes_or_gathers_the_elements_gives_their_fields() {
    let over_join = call(
        "Expr.over",
        json!({
            "partition_by": many(vec![column_argument("one")]),
            "mapping_strategy": { "choice": "join" },
        }),
    );
    let cases = [
        ("dated", vec![bare("Expr.list.first")], dated()),
        ("dated", vec![bare("Expr.explode")], dated()),
        ("dated", vec![bare("Expr.list.reverse")], list(dated())),
        ("dated", vec![bare("Expr.implode")], list(list(dated()))),
        ("dated", vec![over_join], list(list(dated()))),
        ("pairs", vec![bare("Expr.arr.first")], dated()),
        ("pairs", vec![bare("Expr.arr.to_list")], list(dated())),
        // `implode` of a `Struct` gives a list of a `Struct` of the same fields.
        ("one", vec![bare("Expr.implode")], list(dated())),
        (
            "dated",
            vec![bare("Expr.to_physical")],
            list(Dtype::Struct(vec![Field::new("d", Dtype::Int32)])),
        ),
    ];
    for (column, methods, expected) in cases {
        let walked = walk(column, methods.clone());
        assert_eq!(told(&walked), Some(expected), "{column}: {methods:?}");
    }
}

#[test]
fn a_field_of_an_element_is_read_as_the_column_holds_it() {
    let methods = vec![
        bare("Expr.list.first"),
        call("Expr.struct.field", json!({ "name": { "field": "d" } })),
    ];
    assert_eq!(told(&walk("dated", methods)), Some(Dtype::Date));
}

#[test]
fn a_call_beside_structs_of_other_fields_cannot_be_told() {
    let other = column_argument("counted");
    for (method, given) in [
        ("Expr.append", other.clone()),
        ("Expr.eq", other.clone()),
        ("Expr.list.concat", many(vec![other])),
    ] {
        let walked = walk("dated", vec![call(method, json!({ "other": given }))]);
        assert_eq!(walked.refusal(), None, "{method}");
        assert!(
            walked
                .not_known()
                .is_some_and(|words| words.contains("different fields")),
            "{method}: {:?}",
            walked.not_known()
        );
    }
}

#[test]
fn a_cast_of_a_list_of_structs_takes_a_list_of_strings_alone() {
    let cast = |dtype: &str| call("Expr.cast", json!({ "dtype": { "dtype": dtype } }));
    for column in ["dated", "counted"] {
        let walked = walk(column, vec![cast("List(Int64)")]);
        assert_eq!(
            walked.refusal().map(|refusal| refusal.refusal().source()),
            Some(RefusalSource::Rule(Rule::NestedStructCastsToStrings)),
            "{column}"
        );
        assert_eq!(
            told(&walk(column, vec![cast("List(String)")])),
            Some(list(Dtype::String)),
            "{column}"
        );
    }
}

#[test]
fn a_rule_that_reads_the_fields_reads_those_of_the_values() {
    // A slice of an `Array` that makes an `Array` gives a field that Polars stores as another
    // dtype under the wrong dtype.
    let cut = call("Expr.arr.head", json!({ "as_array": { "boolean": true } }));
    assert_eq!(
        walk("pairs", vec![cut])
            .refusal()
            .map(|refusal| refusal.refusal().source()),
        Some(RefusalSource::Rule(Rule::ArrayCutKeepsItsDtype))
    );
}

#[test]
fn a_count_of_structs_of_unknown_fields_gives_no_measured_field() {
    // The walk does not carry the fields of a condition of two `Struct`s.
    let counts = || expression_from(col_call("dated"), vec![bare("Expr.value_counts")]);
    let literal = call("polars.lit", json!({ "value": { "boolean": true } }));
    let condition = expression_from(
        call(
            "polars.when",
            json!({ "predicates": many(vec![expression_from(literal, Vec::new())]) }),
        ),
        vec![
            call("When.then", json!({ "statement": counts() })),
            call("Then.otherwise", json!({ "statement": counts() })),
            bare("Expr.value_counts"),
        ],
    );
    let dtype = told(&walk_of(condition)).expect("a dtype");
    assert!(
        matches!(&dtype, Dtype::Struct(fields) if !format!("{fields:?}").contains("\"x\"")),
        "{dtype:?}"
    );
}

#[test]
fn a_repeat_of_a_list_of_structs_is_cast_to_strings_alone() {
    let repeated = |dtype: &str| {
        walk_of(expression_from(
            call(
                "polars.repeat",
                json!({
                    "value": expression_from(col_call("dated"), vec![bare("Expr.first")]),
                    "n": expression_from(
                        call("polars.lit", json!({ "value": { "integer": 2 } })),
                        Vec::new(),
                    ),
                    "dtype": { "dtype": dtype },
                }),
            ),
            Vec::new(),
        ))
    };
    assert_eq!(
        repeated("List(Int64)")
            .refusal()
            .map(|refusal| refusal.refusal().source()),
        Some(RefusalSource::Rule(Rule::NestedStructCastsToStrings))
    );
    assert_eq!(repeated("List(String)").refusal(), None);
}

/// A null literal as a count, a length or a share says nothing of a list of structs: the walk
/// neither refuses it nor claims a dtype.
#[test]
fn a_null_count_of_a_list_of_structs_is_not_judged() {
    let null = || {
        expression_from(
            call("polars.lit", json!({ "value": { "boolean": null } })),
            Vec::new(),
        )
    };
    for (method, parameter) in [
        ("Expr.head", "n"),
        ("Expr.slice", "length"),
        ("Expr.sample", "fraction"),
    ] {
        let mut given = json!({});
        given[parameter] = null();
        if method == "Expr.slice" {
            given["offset"] = expression_from(
                call("polars.lit", json!({ "value": { "integer": 0 } })),
                Vec::new(),
            );
        }
        let walked = walk("dated", vec![call(method, given)]);
        assert_eq!(walked.refusal(), None, "{method}");
        assert!(walked.not_known().is_some(), "{method}");
    }
}

/// A list of `Null` and an array of `String` are read as a list and an array of numbers, which
/// says nothing of a shift beside structs: Polars casts the nulls to the structs and the structs
/// to strings.
#[test]
fn a_shift_of_structs_beside_a_list_of_nulls_or_strings_is_not_judged() {
    for (column, filled_with) in [("nulls", "dated"), ("dated", "nulls"), ("dated", "strings")] {
        let fill = expression_from(col_call(filled_with), vec![bare("Expr.first")]);
        let walked = walk(
            column,
            vec![call(
                "Expr.shift",
                json!({
                    "n": expression_from(
                        call("polars.lit", json!({ "value": { "integer": 1 } })),
                        Vec::new(),
                    ),
                    "fill_value": fill,
                }),
            )],
        );
        assert_eq!(walked.refusal(), None, "{column}");
        assert!(walked.not_known().is_some(), "{column}");
    }
}

/// A function that puts lists of structs in one dtype keeps a field of a class alone, which a call
/// after the field is read is judged by.
#[test]
fn a_gathered_list_of_structs_keeps_the_class_of_a_field_of_no_dtype_in_full() {
    let held = || {
        expression_from(
            call(
                "polars.struct",
                json!({ "exprs": many(vec![expression_from(
                    col_call("below"),
                    vec![bare("Expr.sort")],
                )]) }),
            ),
            vec![bare("Expr.implode")],
        )
    };
    let gathered = expression_from(
        call(
            "polars.coalesce",
            json!({ "exprs": held(), "more_exprs": many(vec![held()]) }),
        ),
        vec![
            bare("Expr.list.first"),
            call(
                "Expr.struct.field",
                json!({ "name": { "field": "below" }, "more_names": many(Vec::new()) }),
            ),
            call(
                "Expr.shift",
                json!({
                    "n": expression_from(
                        call("polars.lit", json!({ "value": { "integer": 1 } })),
                        Vec::new(),
                    ),
                    "fill_value": expression_from(col_call("flag"), vec![bare("Expr.first")]),
                }),
            ),
        ],
    );
    assert!(walk_of(gathered).refusal().is_some());
}
