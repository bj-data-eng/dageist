//! Catalogue words and initial settings used by the editor.

mod comparison;
mod starting;
mod words;

#[cfg(test)]
mod tests;

pub(crate) use comparison::comparison_phrase;
pub use starting::{
    LinkStart, Setting, StepFrame, StepStart, default_setting, start_link, start_step,
};
pub(crate) use starting::{start_setting, starts_left_out};
pub use words::{SummaryPhrase, SummaryWord, Words, WordsError, english};
