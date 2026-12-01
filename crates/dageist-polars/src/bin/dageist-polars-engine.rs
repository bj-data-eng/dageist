//! Process entry point for the native Polars engine.

#![deny(clippy::dbg_macro, clippy::print_stderr, clippy::print_stdout)]

dageist_polars::declare_polars_allocator!();

fn main() -> std::process::ExitCode {
    dageist_polars::run_engine_worker()
}
