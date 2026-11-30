//! Coordinates stdin closure with native calls and ownership of stdout.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

const EOF_WRITE_GRACE: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(super) struct Lifecycle {
    state: Mutex<State>,
    write_finished: Condvar,
}

#[derive(Default)]
struct State {
    input_end: Option<InputEnd>,
    native_running: bool,
    write_in_flight: bool,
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

    pub(super) fn start_native(&self) -> bool {
        let mut state = self.state();
        if state.input_end.is_some() {
            return false;
        }
        debug_assert!(!state.native_running);
        state.native_running = true;
        true
    }

    pub(super) fn finish_native(&self) {
        self.state().native_running = false;
    }

    pub(super) fn native_running(&self) -> bool {
        self.state().native_running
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
        if state.native_running {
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
        let lifecycle = Lifecycle::default();
        assert!(!lifecycle.input_end_requires_exit(InputEnd::Eof));
        assert!(lifecycle.start_write().is_none());
        assert!(!lifecycle.start_native());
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
