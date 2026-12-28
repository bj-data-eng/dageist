use dageist_engine_contract::wire::{ModelError, WireDocumentDtype, WireDtype, WireSchema};
use dageist_engine_contract::{
    CategoricalPhysical, Categories, DocumentDtype, Dtype, EnumCategories, Field, Schema, TimeUnit,
    TimeZonePolicy,
};
use serde_json::{Value, json};

#[test]
fn runtime_dtypes_keep_native_names_sizes_and_field_order() {
    let dtype = Dtype::Struct(vec![
        Field::new(
            "unknown zone",
            Dtype::List(Box::new(Dtype::Datetime(
                TimeUnit::Microseconds,
                Some("utc+03:17 (runtime label)".to_owned()),
            ))),
        ),
        Field::new("array", Dtype::Array(Box::new(Dtype::UInt128), 7)),
        Field::new("decimal", Dtype::Decimal(32, 19)),
        Field::new(
            "unclassified",
            Dtype::Unclassified {
                name: "raw".to_owned(),
                display: "Raw('long name')".to_owned(),
            },
        ),
        Field::new("empty", Dtype::Struct(vec![])),
    ]);
    let expected = json!({"nodes": [
        {"kind": "datetime", "unit": "us", "zone": "utc+03:17 (runtime label)"},
        {"kind": "list"},
        {"kind": "uint128"},
        {"kind": "array", "width": 7},
        {"kind": "decimal", "precision": 32, "scale": 19},
        {"kind": "unclassified", "name": "raw", "display": "Raw('long name')"},
        {"kind": "struct", "field_names": []},
        {"kind": "struct", "field_names": ["unknown zone", "array", "decimal", "unclassified", "empty"]}
    ]});

    assert_eq!(
        serde_json::to_value(WireDtype::from_model(&dtype).unwrap()).unwrap(),
        expected
    );
    let incoming = serde_json::from_value::<WireDtype>(expected).unwrap();
    assert_eq!(incoming.into_model().unwrap(), dtype);
}

#[test]
fn remaining_dtype_leaves_round_trip() {
    for dtype in [
        Dtype::Int8,
        Dtype::Int16,
        Dtype::Int32,
        Dtype::Int64,
        Dtype::Int128,
        Dtype::UInt8,
        Dtype::UInt16,
        Dtype::UInt32,
        Dtype::UInt64,
        Dtype::Float16,
        Dtype::Float32,
        Dtype::Float64,
        Dtype::String,
        Dtype::Binary,
        Dtype::Categorical(Categories::global()),
        Dtype::Categorical(Categories::new("n", "ns", CategoricalPhysical::UInt8)),
        Dtype::Enum(EnumCategories::listed_of(vec![
            "a".to_owned(),
            "b".to_owned(),
        ])),
        Dtype::Enum(EnumCategories::unlisted(70_000, [7; 32])),
        Dtype::Boolean,
        Dtype::Null,
        Dtype::Date,
        Dtype::Time,
        Dtype::Datetime(TimeUnit::Nanoseconds, None),
        Dtype::Duration(TimeUnit::Milliseconds),
    ] {
        let wire = WireDtype::from_model(&dtype).unwrap();
        let serialized = serde_json::to_string(&wire).unwrap();
        let decoded = serde_json::from_str::<WireDtype>(&serialized).unwrap();
        assert_eq!(decoded.into_model().unwrap(), dtype);
    }
}

#[test]
fn schemas_keep_order_and_reject_duplicate_names() {
    let schema = Schema::try_from_columns(vec![
        Field::new("z", Dtype::Duration(TimeUnit::Milliseconds)),
        Field::new("a", Dtype::Date),
        Field::new("A", Dtype::Time),
    ])
    .unwrap();
    let expected = json!({"columns": [
        {"name": "z", "dtype": {"nodes": [{"kind": "duration", "unit": "ms"}]}},
        {"name": "a", "dtype": {"nodes": [{"kind": "date"}]}},
        {"name": "A", "dtype": {"nodes": [{"kind": "time"}]}}
    ]});
    assert_eq!(
        serde_json::to_value(WireSchema::from_model(&schema).unwrap()).unwrap(),
        expected
    );
    let incoming = serde_json::from_value::<WireSchema>(expected).unwrap();
    assert_eq!(incoming.into_model().unwrap(), schema);
    let empty = serde_json::from_value::<WireSchema>(json!({"columns": []})).unwrap();
    assert_eq!(
        empty.into_model().unwrap(),
        Schema::try_from_columns(vec![]).unwrap()
    );
    let duplicate = serde_json::from_value::<WireSchema>(json!({"columns": [
        {"name": "a", "dtype": {"nodes": [{"kind": "date"}]}},
        {"name": "a", "dtype": {"nodes": [{"kind": "time"}]}}
    ]}))
    .unwrap();
    assert!(matches!(duplicate.into_model(), Err(ModelError::Schema(_))));
}

#[test]
fn malformed_shapes_and_members_are_rejected() {
    for nodes in [
        json!([]),
        json!([{"kind": "list"}]),
        json!([{"kind": "list"}, {"kind": "int64"}]),
        json!([{"kind": "int64"}, {"kind": "struct", "field_names": ["x", "y"]}]),
        json!([{"kind": "int64"}, {"kind": "date"}]),
    ] {
        let wire = serde_json::from_value::<WireDtype>(json!({"nodes": nodes})).unwrap();
        assert!(matches!(wire.into_model(), Err(ModelError::Shape { .. })));
    }

    for data in [
        r#"{"nodes": [{"kind": "unexpected"}]}"#,
        r#"{"nodes": [{"kind": "list", "extra": 1}]}"#,
        r#"{"nodes": [{"kind": "array"}]}"#,
        r#"{"nodes": [{"kind": "array", "width": -1}]}"#,
        r#"{"nodes": [{"kind": "array", "width": 18446744073709551616}]}"#,
        r#"{"nodes": [{"kind": "datetime", "unit": "us"}]}"#,
        r#"{"nodes": [{"kind": "datetime", "unit": "s", "zone": null}]}"#,
        r#"{"nodes": [{"kind": "datetime", "unit": {"us": null}, "zone": null}]}"#,
        r#"{"nodes": [{"kind": "datetime", "unit": "us", "zone": null, "zone": "UTC"}]}"#,
        r#"{"nodes": [{"kind": "int64", "kind": "time"}]}"#,
        r#"{"nodes": [], "extra": 1}"#,
    ] {
        assert!(serde_json::from_str::<WireDtype>(data).is_err(), "{data}");
    }
    for data in [
        r#"{"columns": [{"name":"x", "dtype":{"nodes":[{"kind":"null"}]}, "index":0}]}"#,
        r#"{"columns": [{"dtype":{"nodes":[{"kind":"null"}]}}]}"#,
    ] {
        assert!(serde_json::from_str::<WireSchema>(data).is_err(), "{data}");
    }
}

#[test]
fn runtime_depth_limit_is_checked_in_both_directions() {
    let mut dtype = Dtype::Int64;
    let mut nodes = vec![json!({"kind": "int64"})];
    for list_count in 0..=128 {
        if list_count >= 127 {
            let outgoing = WireDtype::from_model(&dtype);
            let incoming = serde_json::from_value::<WireDtype>(json!({"nodes": nodes})).unwrap();
            if list_count == 127 {
                assert_eq!(
                    serde_json::to_value(outgoing.unwrap()).unwrap(),
                    json!({"nodes": nodes})
                );
                assert_eq!(incoming.into_model().unwrap(), dtype);
            } else {
                assert!(matches!(outgoing, Err(ModelError::TooDeep { limit: 128 })));
                assert!(matches!(
                    incoming.into_model(),
                    Err(ModelError::TooDeep { limit: 128 })
                ));
            }
        }
        dtype = Dtype::List(Box::new(dtype));
        nodes.push(json!({"kind": "list"}));
    }
}

fn authored(spelling: &str, unchecked_time_zone: bool) -> WireDocumentDtype {
    serde_json::from_value::<WireDocumentDtype>(json!({
        "spelling": spelling,
        "unchecked_time_zone": unchecked_time_zone
    }))
    .unwrap()
}

#[test]
fn authored_dtypes_apply_the_supplied_policy_and_check_the_unchecked_bit() {
    let spelling = "List(Datetime(time_unit='us', time_zone='Unknown/Place'))";
    assert!(matches!(
        authored(spelling, true).into_model(TimeZonePolicy::Validate),
        Err(ModelError::DocumentDtype(_))
    ));
    let bypassed = authored(spelling, true)
        .into_model(TimeZonePolicy::Bypass)
        .unwrap();
    assert!(bypassed.has_unchecked_time_zone());
    assert_eq!(bypassed.to_string(), spelling);
    let encoded: Value =
        serde_json::to_value(WireDocumentDtype::from_model(&bypassed).unwrap()).unwrap();
    assert_eq!(
        encoded,
        json!({"spelling": spelling, "unchecked_time_zone": true})
    );
    assert!(matches!(
        authored(spelling, false).into_model(TimeZonePolicy::Bypass),
        Err(ModelError::Invalid {
            field: "unchecked_time_zone",
            ..
        })
    ));

    let known = "Datetime(time_unit='ms', time_zone='UTC')";
    for policy in [TimeZonePolicy::Validate, TimeZonePolicy::Bypass] {
        let accepted = authored(known, false).into_model(policy).unwrap();
        assert!(!accepted.has_unchecked_time_zone());
        assert_eq!(accepted.to_string(), known);
        assert!(matches!(
            authored(known, true).into_model(policy),
            Err(ModelError::Invalid {
                field: "unchecked_time_zone",
                ..
            })
        ));
        assert!(matches!(
            authored("Datetime(time_unit='ms', time_zone='utc')", false).into_model(policy),
            Err(ModelError::DocumentDtype(_))
        ));
    }
    assert!(serde_json::from_str::<WireDocumentDtype>(r#"{"spelling":"Date"}"#).is_err());
}

#[test]
fn authored_dtypes_keep_the_editor_grammar_and_list_limit() {
    let spelling = format!("{}Int64{}", "List(".repeat(32), ")".repeat(32));
    let dtype = DocumentDtype::parse(&spelling, TimeZonePolicy::Validate).unwrap();
    let encoded = WireDocumentDtype::from_model(&dtype).unwrap();
    assert_eq!(encoded.into_model(TimeZonePolicy::Validate).unwrap(), dtype);
    let deeper = format!("List({spelling})");
    for spelling in [
        deeper.as_str(),
        "Int64 ",
        "Datetime(time_unit='s', time_zone=None)",
        "Decimal",
    ] {
        assert!(matches!(
            authored(spelling, false).into_model(TimeZonePolicy::Validate),
            Err(ModelError::DocumentDtype(_))
        ));
    }
}
