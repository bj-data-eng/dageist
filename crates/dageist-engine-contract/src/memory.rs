//! The memory an engine reports of itself.
//!
//! The host reads the machine's memory and the worker process's size from outside. What only the
//! engine knows is how much it counts as its own, and the memory it stops at, so an engine says
//! those two, and the host shows them beside what it reads.

/// A number of bytes of memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Bytes(u64);

impl Bytes {
    /// `bytes` bytes.
    #[must_use]
    pub const fn new(bytes: u64) -> Self {
        Self(bytes)
    }

    /// The number of bytes.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// What an engine says of its own memory, at the moment it was asked.
///
/// The count is the engine's, taken at its allocator, so it is the memory the engine's work holds
/// and not what the system shows for the process: the system's figure is larger while the engine
/// holds freed memory it has not given back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineMemory {
    allocated: Bytes,
    stop_at: Option<Bytes>,
}

impl EngineMemory {
    /// An engine that counts `allocated` as its own and, where it has one, stops past `stop_at`.
    #[must_use]
    pub const fn new(allocated: Bytes, stop_at: Option<Bytes>) -> Self {
        Self { allocated, stop_at }
    }

    /// The memory the engine counts as its own.
    #[must_use]
    pub const fn allocated(&self) -> Bytes {
        self.allocated
    }

    /// The memory past which the engine ends, where it has such a limit.
    #[must_use]
    pub const fn stop_at(&self) -> Option<Bytes> {
        self.stop_at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_engines_memory_keeps_the_count_and_the_limit_it_was_given() {
        let held = EngineMemory::new(Bytes::new(7), Some(Bytes::new(9)));
        assert_eq!(held.allocated().get(), 7);
        assert_eq!(held.stop_at(), Some(Bytes::new(9)));
        assert_eq!(EngineMemory::new(Bytes::new(0), None).stop_at(), None);
    }

    #[test]
    fn amounts_of_memory_order_by_their_bytes() {
        assert!(Bytes::new(1) < Bytes::new(2));
        assert_eq!(Bytes::new(3), Bytes::new(3));
    }
}
