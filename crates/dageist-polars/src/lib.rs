//! Native Polars operations for the Dageist engine contract.

#![deny(clippy::dbg_macro, clippy::print_stderr, clippy::print_stdout)]

mod allocator;
mod block;
pub mod catalog;
mod engine;
mod engine_worker;
mod execution;
mod frame;
mod inputs;
pub mod polars_types;
mod preview;
mod questions;
mod sample;
mod startup;
mod stored;
mod table;
mod text;
mod values;

#[doc(hidden)]
pub use allocator::assert_polars_allocator_selected;
#[doc(hidden)]
pub use polars_ooc::Allocator;

pub use questions::InProcessEngine;
pub use sample::generate_documents;
pub use startup::PolarsSession;
pub use stored::ParquetTable;
pub use table::Table;

/// Runs the native engine worker as a process entry point.
///
/// Call this from the executable's worker mode after selecting the Polars
/// allocator. The worker owns standard input and output, installs a
/// process-wide panic hook, and may exit the process directly.
pub fn run_engine_worker() -> std::process::ExitCode {
    engine_worker::main()
}

/// Selects the Polars tracking allocator in an executable that runs the adapter.
#[macro_export]
macro_rules! declare_polars_allocator {
    () => {
        #[global_allocator]
        static DAGEIST_POLARS_ALLOCATOR: $crate::Allocator = $crate::Allocator;

        #[cfg(test)]
        #[test]
        #[ignore = "run allocation accounting in isolation"]
        fn polars_allocator_is_selected() {
            $crate::assert_polars_allocator_selected();
        }
    };
}

#[cfg(test)]
declare_polars_allocator!();
