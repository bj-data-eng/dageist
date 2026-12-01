//! Coordinates stdin closure with native calls and ownership of stdout.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use dageist_engine_contract::wire::RequestId;

use super::WorkerError;

const MAX_NATIVE_WORK: usize = dageist_engine_contract::wire::MAX_OUTSTANDING_REQUESTS;
const EOF_WRITE_GRACE: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(super) struct Lifecycle {
    state: Mutex<State>,
    write_finished: Condvar,
}

#[derive(Default)]
struct State {
    input_end: Option<InputEnd>,
    native_work: [Option<RequestId>; MAX_NATIVE_WORK],
    write_in_flight: bool,
}

impl State {
    fn native_running(&self) -> bool {
        self.native_work.iter().any(Option::is_some)
    }
}

pub(super) enum InputEnd {
    Eof,
    Failed(Arc<str>),
}

#[derive(Debug, PartialEq, Eq)]
enum TerminalPhase {
    Idle,
    Native,
    Writing,
}

impl Lifecycle {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("the worker lifecycle lock")
    }

    pub(super) fn start_native(
        self: &Arc<Self>,
        id: RequestId,
    ) -> Result<Option<NativePermit>, WorkerError> {
        let mut state = self.state();
        if state.input_end.is_some() {
            return Ok(None);
        }
        if state.native_work.contains(&Some(id)) {
            return Err(WorkerError::Protocol(
                "native work already claimed this request",
            ));
        }
        let Some((slot, entry)) = state
            .native_work
            .iter_mut()
            .enumerate()
            .find(|(_, entry)| entry.is_none())
        else {
            return Err(WorkerError::Protocol("native work limit exceeded"));
        };
        *entry = Some(id);
        Ok(Some(NativePermit {
            lifecycle: Arc::clone(self),
            id,
            slot,
        }))
    }

    pub(super) fn native_running(&self) -> bool {
        self.state().native_running()
    }

    pub(super) fn start_write(&self) -> Option<WritePermit<'_>> {
        let mut state = self.state();
        if state.input_end.is_some() {
            return None;
        }
        debug_assert!(!state.write_in_flight);
        state.write_in_flight = true;
        Some(WritePermit(self))
    }

    fn mark_input_end(&self, end: InputEnd) -> TerminalPhase {
        let mut state = self.state();
        state.input_end = Some(end);
        if state.native_running() {
            TerminalPhase::Native
        } else if state.write_in_flight {
            TerminalPhase::Writing
        } else {
            TerminalPhase::Idle
        }
    }

    fn wait_for_write(&self) -> bool {
        let (state, _) = self
            .write_finished
            .wait_timeout_while(self.state(), EOF_WRITE_GRACE, |state| state.write_in_flight)
            .expect("the worker lifecycle lock");
        !state.write_in_flight
    }

    pub(super) fn input_end_requires_exit(&self, end: InputEnd) -> bool {
        match self.mark_input_end(end) {
            TerminalPhase::Idle => false,
            TerminalPhase::Native => true,
            TerminalPhase::Writing => !self.wait_for_write(),
        }
    }

    pub(super) fn input_failure(&self) -> Option<Arc<str>> {
        match &self.state().input_end {
            Some(InputEnd::Failed(message)) => Some(Arc::clone(message)),
            Some(InputEnd::Eof) | None => None,
        }
    }
}

pub(super) struct NativePermit {
    lifecycle: Arc<Lifecycle>,
    id: RequestId,
    slot: usize,
}

impl NativePermit {
    pub(super) const fn request_id(&self) -> RequestId {
        self.id
    }

    pub(super) const fn slot(&self) -> usize {
        self.slot
    }
}

impl Drop for NativePermit {
    fn drop(&mut self) {
        let active = self.lifecycle.state().native_work[self.slot].take();
        debug_assert_eq!(active, Some(self.id));
    }
}

pub(super) struct WritePermit<'a>(&'a Lifecycle);

impl Drop for WritePermit<'_> {
    fn drop(&mut self) {
        self.0.state().write_in_flight = false;
        self.0.write_finished.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eof_rejects_new_writes_and_native_jobs() {
        let lifecycle = Arc::new(Lifecycle::default());
        assert!(!lifecycle.input_end_requires_exit(InputEnd::Eof));
        assert!(lifecycle.start_write().is_none());
        assert!(lifecycle.start_native(request(1)).unwrap().is_none());
    }

    #[test]
    fn exact_native_claims_reject_duplicates_and_are_bounded() {
        let lifecycle = Arc::new(Lifecycle::default());
        let first = lifecycle.start_native(request(1)).unwrap().unwrap();
        assert_eq!(first.request_id(), request(1));
        assert!(matches!(
            lifecycle.start_native(request(1)),
            Err(WorkerError::Protocol(
                "native work already claimed this request"
            ))
        ));

        let mut claims: Vec<_> = (2..=8)
            .map(|id| lifecycle.start_native(request(id)).unwrap().unwrap())
            .collect();
        assert!(matches!(
            lifecycle.start_native(request(9)),
            Err(WorkerError::Protocol("native work limit exceeded"))
        ));
        drop(first);
        let next = lifecycle.start_native(request(9)).unwrap().unwrap();
        assert_eq!(next.request_id(), request(9));
        claims.clear();
        assert!(lifecycle.native_running());
        drop(next);
        assert!(!lifecycle.native_running());
    }

    #[test]
    fn a_remaining_native_claim_forces_retirement_even_with_a_writer() {
        let lifecycle = Arc::new(Lifecycle::default());
        let first = lifecycle.start_native(request(1)).unwrap().unwrap();
        let second = lifecycle.start_native(request(2)).unwrap().unwrap();
        let writing = lifecycle.start_write().expect("an open pipe");
        drop(first);
        assert!(lifecycle.native_running());
        assert_eq!(
            lifecycle.mark_input_end(InputEnd::Failed("truncated input".into())),
            TerminalPhase::Native,
        );
        drop(second);
        drop(writing);
        assert!(!lifecycle.native_running());
        assert!(lifecycle.start_native(request(3)).unwrap().is_none());
        assert!(lifecycle.start_write().is_none());
        assert_eq!(
            lifecycle.input_failure().as_deref(),
            Some("truncated input")
        );
    }

    fn request(id: u64) -> RequestId {
        RequestId::new(id).unwrap()
    }

    #[test]
    fn a_finished_write_does_not_erase_a_detected_input_failure() {
        let lifecycle = Lifecycle::default();
        let writing = lifecycle.start_write().expect("an open pipe");
        let failure = InputEnd::Failed("truncated input".into());
        assert_eq!(lifecycle.mark_input_end(failure), TerminalPhase::Writing);
        drop(writing);
        assert!(lifecycle.wait_for_write());
        assert_eq!(
            lifecycle.input_failure().as_deref(),
            Some("truncated input")
        );
        assert!(lifecycle.start_write().is_none());
    }

    #[test]
    fn completing_a_claimed_write_allows_graceful_shutdown() {
        let lifecycle = Lifecycle::default();
        let writing = lifecycle.start_write().expect("an open pipe");
        assert_eq!(
            lifecycle.mark_input_end(InputEnd::Eof),
            TerminalPhase::Writing
        );
        drop(writing);
        assert!(lifecycle.wait_for_write());
        assert!(lifecycle.start_write().is_none());
    }
}
