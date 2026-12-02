//! The grids that hold the engine's walk to Polars, each built from the axes of
//! `dageist-polars-fuzz` and judged by its judge, on the framework of `dageist_fuzz::grid`.

dageist_polars::declare_polars_allocator!();

use dageist_test_support::process as support;

mod budget_support;
mod datetime_constants;
mod durations;
mod group;
mod join_keys;
mod kernels;
mod lists;
mod literal;
mod membership;
mod null_legacy;
mod nulls;
mod open;
mod range_counts;
mod ranges;
mod round_every;
mod round_receivers;
mod taken;
mod timezone;
mod untyped;
mod value_budget;
mod value_budget_edges;
mod worker;
