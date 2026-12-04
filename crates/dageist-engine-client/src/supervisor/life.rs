//! The life of the worker the supervisor holds, as the states it passes through and the
//! transitions between them.
//!
//! | From | Transition | To |
//! | --- | --- | --- |
//! | `Cold`, `Idle`, `Replacing` | a worker starts | `Ready` |
//! | `Cold`, `Replacing` | a worker fails to start | `Latched` |
//! | `Idle` | a worker fails to start | `Replacing`, or `Latched` where no other can start |
//! | `Ready` | the generation retires | `Replacing`, or `Latched` where its replacement was unproven |
//! | `Ready` | the generation is reaped idle | `Idle` |
//! | `Latched` | a retry is allowed | `Replacing` |
//!
//! A worker that has not answered yet gets one try, so a failure to start it is latched for the
//! calls. A worker that ended is replaced by the next demand, and a replacement that fails is
//! latched too. A worker that was reaped idle is started again as if it were the first, and a
//! failure of that is latched only where no other worker could start either. A latched failure
//! answers every demand until a retry is allowed.

use dageist_engine_contract::wire::Epoch;

use super::Session;
use crate::failure::Failure;

/// What the supervisor holds of its worker.
pub(super) enum Life {
    /// No worker has answered yet.
    Cold,
    /// A worker generation runs.
    Ready(Box<Session>),
    /// The worker that was running was reaped because it was idle, and none has run since.
    Idle,
    /// The worker generation that was running ended, and its replacement is not started yet.
    Replacing,
    /// No worker is started until a retry is allowed, and every demand is answered with the
    /// failure.
    Latched(Failure),
}

impl Life {
    pub(super) fn session(&self) -> Option<&Session> {
        match self {
            Self::Ready(session) => Some(session),
            _ => None,
        }
    }

    pub(super) fn session_mut(&mut self) -> Option<&mut Session> {
        match self {
            Self::Ready(session) => Some(session),
            _ => None,
        }
    }

    pub(super) fn epoch(&self) -> Option<Epoch> {
        self.session().map(|session| session.ready.epoch)
    }

    /// Whether a worker started now replaces one that ended, rather than starting after none or
    /// after one that was reaped.
    pub(super) const fn is_replacing(&self) -> bool {
        matches!(self, Self::Replacing | Self::Latched(_))
    }

    /// The failure that answers every demand, where one is latched.
    pub(super) const fn latched(&self) -> Option<&Failure> {
        match self {
            Self::Latched(failure) => Some(failure),
            _ => None,
        }
    }

    /// A retry is allowed: the latch is taken off and the next worker is a replacement.
    pub(super) fn unlatch(&mut self) {
        if matches!(self, Self::Latched(_)) {
            *self = Self::Replacing;
        }
    }

    /// A worker generation started, from a state in which none ran.
    pub(super) fn start(&mut self, session: Session) {
        assert!(
            !matches!(self, Self::Ready(_)),
            "a worker generation started while another runs"
        );
        *self = Self::Ready(Box::new(session));
    }

    /// Starting a worker failed. The failure is latched where no worker has answered, where the
    /// worker that failed was a replacement, or where it says no other can start; it is not where
    /// the worker that was reaped idle is the one that did not start again.
    pub(super) fn failed_to_start(&mut self, failure: &Failure) {
        let final_failure = match self {
            Self::Cold | Self::Replacing => true,
            Self::Idle => {
                matches!(failure, Failure::Backend(cause) if cause.prevents_replacement())
            }
            Self::Ready(_) | Self::Latched(_) => {
                unreachable!("no worker is started while one runs or a failure is latched")
            }
        };
        *self = if final_failure {
            Self::Latched(failure.clone())
        } else {
            Self::Replacing
        };
    }

    /// The running generation ended and is retired: the next worker replaces it, unless `latch`
    /// is given, which then answers every demand until a retry is allowed.
    pub(super) fn retire(&mut self, latch: Option<Failure>) -> Session {
        let Self::Ready(session) = std::mem::replace(self, Self::Replacing) else {
            unreachable!("a worker generation to retire");
        };
        if let Some(failure) = latch {
            *self = Self::Latched(failure);
        }
        *session
    }

    /// The running generation is reaped because it is idle.
    pub(super) fn reap(&mut self) -> Session {
        let Self::Ready(session) = std::mem::replace(self, Self::Idle) else {
            unreachable!("an active worker may become idle");
        };
        *session
    }

    /// The running generation, if any, at the end of the supervisor.
    pub(super) fn into_session(self) -> Option<Session> {
        match self {
            Self::Ready(session) => Some(*session),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::failure::WorkerFailure;

    fn ordinary() -> Failure {
        WorkerFailure::StartupDeadline.into()
    }

    fn final_for_every_worker() -> Failure {
        WorkerFailure::Compatibility.into()
    }

    #[test]
    fn a_first_worker_that_fails_to_start_latches_the_failure() {
        let mut life = Life::Cold;
        life.failed_to_start(&ordinary());
        assert!(life.latched().is_some());
        assert!(life.is_replacing());
        assert!(life.session().is_none());
    }

    #[test]
    fn a_replacement_that_fails_to_start_latches_the_failure() {
        let mut life = Life::Replacing;
        life.failed_to_start(&ordinary());
        assert!(life.latched().is_some());
    }

    #[test]
    fn a_worker_reaped_idle_that_fails_to_start_again_is_replaced_by_the_next_demand() {
        let mut life = Life::Idle;
        assert!(!life.is_replacing());
        life.failed_to_start(&ordinary());
        assert!(life.latched().is_none());
        assert!(matches!(life, Life::Replacing));
    }

    #[test]
    fn a_worker_reaped_idle_that_no_other_can_replace_latches_the_failure() {
        let mut life = Life::Idle;
        life.failed_to_start(&final_for_every_worker());
        assert!(life.latched().is_some());
    }

    #[test]
    fn a_retry_takes_the_latch_off_and_the_next_worker_is_a_replacement() {
        let mut life = Life::Latched(ordinary());
        life.unlatch();
        assert!(life.latched().is_none());
        assert!(matches!(life, Life::Replacing));
    }

    #[test]
    fn a_retry_leaves_a_state_that_is_not_latched_as_it_was() {
        for mut life in [Life::Cold, Life::Idle, Life::Replacing] {
            let before = std::mem::discriminant(&life);
            life.unlatch();
            assert_eq!(std::mem::discriminant(&life), before);
        }
    }

    #[test]
    fn no_state_without_a_running_worker_has_a_session_or_an_epoch() {
        for life in [
            Life::Cold,
            Life::Idle,
            Life::Replacing,
            Life::Latched(ordinary()),
        ] {
            assert!(life.session().is_none());
            assert!(life.epoch().is_none());
            assert!(life.into_session().is_none());
        }
    }
}
