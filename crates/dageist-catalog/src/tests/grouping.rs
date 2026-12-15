use crate::{Applies, EntryKind, Family, entries, entry};

#[test]
fn the_methods_of_a_lazy_group_by_are_of_the_grouped_family_and_group_by_begins_them() {
    for entry in entries() {
        let id = entry.id().as_str();
        assert_eq!(
            entry.applies() == Applies::Grouped,
            id.starts_with("LazyGroupBy."),
            "{id}: the methods of a lazy group by are what applies to a group by"
        );
        assert_eq!(
            entry.family() == Family::Grouped,
            entry.applies() == Applies::Grouped,
            "{id}: the Grouped family is the methods of a lazy group by"
        );
    }
    // `group_by` is a step of the list that begins the grouped step, and `having` is the one call
    // that continues it.
    assert_eq!(
        entry("LazyFrame.group_by").expect("an entry").kind(),
        EntryKind::Grouping
    );
    assert_eq!(
        entry("LazyGroupBy.having").expect("an entry").kind(),
        EntryKind::GroupedStep
    );
    let finishing: Vec<&str> = entries()
        .iter()
        .filter(|entry| entry.kind() == EntryKind::GroupedEnd)
        .map(|entry| entry.id().as_str())
        .collect();
    assert_eq!(
        finishing,
        [
            "LazyGroupBy.agg",
            "LazyGroupBy.all",
            "LazyGroupBy.first",
            "LazyGroupBy.head",
            "LazyGroupBy.last",
            "LazyGroupBy.len",
            "LazyGroupBy.max",
            "LazyGroupBy.mean",
            "LazyGroupBy.median",
            "LazyGroupBy.min",
            "LazyGroupBy.n_unique",
            "LazyGroupBy.quantile",
            "LazyGroupBy.sum",
            "LazyGroupBy.tail",
        ]
    );
}
