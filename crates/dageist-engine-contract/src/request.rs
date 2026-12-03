//! Request identity, deadlines and cooperative cancellation.
//!
//! Every request has a deadline, chosen by the caller that makes it. A request cannot be made
//! without one, and nothing downstream supplies a deadline of its own: the engine and its client
//! hold the caller to the one it gave.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::EngineError;

/// The identity, deadline and cancellation state shared by the questions of one request.
#[derive(Debug)]
pub struct RequestContext {
    id: u64,
    deadline: Instant,
    cancellation: Arc<Cancellation>,
}

/// The cancellation of one request: its flag, and who is to be woken when it is set.
#[derive(Default)]
struct Cancellation {
    cancelled: AtomicBool,
    hooks: Mutex<Vec<(u64, Hook)>>,
    next_hook: AtomicU64,
}

type Hook = Arc<dyn Fn() + Send + Sync>;

impl Cancellation {
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        // The hooks run outside the lock, so a hook may end its own registration.
        let hooks: Vec<Hook> = self
            .hooks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(_, hook)| Arc::clone(hook))
            .collect();
        for hook in hooks {
            hook();
        }
    }

    fn register(self: &Arc<Self>, hook: Hook) -> CancelHook {
        let id = self.next_hook.fetch_add(1, Ordering::Relaxed);
        self.hooks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((id, Arc::clone(&hook)));
        // A cancellation that came before the registration found no hook to run.
        if self.is_cancelled() {
            hook();
        }
        CancelHook {
            cancellation: Arc::clone(self),
            id,
        }
    }
}

impl std::fmt::Debug for Cancellation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cancellation")
            .field("cancelled", &self.is_cancelled())
            .finish_non_exhaustive()
    }
}

/// A read-only view of a request's explicit cancellation.
#[derive(Clone, Debug)]
pub struct CancellationObserver {
    cancellation: Arc<Cancellation>,
}

impl CancellationObserver {
    /// Whether the request has been explicitly cancelled.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
    }

    /// Runs `hook` when the request is cancelled, so a thread that waits for something else
    /// can be woken instead of looking at the flag again and again.
    ///
    /// The hook runs on the thread that cancels, once, at once when the request was cancelled
    /// already. It must be short and must not wait. It stops being registered when the returned
    /// guard is dropped.
    pub fn on_cancel(&self, hook: impl Fn() + Send + Sync + 'static) -> CancelHook {
        self.cancellation.register(Arc::new(hook))
    }
}

/// The registration of a hook that runs when a request is cancelled; dropping it ends it.
#[derive(Debug)]
#[must_use = "a hook is registered only while its guard is held"]
pub struct CancelHook {
    cancellation: Arc<Cancellation>,
    id: u64,
}

impl Drop for CancelHook {
    fn drop(&mut self) {
        self.cancellation
            .hooks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(id, _)| *id != self.id);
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
            cancellation: Arc::new(Cancellation::default()),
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
            cancellation: Arc::clone(&self.cancellation),
        }
    }

    /// Cancels this request and all questions using it, and runs the hooks registered for it.
    pub fn cancel(&self) {
        self.cancellation.cancel();
    }

    /// Whether this request was explicitly cancelled.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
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

    #[test]
    fn a_hook_runs_once_when_the_request_is_cancelled_and_not_after_its_guard_is_dropped() {
        use std::sync::atomic::AtomicUsize;

        let request = RequestContext::within(Duration::from_secs(60));
        let observer = request.cancellation_observer();
        let woken = Arc::new(AtomicUsize::new(0));
        let ended = Arc::new(AtomicUsize::new(0));
        let guard = {
            let woken = Arc::clone(&woken);
            observer.on_cancel(move || {
                woken.fetch_add(1, Ordering::SeqCst);
            })
        };
        drop({
            let ended = Arc::clone(&ended);
            observer.on_cancel(move || {
                ended.fetch_add(1, Ordering::SeqCst);
            })
        });
        assert_eq!(woken.load(Ordering::SeqCst), 0);
        request.cancel();
        assert_eq!(woken.load(Ordering::SeqCst), 1);
        assert_eq!(
            ended.load(Ordering::SeqCst),
            0,
            "a dropped guard is not run"
        );
        drop(guard);
    }

    #[test]
    fn a_hook_registered_after_the_cancellation_runs_at_once() {
        use std::sync::atomic::AtomicUsize;

        let request = RequestContext::within(Duration::from_secs(60));
        request.cancel();
        let woken = Arc::new(AtomicUsize::new(0));
        let hook = {
            let woken = Arc::clone(&woken);
            request.cancellation_observer().on_cancel(move || {
                woken.fetch_add(1, Ordering::SeqCst);
            })
        };
        assert_eq!(woken.load(Ordering::SeqCst), 1);
        drop(hook);
    }
}
