//! Exact raw call data, flat node grammar, and document location round trips.

use dageist_engine_contract::wire::{ModelError, WireCall, WireLocation, WireStepId};
use dageist_engine_contract::{
    Call, DocumentDtype, Expression, Location, NamedArgument, Root, Segment, StepId,
    TimeZonePolicy, Value,
};
use serde_json::{Value as Json, json};

fn encoded(call: &Call) -> Json {
    serde_json::to_value(WireCall::from_model(call).expect("a bounded call")).expect("call JSON")
}

fn decoded(json: Json) -> Result<Call, ModelError> {
    serde_json::from_value::<WireCall>(json)
        .expect("a wire call")
        .into_model(TimeZonePolicy::Validate)
}

#[test]
fn authored_call_nodes_keep_duplicate_arguments_and_unset_in_order() {
    let call = Call::from_parts(
        "test.unknown",
        vec![
            NamedArgument::new("same", Value::Boolean(None)),
            NamedArgument::new("same", Value::Integer(i64::MIN)),
            NamedArgument::new(
                "",
                Value::TimeZone(Some("raw/not-a-canonical-zone".to_owned())),
            ),
            NamedArgument::new("expr", Value::Expression(Expression::hole())),
        ],
    );
    let expected = json!({"nodes": [
        {"boolean":{"value":null}},
        {"named_argument":{"parameter":"same"}},
        {"integer":{"value":"-9223372036854775808"}},
        {"named_argument":{"parameter":"same"}},
        {"time_zone":{"value":"raw/not-a-canonical-zone"}},
        {"named_argument":{"parameter":""}},
        {"root_hole":{}},
        {"expression":{"methods":0}},
        {"named_argument":{"parameter":"expr"}},
        {"call":{"entry_id":"test.unknown","arguments":4}}
    ]});
    assert_eq!(encoded(&call), expected);
    let found = decoded(expected).expect("no catalogue admission occurs here");
    assert_eq!(found, call);
    assert_eq!(found.argument("same"), Some(&Value::Boolean(None)));
    assert_eq!(found.argument("omitted"), None);
}

#[test]
fn every_raw_value_variant_round_trips_and_methods_and_pairs_stay_in_order() {
    let inner = Expression::from_parts(
        Root::Call(Call::from_parts("start", vec![])),
        vec![
            Call::from_parts(
                "z",
                vec![NamedArgument::new("p", Value::Boolean(Some(false)))],
            ),
            Call::from_parts("a", vec![]),
        ],
    );
    let pairs = vec![
        (Value::String("key".into()), Value::Integer(i64::MAX)),
        (Value::String("key".into()), Value::Table("other".into())),
        (Value::String("last".into()), Value::Expression(inner)),
    ];
    let raw = Call::from_parts(
        "",
        vec![NamedArgument::new(
            "many",
            Value::List(vec![
                Value::Columns(vec!["z".into(), "a".into(), "z".into()]),
                Value::Field("member".into()),
                Value::Float(1.25),
                Value::String("value".into()),
                Value::Boolean(Some(true)),
                Value::Choice("unchecked choice".into()),
                Value::Dtype(
                    DocumentDtype::parse("List(Int64)", TimeZonePolicy::Validate)
                        .expect("a document dtype"),
                ),
                Value::Duration("non-duration raw string".into()),
                Value::Pattern("[".into()),
                Value::TimeZone(None),
                Value::Path("path\nwith\0bytes".into()),
                Value::Pairs(pairs),
                Value::Expression(Expression::input("bound input")),
                Value::None,
            ]),
        )],
    );
    let json = encoded(&raw);
    assert_eq!(decoded(json).expect("all nodes decode"), raw);
}

#[test]
fn authored_float_bits_keep_negative_zero_and_nonfinite_payloads() {
    for (bits, spelling) in [
        (0x8000_0000_0000_0000, "8000000000000000"),
        (0x7ff0_0000_0000_0000, "7ff0000000000000"),
        (0xfff0_0000_0000_0000, "fff0000000000000"),
        (0x7ff8_0000_0000_0123, "7ff8000000000123"),
    ] {
        let call = Call::from_parts(
            "literal",
            vec![NamedArgument::new(
                "value",
                Value::Float(f64::from_bits(bits)),
            )],
        );
        let expected = json!({"nodes": [
            {"float":{"bits":spelling}},
            {"named_argument":{"parameter":"value"}},
            {"call":{"entry_id":"literal","arguments":1}},
        ]});
        assert_eq!(encoded(&call), expected);
        let found = decoded(expected).expect("bits are raw authored data");
        let Some(Value::Float(value)) = found.argument("value") else {
            panic!("expected float");
        };
        assert_eq!(value.to_bits(), bits);
    }
}

#[test]
fn node_records_are_closed_and_nullable_leaves_require_their_field() {
    for source in [
        r#"{}"#,
        r#"{"nodes":[],"extra":0}"#,
        r#"{"nodes":[],"nodes":[]}"#,
        r#"{"nodes":[{"unknown":{}}]}"#,
        r#"{"nodes":[{"boolean":{}}]}"#,
        r#"{"nodes":[{"time_zone":{}}]}"#,
        r#"{"nodes":[{"boolean":{"value":null,"extra":0}}]}"#,
        r#"{"nodes":[{"boolean":{"value":false,"value":null}}]}"#,
        r#"{"nodes":[{"root_hole":{"extra":0}}]}"#,
        r#"{"nodes":[{"integer":{"value":1}}]}"#,
        r#"{"nodes":[{"call":{"entry_id":"name"}}]}"#,
    ] {
        assert!(
            serde_json::from_str::<WireCall>(source).is_err(),
            "{source}"
        );
    }
}

#[test]
fn decoding_checks_child_counts_types_and_root() {
    let leaf = json!({"integer":{"value":"1"}});
    let root = json!({"call":{"entry_id":"root","arguments":0}});
    for nodes in [
        vec![],
        vec![leaf.clone()],
        vec![leaf.clone(), root.clone()],
        vec![json!({"named_argument":{"parameter":"p"}})],
        vec![
            leaf.clone(),
            json!({"call":{"entry_id":"root","arguments":1}}),
        ],
        vec![leaf.clone(), json!({"root_call":{}})],
        vec![root.clone(), json!({"expression":{"methods":0}})],
        vec![
            json!({"root_input":{"name":"input"}}),
            leaf.clone(),
            json!({"expression":{"methods":1}}),
        ],
        vec![root.clone(), json!({"list":{"items":1}})],
        vec![leaf.clone(), root, json!({"pairs":{"entries":1}})],
        vec![leaf, json!({"list":{"items":u64::MAX}})],
    ] {
        assert!(
            matches!(
                decoded(json!({"nodes":nodes})),
                Err(ModelError::Shape { .. }) | Err(ModelError::Invalid { .. })
            ),
            "{nodes:?}"
        );
    }
    assert!(matches!(
        decoded(json!({"nodes":[{"pairs":{"entries":u64::MAX}}]})),
        Err(ModelError::Shape { .. }) | Err(ModelError::Invalid { .. }),
    ));
}

#[test]
fn decoding_rejects_noncanonical_numeric_strings() {
    for node in [
        json!({"integer":{"value":"01"}}),
        json!({"integer":{"value":"+1"}}),
        json!({"integer":{"value":"-0"}}),
        json!({"integer":{"value":"9223372036854775808"}}),
        json!({"float":{"bits":"7FF0000000000000"}}),
        json!({"float":{"bits":"80000000"}}),
        json!({"float":{"bits":"800000000000000g"}}),
    ] {
        assert!(
            matches!(
                decoded(json!({"nodes":[node]})),
                Err(ModelError::Invalid { .. })
            ),
            "{node}"
        );
    }
}

#[test]
fn call_model_depth_is_128_and_does_not_depend_on_json_nesting() {
    fn nested(wrappers: usize) -> Call {
        let value = (0..wrappers).fold(Value::Integer(1), |value, _| Value::List(vec![value]));
        Call::from_parts("root", vec![NamedArgument::new("p", value)])
    }
    let at_limit = nested(125);
    let json = serde_json::to_string(&WireCall::from_model(&at_limit).expect("128 model nodes"))
        .expect("shallow wire JSON");
    let round_trip = serde_json::from_str::<WireCall>(&json)
        .expect("normal serde JSON recursion limit suffices")
        .into_model(TimeZonePolicy::Validate)
        .expect("128 model nodes reconstruct");
    assert_eq!(round_trip, at_limit);
    assert!(matches!(
        WireCall::from_model(&nested(126)),
        Err(ModelError::TooDeep { limit: 128 })
    ));

    let mut nodes = vec![json!({"integer":{"value":"1"}})];
    nodes.extend((0..126).map(|_| json!({"list":{"items":1}})));
    nodes.push(json!({"named_argument":{"parameter":"p"}}));
    nodes.push(json!({"call":{"entry_id":"root","arguments":1}}));
    assert!(matches!(
        decoded(json!({"nodes":nodes})),
        Err(ModelError::TooDeep { limit: 128 })
    ));
}

#[test]
fn locations_keep_relative_and_indexed_anchors_and_every_path_segment() {
    let id = StepId::new(" x😀 ").expect("nonempty id");
    let relative = Location::default()
        .then(Segment::Parameter("named_exprs".into()))
        .then(Segment::Item(3))
        .then(Segment::Key(1))
        .then(Segment::Value(2))
        .then(Segment::Root)
        .then(Segment::Method(4));
    let step_id_json = serde_json::to_value(WireStepId::from_model(&id)).expect("an ID serializes");
    assert_eq!(step_id_json, json!(" x😀 "));
    assert_eq!(
        serde_json::from_value::<WireStepId>(step_id_json)
            .expect("ID JSON")
            .into_model()
            .expect("nonempty ID"),
        id,
    );
    assert_eq!(
        serde_json::to_value(WireLocation::from_model(&relative).expect("a relative location"))
            .expect("location JSON"),
        json!({"step_index":null,"step_id":null,"path":[
            {"parameter":{"name":"named_exprs"}},
            {"item":{"index":3}},
            {"key":{"index":1}},
            {"value":{"index":2}},
            {"root":{}},
            {"method":{"index":4}}
        ]})
    );
    // The start of a query is in no step. A segment after `start` names a part of it.
    let start = Location::of_start().then(Segment::Parameter("empty".to_owned()));
    assert_eq!(
        serde_json::to_value(WireLocation::from_model(&start).expect("the start's location"))
            .expect("location JSON"),
        json!({"step_index":null,"step_id":null,"path":[
            {"start":{}},
            {"parameter":{"name":"empty"}}
        ]})
    );
    // The writer of a query is in no step either.
    let writer = Location::of_writer().then(Segment::Parameter("path".to_owned()));
    assert_eq!(
        serde_json::to_value(WireLocation::from_model(&writer).expect("the writer's location"))
            .expect("location JSON"),
        json!({"step_index":null,"step_id":null,"path":[
            {"writer":{}},
            {"parameter":{"name":"path"}}
        ]})
    );
    assert_eq!(writer.to_string(), "the writer, path");
    assert!(writer.is_of_writer() && !writer.is_of_start() && !start.is_of_writer());
    for location in [
        start,
        writer,
        Location::default(),
        relative.clone(),
        relative.clone().in_step(0, None),
        relative.in_step(usize::MAX, Some(id)),
    ] {
        let wire = WireLocation::from_model(&location).expect("a valid location");
        let json = serde_json::to_value(wire).expect("location JSON");
        let found = serde_json::from_value::<WireLocation>(json)
            .expect("location shape")
            .into_model()
            .expect("location model");
        assert_eq!(found, location);
        assert_eq!(found.to_string(), location.to_string());
    }
}

#[test]
fn locations_reject_missing_fields_empty_ids_and_ids_without_indexes() {
    let empty =
        serde_json::from_str::<WireStepId>(r#""""#).expect("empty string parses structurally");
    assert!(matches!(
        empty.into_model(),
        Err(ModelError::Invalid { .. })
    ));
    for source in [
        r#"{"step_id":null,"path":[]}"#,
        r#"{"step_index":null,"path":[]}"#,
        r#"{"step_index":null,"step_id":null}"#,
        r#"{"step_index":0,"step_id":null,"path":[{"root":{"unknown":0}}]}"#,
        r#"{"step_index":0,"step_id":null,"path":[{"method":{"index":0,"index":1}}]}"#,
    ] {
        assert!(
            serde_json::from_str::<WireLocation>(source).is_err(),
            "{source}"
        );
    }
    for json in [
        json!({"step_index":null,"step_id":"id","path":[]}),
        json!({"step_index":0,"step_id":"","path":[]}),
    ] {
        let wire = serde_json::from_value::<WireLocation>(json).expect("the wire shape is allowed");
        assert!(matches!(wire.into_model(), Err(ModelError::Invalid { .. })));
    }
}

#[test]
fn only_the_dtype_leaf_uses_the_supplied_timezone_policy() {
    let spelling = "Datetime(time_unit='us', time_zone='Unknown/Zone')";
    let json = json!({"nodes": [
        {"dtype":{"value":{"spelling":spelling,"unchecked_time_zone":true}}},
        {"named_argument":{"parameter":"dtype"}},
        {"call":{"entry_id":"literal","arguments":1}}
    ]});
    let wire = serde_json::from_value::<WireCall>(json.clone()).expect("a typed wire leaf");
    assert!(matches!(
        wire.clone().into_model(TimeZonePolicy::Validate),
        Err(ModelError::DocumentDtype(_))
    ));
    let bypass = wire
        .into_model(TimeZonePolicy::Bypass)
        .expect("the explicit bypass accepts the unchecked dtype");
    let Some(Value::Dtype(dtype)) = bypass.argument("dtype") else {
        panic!("expected a dtype argument");
    };
    assert!(dtype.has_unchecked_time_zone());
    assert_eq!(dtype.to_string(), spelling);
    assert_eq!(encoded(&bypass), json);
}

#[test]
fn a_large_utf8_argument_is_preserved_as_one_leaf() {
    let string = "résumé\n📄\0".repeat(24_000);
    let call = Call::from_parts(
        "literal",
        vec![NamedArgument::new("value", Value::String(string))],
    );
    let encoded = serde_json::to_vec(&WireCall::from_model(&call).expect("a shallow call"))
        .expect("wire JSON");
    assert!(encoded.len() > 256 * 1024);
    let wire = serde_json::from_slice::<WireCall>(&encoded).expect("wire JSON");
    assert_eq!(
        wire.into_model(TimeZonePolicy::Validate)
            .expect("a shallow call"),
        call,
    );
}
