//! The panics of Polars in a grid's process: which cell each belongs to, and whether Polars can
//! still be asked after one.
//!
//! A panic of Polars that unwinds to the thread that asked is caught there, and is the cell's
//! outcome, "Polars panicked". A panic Polars catches on a thread of its own and turns into an
//! error never reaches the thread that asked, and reads as a refusal. The hook [`install`]s sees
//! both, and [`watch`] says which cell a panic was raised in.
//!
//! # What the hook records
//!
//! Only panics raised in what Polars is built from or calls: a location in this repository's own
//! source is a fault of the harness or of the walk, which no cell's outcome says, and which the
//! default report is for. Two panics Polars raises on purpose and recovers from itself are not
//! Polars' panics: its lazy engine's `todo!` that it answers by running the plan in memory, and
//! the query abort it raises to stop a query. The hook always passes the panic on to the hook that
//! was installed before it, so the report that diagnoses a harness bug is printed as it was.
//!
//! # Whose panic it was
//!
//! A panic raised on the thread that asked is that cell's. A panic raised on any other thread, one
//! of Polars' own, may be that of any cell that was asking at that time, or of a use of Polars that
//! no ask names, such as the walk of a cell judged beside it: the cell that finds one it may not
//! own asks again with no other cell asking, and is held to the panic only where it comes again on
//! the second time too. A grid's judge asks Polars through [`watch`], which holds every ask beside
//! the others and gives the ask alone to the one that must be asked again.
//!
//! # A known answer
//!
//! A panic can leave what Polars shares broken: a panic of one of its streaming executor's tasks
//! leaves the executor unable to run the queries after it. Nothing a panic leaves is read from
//! Polars, so after a cell on which Polars panicked, [`watch`] asks each engine a fixed small
//! question whose answer is written here, and a differing answer stops the run: the judge panics,
//! and the framework names the cell, so no later cell is judged on a broken Polars. The engines
//! are Polars, in the in-memory engine and the streaming engine that a query may be executed by,
//! and the engine of this repository's own questions about literals and dates.

use std::any::Any;
use std::fmt;
use std::panic::{AssertUnwindSafe, PanicHookInfo};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, Once, PoisonError, RwLock};
use std::thread::{self, ThreadId};

use dageist_engine_contract::polars::LocalPolarsQuestions;
use dageist_engine_contract::{Dtype, LiteralValue, RequestContext};
use polars::prelude::{DataFrame, Engine, IntoLazy, NamedFrom, Series, SortMultipleOptions, col};

use polars_core::query_result::QueryResult;

use crate::fixture_engine;

/// The prefixes in this repository that a source path begins with, as the compiler writes it for a
/// package of the workspace or for its tests; the source of anything else is a dependency's, the
/// language's or Polars'.
const OWN_SOURCES: [&str; 3] = ["crates/dageist-", "src/", "tests/"];
/// How the message of a panic that Polars' lazy engine recovers from begins: an unimplemented part
/// of the streaming engine, which the plan is then run in memory for.
const RECOVERED: &str = "not yet implemented";
/// What the message of a query abort holds, which Polars raises to stop a query and catches.
const ABORT: &str = "__POLARS_ABORT_";
/// What a panic that carries no message says.
const NO_MESSAGE: &str = "a panic with no message";

/// A panic of Polars: what it said, and where it was raised where that is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolarsPanic {
    message: String,
    location: Option<String>,
}

impl PolarsPanic {
    /// The first line of what the panic said.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The location the panic was raised at, as the compiler writes it.
    #[must_use]
    pub fn location(&self) -> Option<&str> {
        self.location.as_deref()
    }
}

impl fmt::Display for PolarsPanic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.location {
            Some(location) => write!(formatter, "{} (at {location})", self.message),
            None => formatter.write_str(&self.message),
        }
    }
}

/// An ask that is being watched, and the panics seen while it ran.
struct Slot {
    id: u64,
    thread: ThreadId,
    /// Panics raised on the thread that asks.
    own: Vec<PolarsPanic>,
    /// Panics raised on another thread, which may be those of any ask.
    maybe: Vec<PolarsPanic>,
}

static SLOTS: Mutex<Vec<Slot>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(0);
/// Held by every ask beside the others, and by one alone where it is asked again.
static GATE: RwLock<()> = RwLock::new(());

thread_local! {
    /// Whether this thread is in a [`watch`], which an ask made inside another is not given its
    /// own.
    static WATCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether this thread is in a [`beside`], which holds the gate an ask would hold.
    static BESIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Installs the hook that records the panics of Polars, once: the hook that was installed before
/// is called for every panic after the record is made.
pub fn install() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            record(info);
            previous(info);
        }));
    });
}

fn is_own_source(location: Option<&str>) -> bool {
    location.is_some_and(|location| OWN_SOURCES.iter().any(|own| location.starts_with(own)))
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().trim().to_owned()
}

fn text_of(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| NO_MESSAGE.to_owned())
}

/// Whether Polars raises a panic with this message on purpose and recovers from it.
fn is_recovered(message: &str) -> bool {
    message.starts_with(RECOVERED) || message.contains(ABORT)
}

fn record(info: &PanicHookInfo<'_>) {
    let location = info.location().map(|location| {
        format!(
            "{}:{}:{}",
            location.file(),
            location.line(),
            location.column()
        )
    });
    if is_own_source(location.as_deref()) {
        return;
    }
    let message = info
        .payload_as_str()
        .map_or_else(|| NO_MESSAGE.to_owned(), first_line);
    if is_recovered(&message) {
        return;
    }
    let panic = PolarsPanic { message, location };
    let mut slots = SLOTS.lock().unwrap_or_else(PoisonError::into_inner);
    let here = thread::current().id();
    if let Some(slot) = slots.iter_mut().find(|slot| slot.thread == here) {
        slot.own.push(panic);
    } else {
        for slot in slots.iter_mut() {
            slot.maybe.push(panic.clone());
        }
    }
}

/// What one ask came to.
struct Asked<T> {
    result: Result<T, Box<dyn Any + Send>>,
    own: Vec<PolarsPanic>,
    maybe: Vec<PolarsPanic>,
}

fn attempt<T>(ask: &impl Fn() -> T) -> Asked<T> {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    SLOTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(Slot {
            id,
            thread: thread::current().id(),
            own: Vec::new(),
            maybe: Vec::new(),
        });
    let result = std::panic::catch_unwind(AssertUnwindSafe(ask));
    let mut slots = SLOTS.lock().unwrap_or_else(PoisonError::into_inner);
    let at = slots
        .iter()
        .position(|slot| slot.id == id)
        .expect("the slot of an ask is removed by that ask alone");
    let slot = slots.swap_remove(at);
    Asked {
        result,
        own: slot.own,
        maybe: slot.maybe,
    }
}

/// An ask that met a panic on another thread, asked again with no other cell asking, twice: the
/// panic is the ask's where each time it is asked it meets a panic, and the second time the one
/// that the first time met or that unwinds to the thread. A panic that does not come again was
/// another use of Polars', which no ask names.
fn confirmed<T>(ask: &impl Fn() -> T) -> Asked<T> {
    let again = attempt(ask);
    if again.result.is_ok() && again.own.is_empty() && again.maybe.is_empty() {
        return again;
    }
    let last = attempt(ask);
    let repeats = last.result.is_err()
        || last.own.iter().chain(&last.maybe).any(|seen| {
            again
                .own
                .iter()
                .chain(&again.maybe)
                .any(|met| met.message == seen.message)
        });
    if repeats {
        // Each panic of the second asking is that ask's alone: it was asked beside no other ask.
        Asked {
            own: last.own.into_iter().chain(last.maybe).collect(),
            maybe: Vec::new(),
            result: last.result,
        }
    } else {
        Asked {
            own: Vec::new(),
            maybe: Vec::new(),
            result: last.result,
        }
    }
}

/// The panic an ask came to, where Polars panicked in it, by the panic that unwound to the thread
/// or by the panics the hook saw.
fn panicked<T>(asked: Asked<T>) -> Result<T, PolarsPanic> {
    match asked.result {
        Err(payload) => {
            let message = first_line(&text_of(&*payload));
            // Where it was raised, where the hook saw this panic raised.
            let location = asked
                .own
                .iter()
                .chain(&asked.maybe)
                .find(|seen| seen.message == message)
                .and_then(|seen| seen.location.clone());
            Err(PolarsPanic { message, location })
        }
        Ok(value) => match asked.own.into_iter().next() {
            Some(panic) => Err(panic),
            None => Ok(value),
        },
    }
}

/// Runs `use_of_polars`, a use of Polars that no ask names, such as the walk of a cell, beside the
/// asks: an ask that is asked again alone is asked when no ask is going on, so that a panic of it
/// is not taken for the ask's. Where it is called inside an ask, or inside another, it only runs.
pub fn beside<T>(use_of_polars: impl FnOnce() -> T) -> T {
    if BESIDE.with(std::cell::Cell::get) || WATCHING.with(std::cell::Cell::get) {
        return use_of_polars();
    }
    let _beside_asks = GATE.read().unwrap_or_else(PoisonError::into_inner);
    BESIDE.with(|beside| beside.set(true));
    let done = std::panic::catch_unwind(AssertUnwindSafe(use_of_polars));
    BESIDE.with(|beside| beside.set(false));
    done.unwrap_or_else(|payload| std::panic::resume_unwind(payload))
}

/// Asks `ask`, a question put to Polars, and says whether Polars panicked in it: the panic that
/// unwound to this thread, or one Polars caught on a thread of its own and turned into an error.
/// After a panic Polars is asked a question whose answer is known, and the judge panics where the
/// answer differs: see the module's notes.
///
/// `ask` may be run three times, where a panic on another thread may be another cell's, so it
/// holds no effect that a second run repeats.
///
/// # Errors
///
/// The panic, where Polars panicked in `ask`.
///
/// # Panics
///
/// When Polars panicked and then answered the known question otherwise than it should.
pub fn watch<T>(ask: impl Fn() -> T) -> Result<T, PolarsPanic> {
    watch_checking(ask, known_answers)
}

/// [`watch`], where `known` is the question asked after a panic: a test of what the run does where
/// Polars answers it otherwise gives one that does.
///
/// # Errors
///
/// The panic, where Polars panicked in `ask`.
///
/// # Panics
///
/// When Polars panicked and `known` says that it then answered otherwise than it should.
pub fn watch_checking<T>(
    ask: impl Fn() -> T,
    known: impl FnOnce() -> Result<(), String>,
) -> Result<T, PolarsPanic> {
    install();
    if WATCHING.with(std::cell::Cell::get) || BESIDE.with(std::cell::Cell::get) {
        return panicked(Asked {
            result: std::panic::catch_unwind(AssertUnwindSafe(&ask)),
            own: Vec::new(),
            maybe: Vec::new(),
        });
    }
    WATCHING.with(|watching| watching.set(true));
    let first = {
        let _beside_others = GATE.read().unwrap_or_else(PoisonError::into_inner);
        attempt(&ask)
    };
    let asked = if first.result.is_ok() && first.own.is_empty() && !first.maybe.is_empty() {
        let _alone = GATE.write().unwrap_or_else(PoisonError::into_inner);
        confirmed(&ask)
    } else {
        first
    };
    WATCHING.with(|watching| watching.set(false));
    let outcome = panicked(asked);
    if outcome.is_err()
        && let Err(differs) = known()
    {
        panic!("Polars answers a known question otherwise after a panic: {differs}");
    }
    outcome
}

/// The rows of the table [`known_answers`] asks about: a key and an integer.
fn known_table() -> DataFrame {
    DataFrame::new(
        3,
        vec![
            Series::new("k".into(), ["b", "a", "b"]).into(),
            Series::new("v".into(), [1_i64, 2, 3]).into(),
        ],
    )
    .expect("two columns of three rows")
}

/// The sum of each key of [`known_table`], by key: what Polars is to give in each engine.
fn known_sums(engine: Engine) -> Result<(Vec<String>, Vec<i64>), String> {
    let grouped = known_table()
        .lazy()
        .group_by([col("k")])
        .agg([col("v").sum()])
        .sort(["k"], SortMultipleOptions::default())
        .collect_with_engine(engine)
        .map_err(|error| error.to_string())?;
    let QueryResult::Single(frame) = grouped else {
        return Err("more than one result".to_owned());
    };
    let keys = frame
        .column("k")
        .and_then(|column| {
            column
                .str()
                .map(|keys| keys.iter().flatten().map(str::to_owned).collect())
        })
        .map_err(|error| error.to_string())?;
    let sums = frame
        .column("v")
        .and_then(|column| column.i64().map(|sums| sums.iter().flatten().collect()))
        .map_err(|error| error.to_string())?;
    Ok((keys, sums))
}

/// Asks each engine a fixed small question, and says where the answer is not the known one.
///
/// # Errors
///
/// What each engine that answered otherwise said.
pub fn known_answers() -> Result<(), String> {
    let mut differs = Vec::new();
    for engine in [Engine::Auto, Engine::InMemory, Engine::Streaming] {
        let asked = std::panic::catch_unwind(AssertUnwindSafe(|| known_sums(engine)));
        match asked {
            Ok(Ok((keys, sums))) if keys == ["a", "b"] && sums == [2, 4] => {}
            Ok(Ok((keys, sums))) => differs.push(format!(
                "Polars in the {engine:?} engine gives the keys {keys:?} with the sums {sums:?}, not [\"a\", \"b\"] with [2, 4]"
            )),
            Ok(Err(error)) => {
                differs.push(format!("Polars in the {engine:?} engine refuses it: {error}"));
            }
            Err(payload) => differs.push(format!(
                "Polars in the {engine:?} engine panics on it: {}",
                first_line(&text_of(&*payload))
            )),
        }
    }
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let engine = fixture_engine();
    match std::panic::catch_unwind(AssertUnwindSafe(|| {
        engine.literal_dtype(&request, &LiteralValue::Integer(1))
    })) {
        Ok(Ok(Some(Dtype::Int32))) => {}
        Ok(other) => differs.push(format!(
            "the engine gives {other:?} for the dtype of the literal 1, not Int32"
        )),
        Err(payload) => differs.push(format!(
            "the engine panics on the dtype of the literal 1: {}",
            first_line(&text_of(&*payload))
        )),
    }
    if differs.is_empty() {
        Ok(())
    } else {
        Err(differs.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_of_this_repository_is_not_polars() {
        assert!(is_own_source(Some(
            "crates/dageist-polars/fuzz/src/lib.rs:1:1"
        )));
        assert!(is_own_source(Some("src/session.rs:9:2")));
        assert!(is_own_source(Some("tests/sample.rs:9:2")));
        assert!(!is_own_source(Some(
            "vendor/polars/crates/polars-core/src/series/mod.rs:10:5"
        )));
        assert!(!is_own_source(Some(
            "/rustc/abc/library/core/src/option.rs:1:1"
        )));
        assert!(!is_own_source(None));
    }

    #[test]
    fn the_panics_polars_recovers_from_are_not_recorded() {
        assert!(is_recovered("not yet implemented: a streaming node"));
        assert!(is_recovered("__POLARS_ABORT_KEYBOARD_INTERRUPT"));
        assert!(!is_recovered("index out of bounds"));
    }
}
