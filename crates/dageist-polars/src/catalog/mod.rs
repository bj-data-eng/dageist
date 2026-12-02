//! Native Polars builders registered by catalogue entry identifier.

use dageist_catalog::EntryId;
use dageist_engine_contract::{BuildError, EngineError};
use polars::prelude::PolarsError;

mod arguments;
mod budget;
mod builders;
mod condition;
mod duration;
mod nested;
mod structs;
mod timezone;

#[cfg(test)]
mod condition_stages;
#[cfg(test)]
mod tests;

pub use arguments::{Argument, Arguments, PatternMeans};
pub(crate) use budget::{
    Interval, collect, engine_error, is_zoned, most_values, tick_of, wait_ended_by, whole_values,
};
pub use builders::Build;
pub use condition::Conditional;
pub(crate) use duration::{TOO_LARGE, fits_polars};
pub use duration::{any_moment, check_duration};
pub use timezone::check_time_zone;

pub(crate) use builders::{group_keys, time_of_day, typed_literal, written_columns};

/// The Polars builder registered for `id`.
#[must_use]
pub fn builder(id: &EntryId) -> Option<Build> {
    builders::BUILDERS
        .binary_search_by_key(&id.as_str(), |(entry, _)| *entry)
        .ok()
        .map(|at| builders::BUILDERS[at].1)
}

fn backend_error(error: PolarsError) -> BuildError {
    BuildError::Polars(EngineError::backend(error))
}
