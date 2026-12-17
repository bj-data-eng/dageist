//! Editor query and starter controls with a pinned native Polars oracle.

dageist_polars::declare_polars_allocator!();

mod candidates;
mod literal_reading;
mod local;
mod nested;
mod nulls;
mod offers;
mod oracle;
#[allow(
    dead_code,
    reason = "the tables target uses the measured outcome and artifact projection"
)]
#[path = "../tables/probe.rs"]
mod probe;
#[allow(
    dead_code,
    reason = "grouped table generator fixtures share this sample builder"
)]
#[path = "../tables/sample.rs"]
mod sample;
mod starting;
mod strings;
