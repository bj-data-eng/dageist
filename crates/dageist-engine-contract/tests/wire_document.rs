//! Independent wire shapes and native observation round trips for a document.

use std::sync::Arc;

use dageist_engine_contract::{
    AllowedStep, Call, Change, ColumnChange, ColumnValues, Counted, Dtype, EngineError,
    ExpressionDtypes, Field, FirstValues, Location, NativeOutcome, NativeStep, Resolution,
    RunCause, Schema, StepDecision, StepId, StepRefusal, StepRows, TimeZonePolicy,
    wire::{
        WireDecision, WireDocumentExecution, WireDocumentRequest, WireNativeStep, WireWalkTurn,
    },
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

fn assert_shape<T>(value: Value) -> T
where
    T: Serialize + DeserializeOwned,
{
    let decoded: T = serde_json::from_value(value.clone()).expect("specified JSON shape");
    assert_eq!(
        serde_json::to_value(&decoded).expect("encode as JSON"),
        value
    );
    decoded
}

#[test]
fn document_starts_and_gate_messages_have_explicit_shapes() {
    for mode in [
        json!({"kind": "schema_resolution", "source": {"epoch": 2, "token": 3, "kind": "frame"}}),
        json!({"kind": "counted", "source": {"epoch": 2, "token": 4, "kind": "working_rows"}}),
        json!({
            "kind": "preview",
            "source": {"epoch": 2, "token": 4, "kind": "working_rows"},
            "limit": 0
        }),
    ] {
        let request: WireDocumentRequest =
            assert_shape(json!({"mode": mode, "steps": ["last", "first"], "inputs": []}));
        request.validate().expect("valid typed document request");
    }

    let turn: WireWalkTurn =
        assert_shape(json!({"index": 5, "id": "first", "ordinal": 1, "schema": {"columns": []}}));
    turn.validate().expect("valid exact-schema turn");
    let _: WireDecision = assert_shape(json!({"kind": "stop"}));

    let bad_turn: WireWalkTurn =
        assert_shape(json!({"index": 5, "id": "", "ordinal": 1, "schema": {"columns": []}}));
    assert!(bad_turn.validate().is_err());
    assert!(
        serde_json::from_str::<WireWalkTurn>(
            r#"{"index":5,"index":6,"id":"first","ordinal":1,"schema":{"columns":[]}}"#,
        )
        .is_err()
    );
    assert!(
        serde_json::from_value::<WireWalkTurn>(json!({
            "index": 5, "id": "first", "ordinal": 1, "schema": {"columns": []}, "input_facts": {}
        }))
        .is_err()
    );
}

#[test]
fn document_gate_allow_stop_and_engine_failure_are_distinct() {
    let id = StepId::new("middle").expect("step identifier");
    let call = Call::from_parts("select", vec![]);
    let methods = [
        Call::from_parts("first_method", vec![]),
        Call::from_parts("second_method", vec![]),
    ];
    let allowed = WireDecision::from_model(&Ok(StepDecision::Allow(AllowedStep {
        index: 5,
        id: &id,
        ordinal: 2,
        call: &call,
        methods: &methods,
        unjudged: true,
    })))
    .expect("encode the gate admission");
    let json = serde_json::to_value(&allowed).expect("encoded allowed decision");
    assert_eq!(json["kind"], "allow");
    assert_eq!(json["index"], 5);
    assert_eq!(json["id"], "middle");
    assert_eq!(json["ordinal"], 2);
    assert_eq!(json["unjudged"], true);
    let decoded: WireDecision = serde_json::from_value(json).expect("decode gate admission");
    let policy = TimeZonePolicy::default();
    decoded.validate(policy).expect("validate gate admission");
    let WireDecision::Allow { call, methods, .. } = decoded else {
        panic!("admission became a different decision");
    };
    assert_eq!(
        call.into_model(policy).expect("starting call").entry_id(),
        "select"
    );
    let methods = methods
        .into_iter()
        .map(|method| method.into_model(policy).expect("a call with its methods"))
        .collect::<Vec<_>>();
    assert_eq!(
        methods.iter().map(Call::entry_id).collect::<Vec<_>>(),
        ["first_method", "second_method"],
    );

    let stopped = WireDecision::from_model(&Ok(StepDecision::Stop)).expect("encode stop");
    assert_eq!(
        serde_json::to_value(stopped).expect("encoded stopped decision"),
        json!({"kind": "stop"}),
    );
    assert!(serde_json::from_value::<WireDecision>(json!({"kind": "stop", "call": null})).is_err());
    let fault = WireDecision::from_model(&Err(EngineError::cancelled("editor gate")))
        .expect("encode gate failure");
    let json = serde_json::to_value(&fault).expect("encoded gate failure");
    assert_eq!(json["kind"], "engine");
    let decoded: WireDecision = serde_json::from_value(json).expect("decode gate failure");
    let WireDecision::Engine { error } = decoded else {
        panic!("gate failure became a different decision");
    };
    assert!(error.into_model().is_cancelled());
}

#[test]
fn document_handles_require_their_operation_kind() {
    let wrong_schema_resolution: WireDocumentRequest = assert_shape(json!({
        "mode": {"kind": "schema_resolution", "source": {"epoch": 2, "token": 3, "kind": "working_rows"}},
        "steps": [],
        "inputs": []
    }));
    assert!(wrong_schema_resolution.validate().is_err());

    let wrong_report: WireDocumentExecution = assert_shape(json!({
        "kind": "report",
        "source": {"columns": []},
        "steps": [],
        "output": {"epoch": 2, "token": 3, "kind": "working_rows"}
    }));
    assert!(wrong_report.validate().is_err());

    let wrong_preview: WireDocumentExecution = assert_shape(json!({
        "kind": "preview",
        "rows": {"handle": {"epoch": 2, "token": 3, "kind": "frame"}, "estimated_bytes": 0},
        "refusal": null
    }));
    assert!(wrong_preview.validate().is_err());

    let ready_preview: WireDocumentExecution = assert_shape(json!({
        "kind": "preview",
        "rows": {"handle": {"epoch": 2, "token": 3, "kind": "working_rows"}, "estimated_bytes": 0},
        "refusal": null
    }));
    ready_preview.validate().expect("valid preview row handle");

    assert!(
        serde_json::from_value::<WireDocumentExecution>(json!({"kind": "preview", "rows": null}))
            .is_err()
    );
}

#[test]
fn native_observations_preserve_order_counts_nulls_and_refusal_causes() {
    let location = Location::of_step(3, None);
    let first = StepId::new("first").expect("step identifier");
    let next = StepId::new("next").expect("step identifier");
    let schema = Schema::try_from_columns(vec![
        Field::new("z", Dtype::UInt32),
        Field::new("a", Dtype::String),
    ])
    .expect("valid schema");
    let valid_id = first.clone();
    let native = [
        NativeStep {
            index: 3,
            id: first,
            expressions: vec![ExpressionDtypes::new(
                location.clone(),
                Resolution::Several(vec![Dtype::UInt32, Dtype::String]),
                vec![Resolution::Unfinished, Resolution::NoContext],
            )],
            outcome: NativeOutcome::Valid {
                schema,
                changes: vec![
                    ColumnChange::new("z".to_owned(), Change::Replaced),
                    ColumnChange::new("a".to_owned(), Change::Added),
                ],
            },
            rows: StepRows::Counted(Counted::new(
                1,
                5,
                vec![
                    ColumnValues::new("z".to_owned(), FirstValues::new(vec![None], 4)),
                    ColumnValues::new(
                        "a".to_owned(),
                        FirstValues::new(vec![Some("".to_owned()), Some("x".to_owned())], 3),
                    ),
                ],
            )),
        },
        NativeStep {
            index: 4,
            id: next.clone(),
            expressions: vec![ExpressionDtypes::new(
                location.clone(),
                Resolution::Dtype(Dtype::String),
                vec![Resolution::Refused(Arc::new(EngineError::backend(
                    std::io::Error::other("method failed"),
                )))],
            )],
            outcome: NativeOutcome::Refused(StepRefusal::new(
                location.clone(),
                RunCause::UnknownTable("table across the wire".to_owned()),
            )),
            rows: StepRows::Failed(Arc::new(EngineError::backend(std::io::Error::other(
                "count failed",
            )))),
        },
        NativeStep {
            index: 5,
            id: StepId::new("last").expect("step identifier"),
            expressions: vec![],
            outcome: NativeOutcome::Refused(StepRefusal::new(
                location,
                RunCause::UnknownInput("input across the wire".to_owned()),
            )),
            rows: StepRows::NotReached { failed: next },
        },
        NativeStep {
            index: 6,
            id: StepId::new("uncounted").expect("step identifier"),
            expressions: vec![],
            outcome: NativeOutcome::Valid {
                schema: Schema::default(),
                changes: vec![],
            },
            rows: StepRows::NotCounted,
        },
    ];

    for step in native {
        let wire = WireNativeStep::from_model(&step).expect("encode native observation");
        let decoded: WireNativeStep =
            serde_json::from_slice(&serde_json::to_vec(&wire).expect("encoded JSON"))
                .expect("decoded JSON");
        let recovered = decoded.into_model().expect("valid native observation");
        assert_eq!(recovered.index, step.index);
        assert_eq!(recovered.id, step.id);
        match &recovered.outcome {
            NativeOutcome::Valid { schema, changes } if recovered.id == valid_id => {
                assert_eq!(
                    schema.iter().map(Field::name).collect::<Vec<_>>(),
                    ["z", "a"]
                );
                assert_eq!(
                    changes.iter().map(ColumnChange::change).collect::<Vec<_>>(),
                    [Change::Replaced, Change::Added]
                );
                assert_eq!(
                    recovered.expressions[0].location(),
                    &Location::of_step(3, None)
                );
                assert!(matches!(
                    recovered.expressions[0].root(),
                    Resolution::Several(dtypes) if dtypes == &[Dtype::UInt32, Dtype::String],
                ));
                assert!(matches!(
                    recovered.expressions[0].methods(),
                    [Resolution::Unfinished, Resolution::NoContext],
                ));
                let StepRows::Counted(counts) = &recovered.rows else {
                    panic!("missing row counts");
                };
                assert_eq!((counts.received(), counts.kept()), (1, 5));
                assert_eq!(counts.first()[0].name(), "z");
                assert_eq!(counts.first()[0].values().shown(), &[None]);
                assert_eq!(counts.first()[0].values().more(), 4);
                assert_eq!(counts.first()[1].name(), "a");
                assert_eq!(
                    counts.first()[1].values().shown(),
                    &[Some(String::new()), Some("x".to_owned())],
                );
            }
            NativeOutcome::Refused(refusal) if recovered.id.as_str() == "next" => {
                assert!(matches!(
                    refusal.cause(),
                    RunCause::UnknownTable(name) if name == "table across the wire",
                ));
                assert!(matches!(
                    recovered.expressions[0].methods(),
                    [Resolution::Refused(error)] if error.to_string() == "method failed",
                ));
                assert!(
                    matches!(&recovered.rows, StepRows::Failed(error) if error.to_string() == "count failed")
                );
            }
            NativeOutcome::Refused(refusal) => {
                assert!(matches!(
                    refusal.cause(),
                    RunCause::UnknownInput(name) if name == "input across the wire",
                ));
                assert!(
                    matches!(&recovered.rows, StepRows::NotReached { failed } if failed.as_str() == "next")
                );
            }
            NativeOutcome::Valid { .. } => assert!(matches!(recovered.rows, StepRows::NotCounted)),
        }
        assert_eq!(
            WireNativeStep::from_model(&recovered).expect("re-encode recovered observation"),
            wire,
        );
    }
}
