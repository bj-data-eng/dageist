//! The new files of the tables hold each combination of the old ones, and no other. This test
//! goes with the old form.

use std::collections::BTreeMap;
use std::path::Path;

use dageist_catalog::allowed::table::{CONTEXTS, COUNTS, DTYPES, OPTIONS, Tables};
use dageist_catalog::allowed::text_form;

/// The combinations of the old file, sorted, as they are written there.
fn old(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

#[test]
fn the_two_forms_hold_the_same_combinations() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../api/catalogue");
    let mut files = text_form::read_folder(&folder).expect("the folder reads");
    // The three files of the old form that the new one does not have.
    for old in ["contexts.txt", "dtypes.txt", "options.txt"] {
        files.remove(old).expect("the old file");
    }
    let mut new: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for combination in text_form::combinations(&files).expect("the folder reads") {
        new.entry(combination.table.name())
            .or_default()
            .push(combination.text);
    }
    for lines in new.values_mut() {
        lines.sort();
    }
    for (name, text) in [
        ("dtypes", DTYPES),
        ("contexts", CONTEXTS),
        ("options", OPTIONS),
        ("counts", COUNTS),
    ] {
        let old = old(text);
        let new = &new[name];
        assert_eq!(old.len(), new.len(), "{name}");
        for (old, new) in old.iter().zip(new) {
            assert_eq!(old, new, "{name}");
        }
        println!("{name}: {} combinations, the same in both forms", old.len());
    }
    // And the old form reads, so each of these lines is a combination of the catalogue.
    Tables::read(DTYPES, CONTEXTS, OPTIONS, COUNTS).expect("the old tables read");
}
