//! The summary phrase for a catalogue comparison.

use dageist_catalog::Comparison;

use super::words::SummaryPhrase;

/// The phrase of the language file that is the comparison's sign.
#[must_use]
pub(crate) const fn comparison_phrase(comparison: Comparison) -> SummaryPhrase<'static> {
    match comparison {
        Comparison::Equal => SummaryPhrase::Equal,
        Comparison::NotEqual => SummaryPhrase::NotEqual,
        Comparison::Greater => SummaryPhrase::Greater,
        Comparison::AtLeast => SummaryPhrase::AtLeast,
        Comparison::Less => SummaryPhrase::Less,
        Comparison::AtMost => SummaryPhrase::AtMost,
    }
}
