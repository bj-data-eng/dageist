//! What the walk reports of a `concat`: where a rule refuses its tables, and what it cannot tell.
//! The independent Polars plan for these cases is in the engine-fuzz `concat` grid.

use crate::support::{FixtureEngine, RequestContext, document, schema, step};
use dageist_editor::document::{Document, Walk};
use dageist_engine_contract::{
    Dtype, Inputs, RefusalSource, Rule, Schema, Segment, TimeZonePolicy,
};
use serde_json::{Value, json};

/// The table of the step: an integer `k` and a decimal `d`.
fn table() -> Schema {
    schema([("k", Dtype::Int64), ("d", Dtype::Decimal(5, 0))])
}

/// Walks a `concat` of the table of the step and the connected tables `others`, each named by its
/// position, with `arguments` besides `items`.
fn walked(others: &[Schema], items: &[&str], mut arguments: Value) -> Walk {
    let engine = FixtureEngine::with_time_zone_policy(TimeZonePolicy::Validate);
    let mut inputs = Inputs::new();
    for (at, other) in others.iter().enumerate() {
        let name = format!("t{at}");
        inputs
            .add_frame(&name, &name, &engine.frame(other.clone()))
            .expect("a name once");
    }
    let tables: Vec<Value> = items.iter().map(|name| json!({ "table": name })).collect();
    arguments["items"] = json!({ "list": tables });
    let document = Document::read(
        &document(vec![step("s", "polars.concat", arguments)]),
        TimeZonePolicy::Validate,
    )
    .expect("a document");
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let context = engine.context(&request);
    document.steps()[0]
        .walk(
            0,
            &table(),
            &inputs.facts(context.engine, context.request),
            context.questions(),
        )
        .expect("the fixture supplies schema and questions")
}

fn how(word: &str) -> Value {
    json!({ "how": { "choice": word } })
}

fn refused(walk: &Walk) -> Option<(Vec<Segment>, Rule, Option<String>)> {
    walk.refusal().map(|refusal| {
        let RefusalSource::Rule(rule) = refusal.refusal().source() else {
            panic!("{:?}", refusal.refusal())
        };
        (
            refusal.location().path().to_vec(),
            rule,
            refusal.column().map(str::to_owned),
        )
    })
}

fn items() -> Segment {
    Segment::Parameter("items".to_owned())
}

#[test]
fn the_names_of_a_vertical_concat_are_refused_at_the_table_that_differs() {
    let swapped = schema([("d", Dtype::Decimal(5, 0)), ("k", Dtype::Int64)]);
    let walk = walked(&[table(), swapped], &["t0", "t1"], how("vertical"));
    assert_eq!(
        refused(&walk),
        Some((
            vec![items(), Segment::Item(1)],
            Rule::VerticalConcatColumnsMatch,
            None
        ))
    );
    // `how` left out is `vertical`.
    let walk = walked(
        &[schema([("k", Dtype::Int64)])],
        &["t0"],
        Value::Object(serde_json::Map::new()),
    );
    assert_eq!(
        refused(&walk).map(|(_, rule, _)| rule),
        Some(Rule::VerticalConcatColumnsMatch)
    );
}

#[test]
fn a_decimal_of_another_scale_is_refused_at_its_table_and_column() {
    let scaled = schema([("k", Dtype::Int64), ("d", Dtype::Decimal(12, 1))]);
    for word in ["vertical", "diagonal"] {
        let walk = walked(std::slice::from_ref(&scaled), &["t0"], how(word));
        assert_eq!(
            refused(&walk),
            Some((
                vec![items(), Segment::Item(0)],
                Rule::ConcatDecimalsAreOneDtype,
                Some("d".to_owned())
            )),
            "{word}"
        );
    }
    for word in ["vertical_relaxed", "diagonal_relaxed", "horizontal_extend"] {
        let walk = walked(std::slice::from_ref(&scaled), &["t0"], how(word));
        assert_eq!(refused(&walk), None, "{word}");
    }
}

#[test]
fn a_column_that_does_not_cast_to_the_supertype_is_refused_at_its_table() {
    // The supertype of `Int64` and `String` is `String`, to which a `Duration` does not cast: the
    // table of the step is the one whose `k` casts, and the second of `items` does not.
    let strings = schema([("k", Dtype::String)]);
    let durations = schema([(
        "k",
        Dtype::Duration(dageist_engine_contract::TimeUnit::Microseconds),
    )]);
    let walk = walked(
        &[strings, durations],
        &["t0", "t1"],
        how("diagonal_relaxed"),
    );
    assert_eq!(
        refused(&walk),
        Some((
            vec![items(), Segment::Item(1)],
            Rule::ConcatCastsToTheSupertype,
            Some("k".to_owned())
        ))
    );
}

#[test]
fn the_table_of_the_step_is_refused_at_items() {
    // `k` of the step is `Int64` and casts to `Struct{x, y}` as no field of it.
    let fields = vec![
        dageist_engine_contract::Field::new("x", Dtype::Int64),
        dageist_engine_contract::Field::new("y", Dtype::Int64),
    ];
    let structs = schema([("k", Dtype::Struct(fields))]);
    let walk = walked(&[structs], &["t0"], how("diagonal_relaxed"));
    assert_eq!(
        refused(&walk),
        Some((
            vec![items()],
            Rule::ConcatCastsToTheSupertype,
            Some("k".to_owned())
        ))
    );
}

#[test]
fn an_integer_does_not_cast_to_a_struct_of_one_struct() {
    // The supertype of `Int64` and `Struct{k: Struct{z: Int64}}` is the latter. Polars casts a
    // number to a `Struct` of one field as that field, which it does not do for a field that is a
    // `Struct`: "Cannot cast from struct to other types", when it runs.
    let inner = vec![dageist_engine_contract::Field::new("z", Dtype::Int64)];
    let outer = vec![dageist_engine_contract::Field::new(
        "k",
        Dtype::Struct(inner),
    )];
    let nested = schema([("k", Dtype::Struct(outer))]);
    let walk = walked(&[nested], &["t0"], how("diagonal_relaxed"));
    assert_eq!(
        refused(&walk),
        Some((
            vec![items()],
            Rule::ConcatCastsToTheSupertype,
            Some("k".to_owned())
        ))
    );
}

#[test]
fn a_concat_of_one_table_asks_no_rule_and_an_unconnected_table_is_not_known() {
    let walk = walked(&[], &[], how("vertical"));
    assert_eq!(refused(&walk), None);
    assert_eq!(walk.not_known(), None);
    let walk = walked(&[], &["missing"], how("vertical"));
    assert_eq!(refused(&walk), None);
    let words = walk.not_known().expect("not known");
    assert!(
        words.ends_with("the schema of a connected table is not known"),
        "{words}"
    );
}

#[test]
fn an_align_takes_a_common_column_and_a_shared_column_in_every_table() {
    let other = schema([("x", Dtype::Int64)]);
    let walk = walked(&[other], &["t0"], how("align"));
    assert_eq!(
        refused(&walk),
        Some((vec![items()], Rule::AlignTakesACommonColumn, None))
    );
    // `k` is in two of three tables, so that no column is common to them all.
    let key = schema([("k", Dtype::Int64)]);
    let without = schema([("x", Dtype::Int64)]);
    let walk = walked(&[key, without], &["t0", "t1"], how("align"));
    assert_eq!(
        refused(&walk),
        Some((vec![items()], Rule::AlignTakesACommonColumn, None))
    );
    // `k` is in every table, and `x` in the second and third alone: it is refused at the third.
    let keyed = schema([("k", Dtype::Int64), ("x", Dtype::Int64)]);
    for word in [
        "align",
        "align_full",
        "align_inner",
        "align_left",
        "align_right",
    ] {
        let walk = walked(std::slice::from_ref(&keyed), &["t0", "t0"], how(word));
        assert_eq!(
            refused(&walk),
            Some((
                vec![items(), Segment::Item(1)],
                Rule::AlignSharedColumnsAreKeys,
                Some("x".to_owned())
            )),
            "{word}"
        );
        let walk = walked(std::slice::from_ref(&keyed), &["t0"], how(word));
        assert_eq!(refused(&walk), None, "{word}");
    }
}

#[test]
fn strict_is_refused_as_a_form_the_catalogue_omits() {
    let walk = walked(&[], &[], json!({ "strict": { "boolean": false } }));
    assert_eq!(
        refused(&walk).map(|(_, rule, _)| rule),
        Some(Rule::ConcatTakesNoStrict)
    );
}
