//! Native Polars operations for the Dageist engine contract.
//!
//! The `test-util` feature is off by default. It makes public the native access that tests of
//! other packages use: issuing a handle from a Polars value, borrowing the value of a handle,
//! giving a measured class its dtype, planning the write of a writer into an opened file, the
//! scope of `element()` in a body and the check of a plan for a body that Polars evaluates once
//! for each element. The adapter reaches for what it needs from within the crate, so
//! the audited API holds what the product uses. It holds one behaviour too, a last backstop for the
//! tests: the builders of `sample` and `list.sample` refuse a sample with replacement of more than
//! a thousand values or a fraction above 3, which Polars would draw at once. The product builds
//! with no such check and refuses no size.

#![deny(clippy::dbg_macro, clippy::print_stderr, clippy::print_stdout)]

/// Declares a method or function that the adapter calls itself and that tests of other packages
/// call too: public with the `test-util` feature, visible to the crate alone without it.
///
/// The declaration is written once, as an ordinary `fn` with its documentation.
macro_rules! test_util_pub {
    ($(#[$meta:meta])* fn $($declaration:tt)*) => {
        $(#[$meta])*
        #[cfg(feature = "test-util")]
        pub fn $($declaration)*

        $(#[$meta])*
        #[cfg(not(feature = "test-util"))]
        pub(crate) fn $($declaration)*
    };
}

mod allocator;
mod block;
pub mod catalog;
mod engine;
mod engine_worker;
mod execution;
mod frame;
mod inputs;
mod plan_check;
pub mod polars_types;
mod preview;
mod questions;
mod sample;
mod startup;
mod stored;
mod strings;
mod table;
mod values;

#[doc(hidden)]
pub use allocator::assert_polars_allocator_selected;
#[doc(hidden)]
pub use polars_ooc::Allocator;

#[cfg(feature = "test-util")]
pub use frame::write_plan;
#[cfg(feature = "test-util")]
pub use plan_check::{
    accumulates_a_scalar_in_a_group, converted_plan_evaluates_a_body_for_each_element,
    evaluates_a_body_for_each_element,
};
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
