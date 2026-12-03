//! Optional actual-worker document comparison for the named Quick tier.

use dageist_engine_contract::polars::worker_environment;
use dageist_engine_contract::{EngineSettings, Previews};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use dageist_catalog::compatibility_digest;
use dageist_editor::document::{Outcome, Report, RowsError, RunError};
use dageist_engine_client::{EngineClient, WorkerLaunch};
use dageist_engine_contract::wire::{Capability, Epoch, WireEngineError, WireStepRefusal};
use dageist_engine_contract::{
    EngineContext, EngineError, FileFormat, FirstValues, Inputs, Preview, RequestContext,
    Resolution, StepRows, WorkingRows, time_zone_policy,
};
use dageist_fuzz::grid::Judged;
use dageist_polars::polars_types::from_polars_schema;
use dageist_polars_fuzz::fixture_engine;
use dageist_polars_fuzz::judge::{Case, Depth, Outcome as GridOutcome, Question};
use polars::prelude::{DataFrame, ParquetWriter};
use serde_json::Value;

const STARTUP: Duration = Duration::from_secs(5);
const CELL: Duration = Duration::from_secs(10);
const LIMIT: usize = 100;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RowOrder {
    Positional,
    Groups,
}

pub(super) struct GridWorker {
    native_rows: WorkingRows,
    worker_rows: WorkingRows,
    client: EngineClient,
    epoch: Epoch,
    fixture: DataFrame,
    order: RowOrder,
    name: &'static str,
    started: Instant,
    counted: AtomicUsize,
    previews: AtomicUsize,
    renders: AtomicUsize,
    _scratch: Scratch,
}

impl GridWorker {
    pub(super) fn configured(
        name: &'static str,
        order: RowOrder,
        frame: impl FnOnce() -> DataFrame,
    ) -> Option<Self> {
        let executable = PathBuf::from(std::env::var_os("DAGEIST_GRID_WORKER")?);
        assert!(
            executable.is_absolute() && executable.is_file(),
            "DAGEIST_GRID_WORKER must name the built worker by absolute path"
        );
        let scratch =
            std::env::temp_dir().join(format!("dageist-grid-{name}-{}", std::process::id()));
        fs::create_dir(&scratch).expect("a new private grid directory");
        let scratch = Scratch(scratch);
        let path = scratch.0.join("source.parquet");
        let fixture = frame();
        ParquetWriter::new(fs::File::create(&path).expect("a grid fixture source"))
            .finish(&mut fixture.clone())
            .expect("write the exact grid source frame");
        let spill_root = scratch.0.join("spill");
        let policy = time_zone_policy();
        let client = EngineClient::new(WorkerLaunch {
            executable,
            arguments: Vec::new(),
            environment: worker_environment(&spill_root, policy, &EngineSettings::default()),
            spill_root,
            compatibility: compatibility_digest(),
            time_zone_policy: policy,
        })
        .expect("a client for the grid's native worker");
        let started = Instant::now();
        let ready = client
            .readiness(&request(STARTUP))
            .expect("the grid's native Welcome");
        assert!(ready.welcome.capabilities.contains(&Capability::Documents));
        let context = request(CELL);
        let source = client
            .scan(&context, &path, FileFormat::Parquet)
            .expect("scan the grid's exact native source");
        assert_eq!(
            client
                .schema(&context, &source)
                .expect("the grid worker's source schema"),
            from_polars_schema(fixture.schema())
        );
        let worker_rows = client
            .working_rows(&context, &source, fixture.height(), &|| false)
            .expect("collect the reusable grid source")
            .expect("the source was not stopped");
        let native_rows = fixture_engine().working_rows_from_native(fixture.clone());
        assert_eq!(
            client
                .render_preview(&context, &worker_rows)
                .expect("the worker source cells"),
            fixture_engine()
                .render_preview(&context, &native_rows)
                .expect("the native source cells")
        );
        Some(Self {
            native_rows,
            worker_rows,
            client,
            epoch: ready.epoch,
            fixture,
            order,
            name,
            started,
            counted: AtomicUsize::new(0),
            previews: AtomicUsize::new(0),
            renders: AtomicUsize::new(0),
            _scratch: scratch,
        })
    }

    fn compare(&self, case: &Case) {
        assert!(
            case.connections.is_empty(),
            "the process grid fixture has no connected inputs"
        );
        assert!(
            case.working.equals_missing(&self.fixture),
            "every cell uses the retained grid source"
        );
        let inputs = Inputs::new();
        let request = request(CELL);
        let local = EngineContext::new(fixture_engine(), &request);
        let worker = EngineContext::new(&self.client, &request);
        let report = case.document.run_on(&inputs, &self.native_rows, local);
        let other = case.document.run_on(&inputs, &self.worker_rows, worker);
        self.counted.fetch_add(1, Ordering::Relaxed);
        let (report, other) = match (report, other) {
            (Ok(report), Ok(other)) => (report, other),
            (Err(RunError::Planning(expected)), Err(RunError::Planning(found))) => {
                assert_eq!(
                    WireEngineError::from_model(&expected),
                    WireEngineError::from_model(&found)
                );
                return;
            }
            (expected, found) => {
                panic!("worker document mismatch: native {expected:?}; worker {found:?}")
            }
        };
        assert_reports(&report, &other, self.order);
        // Counted already compares semantic refusal, actual row failure, and the unreached suffix.
        if let Some(last) = report.steps().last()
            && let StepRows::Counted(counted) = last.rows()
        {
            let expected = case
                .document
                .rows(&inputs, &self.native_rows, last.id(), LIMIT, local);
            let found = case
                .document
                .rows(&inputs, &self.worker_rows, last.id(), LIMIT, worker);
            self.previews.fetch_add(1, Ordering::Relaxed);
            if let Some((expected, found)) = preview_rows(expected, found) {
                let expected = local
                    .engine
                    .render_preview(&request, &expected)
                    .expect("render the native preview lease");
                let found = worker
                    .engine
                    .render_preview(&request, &found)
                    .expect("render the worker preview lease");
                self.renders.fetch_add(1, Ordering::Relaxed);
                assert_previews(&expected, &found, counted.kept(), self.order);
            }
        }
    }

    pub(super) fn finish(self) {
        assert_eq!(
            self.client
                .readiness(&request(STARTUP))
                .expect("the completed grid's worker")
                .epoch,
            self.epoch
        );
        self.client.shutdown().expect("reap the grid's worker");
        let counted = self.counted.load(Ordering::Relaxed);
        let previews = self.previews.load(Ordering::Relaxed);
        let renders = self.renders.load(Ordering::Relaxed);
        println!(
            "{} process parity: {counted} Counted, {previews} Preview, {renders} RenderPreview, 4 source operations, {} top-level requests in {:?}",
            self.name,
            4 + counted + previews + renders,
            self.started.elapsed(),
        );
    }
}

pub(super) fn judge(
    worker: Option<&GridWorker>,
    question: &Question,
    built: Result<Case, String>,
) -> Judged<GridOutcome> {
    if let (Some(worker), Ok(case)) = (worker, &built) {
        assert_eq!(question.depth, Depth::Rows);
        worker.compare(case);
    }
    question.judge(built)
}

fn assert_reports(expected: &Report, found: &Report, order: RowOrder) {
    assert_eq!(expected.source(), found.source());
    assert_eq!(expected.output().is_some(), found.output().is_some());
    assert_eq!(expected.steps().len(), found.steps().len());
    for (expected, found) in expected.steps().iter().zip(found.steps()) {
        assert_eq!((expected.id(), expected.walk()), (found.id(), found.walk()));
        match (expected.outcome(), found.outcome()) {
            (
                Outcome::Valid { schema, changes },
                Outcome::Valid {
                    schema: actual_schema,
                    changes: actual_changes,
                },
            ) => {
                assert_eq!((schema, changes), (actual_schema, actual_changes));
            }
            (Outcome::Refused(expected), Outcome::Refused(found)) => {
                assert_eq!(
                    WireStepRefusal::from_model(expected).unwrap(),
                    WireStepRefusal::from_model(found).unwrap()
                );
            }
            (Outcome::Incomplete { place }, Outcome::Incomplete { place: actual }) => {
                assert_eq!(place, actual)
            }
            (Outcome::NotRun { blocked_by }, Outcome::NotRun { blocked_by: actual }) => {
                assert_eq!(blocked_by, actual)
            }
            (expected, found) => {
                panic!("worker step outcome mismatch: native {expected:?}; worker {found:?}")
            }
        }
        assert_eq!(expected.expressions().len(), found.expressions().len());
        for (expected, found) in expected.expressions().iter().zip(found.expressions()) {
            assert_eq!(expected.place(), found.place());
            assert_eq!(expected.links().len(), found.links().len());
            assert_resolution(expected.start(), found.start());
            for (expected, found) in expected.links().iter().zip(found.links()) {
                assert_resolution(expected, found);
            }
        }
        assert_rows(expected.rows(), found.rows(), order);
    }
}

fn assert_resolution(expected: &Resolution, found: &Resolution) {
    match (expected, found) {
        (Resolution::Dtype(expected), Resolution::Dtype(found)) => assert_eq!(expected, found),
        (Resolution::Several(expected), Resolution::Several(found)) => assert_eq!(expected, found),
        (Resolution::Unfinished, Resolution::Unfinished)
        | (Resolution::NoContext, Resolution::NoContext) => {}
        (Resolution::Refused(expected), Resolution::Refused(found)) => {
            assert_eq!(
                WireEngineError::from_model(expected),
                WireEngineError::from_model(found)
            );
        }
        (expected, found) => {
            panic!("worker expression resolution mismatch: native {expected:?}; worker {found:?}")
        }
    }
}

fn assert_rows(expected: &StepRows, found: &StepRows, order: RowOrder) {
    match (expected, found) {
        (StepRows::NotCounted, StepRows::NotCounted) => {}
        (StepRows::NotReached { failed }, StepRows::NotReached { failed: actual }) => {
            assert_eq!(failed, actual)
        }
        (StepRows::Failed(expected), StepRows::Failed(found)) => {
            assert_eq!(counted_failure(expected), counted_failure(found));
        }
        (StepRows::Counted(expected), StepRows::Counted(found)) => {
            assert_eq!(
                (expected.received(), expected.kept()),
                (found.received(), found.kept())
            );
            assert_eq!(expected.first().len(), found.first().len());
            for (expected, found) in expected.first().iter().zip(found.first()) {
                assert_eq!(expected.name(), found.name());
                assert_first_values(expected.values(), found.values(), order);
            }
        }
        (expected, found) => {
            panic!("worker row outcome mismatch: native {expected:?}; worker {found:?}")
        }
    }
}

fn counted_failure(error: &EngineError) -> Value {
    let mut wire = serde_json::to_value(WireEngineError::from_model(error))
        .expect("the typed engine diagnostic is serializable");
    if wire["cause"]["kind"] == "backend"
        && let Some(Value::String(message)) = wire.pointer_mut("/cause/message")
        && let Some(normalized) = normalize_physical_expression(message)
    {
        *message = normalized;
    }
    wire
}

const EXPRESSION_HEADER: &str = "\n\nThis error occurred in the following expression:\n";
const PHYSICAL_COLUMN: &str = r#"col("_POLARS_TMP_PHYS_"#;

fn normalize_physical_expression(message: &str) -> Option<String> {
    let (reason, suffix) = message.split_once(EXPRESSION_HEADER)?;
    let (mut expression, remainder) = suffix.split_at(suffix.find('\n').unwrap_or(suffix.len()));
    if !expression.starts_with('\t') || !expression.contains(PHYSICAL_COLUMN) {
        return None;
    }

    let mut names = BTreeMap::new();
    let mut normalized = String::with_capacity(message.len());
    normalized.push_str(reason);
    normalized.push_str(EXPRESSION_HEADER);
    while let Some((before, after)) = expression.split_once(PHYSICAL_COLUMN) {
        normalized.push_str(before);
        normalized.push_str(PHYSICAL_COLUMN);
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        let (name, tail) = after.split_at(digits);
        let is_column = before
            .as_bytes()
            .last()
            .is_none_or(|byte| !byte.is_ascii_alphanumeric() && *byte != b'_');
        if is_column && !name.is_empty() && tail.starts_with(r#"")"#) {
            let next = names.len();
            let ordinal = names.entry(name).or_insert(next);
            normalized.push_str(&ordinal.to_string());
            expression = tail;
        } else {
            expression = after;
        }
    }
    normalized.push_str(expression);
    normalized.push_str(remainder);
    Some(normalized)
}

#[test]
fn counted_failure_preserves_physical_column_identity_and_diagnostic_boundaries() {
    let backend =
        |context, message| EngineError::with_backend(context, std::io::Error::other(message));
    let make = |first, second, third, reason, trailing| {
        format!(
            "{reason}{EXPRESSION_HEADER}\tcol(\"_POLARS_TMP_PHYS_{first}\").replace([col(\"_POLARS_TMP_PHYS_{second}\"), col(\"_POLARS_TMP_PHYS_{third}\")])\n{trailing}"
        )
    };
    let native = make(12, 19, 12, "duplicate old values", "context stack");
    let worker = make(4, 42, 4, "duplicate old values", "context stack");
    let expected = counted_failure(&backend("counting", native));
    assert_eq!(
        expected,
        counted_failure(&backend("counting", worker.clone()))
    );
    for changed in [
        make(4, 42, 73, "duplicate old values", "context stack"),
        make(4, 42, 4, "different failure", "context stack"),
        make(4, 42, 4, "duplicate old values", "different context stack"),
        worker.replace(
            "col(\"_POLARS_TMP_PHYS_42\")",
            "col(\"_POLARS_TMP_PHYS_42x\")",
        ),
        worker.replace(
            "col(\"_POLARS_TMP_PHYS_42\")",
            "literal_col(\"_POLARS_TMP_PHYS_42\")",
        ),
        worker.replace(".replace(", ".replace_strict("),
    ] {
        assert_ne!(expected, counted_failure(&backend("counting", changed)));
    }
    assert_ne!(
        expected,
        counted_failure(&backend("collecting", worker.clone()))
    );
    assert_ne!(
        expected,
        counted_failure(&EngineError::request("counting", worker))
    );

    let outside = r#"col("_POLARS_TMP_PHYS_9")"#;
    let message = format!("{outside}{EXPRESSION_HEADER}\tcol(\"_POLARS_TMP_PHYS_12\")\n{outside}");
    assert_eq!(
        normalize_physical_expression(&message).unwrap(),
        format!("{outside}{EXPRESSION_HEADER}\tcol(\"_POLARS_TMP_PHYS_0\")\n{outside}")
    );
    assert!(normalize_physical_expression(outside).is_none());
}

fn assert_first_values(expected: &FirstValues, found: &FirstValues, order: RowOrder) {
    if order == RowOrder::Positional {
        assert_eq!(expected, found);
    } else {
        // The three-row fixture yields at most two keyed groups or one keyless group.
        assert_eq!((expected.more(), found.more()), (0, 0));
        assert_unordered(expected.shown(), found.shown());
    }
}

fn preview_rows(
    expected: Result<WorkingRows, RowsError>,
    found: Result<WorkingRows, RowsError>,
) -> Option<(WorkingRows, WorkingRows)> {
    match (expected, found) {
        (Ok(expected), Ok(found)) => return Some((expected, found)),
        (Err(RowsError::Collecting(expected)), Err(RowsError::Collecting(found))) => {
            assert_eq!(
                WireEngineError::from_model(&expected),
                WireEngineError::from_model(&found)
            );
        }
        (Err(RowsError::Refused(expected)), Err(RowsError::Refused(found))) => {
            assert_eq!(
                WireStepRefusal::from_model(&expected).unwrap(),
                WireStepRefusal::from_model(&found).unwrap()
            );
        }
        (Err(RowsError::Incomplete(expected)), Err(RowsError::Incomplete(found))) => {
            assert_eq!(expected, found);
        }
        (expected, found) => {
            panic!("worker preview mismatch: native {expected:?}; worker {found:?}")
        }
    }
    None
}

fn assert_previews(expected: &Preview, found: &Preview, kept: usize, order: RowOrder) {
    assert_eq!(expected.columns(), found.columns());
    assert_eq!(
        (expected.rows().len(), found.rows().len()),
        (kept.min(LIMIT), kept.min(LIMIT))
    );
    if order == RowOrder::Positional {
        assert_eq!(expected.rows(), found.rows());
    } else {
        // Compare complete rows to preserve the association of each cell with its group.
        assert!(kept <= LIMIT);
        assert_unordered(expected.rows(), found.rows());
    }
}

fn assert_unordered<T: Ord + std::fmt::Debug>(expected: &[T], found: &[T]) {
    let mut expected: Vec<_> = expected.iter().collect();
    let mut found: Vec<_> = found.iter().collect();
    expected.sort_unstable();
    found.sort_unstable();
    assert_eq!(expected, found);
}

fn request(budget: Duration) -> RequestContext {
    RequestContext::new(Instant::now() + budget)
}
