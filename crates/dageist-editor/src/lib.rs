//! The step document, its editor and its validation walk.

pub mod allowed;
pub mod catalog;
pub mod document;

#[cfg(test)]
dageist_polars::declare_polars_allocator!();
