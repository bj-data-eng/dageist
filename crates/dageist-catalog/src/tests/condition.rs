use crate::{Applies, Family, entry};

#[test]
fn the_calls_of_a_when_then_otherwise_expression_are_of_the_condition_family() {
    let methods = [
        "polars.when",
        "When.then",
        "Then.when",
        "Then.otherwise",
        "ChainedWhen.then",
        "ChainedThen.when",
        "ChainedThen.otherwise",
    ];
    for id in methods {
        let each = entry(id).expect("an entry");
        assert_eq!(each.applies(), Applies::Condition, "{id}");
        assert_eq!(each.family(), Family::Condition, "{id}");
    }
}
