//! The editor and Polars adapter working together over native fixtures, and the adapter's
//! entries held to the set-up Polars needs and to the text Polars writes for a cell.

use dageist_engine_contract::InputReads;
dageist_polars::declare_polars_allocator!();

mod block_fixture;
mod block_text;
mod frames;
mod startup_fixture;

use dageist_test_support::process as support;

include!("startup_entries.rs");
