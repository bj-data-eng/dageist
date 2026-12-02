//! Request identity, deadlines and cooperative cancellation.
//!
//! Every request has a deadline, chosen by the caller that makes it. A request cannot be made
//! without one, and nothing downstream supplies a deadline of its own: the engine and its client
//! hold the caller to the one it gave.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::EngineError;

/// The identity, deadline and cancellation state shared by the questions of one request.
#[derive(Debug)]
pub struct RequestContext {
    id: u64,
    deadline: Instant,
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
    /// Starts a request that must finish by `deadline`, on the local monotonic clock.
    #[must_use]
    pub fn new(deadline: Instant) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            deadline,
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Starts a request that must finish within `budget` from now.
    ///
    /// A budget the monotonic clock cannot reach is halved until it can be reached, so the
    /// deadline is far: more than half of the furthest the clock reaches, and at most the
    /// furthest. Such a deadline never arrives in practice.
    #[must_use]
    pub fn within(budget: Duration) -> Self {
        let now = Instant::now();
        let mut budget = budget;
        loop {
            if let Some(deadline) = now.checked_add(budget) {
                return Self::new(deadline);
            }
            budget /= 2;
        }
    }

    /// The process-local request identity.
    #[must_use]
    pub const fn id(&self) -> u64 {
        self.id
    }

    /// The deadline on the local monotonic clock.
    #[must_use]
    pub const fn deadline(&self) -> Instant {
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
        if Instant::now() >= self.deadline {
            return Err(EngineError::deadline_exceeded("engine request"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_holds_its_deadline_and_expires_when_it_arrives() {
        let before = Instant::now();
        let request = RequestContext::within(Duration::from_secs(60));
        assert!(request.deadline() >= before + Duration::from_secs(60));
        assert!(request.check().is_ok());

        let arrived = RequestContext::new(Instant::now());
        assert!(arrived.check().unwrap_err().is_deadline_exceeded());
        arrived.cancel();
        assert!(arrived.check().unwrap_err().is_cancelled());
    }

    #[test]
    fn a_budget_the_clock_cannot_reach_is_a_far_deadline_and_not_a_panic() {
        let request = RequestContext::within(Duration::MAX);
        assert!(request.check().is_ok());
        assert!(request.deadline() > Instant::now() + Duration::from_secs(365 * 24 * 60 * 60));
    }

    #[test]
    fn owned_observer_reads_the_original_request_cancellation() {
        let request = RequestContext::within(Duration::from_secs(60));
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
