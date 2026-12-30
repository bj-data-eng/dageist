//! What holds the engine to Polars: the one way Polars is asked of a step, the grids that judge
//! every combination of the catalogue's axes, and the campaign that samples their compositions.
//!
//! The framework mechanics are [`dageist_fuzz`]'s: its [`grid`](dageist_fuzz::grid) for grids
//! and its property runner for campaigns. This package owns what they are about:
//!
//! - [`ask`] asks Polars of a step directly, built through the catalogue's own build functions and
//!   without the engine's refusals, so a refusal the engine makes can be held to Polars.
//! - [`judge`] judges a grid's cell: the [`Case`](judge::Case) of one step, asked of the walk and
//!   of Polars, and sorted into one [`Outcome`](judge::Outcome).
//! - [`panics`] sees the panics of Polars in a grid's process, says which cell each is of, and asks
//!   Polars a question it is known to answer after one, so that a run never goes on with a Polars a
//!   panic broke.
//! - [`parity`] is the second judge of a cell: the engine's real worker, which runs the cell's
//!   document as the application does, and is held to what the in-process engine says of it.
//! - [`world`] is the one table every grid runs on, a column of every class and dtype.
//! - [`literals`] are the literals a document writes, at the edges of every class.
//! - [`doc`] writes the JSON of a step document.
//! - [`contexts`] are every context an expression stands in, and the case of a step that holds one
//!   there.
//! - [`files`] makes the files that the grids of the reader entries read, in a folder of their own.
//! - [`dtype_samples`] are the dtypes of a document, each with the fields that a file of a reader
//!   holds of it.
//! - [`infer_length`] reads the `infer_schema_length` of `scan_csv` before Polars is asked of a
//!   case that holds it, which reserves memory for that many rows before it reads one.
//! - `bodies` says where each call stands among the bodies of lists and arrays and how often it
//!   runs there, which the guards of a size multiply by.
//! - [`constant_body`] says whether a group or a window evaluates a constant body of `list.agg`,
//!   `arr.agg`, `arr.eval` or `cumulative_eval`, which can read memory that nothing wrote.
//! - [`range_size`] reads the size of a range for each row before Polars is asked of a case that
//!   holds one, which makes every list it is told to.
//! - [`repeat_size`] reads the size of the lists of `repeat_by` before Polars is asked of a case
//!   that holds one, which makes every list it is told to.
//! - [`sample`] reads the size of a sample with replacement before Polars is asked of a case that
//!   holds one, which draws all its values at once.
//! - [`shape_size`] reads the size of the rows that `reshape` and `hist` make before Polars is
//!   asked of a case that holds one.
//! - [`window_size`] reads the size of what `rolling` and `group_by_dynamic` of a table and
//!   `Expr.rolling` make before Polars is asked of a case that holds one.
//! - [`write_size`] counts the bytes of the file of a writer and of its compression level before
//!   Polars is asked of a case that writes one.
//! - [`timezones`] are the strings a time zone is written as: every name of the zone database the
//!   contract pins, its misspellings, and the fixed offsets by the rule that writes one.
//! - [`axes`] are what the catalogue and the tables give a grid to cross: methods, parameters by
//!   their role, calls by what they do, the orders of two operands.
//! - [`two_tables`] are the axes of a step on two tables: the dtypes of a column of each.
//!
//! The grids are in `tests/grids/`, and the campaign target in `tests/allowed_fuzz/`. No
//! production crate depends on this package.

#![forbid(unsafe_code)]

use dageist_catalog::{Entry, entry};
use dageist_engine_contract::EngineContext;
use dageist_engine_contract::TimeZonePolicy;
use dageist_engine_contract::polars::{LocalPolarsQuestions, QuestionContext};
use dageist_engine_contract::{Call, RequestContext};
use dageist_polars::InProcessEngine;
use std::sync::OnceLock;

pub mod ask;
pub mod axes;
mod bodies;
pub mod constant_body;
pub mod contexts;
pub mod doc;
pub mod dtype_samples;
pub mod extension;
pub mod files;
pub mod infer_length;
pub mod judge;
pub mod lists;
pub mod literals;
pub mod panics;
pub mod parity;
pub mod range_size;
pub mod repeat_size;
pub mod sample;
pub mod shape_size;
pub mod timezones;
pub mod two_tables;
pub mod window_size;
pub mod world;
pub mod write_size;

/// Supplies the production editor's in-process questions for one fuzz operation.
pub fn with_questions<T>(run: impl FnOnce(QuestionContext<'_>) -> T) -> T {
    with_engine(|context| run(context.questions()))
}

/// Supplies the in-process engine and request for one fuzz operation.
///
/// The operation uses Polars with no ask of [`panics::watch`] to name it, so it is held
/// [`panics::beside`] the asks of the cells judged beside it.
pub fn with_engine<T>(run: impl FnOnce(EngineContext<'_, InProcessEngine>) -> T) -> T {
    // A fuzz operation is a test's own work, not a request of the application, so its deadline
    // only stops a run that hangs.
    let request = RequestContext::within(std::time::Duration::from_secs(3600));
    panics::beside(|| run(EngineContext::new(fixture_engine(), &request)))
}

/// The time zone policy of the Polars this harness asks, which is the policy its asker reports:
/// what the harness reads a document or a dtype under cannot disagree with that Polars.
#[must_use]
pub fn asked_policy() -> TimeZonePolicy {
    fixture_engine().time_zone_policy()
}

/// The adapter that owns native fixtures for this test executable.
pub fn fixture_engine() -> &'static InProcessEngine {
    static ENGINE: OnceLock<InProcessEngine> = OnceLock::new();
    ENGINE.get_or_init(InProcessEngine::new)
}

/// Returns the metadata of a checked fixture call.
pub fn entry_of(call: &Call) -> &'static Entry {
    entry(call.entry_id()).expect("a checked fixture call has a catalogue entry")
}

/// Gives a measured class its native example dtype for direct Polars fixtures. The adapter
/// holds the one definition, which its own tests use too.
pub use dageist_polars::polars_types::polars_example_dtype;
