//! The second judge of a grid's cell: the engine's real worker, the process the application runs.
//!
//! The first judge asks the walk and Polars, in this process, what they say of a cell's step. The
//! second runs the cell's whole document through the worker, over the pipes the application uses,
//! and holds what comes back to what the in-process engine says of the same document: the report
//! of every step, the refusals with their words, the rows each step keeps and the preview of the
//! last. A cell where they differ is the [`WorkerDiffers`](crate::judge::Outcome::WorkerDiffers)
//! outcome, which a grid names with a `Known` line or fixes. Every grid whose cells are judged by
//! [`Question::judge`](crate::judge::Question::judge) has it with no code of its own.
//!
//! `DAGEIST_GRID_WORKER` names the built worker by absolute path, which asks for it; the
//! [how-to](../../../../docs/how-to.md#hold-a-grid-to-the-real-worker) builds it. A run without the
//! variable gives no cell to the worker and the tally says so. `DAGEIST_GRID_WORKER_EVERY=<n>`
//! gives the worker one cell in `n`, the cells being chosen by a hash of the cell's document, so a
//! run gives it the same cells at any number of threads. Each cell the worker did not judge is
//! counted with why: the run did not ask, the cell is not in the sample, a table of it does not
//! come back from Parquet as it went, or Polars or the walk panicked on it.
//!
//! The worker runs the documents of every cell, so it holds what they read: a table of a cell, or a
//! list, is written once as Parquet, scanned by the worker and checked to come back as it went, and
//! shared by every cell that holds the same table.
//!
//! # Cells Polars panics on
//!
//! A cell on which Polars or the walk panicked in this process is never given to the worker. The
//! worker ends on any panic, which is its policy, and so on a panic Polars survives on a thread of
//! its own, which a cell cannot be known to hold before it is given to it. The threads of a grid
//! share one worker, so a cell that ends it takes the cells being answered at that moment with it:
//! each of them is given again, to the worker that replaces it, with no other cell beside it, and
//! only a cell that ends the worker then, on a panic it prints, is counted as one that ends it, and
//! never as a difference. A worker that ends in another way is a difference that names the cell.
//!
//! # What Polars leaves in no fixed order
//!
//! Two runs of one engine differ in what Polars is not asked to order, so the two engines do. A
//! comparison lets that pass and nothing else, and reads what is free from the step: see
//! [`order`]. The rows of a group by or a join that is not given `maintain_order` come in any
//! order, and are compared as whole rows. The values of `mode` and `unique` that are not given
//! `maintain_order`, of `value_counts` that is not given `sort`, and of `top_k` and `bottom_k`,
//! come in any order, in the columns the call feeds and in no other. Everything else, a filter, a
//! sort, a slice, a column no such call feeds, is held to its order. The tally says which
//! happened: rows in another order, values in another order, or values left unchecked where only
//! some are shown or a call picks of them.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Debug;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use dageist_catalog::compatibility_digest;
use dageist_editor::document::{Outcome, Report, RowsError, RunError};
use dageist_engine_client::{EngineClient, WorkerFailure, WorkerLaunch};
use dageist_engine_contract::polars::{QueryError, worker_environment};
use dageist_engine_contract::wire::{Capability, Epoch, WireEngineError, WireStepRefusal};
use dageist_engine_contract::{
    ConnectedColumn, EngineContext, EngineError, EngineSettings, FileFormat, FirstValues, Frame,
    InputReads as _, Inputs, ListOrigin, Preview, Previews as _, RequestContext, Resolution,
    StepRows, WorkingRows, time_zone_policy,
};
use dageist_polars::polars_types::from_polars_schema;
use polars::prelude::{DataFrame, IntoLazy, ParquetWriter};
use serde_json::Value;

use crate::fixture_engine;
use crate::judge::{Case, Depth};

mod order;
use order::{Freedom, Same};

/// The variable that names the built worker by absolute path.
pub const WORKER_VARIABLE: &str = "DAGEIST_GRID_WORKER";
/// The variable that gives the worker one cell in as many as it says.
pub const EVERY_VARIABLE: &str = "DAGEIST_GRID_WORKER_EVERY";

/// What the tally says of a cell the worker judged and found as the in-process engine.
pub const JUDGED: &str = "the worker judged";
/// What the tally says of a cell the worker judged and found to hold the same rows in another
/// order, which a group by or a join that is not asked to keep its order gives from one run to the
/// next.
pub const JUDGED_ROWS_REORDERED: &str =
    "the worker judged, its rows in another order where a group by or a join keeps none";
/// What the tally says of a cell the worker judged and found to hold the same values of a column
/// in another order, where the call that gives them is not asked to keep its order.
pub const JUDGED_VALUES_REORDERED: &str =
    "the worker judged, its values in another order where a call gives them in none";
/// What the tally says of a cell the worker judged but for values that a call of the cell gives in
/// no order Polars keeps ([`UNORDERED`]), which differ between two runs of one engine.
pub const JUDGED_UNCHECKED: &str =
    "the worker judged, its values unchecked where a call gives them in no fixed order";
/// What the tally says of a cell on which the worker ended, alone with the cell, on a panic of
/// Polars: [`ended_by_panic`].
pub const JUDGED_ENDED: &str =
    "the worker ended on a panic of Polars, which its panic hook ends the process on";
/// What the tally says of a cell when the run did not ask for the worker.
pub const NOT_ASKED: &str = "worker parity skipped: DAGEIST_GRID_WORKER is not set";
/// What the tally says of a cell the sample of `DAGEIST_GRID_WORKER_EVERY` leaves out.
pub const NOT_SAMPLED: &str =
    "worker parity skipped: the cell is not in the sample of DAGEIST_GRID_WORKER_EVERY";
/// What the tally says of a cell with a table that does not come back from Parquet as it went.
pub const NOT_PARQUET: &str =
    "worker parity skipped: a table of the cell does not come back from Parquet as it went";
/// What the tally says of a cell on which Polars or the walk panicked.
pub const PANICKED: &str = "worker parity skipped: Polars or the walk panicked on the cell";

/// How long each request of a cell has: the grid's own deadline for a cell is longer, since a cell
/// waits for the worker's turn among the threads that judge.
const REQUEST: Duration = Duration::from_secs(30);
/// How long the worker has to say it is ready.
const STARTUP: Duration = Duration::from_secs(30);
/// How many times the worker that ended is asked to start again before the cell is given up.
const RESTARTS: usize = 4;
/// The rows of a preview of the last step.
const LIMIT: usize = 100;
/// How old the files of an earlier run are before this one removes them.
const STALE: Duration = Duration::from_secs(24 * 60 * 60);

/// What became of a cell's turn with the second judge.
pub struct Second {
    /// The words the tally counts the cell under.
    pub words: &'static str,
    /// How long the worker and its comparison took.
    pub spent: Duration,
    /// Where the worker's answer is not the in-process engine's: what each said.
    pub differs: Option<String>,
}

impl Second {
    const fn without(words: &'static str) -> Self {
        Self {
            words,
            spent: Duration::ZERO,
            differs: None,
        }
    }
}

/// Gives `case` to the worker the run asked for, when it asked for one and the cell is of it.
///
/// `crashed` says that Polars or the walk panicked on the cell, which keeps it from being asked
/// again.
#[must_use]
pub fn second_judge(case: &Case, depth: Depth, crashed: bool) -> Second {
    let Some(worker) = of_run() else {
        return Second::without(NOT_ASKED);
    };
    if crashed {
        return Second::without(PANICKED);
    }
    if !worker.is_sampled(case) {
        return Second::without(NOT_SAMPLED);
    }
    let started = Instant::now();
    let outcome = worker.compared(case, depth);
    let spent = started.elapsed();
    match outcome {
        Ok(Compared::Same) => Second {
            words: JUDGED,
            spent,
            differs: None,
        },
        Ok(Compared::Unchecked) => Second {
            words: JUDGED_UNCHECKED,
            spent,
            differs: None,
        },
        Ok(Compared::RowsReordered) => Second {
            words: JUDGED_ROWS_REORDERED,
            spent,
            differs: None,
        },
        Ok(Compared::ValuesReordered) => Second {
            words: JUDGED_VALUES_REORDERED,
            spent,
            differs: None,
        },
        Ok(Compared::NotParquet) => Second::without(NOT_PARQUET),
        Ok(Compared::Panicked) => Second::without(PANICKED),
        Ok(Compared::WorkerEnded) => Second {
            words: JUDGED_ENDED,
            spent,
            differs: None,
        },
        Err(difference) => Second {
            words: JUDGED,
            spent,
            differs: Some(difference),
        },
    }
}

/// The worker the run asked for, started when the first cell is given to it.
fn of_run() -> Option<&'static Worker> {
    static WORKER: OnceLock<Option<Worker>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            let executable = PathBuf::from(std::env::var_os(WORKER_VARIABLE)?);
            assert!(
                executable.is_absolute() && executable.is_file(),
                "{WORKER_VARIABLE} must name the built worker by absolute path"
            );
            let every = std::env::var(EVERY_VARIABLE).ok().map_or(1, |text| {
                text.trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|every| *every > 0)
                    .unwrap_or_else(|| panic!("{EVERY_VARIABLE} must be a number above zero"))
            });
            Some(Worker::start(executable, every))
        })
        .as_ref()
}

/// The running worker, and every table a cell has given it so far.
struct Worker {
    client: EngineClient,
    every: u64,
    folder: PathBuf,
    /// Held by every cell while the worker answers it, and by one alone where it ended on it.
    gate: RwLock<()>,
    cache: Mutex<Cache>,
}

/// The tables the worker holds, which an engine that ended no longer does: each handle it gave
/// belongs to the engine it was given by, so what a stopped worker held is held again by the one
/// that replaces it.
struct Cache {
    /// The generation of the worker the tables are held by.
    epoch: Epoch,
    slots: HashMap<String, Vec<Arc<Slot>>>,
}

/// One table or list of a cell, and what the two engines hold of it once it is prepared.
struct Slot {
    list: bool,
    data: DataFrame,
    /// What preparing it came to, or nothing before it is prepared. A table that does not come
    /// back from Parquet as it went is prepared as nothing.
    held: Mutex<Option<Option<Arc<Held>>>>,
}

enum Held {
    /// A table: the plan of the table and the rows of it, in each engine.
    Table {
        native: Frame,
        worker: Frame,
        native_rows: WorkingRows,
        worker_rows: WorkingRows,
    },
    /// A list: the values of the column, in each engine.
    List {
        native: ConnectedColumn,
        worker: ConnectedColumn,
    },
}

/// A run of the worker that did not end the worker, or the ending of it.
fn ended<T>(run: Result<T, RunError>) -> Result<Result<T, RunError>, Failure> {
    match run {
        Err(RunError::Engine(error) | RunError::Planning(error)) if error.is_engine_ended() => {
            Err(Failure::Stopped(error))
        }
        other => Ok(other),
    }
}

/// The result of `ask`, the in-process engine asked of the cell, or that a panic reached this
/// thread: Polars answers by it, as it does by a refusal, and what it panics on is no cell to give
/// the worker.
fn unwound<T>(ask: impl FnOnce() -> T) -> Result<T, Failure> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(ask)).map_err(|_| Failure::Panicked)
}

/// Where the worker ended because Polars panicked, the panic it printed: the worker ends on any
/// panic, which is its own policy, and so on the ones on a thread of Polars' own that Polars
/// survives in process, as a refusal. Nothing else is told as a panic: a worker that ended in
/// another way, or of which no panic is said, is a difference.
fn ended_by_panic(error: &EngineError) -> Option<String> {
    let failure = std::error::Error::source(error)?.downcast_ref::<Arc<WorkerFailure>>()?;
    let WorkerFailure::Exited { status, stderr } = failure.underlying() else {
        return None;
    };
    if status.and_then(|status| status.code()) != Some(WORKER_PANIC_STATUS) {
        return None;
    }
    let text = String::from_utf8_lossy(stderr);
    let (_, panic) = text.split_once(WORKER_PANIC_MARK)?;
    Some(panic.lines().take(3).collect::<Vec<_>>().join(" "))
}

/// The status the worker exits with on a panic, and the words its stderr opens the panic with.
const WORKER_PANIC_STATUS: i32 = 70;
const WORKER_PANIC_MARK: &str = "panic: ";

/// What a comparison lets pass where the two engines say what the cell does in another way that
/// is no difference: only what the document leaves free, which [`Freedom`] reads from each step.
struct Leniency {
    /// What each step of the document leaves free.
    freedoms: Vec<Freedom>,
    /// Rows were the same in another order, which a group by or a join that keeps none gives.
    rows_reordered: bool,
    /// Values a free call gives were the same in another order.
    values_reordered: bool,
    /// Values a free call gives were left unchecked, since only some of them are shown.
    unchecked: bool,
}

impl Leniency {
    fn of(case: &Case) -> Self {
        Self {
            freedoms: Freedom::of_steps(&case.document.write()),
            rows_reordered: false,
            values_reordered: false,
            unchecked: false,
        }
    }

    /// What the step leaves free, where the document has such a step.
    fn freedom(&self, step: usize) -> &Freedom {
        self.freedoms
            .get(step)
            .expect("the engines report the steps of the document")
    }

    fn note(&mut self, same: Same) {
        match same {
            Same::Exactly => {}
            Same::RowsReordered => self.rows_reordered = true,
            Same::ValuesReordered => self.values_reordered = true,
            Same::Unchecked => self.unchecked = true,
        }
    }
}

/// How the worker's answer to a cell compares with the in-process engine's.
enum Compared {
    Same,
    /// The same, but for values the cell's calls give in no fixed order, which were left unchecked.
    Unchecked,
    /// The same rows, in another order a group by or a join gives.
    RowsReordered,
    /// The same values of a column, in another order a free call gives.
    ValuesReordered,
    /// A table of the cell does not come back from Parquet as it went, so the cell cannot be
    /// given to the worker.
    NotParquet,
    /// A panic of Polars reached the thread of the in-process engine.
    Panicked,
    /// The worker ended on a panic of Polars when the cell was given to it alone, which it does
    /// on any panic, where Polars survives the ones on a thread of its own: [`ended_by_panic`].
    WorkerEnded,
}

/// Why a cell has no answer to compare, or a different one.
enum Failure {
    /// The worker ended, or the handle it was given is of one that did. The worker is started
    /// again, and the cell is given to it once more.
    Stopped(EngineError),
    /// A panic of Polars or of the walk reached the thread of the in-process engine: the cell is
    /// not one to hold the worker to.
    Panicked,
    /// What each said, where they do not say the same.
    Differs(String),
}

impl From<String> for Failure {
    fn from(difference: String) -> Self {
        Self::Differs(difference)
    }
}

/// What the worker answered, or why it did not: a request it refused is nothing to hold a table
/// to, and an engine that ended is a failure the cell is given again for.
fn answered<T, E: Debug>(answer: Result<T, QueryError<E>>) -> Result<Option<T>, Failure> {
    match answer {
        Ok(value) => Ok(Some(value)),
        Err(QueryError::Rejected(_)) => Ok(None),
        Err(QueryError::Engine(error)) => Err(stopped_or_differs("a table", error)),
    }
}

/// An engine that ended, or what the worker said of `what` when it did not answer for another reason.
fn stopped_or_differs(what: &str, error: EngineError) -> Failure {
    if error.is_engine_ended() {
        Failure::Stopped(error)
    } else {
        Failure::Differs(format!("the worker did not answer for {what}: {error:?}"))
    }
}

/// The answer of `$answer`, or the end of the preparation of a table that is nothing to hold to.
macro_rules! got {
    ($answer:expr) => {
        match answered($answer)? {
            Some(value) => value,
            None => return Ok(None),
        }
    };
}

impl Worker {
    fn start(executable: PathBuf, every: u64) -> Self {
        let folder = std::env::temp_dir().join("dageist-grid-worker");
        fs::create_dir_all(&folder).expect("a folder for the grids' worker");
        sweep(&folder);
        let folder = folder.join(std::process::id().to_string());
        fs::create_dir_all(&folder).expect("a folder for this run's worker");
        let spill_root = folder.join("spill");
        let policy = time_zone_policy();
        let client = EngineClient::new(WorkerLaunch {
            executable,
            arguments: Vec::new(),
            environment: worker_environment(&spill_root, policy, &EngineSettings::default()),
            spill_root,
            compatibility: compatibility_digest(),
            time_zone_policy: policy,
        })
        .expect("a client for the grids' worker");
        let ready = client
            .readiness(&RequestContext::within(STARTUP))
            .expect("the grids' worker welcomes the client");
        assert!(
            ready.welcome.capabilities.contains(&Capability::Documents),
            "the grids' worker runs documents"
        );
        Self {
            client,
            every,
            folder,
            gate: RwLock::new(()),
            cache: Mutex::new(Cache {
                epoch: ready.epoch,
                slots: HashMap::new(),
            }),
        }
    }

    /// Whether the cell is among the one in `every` the worker judges, which the document says: a
    /// cell is the same at any number of threads and in any run.
    fn is_sampled(&self, case: &Case) -> bool {
        if self.every == 1 {
            return true;
        }
        let mut hasher = std::hash::DefaultHasher::new();
        case.document.write().hash(&mut hasher);
        format!("{:?}", case.working.schema()).hash(&mut hasher);
        case.connections.shapes().hash(&mut hasher);
        hasher.finish().is_multiple_of(self.every)
    }

    /// The cell given to the worker, with the others given at the same time, and given once more
    /// alone where the worker ended on it. A worker that ends takes every cell it was working on
    /// with it, so the one that ended it is not the one that is told it has: each of them is given
    /// to the worker that replaces it with no other cell beside it, and only a cell that ends it
    /// then is the one that did.
    fn compared(&self, case: &Case, depth: Depth) -> Result<Compared, String> {
        {
            let _beside_others = self.gate.read().expect("no thread panics holding it");
            match self.compare(case, depth) {
                Err(Failure::Stopped(_)) => {}
                Ok(compared) => return Ok(compared),
                Err(Failure::Panicked) => return Ok(Compared::Panicked),
                Err(Failure::Differs(difference)) => return Err(difference),
            }
        }
        let _alone = self.gate.write().expect("no thread panics holding it");
        if let Err(error) = self.restart() {
            return Err(format!("the worker ended and did not restart: {error}"));
        }
        match self.compare(case, depth) {
            Ok(compared) => Ok(compared),
            Err(Failure::Panicked) => Ok(Compared::Panicked),
            Err(Failure::Stopped(error)) if ended_by_panic(&error).is_some() => {
                Ok(Compared::WorkerEnded)
            }
            Err(Failure::Stopped(error)) => Err(format!(
                "the worker ended on the cell, given to it with no other cell beside it: {error:?}"
            )),
            Err(Failure::Differs(difference)) => Err(difference),
        }
    }

    /// Has the worker that ended replaced, where none has, and drops every table the one that
    /// ended held, for the engine that replaces it knows no handle of its predecessor. Only the
    /// cell that is alone with the worker calls it.
    fn restart(&self) -> Result<(), EngineError> {
        // A worker that is ending answers the first ask with the end of its generation, and the
        // next one starts the one that replaces it, so each ask is met with another until it
        // answers, a few times and no more.
        let mut asked = 1;
        let ready = loop {
            match self.client.retry(&request()) {
                Ok(ready) => break ready,
                Err(error) if error.is_engine_ended() && asked < RESTARTS => asked += 1,
                Err(error) => return Err(error),
            }
        };
        let mut cache = self.cache.lock().expect("no thread panics holding it");
        if cache.epoch != ready.epoch {
            cache.epoch = ready.epoch;
            cache.slots.clear();
        }
        Ok(())
    }

    /// The table or list of `data`, prepared once for every cell that holds it, or nothing where it
    /// does not come back from Parquet as it went.
    fn prepared(&self, list: bool, data: &DataFrame) -> Result<Option<Arc<Held>>, Failure> {
        let key = format!("{list} {:?}", data.schema());
        let slot = {
            let mut cache = self.cache.lock().expect("no thread panics holding it");
            let slots = cache.slots.entry(key).or_default();
            if let Some(slot) = slots
                .iter()
                .find(|slot| slot.data.equals_missing(data))
                .map(Arc::clone)
            {
                slot
            } else {
                let slot = Arc::new(Slot {
                    list,
                    data: data.clone(),
                    held: Mutex::new(None),
                });
                slots.push(Arc::clone(&slot));
                slot
            }
        };
        let mut held = slot
            .held
            .lock()
            .expect("no thread panics preparing a table");
        if let Some(done) = held.as_ref() {
            return Ok(done.clone());
        }
        let prepared = self.prepare(&slot)?.map(Arc::new);
        *held = Some(prepared.clone());
        Ok(prepared)
    }

    /// Writes the table as Parquet, has the worker scan it and holds what the worker says of it to
    /// the table: its schema and its rows as they are shown.
    fn prepare(&self, slot: &Slot) -> Result<Option<Held>, Failure> {
        static FILES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = self.folder.join(format!(
            "table-{}.parquet",
            FILES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let mut data = slot.data.clone();
        let written =
            ParquetWriter::new(fs::File::create(&path).expect("a file for a table of the grid"))
                .finish(&mut data);
        if written.is_err() {
            return Ok(None);
        }
        let request = request();
        let worker = got!(self.client.scan(&request, &path, FileFormat::Parquet));
        if got!(self.client.schema(&request, &worker)) != from_polars_schema(data.schema()) {
            return Ok(None);
        }
        let worker_rows = got!(
            self.client
                .working_rows(&request, &worker, data.height(), &|| false)
        );
        let Some(worker_rows) = worker_rows else {
            return Ok(None);
        };
        let native = fixture_engine().frame_from_lazy(data.clone().lazy());
        let native_rows = fixture_engine().working_rows_from_native(data.clone());
        let shown = got!(self.client.render_preview(&request, &worker_rows));
        let Ok(expected) = fixture_engine().render_preview(&request, &native_rows) else {
            return Ok(None);
        };
        if shown != expected {
            return Ok(None);
        }
        if !slot.list {
            return Ok(Some(Held::Table {
                native,
                worker,
                native_rows,
                worker_rows,
            }));
        }
        let name = data.get_column_names()[0].as_str().to_owned();
        let worker = got!(self.client.read_column(&request, &worker, &name));
        let Ok(native) = fixture_engine().read_column(&request, &native, &name) else {
            return Ok(None);
        };
        Ok(Some(Held::List { native, worker }))
    }

    /// The inputs of the case's connections as each engine holds them, or nothing where one is
    /// not a table the worker can be held to.
    fn inputs(&self, case: &Case) -> Result<Option<(Inputs, Inputs)>, Failure> {
        let mut native = Inputs::new();
        let mut worker = Inputs::new();
        for (name, table) in case.connections.tables() {
            let Some(held) = self.prepared(false, table)? else {
                return Ok(None);
            };
            let Held::Table {
                native: n,
                worker: w,
                ..
            } = &*held
            else {
                return Ok(None);
            };
            native
                .add_frame(name, name, n)
                .expect("a table that is connected once");
            worker
                .add_frame(name, name, w)
                .expect("a table that is connected once");
        }
        for (name, list) in case.connections.lists() {
            let Some(held) = self.prepared(true, &list.clone().into_frame())? else {
                return Ok(None);
            };
            let Held::List {
                native: n,
                worker: w,
            } = &*held
            else {
                return Ok(None);
            };
            native
                .add_list(name, ListOrigin::Parameter, n.clone())
                .expect("a list that is connected once");
            worker
                .add_list(name, ListOrigin::Parameter, w.clone())
                .expect("a list that is connected once");
        }
        Ok(Some((native, worker)))
    }

    /// Runs the case's document through the worker, and then in process, and compares what each
    /// says. Where the worker's own run ends, the in-process engine is not asked.
    fn compare(&self, case: &Case, depth: Depth) -> Result<Compared, Failure> {
        let Some(working) = self.prepared(false, &case.working)? else {
            return Ok(Compared::NotParquet);
        };
        let Held::Table {
            native: native_frame,
            worker: worker_frame,
            native_rows,
            worker_rows,
        } = &*working
        else {
            return Ok(Compared::NotParquet);
        };
        let Some((native_inputs, worker_inputs)) = self.inputs(case)? else {
            return Ok(Compared::NotParquet);
        };
        let request = request();
        let local = EngineContext::new(fixture_engine(), &request);
        let remote = EngineContext::new(&self.client, &request);
        let (found, expected) = match depth {
            Depth::Plan => {
                let found =
                    case.document
                        .run_frame_until(&worker_inputs, worker_frame, &|| false, remote);
                let found = ended(found)?;
                (
                    found,
                    unwound(|| {
                        case.document.run_frame_until(
                            &native_inputs,
                            native_frame,
                            &|| false,
                            local,
                        )
                    })?,
                )
            }
            Depth::Rows => {
                let found = case
                    .document
                    .run_on(&worker_inputs, worker_rows, remote)
                    .map(Some);
                let found = ended(found)?;
                (
                    found,
                    unwound(|| {
                        case.document
                            .run_on(&native_inputs, native_rows, local)
                            .map(Some)
                    })?,
                )
            }
        };
        let mut leniency = Leniency::of(case);
        match (expected, found) {
            (Ok(Some(expected)), Ok(Some(found))) => {
                compare_reports(&expected, &found, &mut leniency)?;
                if depth == Depth::Rows
                    && let Some(last) = expected.steps().last()
                    && let StepRows::Counted(counted) = last.rows()
                {
                    let through = last.id();
                    let kept = counted.kept();
                    let last_step = expected.steps().len() - 1;
                    let found =
                        case.document
                            .rows(&worker_inputs, worker_rows, through, LIMIT, remote);
                    if matches!(&found, Err(RowsError::Engine(error)) if error.is_engine_ended()) {
                        let Err(RowsError::Engine(error)) = found else {
                            unreachable!("matched above")
                        };
                        return Err(Failure::Stopped(error));
                    }
                    let expected = unwound(|| {
                        case.document
                            .rows(&native_inputs, native_rows, through, LIMIT, local)
                    })?;
                    if let Some((expected, found)) = preview_rows(expected, found)? {
                        let expected = unwound(|| local_preview(&request, &expected))??;
                        let found = worker_preview(&self.client, &request, &found)?;
                        compare_previews(last_step, &expected, &found, kept, &mut leniency)?;
                    }
                }
            }
            (Err(RunError::Planning(expected)), Err(RunError::Planning(found))) => same(
                "the refusal of the plan",
                &wire_value(&WireEngineError::from_model(&expected)),
                &wire_value(&WireEngineError::from_model(&found)),
            )?,
            (expected, found) => {
                return Err(format!("in process {expected:?}; the worker {found:?}").into());
            }
        }
        Ok(if leniency.unchecked {
            Compared::Unchecked
        } else if leniency.rows_reordered {
            Compared::RowsReordered
        } else if leniency.values_reordered {
            Compared::ValuesReordered
        } else {
            Compared::Same
        })
    }
}

/// Removes what earlier runs left of the folder, since a process holds its worker to its end and
/// cannot remove the files the worker reads then.
fn sweep(folder: &std::path::Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age > STALE));
        if old {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn request() -> RequestContext {
    RequestContext::new(Instant::now() + REQUEST)
}

fn local_preview(request: &RequestContext, rows: &WorkingRows) -> Result<Preview, String> {
    fixture_engine()
        .render_preview(request, rows)
        .map_err(|error| format!("the in-process preview of the rows: {error:?}"))
}

fn worker_preview(
    client: &EngineClient,
    request: &RequestContext,
    rows: &WorkingRows,
) -> Result<Preview, Failure> {
    match client.render_preview(request, rows) {
        Ok(preview) => Ok(preview),
        Err(QueryError::Rejected(error)) => {
            Err(format!("the worker's preview of the rows is refused: {error:?}").into())
        }
        Err(QueryError::Engine(error)) => Err(stopped_or_differs("a preview", error)),
    }
}

type Check = Result<(), String>;

/// Whether `found`, what the worker said, is what the in-process engine did.
fn same<T: PartialEq + Debug>(what: &str, expected: &T, found: &T) -> Check {
    if expected == found {
        Ok(())
    } else {
        Err(format!(
            "{what}: in process {expected:?}; the worker {found:?}"
        ))
    }
}

fn compare_reports(expected: &Report, found: &Report, leniency: &mut Leniency) -> Check {
    same("the source", &expected.source(), &found.source())?;
    same(
        "whether there is an output",
        &expected.output().is_some(),
        &found.output().is_some(),
    )?;
    same(
        "the number of steps",
        &expected.steps().len(),
        &found.steps().len(),
    )?;
    for (at, (expected, found)) in expected.steps().iter().zip(found.steps()).enumerate() {
        same(
            "a step's id and walk",
            &(expected.id(), expected.walk()),
            &(found.id(), found.walk()),
        )?;
        match (expected.outcome(), found.outcome()) {
            (
                Outcome::Valid { schema, changes },
                Outcome::Valid {
                    schema: actual_schema,
                    changes: actual_changes,
                },
            ) => same(
                "a valid step",
                &(schema, changes),
                &(actual_schema, actual_changes),
            )?,
            (Outcome::Refused(expected), Outcome::Refused(found)) => same(
                "a step's refusal",
                &wire_value(
                    &WireStepRefusal::from_model(expected).map_err(|error| format!("{error:?}"))?,
                ),
                &wire_value(
                    &WireStepRefusal::from_model(found).map_err(|error| format!("{error:?}"))?,
                ),
            )?,
            (Outcome::Incomplete { place }, Outcome::Incomplete { place: actual }) => {
                same("where a step is incomplete", place, actual)?;
            }
            (Outcome::NotRun { blocked_by }, Outcome::NotRun { blocked_by: actual }) => {
                same("what blocks a step", blocked_by, actual)?;
            }
            (expected, found) => {
                return Err(format!(
                    "a step's outcome: in process {expected:?}; the worker {found:?}"
                ));
            }
        }
        same(
            "the expressions of a step",
            &expected.expressions().len(),
            &found.expressions().len(),
        )?;
        for (expected, found) in expected.expressions().iter().zip(found.expressions()) {
            same("an expression's place", expected.place(), found.place())?;
            same(
                "the links of an expression",
                &expected.links().len(),
                &found.links().len(),
            )?;
            compare_resolutions(expected.start(), found.start())?;
            for (expected, found) in expected.links().iter().zip(found.links()) {
                compare_resolutions(expected, found)?;
            }
        }
        compare_rows(at, expected.rows(), found.rows(), leniency)?;
    }
    Ok(())
}

fn compare_resolutions(expected: &Resolution, found: &Resolution) -> Check {
    match (expected, found) {
        (Resolution::Dtype(expected), Resolution::Dtype(found)) => same("a dtype", expected, found),
        (Resolution::Several(expected), Resolution::Several(found)) => {
            same("the dtypes of an expression", expected, found)
        }
        (Resolution::Unfinished, Resolution::Unfinished)
        | (Resolution::NoContext, Resolution::NoContext) => Ok(()),
        (Resolution::Refused(expected), Resolution::Refused(found)) => same(
            "the refusal of an expression",
            &wire_value(&WireEngineError::from_model(expected)),
            &wire_value(&WireEngineError::from_model(found)),
        ),
        (expected, found) => Err(format!(
            "an expression's resolution: in process {expected:?}; the worker {found:?}"
        )),
    }
}

fn compare_rows(
    step: usize,
    expected: &StepRows,
    found: &StepRows,
    leniency: &mut Leniency,
) -> Check {
    match (expected, found) {
        (StepRows::NotCounted, StepRows::NotCounted) => Ok(()),
        (StepRows::NotReached { failed }, StepRows::NotReached { failed: actual }) => {
            same("the step a count did not reach", failed, actual)
        }
        (StepRows::Failed(expected), StepRows::Failed(found)) => same(
            "the failure of a count",
            &counted_failure(expected),
            &counted_failure(found),
        ),
        (StepRows::Counted(expected), StepRows::Counted(found)) => {
            same(
                "the rows a step received and kept",
                &(expected.received(), expected.kept()),
                &(found.received(), found.kept()),
            )?;
            same(
                "the columns of a count",
                &expected.first().len(),
                &found.first().len(),
            )?;
            let mut names = Vec::new();
            for (expected, found) in expected.first().iter().zip(found.first()) {
                same("a column's name", &expected.name(), &found.name())?;
                names.push(expected.name());
            }
            compare_first_values(
                step,
                &names,
                &expected
                    .first()
                    .iter()
                    .map(|column| column.values())
                    .collect::<Vec<_>>(),
                &found
                    .first()
                    .iter()
                    .map(|column| column.values())
                    .collect::<Vec<_>>(),
                leniency,
            )?;
            Ok(())
        }
        (expected, found) => Err(format!(
            "what a step's rows say: in process {expected:?}; the worker {found:?}"
        )),
    }
}

/// The failure of a count as it is sent, with what the two engines word differently in a message
/// made the same: see [`wire_value`].
#[must_use]
pub fn counted_failure(error: &EngineError) -> Value {
    wire_value(&WireEngineError::from_model(error))
}

/// `wire` as it is sent, with every message of a backend made the same where the two engines word
/// it differently without differing: the physical columns Polars names in a message are numbered by
/// the order they appear in, since their numbers are Polars' own counter, and the leaf of the plan
/// it prints, which is the table the step runs on, is left out, since a cell's table is a frame in
/// process and a Parquet scan in the worker.
fn wire_value(wire: &impl serde::Serialize) -> Value {
    let mut value = serde_json::to_value(wire).expect("a typed diagnostic is serializable");
    normalize_messages(&mut value);
    value
}

fn normalize_messages(value: &mut Value) {
    match value {
        Value::String(message) => {
            if let Some(normalized) = normalize_physical_expression(message) {
                *message = normalized;
            }
            if let Some(normalized) = normalize_plan_leaf(message) {
                *message = normalized;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(normalize_messages),
        Value::Object(fields) => fields.values_mut().for_each(normalize_messages),
        _ => {}
    }
}

const PLAN_HEADER: &str = "Resolved plan until failure:";
const PLAN_END: &str = "\n\nThis error occurred with the following context stack:";

/// The message without the lines that say what table the plan reads, or `None` where it prints no
/// plan. The plan Polars prints ends in the table it was given, a frame or a scan, which says how
/// the table was held and not what the step does.
#[must_use]
pub fn normalize_plan_leaf(message: &str) -> Option<String> {
    let (before, rest) = message.split_once(PLAN_HEADER)?;
    let (plan, after) = rest
        .find(PLAN_END)
        .map_or((rest, ""), |at| rest.split_at(at));
    let kept: Vec<&str> = plan
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            !(line.starts_with("DF [")
                || line.starts_with("Parquet SCAN")
                || line.starts_with("PROJECT ")
                || line.starts_with("ESTIMATED ROWS"))
        })
        .collect();
    Some(format!("{before}{PLAN_HEADER}{}{after}", kept.join("\n")))
}

const PHYSICAL_COLUMN: &str = "_POLARS_TMP_PHYS_";

/// The message with the number of each physical column it names replaced by the order the columns
/// appear in, or `None` where it names no physical column. Polars numbers them by a counter of its
/// own, in the reason it gives and in each expression it prints, so the same failure of two
/// engines names them differently; one column keeps one number, and another column another.
#[must_use]
pub fn normalize_physical_expression(message: &str) -> Option<String> {
    if !message.contains(PHYSICAL_COLUMN) {
        return None;
    }
    let mut names = BTreeMap::new();
    let mut normalized = String::with_capacity(message.len());
    let mut rest = message;
    let mut found = false;
    while let Some((before, after)) = rest.split_once(PHYSICAL_COLUMN) {
        normalized.push_str(before);
        normalized.push_str(PHYSICAL_COLUMN);
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        let (name, tail) = after.split_at(digits);
        let is_name =
            |byte: Option<&u8>| byte.is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'_');
        if !name.is_empty() && is_name(before.as_bytes().last()) && is_name(tail.as_bytes().first())
        {
            let next = names.len();
            let ordinal = names.entry(name).or_insert(next);
            normalized.push_str(&ordinal.to_string());
            found = true;
            rest = tail;
        } else {
            rest = after;
        }
    }
    normalized.push_str(rest);
    found.then_some(normalized)
}

/// The first values of the columns of a step: as they come, or in another order where the
/// document leaves it free, which [`order::compare`] holds to what it leaves free and no more.
fn compare_first_values(
    step: usize,
    names: &[&str],
    expected: &[&FirstValues],
    found: &[&FirstValues],
    leniency: &mut Leniency,
) -> Check {
    fn more(columns: &[&FirstValues]) -> Vec<usize> {
        columns.iter().map(|column| column.more()).collect()
    }
    fn shown<'a>(columns: &[&'a FirstValues]) -> Vec<&'a [Option<String>]> {
        columns.iter().map(|column| column.shown()).collect()
    }
    if more(expected) != more(found) {
        return Err(format!(
            "the values left out of the columns: in process {:?}; the worker {:?}",
            more(expected),
            more(found)
        ));
    }
    let complete = more(expected).iter().all(|more| *more == 0);
    match order::compare(
        leniency.freedom(step),
        names,
        &shown(expected),
        &shown(found),
        complete,
    ) {
        Some(same) => {
            leniency.note(same);
            Ok(())
        }
        None => Err(format!(
            "the first values of the columns {names:?}: in process {expected:?}; the worker {found:?}"
        )),
    }
}

type Rows = (WorkingRows, WorkingRows);

/// The rows of the last step through each engine, or where both say they cannot be had, that
/// they say the same.
fn preview_rows(
    expected: Result<WorkingRows, RowsError>,
    found: Result<WorkingRows, RowsError>,
) -> Result<Option<Rows>, String> {
    match (expected, found) {
        (Ok(expected), Ok(found)) => return Ok(Some((expected, found))),
        (Err(RowsError::Collecting(expected)), Err(RowsError::Collecting(found))) => same(
            "the failure of a preview",
            &wire_value(&WireEngineError::from_model(&expected)),
            &wire_value(&WireEngineError::from_model(&found)),
        )?,
        (Err(RowsError::Refused(expected)), Err(RowsError::Refused(found))) => same(
            "the refusal of a preview",
            &wire_value(
                &WireStepRefusal::from_model(&expected).map_err(|error| format!("{error:?}"))?,
            ),
            &wire_value(
                &WireStepRefusal::from_model(&found).map_err(|error| format!("{error:?}"))?,
            ),
        )?,
        (Err(RowsError::Incomplete(expected)), Err(RowsError::Incomplete(found))) => {
            same("where a preview is incomplete", &expected, &found)?;
        }
        (expected, found) => {
            return Err(format!(
                "a preview: in process {expected:?}; the worker {found:?}"
            ));
        }
    }
    Ok(None)
}

fn compare_previews(
    step: usize,
    expected: &Preview,
    found: &Preview,
    kept: usize,
    leniency: &mut Leniency,
) -> Check {
    same(
        "the columns of a preview",
        &expected.columns(),
        &found.columns(),
    )?;
    same(
        "the number of rows of a preview",
        &(expected.rows().len(), found.rows().len()),
        &(kept.min(LIMIT), kept.min(LIMIT)),
    )?;
    let columns = |preview: &Preview| -> Vec<Vec<Option<String>>> {
        (0..preview.columns().len())
            .map(|at| preview.rows().iter().map(|row| row[at].clone()).collect())
            .collect()
    };
    let (expected_columns, found_columns) = (columns(expected), columns(found));
    let names: Vec<&str> = expected
        .columns()
        .iter()
        .map(|column| column.name())
        .collect();
    // Every row is shown where there are no more than the preview holds: a preview that has only
    // some of the rows of a table that keeps no order shows rows of no one's choosing.
    let complete = kept <= LIMIT;
    match order::compare(
        leniency.freedom(step),
        &names,
        &expected_columns
            .iter()
            .map(Vec::as_slice)
            .collect::<Vec<_>>(),
        &found_columns.iter().map(Vec::as_slice).collect::<Vec<_>>(),
        complete,
    ) {
        Some(same) => {
            leniency.note(same);
            Ok(())
        }
        None => Err(format!(
            "the rows of a preview: in process {:?}; the worker {:?}",
            expected.rows(),
            found.rows()
        )),
    }
}

#[cfg(test)]
mod tests;
