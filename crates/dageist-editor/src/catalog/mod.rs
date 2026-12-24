//! Catalogue words and initial settings used by the editor.

mod comparison;
mod starting;
mod words;

#[cfg(test)]
mod tests;

pub(crate) use comparison::comparison_phrase;
pub use starting::{
    MethodStart, Setting, StepEntry, StepFrame, default_setting, start_method,
    starts_from_the_schema, step_entry,
};
pub(crate) use starting::{start_setting, starts_left_out};
pub use words::{SummaryPhrase, SummaryWord, Words, WordsError, english};
