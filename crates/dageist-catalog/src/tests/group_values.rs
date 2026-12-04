use crate::group_values::{FINISHES, GROUP_VALUES};
use crate::{EntryKind, Finish, GroupValues, Kind, entries, entry};

#[test]
fn every_call_that_finishes_a_group_by_says_what_it_reads_and_no_other_does() {
    let finishing: Vec<&str> = entries()
        .iter()
        .filter(|entry| entry.kind() == EntryKind::GroupedEnd)
        .map(|entry| entry.id().as_str())
        .collect();
    let classified: Vec<&str> = FINISHES.iter().map(|(id, _)| *id).collect();
    assert_eq!(classified, finishing);
    for entry in entries() {
        assert_eq!(
            Finish::of(entry).is_some(),
            entry.kind() == EntryKind::GroupedEnd,
            "{}",
            entry.id().as_str()
        );
    }
}

#[test]
fn the_finishes_that_read_no_column_of_their_own_are_agg_and_len() {
    let reading_none: Vec<&str> = entries()
        .iter()
        .filter(|entry| Finish::of(entry).is_some_and(|finish| !finish.reads_every_column()))
        .map(|entry| entry.id().as_str())
        .collect();
    assert_eq!(reading_none, ["LazyGroupBy.agg", "LazyGroupBy.len"]);
    assert_eq!(
        Finish::of(entry("LazyGroupBy.agg").expect("an entry")),
        Some(Finish::Aggregates)
    );
    assert_eq!(
        Finish::of(entry("LazyGroupBy.len").expect("an entry")),
        Some(Finish::Rows)
    );
}

#[test]
fn each_entry_that_meets_the_values_of_a_group_is_in_the_catalogue_in_order() {
    let ids: Vec<&str> = GROUP_VALUES.iter().map(|(id, _)| *id).collect();
    assert!(ids.is_sorted());
    for (id, values) in GROUP_VALUES {
        let found = entry(id).expect("an entry of the catalogue");
        assert_eq!(GroupValues::of(found), Some(values), "{id}");
        if let GroupValues::Hands(parameter) = values {
            let held = found
                .parameters()
                .iter()
                .find(|held| held.name() == parameter)
                .unwrap_or_else(|| panic!("{id} has a parameter {parameter}"));
            assert!(
                matches!(held.kind(), Kind::Expression(_)),
                "{id}: {parameter} holds an expression that aggregates"
            );
        }
    }
    assert_eq!(GroupValues::of(entry("Expr.sum").expect("an entry")), None);
}
