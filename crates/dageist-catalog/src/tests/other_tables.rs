//! What the catalogue says of the parameters that read the columns of another table than the one
//! the step begins with.

use crate::{Kind, entries};

#[test]
fn the_table_a_parameter_reads_columns_of_is_a_table_parameter_of_the_same_entry() {
    for entry in entries() {
        for parameter in entry.parameters() {
            let Some(table) = parameter.columns_of() else {
                continue;
            };
            let held = entry
                .parameters()
                .iter()
                .find(|other| other.name() == table);
            assert_eq!(
                held.map(|held| held.kind()),
                Some(Kind::Table),
                "{}#{}",
                entry.id().as_str(),
                parameter.name()
            );
        }
    }
}

#[test]
fn the_keys_of_the_second_table_are_the_parameters_that_read_its_columns() {
    // Of the signatures of `api/polars/python.txt`, `right_on` names the keys of `other` and of no
    // other table. `on` names columns of both tables, and `left_on` those of the table the step
    // begins with.
    let reading: Vec<(&str, &str, Option<&str>)> = entries()
        .iter()
        .flat_map(|entry| {
            entry
                .parameters()
                .iter()
                .filter(|parameter| parameter.columns_of().is_some())
                .map(|parameter| {
                    (
                        entry.id().as_str(),
                        parameter.name(),
                        parameter.columns_of(),
                    )
                })
        })
        .collect();
    assert_eq!(
        reading,
        [
            ("LazyFrame.join", "right_on", Some("other")),
            ("LazyFrame.update", "right_on", Some("other")),
        ]
    );
}
