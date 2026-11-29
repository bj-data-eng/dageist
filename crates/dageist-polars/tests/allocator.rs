//! A native test executable declares the Polars allocator, as the Python release does.
//! Polars reads its allocation count to decide when streaming spills to disk.

dageist_polars::declare_polars_allocator!();

#[test]
fn memory_a_program_allocates_is_counted_by_polars() {
    dageist_polars::assert_polars_allocator_selected();
}
