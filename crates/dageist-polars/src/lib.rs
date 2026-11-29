//! Native Polars operations for the Dageist engine contract.

mod allocator;
mod block;
pub mod catalog;
mod engine;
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
pub use sample::{DOCUMENT_COLUMNS, documents_generated, generate_documents};
pub use startup::PolarsSession;
pub use stored::ParquetTable;
pub use table::Table;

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
