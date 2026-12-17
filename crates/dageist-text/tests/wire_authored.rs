use dageist_engine_contract::TimeZonePolicy;
use dageist_engine_contract::wire::{
    ControlBody, Epoch, RequestId, WireCall, WireContinuation, WireControl, WireDecision,
    WireStepId,
};

fn nested_fill_null(layers: usize) -> String {
    let mut expression = String::from("pl.col('value')");
    for _ in 0..layers {
        expression = format!("pl.col('value').fill_null({expression})");
    }
    format!("lf.with_columns(output = {expression})")
}

#[test]
fn authored_call_at_its_document_depth_limit_crosses_the_wire() {
    let document = dageist_text::read(&nested_fill_null(22), TimeZonePolicy::Validate)
        .expect("within the document limit");
    assert!(dageist_text::read(&nested_fill_null(23), TimeZonePolicy::Validate).is_err());
    let step = &document.steps()[0];
    let policy = TimeZonePolicy::Validate;
    let decision = WireDecision::Allow {
        index: 0,
        id: WireStepId::from_model(step.id()),
        ordinal: 0,
        call: WireCall::from_model(step.call()).expect("accepted authored calls are portable"),
        methods: step
            .methods()
            .iter()
            .map(|call| WireCall::from_model(call).unwrap())
            .collect(),
        unjudged: false,
    };
    let control = WireControl::new(
        Epoch::new(1).unwrap(),
        RequestId::new(1),
        ControlBody::Decide(WireContinuation {
            remaining_ms: 1000,
            ordinal: 0,
            decision,
        }),
    )
    .unwrap();
    let decoded = WireControl::decode(&control.encode().unwrap()).unwrap();
    let ControlBody::Decide(continuation) = decoded.into_body() else {
        panic!("document decision expected");
    };
    continuation.decision.validate(policy).unwrap();
    let WireDecision::Allow { call, methods, .. } = continuation.decision else {
        panic!("admitted step expected");
    };
    assert_eq!(&call.into_model(policy).unwrap(), step.call());
    assert!(methods.is_empty());
}
