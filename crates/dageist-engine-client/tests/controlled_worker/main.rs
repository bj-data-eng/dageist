//! Transport tests of the engine client against a controlled worker.
//!
//! Each test starts the controlled worker binary, which answers one named scenario from the
//! fixtures it shares with these tests, and observes the client's behavior: its startup, its
//! frames, its working rows, its tables, its documents and its cache of pure answers. The worker is
//! not Polars; the real one is exercised through the adapter's own tests.

#[path = "../support/scenarios.rs"]
mod scenarios;

mod documents;
mod frames;
mod memory;
mod panic;
mod protocol_fuzz;
mod pure_cache;
mod start;
mod support;
mod tables;
mod working_rows;
