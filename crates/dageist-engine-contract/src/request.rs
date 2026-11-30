//! Request identity, deadlines and cooperative cancellation.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use crate::EngineError;

/// The identity, deadline and cancellation state shared by the questions of one request.
#[derive(Debug)]
pub struct RequestContext {
    id: u64,
    deadline: Option<Instant>,
    cancelled: Arc<AtomicBool>,
}

/// A read-only view of a request's explicit cancellation.
#[derive(Clone, Debug)]
pub struct CancellationObserver {
    cancelled: Arc<AtomicBool>,
}

impl CancellationObserver {
    /// Whether the request has been explicitly cancelled.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

impl RequestContext {
    /// Starts a request with the caller's deadline on the local monotonic clock, if any.
    #[must_use]
    pub fn new(deadline: Option<Instant>) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            deadline,
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Starts a local request with no deadline.
    #[must_use]
    pub fn local() -> Self {
        Self::new(None)
    }

    /// The process-local request identity.
    #[must_use]
    pub const fn id(&self) -> u64 {
        self.id
    }

    /// The deadline on the local monotonic clock, if supplied.
    #[must_use]
    pub const fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// Shares this request's cancellation state with an observer that can outlive the borrow.
    #[must_use]
    pub fn cancellation_observer(&self) -> CancellationObserver {
        CancellationObserver {
            cancelled: Arc::clone(&self.cancelled),
        }
    }

    /// Cancels this request and all questions using it.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    /// Whether this request was explicitly cancelled.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    /// Checks whether the request may continue.
    ///
    /// # Errors
    ///
    /// When the request was cancelled or its deadline has arrived. Explicit cancellation takes
    /// precedence when both are observed.
    pub fn check(&self) -> Result<(), EngineError> {
        if self.is_cancelled() {
            return Err(EngineError::cancelled("engine request"));
        }
        if self
            .deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            return Err(EngineError::deadline_exceeded("engine request"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_observer_reads_the_original_request_cancellation() {
        let request = RequestContext::local();
        let observer = request.cancellation_observer();
        let cloned = observer.clone();
        assert!(!observer.is_cancelled());
        std::thread::scope(|scope| scope.spawn(|| request.cancel()).join().unwrap());
        assert!(request.is_cancelled());
        drop(request);
        assert!(observer.is_cancelled());
        assert!(cloned.is_cancelled());
    }
}
