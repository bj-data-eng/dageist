//! Process entry point for the native Polars engine.

dageist_polars::declare_polars_allocator!();

#[deny(clippy::dbg_macro, clippy::print_stderr, clippy::print_stdout)]
mod engine_worker;

#[deny(clippy::dbg_macro, clippy::print_stderr, clippy::print_stdout)]
fn main() -> std::process::ExitCode {
    engine_worker::main()
}
