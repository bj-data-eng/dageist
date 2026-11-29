//! Verifying that an executable selected the tracked Polars allocator.

/// How much memory the test sets aside.
const BLOCK: usize = 64 << 20;

/// Probes allocation accounting in an isolated executable test.
///
/// # Panics
///
/// Panics if the allocator does not count a newly reserved block.
pub fn assert_polars_allocator_selected() {
    let before = polars_ooc::estimate_memory_usage();

    let block = std::hint::black_box(vec![1_u8; BLOCK]);
    let during = polars_ooc::estimate_memory_usage();
    drop(block);

    // Other threads allocate too, so only the set-aside block is required to show.
    assert!(
        during >= before + BLOCK as u64 / 2,
        "Polars counted {during} bytes with a {BLOCK}-byte block set aside, against {before} before it",
    );
}
