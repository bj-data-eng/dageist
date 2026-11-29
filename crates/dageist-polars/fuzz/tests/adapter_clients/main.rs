//! The editor and Polars adapter working together over native fixtures.

dageist_polars::declare_polars_allocator!();

mod block_text;
mod frames;

#[path = "../../../tests/support/startup_fixture.rs"]
mod startup_fixture;
#[path = "../../../tests/support/mod.rs"]
mod support;

include!("startup_entries.rs");
