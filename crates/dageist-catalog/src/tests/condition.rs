use crate::{Applies, Family, entry};

#[test]
fn the_links_are_conditions_of_the_condition_family() {
    let links = [
        "polars.when",
        "When.then",
        "Then.when",
        "Then.otherwise",
        "ChainedWhen.then",
        "ChainedThen.when",
        "ChainedThen.otherwise",
    ];
    for id in links {
        let each = entry(id).expect("an entry");
        assert_eq!(each.applies(), Applies::Condition, "{id}");
        assert_eq!(each.family(), Family::Condition, "{id}");
    }
}
