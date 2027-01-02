//! Native Polars builders registered by catalogue entry identifier.

use dageist_catalog::EntryId;
use dageist_engine_contract::BuildError;
use polars::prelude::PolarsError;

mod arguments;
mod builders;
mod condition;
mod duration;
mod element_scope;
mod join_where;
mod nested;
mod nested_values;
mod refusals;
mod structs;
mod timezone;

#[cfg(test)]
mod condition_stages;
#[cfg(test)]
mod tests;

pub use arguments::{Argument, Arguments, PatternMeans};
pub use builders::Build;
pub use condition::Conditional;
pub(crate) use duration::{TOO_LARGE, fits_polars};
pub use duration::{any_datetime, check_duration, counted_key};
#[cfg(feature = "test-util")]
pub use element_scope::ElementScope;
#[cfg(not(feature = "test-util"))]
pub(crate) use element_scope::ElementScope;
pub(crate) use element_scope::named_apart;
pub use join_where::columns_of_a_join_where;
pub(crate) use join_where::predicate_that_is_not_elementwise;
#[cfg(feature = "test-util")]
pub use refusals::KEY_CHECK;
pub(crate) use refusals::{
    WindowIn, engine_error, is_of_binary_written_as_json, key_that_panics_a_count_of_groups,
    window_resolved_without_a_column, without_check_words, without_checks,
};
pub use timezone::check_time_zone;

pub(crate) use builders::functions::{cast_literal, time_literal};
pub(crate) use builders::groups::{group_aggregates, group_conditions, group_keys};
pub(crate) use builders::reading::written_columns;

/// The Polars builder registered for `id`.
#[must_use]
pub fn builder(id: &EntryId) -> Option<Build> {
    builders::BUILDERS
        .binary_search_by_key(&id.as_str(), |(entry, _)| *entry)
        .ok()
        .map(|at| builders::BUILDERS[at].1)
}

/// The parameter of `id` that holds the list the entry looks a value up in, if it looks one up:
/// a connected list given there alone is built as one list of its values.
#[must_use]
pub fn list_lookup(id: &EntryId) -> Option<&'static str> {
    builders::LIST_LOOKUPS
        .iter()
        .find(|(entry, _)| *entry == id.as_str())
        .map(|&(_, parameter)| parameter)
}

fn backend_error(error: PolarsError) -> BuildError {
    BuildError::Rejected(engine_error("", error))
}
