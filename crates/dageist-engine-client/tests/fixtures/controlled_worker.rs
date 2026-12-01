//! A controlled engine worker for the client's transport tests.
//!
//! It takes one scenario name and one fixture directory, speaks the worker side of the protocol
//! from `tests/support`, and misbehaves exactly as that scenario says.
#![forbid(unsafe_code)]

#[path = "../support/fake_worker/mod.rs"]
mod fake_worker;
#[path = "../support/scenarios.rs"]
mod scenarios;

use std::env;
use std::path::PathBuf;

fn main() {
    let mut arguments = env::args_os().skip(1);
    let scenario = arguments.next().expect("worker scenario");
    let root = PathBuf::from(arguments.next().expect("fixture path"));
    assert!(arguments.next().is_none(), "unexpected worker argument");
    fake_worker::worker(scenario.to_str().expect("ASCII scenario"), &root);
}
