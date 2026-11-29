//! The grids that hold the engine's walk to Polars, each built from the axes of
//! `dageist-engine-fuzz` and judged by its judge, on the framework of `dageist_fuzz::grid`.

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
