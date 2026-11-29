//! The comparisons a test makes, against the English language file and the catalogue.

use crate::catalog::{SummaryPhrase, Words, comparison_phrase, english};
use dageist_catalog::Comparison;

#[test]
fn each_comparison_has_the_sign_the_english_file_gives_it() {
    // `!=`, `>=` and `<=` are written as one character each: `≠`, `≥` and `≤`.
    let signs: Vec<&str> = Comparison::ALL
        .iter()
        .map(|comparison| english().sign(*comparison).expect("a sign"))
        .collect();
    assert_eq!(signs, ["==", "≠", ">", "≥", "<", "≤"]);
}

#[test]
fn a_language_file_with_no_summary_gives_no_sign() {
    let words = Words::parse("").expect("a language file");
    assert_eq!(words.sign(Comparison::Equal), None);
}

#[test]
fn a_sign_is_the_phrase_a_summary_writes_it_with() {
    for comparison in Comparison::ALL {
        assert_eq!(
            english().sign(comparison),
            Some(english().say(comparison_phrase(comparison)).as_str()),
            "{comparison:?}"
        );
    }
    assert_eq!(english().say(SummaryPhrase::Equal), "==");
}
