//! Exact scalar wire records and model admission at the byte boundary.

use dageist_engine_contract::wire::{ModelError, WireLiteralValue, WireScalar};
use dageist_engine_contract::{Dtype, LiteralValue, Scalar, ScalarError, ScalarValue, TimeUnit};
use serde_json::{Value, json};

const SIGNED_MINIMUM: &str = r#"{"nodes":[{"dtype":{"nodes":[{"kind":"int128"}]},"value":{"kind":"integer","value":"-170141183460469231731687303715884105728"}}]}"#;
const UNSIGNED_MAXIMUM: &str = r#"{"nodes":[{"dtype":{"nodes":[{"kind":"uint128"}]},"value":{"kind":"unsigned","value":"340282366920938463463374607431768211455"}}]}"#;
const FLOAT16_NAN: &str = r#"{"nodes":[{"dtype":{"nodes":[{"kind":"float16"}]},"value":{"kind":"float16","value":"7e11"}}]}"#;
const FLOAT32_INFINITY: &str = r#"{"nodes":[{"dtype":{"nodes":[{"kind":"float32"}]},"value":{"kind":"float32","value":"ff800000"}}]}"#;
const FLOAT64_NEGATIVE_ZERO: &str = r#"{"nodes":[{"dtype":{"nodes":[{"kind":"float64"}]},"value":{"kind":"float64","value":"8000000000000000"}}]}"#;
const ORDERED_LIST: &str = concat!(
    r#"{"nodes":["#,
    r#"{"dtype":{"nodes":[{"kind":"int8"}]},"value":{"kind":"integer","value":"7"}},"#,
    r#"{"dtype":{"nodes":[{"kind":"int8"}]},"value":{"kind":"null"}},"#,
    r#"{"dtype":{"nodes":[{"kind":"int8"}]},"value":{"kind":"integer","value":"-2"}},"#,
    r#"{"dtype":{"nodes":[{"kind":"int8"},{"kind":"list"}]},"value":{"kind":"list","children":3}}]}"#,
);

fn scalar(dtype: Dtype, value: ScalarValue) -> Scalar {
    Scalar::new(dtype, value).expect("a valid scalar fixture")
}

fn decode(bytes: &str) -> Result<Scalar, ModelError> {
    serde_json::from_str::<WireScalar>(bytes)
        .expect("a structurally valid wire record")
        .into_model()
}

fn exact_scalar(model: &Scalar, bytes: &str) {
    let wire = WireScalar::from_model(model).unwrap();
    assert_eq!(serde_json::to_vec(&wire).unwrap(), bytes.as_bytes());
    assert_eq!(&decode(bytes).unwrap(), model);
}

#[test]
fn scalar_numeric_strings_match_independent_wire_bytes() {
    for (dtype, value, bytes) in [
        (
            Dtype::Int128,
            ScalarValue::Integer(i128::MIN),
            SIGNED_MINIMUM,
        ),
        (
            Dtype::UInt128,
            ScalarValue::Unsigned(u128::MAX),
            UNSIGNED_MAXIMUM,
        ),
        (Dtype::Float16, ScalarValue::Float16(0x7e11), FLOAT16_NAN),
        (
            Dtype::Float32,
            ScalarValue::Float32(0xff80_0000),
            FLOAT32_INFINITY,
        ),
        (
            Dtype::Float64,
            ScalarValue::Float64(0x8000_0000_0000_0000),
            FLOAT64_NEGATIVE_ZERO,
        ),
    ] {
        exact_scalar(&scalar(dtype, value), bytes);
    }
}

#[test]
fn temporal_values_keep_signed_decimal_ticks_and_runtime_timezone_spelling() {
    for (dtype, value, bytes) in [
        (
            Dtype::Date,
            ScalarValue::Date(-3),
            r#"{"nodes":[{"dtype":{"nodes":[{"kind":"date"}]},"value":{"kind":"date","value":"-3"}}]}"#,
        ),
        (
            Dtype::Time,
            ScalarValue::Time(42),
            r#"{"nodes":[{"dtype":{"nodes":[{"kind":"time"}]},"value":{"kind":"time","value":"42"}}]}"#,
        ),
        (
            Dtype::Datetime(
                TimeUnit::Nanoseconds,
                Some("observed/backend-zone".to_owned()),
            ),
            ScalarValue::Datetime(i64::MIN),
            r#"{"nodes":[{"dtype":{"nodes":[{"kind":"datetime","unit":"ns","zone":"observed/backend-zone"}]},"value":{"kind":"datetime","value":"-9223372036854775808"}}]}"#,
        ),
        (
            Dtype::Duration(TimeUnit::Milliseconds),
            ScalarValue::Duration(-9),
            r#"{"nodes":[{"dtype":{"nodes":[{"kind":"duration","unit":"ms"}]},"value":{"kind":"duration","value":"-9"}}]}"#,
        ),
    ] {
        exact_scalar(&scalar(dtype, value), bytes);
    }
}

#[test]
fn scalar_list_wire_orders_canonical_children_before_their_parent() {
    let list = scalar(
        Dtype::List(Box::new(Dtype::Int8)),
        ScalarValue::List(vec![
            scalar(Dtype::Int8, ScalarValue::Integer(7)),
            scalar(Dtype::Int8, ScalarValue::Null),
            scalar(Dtype::Int8, ScalarValue::Integer(-2)),
        ]),
    );
    exact_scalar(&list, ORDERED_LIST);
}

#[test]
fn scalar_model_round_trip_preserves_resolved_dtypes_and_bits() {
    for (dtype, value) in [
        (Dtype::Null, ScalarValue::Null),
        (Dtype::Int8, ScalarValue::Integer(i8::MIN.into())),
        (Dtype::Int16, ScalarValue::Integer(i16::MAX.into())),
        (Dtype::Int32, ScalarValue::Integer(i32::MIN.into())),
        (Dtype::Int64, ScalarValue::Integer(i64::MIN.into())),
        (Dtype::UInt8, ScalarValue::Unsigned(u8::MAX.into())),
        (Dtype::UInt16, ScalarValue::Unsigned(u16::MAX.into())),
        (Dtype::UInt32, ScalarValue::Unsigned(u32::MAX.into())),
        (Dtype::UInt64, ScalarValue::Unsigned(u64::MAX.into())),
        (Dtype::Float16, ScalarValue::Float16(0x8000)),
        (Dtype::Float16, ScalarValue::Float16(0x7c00)),
        (Dtype::Float32, ScalarValue::Float32(0x8000_0000)),
        (Dtype::Float32, ScalarValue::Float32(0x7fc0_1234)),
        (Dtype::Float64, ScalarValue::Float64(0x7ff8_0000_0000_1234)),
        (Dtype::Float64, ScalarValue::Float64(0x7ff0_0000_0000_0000)),
        (Dtype::Float64, ScalarValue::Float64(1)),
        (Dtype::String, ScalarValue::String("é\0😀".to_owned())),
        (Dtype::Boolean, ScalarValue::Boolean(false)),
        (Dtype::Date, ScalarValue::Date(i32::MIN)),
        (Dtype::Time, ScalarValue::Time(86_399_999_999_999)),
        (
            Dtype::Datetime(
                TimeUnit::Nanoseconds,
                Some("observed/backend-zone".to_owned()),
            ),
            ScalarValue::Datetime(i64::MIN),
        ),
        (
            Dtype::Duration(TimeUnit::Milliseconds),
            ScalarValue::Duration(i64::MAX),
        ),
        (Dtype::List(Box::new(Dtype::Null)), ScalarValue::Null),
        (
            Dtype::List(Box::new(Dtype::Int8)),
            ScalarValue::List(Vec::new()),
        ),
    ] {
        let model = scalar(dtype, value);
        let bytes = serde_json::to_string(&WireScalar::from_model(&model).unwrap()).unwrap();
        assert_eq!(decode(&bytes).unwrap(), model);
    }
}

#[test]
fn literals_match_independent_wire_bytes_and_reject_nonfinite_bits() {
    for (model, bytes) in [
        (
            LiteralValue::Integer(i64::MIN),
            r#"{"kind":"integer","value":"-9223372036854775808"}"#,
        ),
        (
            LiteralValue::float(-0.0).unwrap(),
            r#"{"kind":"float","value":"8000000000000000"}"#,
        ),
        (
            LiteralValue::float(f64::from_bits(1)).unwrap(),
            r#"{"kind":"float","value":"0000000000000001"}"#,
        ),
        (
            LiteralValue::String("a".to_owned()),
            r#"{"kind":"string","value":"a"}"#,
        ),
        (
            LiteralValue::Boolean(true),
            r#"{"kind":"boolean","value":true}"#,
        ),
        (LiteralValue::Null, r#"{"kind":"null"}"#),
    ] {
        let wire = WireLiteralValue::from_model(&model);
        assert_eq!(serde_json::to_vec(&wire).unwrap(), bytes.as_bytes());
        assert_eq!(
            serde_json::from_str::<WireLiteralValue>(bytes)
                .unwrap()
                .into_model()
                .unwrap(),
            model
        );
    }
    for bits in ["7ff8000000000001", "7ff0000000000000", "fff0000000000000"] {
        let wire = serde_json::from_value::<WireLiteralValue>(json!({"kind":"float","value":bits}))
            .unwrap();
        assert!(matches!(
            wire.into_model(),
            Err(ModelError::Invalid {
                field: "literal.float",
                ..
            })
        ));
    }
}

#[test]
fn numeric_values_reject_noncanonical_spellings_and_overflow() {
    for (kind, field, spellings) in [
        (
            SIGNED_MINIMUM,
            "scalar.integer",
            &[
                "-0",
                "+1",
                "01",
                " 1",
                "1e2",
                "170141183460469231731687303715884105728",
            ][..],
        ),
        (
            UNSIGNED_MAXIMUM,
            "scalar.unsigned",
            &["-1", "340282366920938463463374607431768211456"],
        ),
        (
            FLOAT16_NAN,
            "scalar.float16",
            &["7E11", "07e11", "7e1", "7x11", "７11"],
        ),
        (
            FLOAT32_INFINITY,
            "scalar.float32",
            &["FF800000", "ff80000", "0xff800000"],
        ),
        (
            FLOAT64_NEGATIVE_ZERO,
            "scalar.float64",
            &["800000000000000G", "800000000000000"],
        ),
    ] {
        for spelling in spellings {
            let mut raw: Value = serde_json::from_str(kind).unwrap();
            raw["nodes"][0]["value"]["value"] = json!(spelling);
            let error = serde_json::from_value::<WireScalar>(raw)
                .unwrap()
                .into_model()
                .unwrap_err();
            assert!(
                matches!(error, ModelError::Invalid { field: found, .. } if found == field),
                "{error}"
            );
        }
    }
}

#[test]
fn scalar_admission_enforces_shape_dtype_and_range() {
    let mut wire: Value = serde_json::from_str(ORDERED_LIST).unwrap();
    wire["nodes"][3]["value"]["children"] = json!(u64::MAX);
    assert!(
        serde_json::from_value::<WireScalar>(wire.clone())
            .unwrap()
            .into_model()
            .is_err()
    );
    wire["nodes"][3]["value"]["children"] = json!(4);
    assert!(matches!(
        serde_json::from_value::<WireScalar>(wire.clone())
            .unwrap()
            .into_model(),
        Err(ModelError::Shape { .. })
    ));
    wire["nodes"][3]["value"]["children"] = json!(2);
    assert!(matches!(
        serde_json::from_value::<WireScalar>(wire)
            .unwrap()
            .into_model(),
        Err(ModelError::Shape { .. })
    ));
    assert!(matches!(
        decode(r#"{"nodes":[]}"#),
        Err(ModelError::Shape { .. })
    ));

    let mut wire: Value = serde_json::from_str(ORDERED_LIST).unwrap();
    wire["nodes"][1]["dtype"]["nodes"][0]["kind"] = json!("int16");
    assert!(matches!(
        serde_json::from_value::<WireScalar>(wire)
            .unwrap()
            .into_model(),
        Err(ModelError::Scalar(ScalarError::ListInnerDtype {
            index: 1,
            expected: Dtype::Int8,
            found: Dtype::Int16
        }))
    ));
    for (bytes, expected) in [
        (
            r#"{"nodes":[{"dtype":{"nodes":[{"kind":"int8"}]},"value":{"kind":"integer","value":"128"}}]}"#,
            ScalarError::OutOfRange(Dtype::Int8),
        ),
        (
            r#"{"nodes":[{"dtype":{"nodes":[{"kind":"time"}]},"value":{"kind":"time","value":"-1"}}]}"#,
            ScalarError::OutOfRange(Dtype::Time),
        ),
        (
            r#"{"nodes":[{"dtype":{"nodes":[{"kind":"boolean"}]},"value":{"kind":"integer","value":"1"}}]}"#,
            ScalarError::MismatchedValue(Dtype::Boolean),
        ),
        (
            r#"{"nodes":[{"dtype":{"nodes":[{"kind":"decimal","precision":5,"scale":2}]},"value":{"kind":"null"}}]}"#,
            ScalarError::UnsupportedDtype(Dtype::Decimal(5, 2)),
        ),
    ] {
        assert!(matches!(decode(bytes), Err(ModelError::Scalar(error)) if error == expected));
    }
}

#[test]
fn wire_records_require_exactly_their_declared_fields() {
    for bytes in [
        r#"{"kind":"null","value":"extra"}"#,
        r#"{"kind":"integer","value":1}"#,
        r#"{"kind":"integer","value":"1","value":"2"}"#,
        r#"{"kind":"float"}"#,
        r#"{"kind":"unknown"}"#,
    ] {
        assert!(
            serde_json::from_str::<WireLiteralValue>(bytes).is_err(),
            "{bytes}"
        );
    }
    for bytes in [
        r#"{"nodes":[],"nodes":[]}"#,
        r#"{"nodes":[],"extra":true}"#,
        r#"{"nodes":[{"dtype":{"nodes":[{"kind":"int8"}]},"value":{"kind":"null","extra":true}}]}"#,
        r#"{"nodes":[{"dtype":{"nodes":[{"kind":"int8"},{"kind":"list"}]},"value":{"kind":"list"}}]}"#,
    ] {
        assert!(
            serde_json::from_str::<WireScalar>(bytes).is_err(),
            "{bytes}"
        );
    }
}

#[test]
fn scalar_depth_is_bounded_on_encode_and_decode() {
    let nest = |value: Scalar| {
        let dtype = Dtype::List(Box::new(value.dtype().clone()));
        scalar(dtype, ScalarValue::List(vec![value]))
    };
    let model = (1..128).fold(scalar(Dtype::Int8, ScalarValue::Null), |value, _| {
        nest(value)
    });
    let wire = WireScalar::from_model(&model).unwrap();
    let mut raw = serde_json::to_value(&wire).unwrap();
    let decoded = serde_json::from_value::<WireScalar>(raw.clone())
        .unwrap()
        .into_model()
        .unwrap();
    assert_eq!(decoded, model);

    raw["nodes"].as_array_mut().unwrap().push(json!({
        "dtype": {"nodes": [{"kind": "int8"}, {"kind": "list"}]},
        "value": {"kind": "list", "children": 1},
    }));
    assert!(matches!(
        serde_json::from_value::<WireScalar>(raw)
            .unwrap()
            .into_model(),
        Err(ModelError::TooDeep { limit: 128 })
    ));
    assert!(matches!(
        WireScalar::from_model(&nest(model)),
        Err(ModelError::TooDeep { limit: 128 })
    ));
}
