//! The catalogue: every Polars operation the step editor can offer, held as
//! data.
//!
//! An [`Entry`] describes one Python-level Polars item, such as `Expr.shift`
//! or `LazyFrame.filter`: where it applies, the family it is swapped within,
//! its parameters and the kind of each, the dtypes it accepts, whether it
//! needs a collect, and the function that builds it in Polars. A view draws
//! each parameter by the rule for its [`Kind`], never by a look made for one
//! operation. Saved steps name an entry by its [`EntryId`], so a change in
//! Polars is absorbed by the entry, not by what was saved.
//!
//! The words the editor shows, Polars' own names included, come from the
//! language files beside this module, keyed by the same identifiers.

mod arguments;
mod builders;
mod comparison;
mod condition;
mod duration;
mod nested;
mod starting;
mod structs;
#[cfg(test)]
mod tests;
mod timezone;
mod words;

pub use arguments::{Argument, Arguments, BuildError, PatternMeans};
pub use builders::Build;
pub(crate) use builders::{group_keys, time_of_day, typed_literal, written_columns};
pub use condition::Conditional;
pub use duration::{any_moment, check_duration};
pub use starting::{
    LinkStart, Setting, StepFrame, StepStart, default_setting, start_link, start_step,
};
pub(crate) use starting::{start_setting, starts_left_out};
pub use timezone::check_time_zone;
pub use words::{SummaryPhrase, SummaryWord, Words, WordsError, english};

pub(crate) use comparison::comparison_phrase;
pub(crate) use dageist_catalog::{
    Applies, Comparison, DefaultValue, Dtypes, Entry, EntryId, Family, Kind, Parameter, Shape,
    Writes, entry,
};
pub(crate) use dageist_catalog::{ArgumentPart, ArgumentValue, ArgumentView, validate_arguments};

/// The Polars builder registered for `id`.
#[must_use]
pub fn builder(id: &EntryId) -> Option<Build> {
    builders::BUILDERS
        .binary_search_by_key(&id.as_str(), |(entry, _)| *entry)
        .ok()
        .map(|at| builders::BUILDERS[at].1)
}
