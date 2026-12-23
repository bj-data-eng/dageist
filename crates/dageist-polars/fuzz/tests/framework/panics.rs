//! The panics of Polars in a grid's process: which cell a panic belongs to, and the question Polars
//! is asked after one.
//!
//! The panics here are raised by the language's library, at a location that is not this
//! repository's, as Polars' are: the hook records panics raised anywhere but in this repository's
//! own source.

use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use dageist_polars_fuzz::panics::{beside, known_answers, watch, watch_checking};

/// What the library panics with where a radix is out of range, at a location in the library.
fn panic_of_the_library() -> i32 {
    i32::from_str_radix("1", 99).unwrap_or_default()
}

/// The longest any wait of these tests is, where something that should happen does not.
const LIMIT: Duration = Duration::from_secs(30);

/// Set in a process that [`is_in_a_process_of_its_own`] starts, to the name of its test.
const ALONE: &str = "DAGEIST_TEST_PANICS_ALONE";

/// Whether this is a process that runs the test of this module named `test` and no other. Where it
/// is not, the test is run in such a process, which fails it here where it fails there.
///
/// A test that waits for another ask while it holds the lock of the asks runs so. Another test of
/// the same process that asks alone meanwhile waits for that lock, and the ask that is waited for
/// waits behind it: neither can continue.
fn is_in_a_process_of_its_own(test: &str) -> bool {
    if std::env::var(ALONE).is_ok_and(|named| named == test) {
        return true;
    }
    let path = format!("panics::{test}");
    let output = Command::new(std::env::current_exe().expect("the test program"))
        .args(["--exact", &path, "--nocapture", "--test-threads", "1"])
        .env(ALONE, test)
        .output()
        .expect("the test program starts again");
    let printed = format!(
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("running 1 test"),
        "the process did not run exactly {path}\n{printed}"
    );
    assert!(output.status.success(), "{path} fails alone\n{printed}");
    false
}

/// Waits until `count` has reached `expected`, which each thread that has arrived has added itself
/// to, and fails with how many had when the limit passed.
fn meet(count: &AtomicUsize, expected: usize) {
    count.fetch_add(1, Ordering::SeqCst);
    let until = Instant::now() + LIMIT;
    while count.load(Ordering::SeqCst) < expected {
        assert!(
            Instant::now() < until,
            "{} of {expected} met in {LIMIT:?}",
            count.load(Ordering::SeqCst)
        );
        std::thread::yield_now();
    }
}

/// A panic raised on a thread that catches it and goes on, as Polars' own threads do where they
/// turn a panic into an error.
fn panic_caught_on_a_thread_of_its_own() {
    std::thread::spawn(|| {
        let _ = std::panic::catch_unwind(panic_of_the_library);
    })
    .join()
    .expect("the thread catches the panic");
}

#[test]
fn an_ask_that_does_not_panic_gives_its_answer() {
    assert_eq!(watch(|| 7), Ok(7));
}

#[test]
fn a_panic_that_unwinds_to_the_thread_that_asks_is_the_panic_of_the_ask_with_where_it_was_raised() {
    let panic = watch(panic_of_the_library).expect_err("the ask panics");
    assert!(panic.message().contains("radix"), "{panic}");
    let location = panic.location().expect("the hook saw where it was raised");
    assert!(!location.starts_with("crates/dageist-"), "{location}");
    assert!(panic.to_string().contains(location), "{panic}");
}

#[test]
fn a_panic_caught_on_a_thread_of_its_own_is_the_panic_of_the_ask_that_made_it() {
    // The ask is answered, and the panic never reaches the thread that asked.
    let panic = watch(|| {
        panic_caught_on_a_thread_of_its_own();
        5
    })
    .expect_err("the ask met a panic");
    assert!(panic.message().contains("radix"), "{panic}");
}

#[test]
fn a_panic_on_another_thread_while_two_asks_are_made_is_the_panic_of_the_ask_that_made_it_alone() {
    // Each ask waits for the other to start while it holds the lock of the asks.
    if !is_in_a_process_of_its_own(
        "a_panic_on_another_thread_while_two_asks_are_made_is_the_panic_of_the_ask_that_made_it_alone",
    ) {
        return;
    }
    // Both asks are running when the panic is raised, so the hook cannot tell whose it is: each
    // asks again with nothing else asking, and only the one that raises it meets it.
    let arrived = AtomicUsize::new(0);
    let attempts = [AtomicUsize::new(0), AtomicUsize::new(0)];
    let ask = |who: usize| {
        let first = attempts[who].fetch_add(1, Ordering::SeqCst) == 0;
        if who == 0 {
            panic_caught_on_a_thread_of_its_own();
        }
        if first {
            // Neither ends before the panic is raised.
            meet(&arrived, 2);
        }
        who
    };
    let (raising, calm) = std::thread::scope(|scope| {
        let raising = scope.spawn(|| watch(|| ask(0)));
        let calm = scope.spawn(|| watch(|| ask(1)));
        (
            raising.join().expect("no panic escapes"),
            calm.join().expect("no panic escapes"),
        )
    });
    assert!(
        raising
            .as_ref()
            .is_err_and(|panic| panic.message().contains("radix")),
        "{raising:?}"
    );
    assert_eq!(calm, Ok(1));
}

#[test]
fn a_panic_on_another_thread_that_does_not_come_again_is_not_the_panic_of_the_ask_even_alone() {
    // Something else that uses Polars, which no ask names, raises a panic while this ask is the
    // only one asking: asked again, the ask meets nothing, so the panic was never its own.
    let attempts = AtomicUsize::new(0);
    let answered = watch(|| {
        if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
            panic_caught_on_a_thread_of_its_own();
        }
        9
    });
    assert_eq!(answered, Ok(9));
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}

#[test]
fn a_panic_on_another_thread_that_comes_once_more_but_not_twice_is_not_the_panic_of_the_ask() {
    // Asked again, the ask meets a panic once more, and asked a third time it meets none: nothing
    // that repeats is the cell's, so it is not a panic of the cell.
    let attempts = AtomicUsize::new(0);
    let answered = watch(|| {
        if attempts.fetch_add(1, Ordering::SeqCst) < 2 {
            panic_caught_on_a_thread_of_its_own();
        }
        4
    });
    assert_eq!(answered, Ok(4));
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
}

#[test]
fn an_ask_is_asked_again_only_when_no_use_of_polars_beside_it_is_going_on() {
    // The use of Polars beside the ask holds the lock of the asks until the ask has been asked.
    if !is_in_a_process_of_its_own(
        "an_ask_is_asked_again_only_when_no_use_of_polars_beside_it_is_going_on",
    ) {
        return;
    }
    // A use of Polars that no ask names, the walk of another cell, is held beside the asks, so that
    // an ask that is asked again alone is asked when it has ended and not while it is going on.
    let (started, has_started) = mpsc::channel();
    let (first_asked, has_first_asked) = mpsc::channel();
    let ended = AtomicBool::new(false);
    let attempts = AtomicUsize::new(0);
    let met_it_open = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let ended = &ended;
        scope.spawn(move || {
            beside(|| {
                started.send(()).expect("the asking thread waits");
                has_first_asked
                    .recv_timeout(LIMIT)
                    .expect("the ask says it has asked");
                // The use of Polars goes on 50 milliseconds after the ask has been asked once.
                std::thread::sleep(std::time::Duration::from_millis(50));
                ended.store(true, Ordering::SeqCst);
            });
        });
        has_started
            .recv_timeout(LIMIT)
            .expect("the use of Polars started");
        let answered = watch(|| {
            if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                panic_caught_on_a_thread_of_its_own();
                first_asked.send(()).expect("the other thread waits");
            } else if !ended.load(Ordering::SeqCst) {
                met_it_open.store(true, Ordering::SeqCst);
            }
            3
        });
        assert_eq!(answered, Ok(3));
    });
    assert!(!met_it_open.load(Ordering::SeqCst));
}

#[test]
fn polars_answers_the_known_questions_in_every_engine_when_nothing_broke_it() {
    known_answers().expect("a Polars that was not broken gives the known answers");
}

#[test]
fn a_known_answer_that_differs_after_a_panic_stops_the_run_with_what_differs() {
    let failure = std::panic::catch_unwind(|| {
        watch_checking(panic_of_the_library, || {
            Err("the streaming engine gives no rows".to_owned())
        })
    })
    .expect_err("the run stops");
    let said = failure
        .downcast_ref::<String>()
        .cloned()
        .expect("a failure message");
    assert!(
        said.contains("Polars answers a known question otherwise after a panic")
            && said.contains("the streaming engine gives no rows"),
        "{said}"
    );
}

#[test]
fn the_known_question_is_asked_only_after_a_panic() {
    let asked = AtomicUsize::new(0);
    let answered = watch_checking(
        || 1,
        || {
            asked.fetch_add(1, Ordering::SeqCst);
            Ok(())
        },
    );
    assert_eq!(answered, Ok(1));
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    let panicked = watch_checking(panic_of_the_library, || {
        asked.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    assert!(panicked.is_err());
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}
