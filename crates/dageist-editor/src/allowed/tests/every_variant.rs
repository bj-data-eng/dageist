//! The editor's condition states in their reported order.

use crate::allowed::ConditionState;

const fn next_state(state: ConditionState) -> Option<ConditionState> {
    match state {
        ConditionState::When => Some(ConditionState::Then),
        ConditionState::Then => Some(ConditionState::ChainedWhen),
        ConditionState::ChainedWhen => Some(ConditionState::ChainedThen),
        ConditionState::ChainedThen => None,
    }
}

#[test]
fn the_condition_state_list_is_every_variant_in_order() {
    let mut states = vec![ConditionState::When];
    while let Some(state) = next_state(*states.last().expect("the initial state")) {
        assert!(
            states.len() < ConditionState::ALL.len(),
            "the chain does not end"
        );
        states.push(state);
    }
    assert_eq!(states, ConditionState::ALL);
}
