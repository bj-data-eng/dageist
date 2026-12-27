//! A panic of Polars at a native question: what the worker keeps of it until it answers.
//!
//! A panic that unwinds to the thread that runs a question is the question's answer, "Polars
//! panicked", with the panic's message and where it was raised, and the worker finishes after
//! answering it: a panic can leave Polars' shared state broken, as a panic of a task of its
//! streaming executor leaves the executor unable to run the queries after it. The client starts
//! another worker and asks again the questions that were running beside it or waiting.
//!
//! The hook decides which panics those are. A panic is the worker's own fault, and ends the
//! process at once with [`PANIC_EXIT_STATUS`](super::PANIC_EXIT_STATUS), when it is raised in the
//! source of this repository or on a thread that is one of the worker's own other than a native
//! lane. Any other panic is raised in what Polars is built from or calls, on a thread that runs
//! Polars, and is kept for the lane that catches the unwind. A panic that Polars recovers from, or
//! turns into an error on a thread of its own, is kept as well and never read, since it does not
//! unwind to a lane.

use std::any::Any;
use std::cell::RefCell;
use std::panic::PanicHookInfo;
use std::process;
use std::sync::Mutex;
use std::thread;

use dageist_engine_contract::PolarsPanic;

use super::{PANIC_EXIT_STATUS, diagnostic};

/// The directories of this repository a source path begins with, as the compiler writes it for a
/// package of the workspace; the source of anything else is a dependency.
const OWN_SOURCES: [&str; 4] = ["crates/dageist-", "src/", r"crates\dageist-", r"src\"];
/// The name a thread that runs a native question has, with the number of its lane after it.
pub(super) const LANE_THREAD_PREFIX: &str = "engine-native-";
/// The names the worker's other threads begin with.
const WORKER_THREAD_PREFIX: &str = "engine-";
/// What a panic that carries no string message says.
const NO_MESSAGE: &str = "a panic with no message";

/// What a panic said and where it was raised.
#[derive(Clone)]
struct Recorded {
    message: String,
    location: Option<String>,
}

thread_local! {
    /// The last panic of Polars raised on this thread, which the lane that catches the unwind
    /// reads.
    static RAISED_HERE: RefCell<Option<Recorded>> = const { RefCell::new(None) };
}

/// The last panic of Polars raised on any thread, for one that unwinds to a lane from a thread of
/// Polars' own, as the streaming executor resumes the panic of one of its tasks.
static RAISED_ANYWHERE: Mutex<Option<Recorded>> = Mutex::new(None);

/// Whether `thread` is one of the worker's own that no native question runs on.
fn is_worker_thread(thread: &thread::Thread) -> bool {
    match thread.name() {
        Some("main") => true,
        Some(name) => {
            name.starts_with(WORKER_THREAD_PREFIX) && !name.starts_with(LANE_THREAD_PREFIX)
        }
        None => false,
    }
}

fn is_own_source(location: Option<&str>) -> bool {
    location.is_some_and(|location| OWN_SOURCES.iter().any(|own| location.starts_with(own)))
}

/// Installs the worker's panic hook.
pub(super) fn install_hook() {
    std::panic::set_hook(Box::new(|info| {
        diagnostic(format_args!("panic: {info}"));
        let location = location_of(info);
        if is_own_source(location.as_deref()) || is_worker_thread(&thread::current()) {
            process::exit(PANIC_EXIT_STATUS);
        }
        let recorded = Recorded {
            message: info
                .payload_as_str()
                .map_or_else(|| NO_MESSAGE.to_owned(), ToOwned::to_owned),
            location,
        };
        RAISED_HERE.with(|here| *here.borrow_mut() = Some(recorded.clone()));
        *RAISED_ANYWHERE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(recorded);
    }));
}

fn location_of(info: &PanicHookInfo<'_>) -> Option<String> {
    info.location().map(|location| {
        format!(
            "{}:{}:{}",
            location.file(),
            location.line(),
            location.column()
        )
    })
}

fn message_of(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|message| (*message).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| NO_MESSAGE.to_owned())
}

/// The panic of Polars that unwound to the caller, with where the hook saw it raised: on this
/// thread, or on another that the unwind came from, whichever said the same.
pub(super) fn caught(payload: &(dyn Any + Send)) -> PolarsPanic {
    let message = message_of(payload);
    let here = RAISED_HERE.with(|here| here.borrow_mut().take());
    let anywhere = RAISED_ANYWHERE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    let location = [here, anywhere]
        .into_iter()
        .flatten()
        .find(|recorded| recorded.message == message)
        .and_then(|recorded| recorded.location);
    // A panic of Polars can write an expression into its words, with the check of a window key.
    PolarsPanic::new(
        crate::catalog::without_check_words(&message),
        location.as_deref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_of_this_repository_is_the_workers_own() {
        assert!(is_own_source(Some("crates/dageist-polars/src/lib.rs:1:1")));
        assert!(is_own_source(Some("src/session.rs:9:2")));
        assert!(is_own_source(Some(r"crates\dageist-polars\src\lib.rs:1:1")));
        assert!(is_own_source(Some(r"src\session.rs:9:2")));
        assert!(!is_own_source(Some(
            "vendor/polars/crates/polars-core/src/series/mod.rs:10:5"
        )));
        assert!(!is_own_source(Some(
            r"vendor\polars\crates\polars-core\src\series\mod.rs:10:5"
        )));
        assert!(!is_own_source(Some(
            "/home/user/.cargo/registry/src/index/chrono-0.4/src/lib.rs:1:1"
        )));
        assert!(!is_own_source(None));
    }

    #[test]
    fn a_panic_that_writes_a_checked_key_reads_without_the_check() {
        let payload = String::from("no col(\"g\").__dageist_held_to_the_rows__([len()]) here");
        assert_eq!(caught(&payload).message(), "no col(\"g\") here");
    }

    #[test]
    fn a_payload_that_is_a_string_is_the_panics_message() {
        assert_eq!(message_of(&"literal"), "literal");
        assert_eq!(message_of(&String::from("formatted")), "formatted");
        assert_eq!(message_of(&7_u8), NO_MESSAGE);
    }
}
