//! The grids that hold the engine's walk to Polars, each built from the axes of
//! `dageist-polars-fuzz` and judged by its judge, on the framework of `dageist_fuzz::grid`.

dageist_polars::declare_polars_allocator!();

mod group;
mod join_keys;
mod kernels;
mod lists;
mod literal;
mod membership;
mod null_legacy;
mod nulls;
mod open;
mod ranges;
mod taken;
mod timezone;
mod untyped;
mod worker;
