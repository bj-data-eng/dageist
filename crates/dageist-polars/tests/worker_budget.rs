//! The budget of values a call may make, through the real worker process: a range, a repeat and a
//! padding that make more are refused, and the worker goes on answering.
//!
//! The counts here pass the budget by little, so that the test never asks Polars for more than a
//! few million values even where a refusal were missing.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use dageist_engine_client::{EngineClient, WorkerLaunch};
use dageist_engine_contract::limits::{Limit, MAX_MADE_VALUES};
use dageist_engine_contract::polars::{
    DateParts, LocalPolarsQuestions, QueryError, RangeBound, RangeError, RangeRequest,
    TemporalConstant, TemporalRange, TimeParts,
};
use dageist_engine_contract::wire::CompatibilityDigest;
use dageist_engine_contract::{
    AllowedStep, BuildError, Call, DocumentExecution, DocumentGate, DocumentMode, EngineError,
    Expression, FileFormat, Given, Inputs, LiteralValue, NativeOutcome, RequestContext, RunCause,
    Start, StepDecision, StepId, StepRows, TimeZonePolicy, Value, WalkTurn,
};
use polars::prelude::{ParquetWriter, df};

dageist_polars::declare_polars_allocator!();

/// The most values a call may make, as the engine states it.
const BUDGET: i64 = MAX_MADE_VALUES as i64;

/// The rows of the source the documents run on.
const ROWS: usize = 1000;

struct SpillRoot(PathBuf);

impl SpillRoot {
    fn new(test: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("dageist-worker-{test}-{}", std::process::id()));
        fs::create_dir(&path).expect("a new private worker spill directory");
        Self(path)
    }
}

impl Drop for SpillRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn launch_worker(spill: &SpillRoot, compatibility: CompatibilityDigest) -> EngineClient {
    EngineClient::new(WorkerLaunch {
        executable: PathBuf::from(env!("CARGO_BIN_EXE_dageist-polars-engine")),
        arguments: Vec::new(),
        spill_root: spill.0.clone(),
        compatibility,
        time_zone_policy: TimeZonePolicy::Validate,
    })
    .expect("a client for the native worker")
}

fn whole(number: i64) -> Value {
    Value::Expression(Expression::from_parts(
        Start::Call(Call::from_parts(
            "polars.lit",
            vec![Given::new("value", Value::Integer(number))],
        )),
        vec![],
    ))
}

fn column(name: &str, links: Vec<Call>) -> Value {
    Value::Expression(Expression::from_parts(
        Start::Call(Call::from_parts(
            "polars.col",
            vec![Given::new("name", Value::Columns(vec![name.to_owned()]))],
        )),
        links,
    ))
}

/// The step `select(expression)`.
fn select(expression: Value) -> Call {
    Call::from_parts(
        "LazyFrame.select",
        vec![Given::new("exprs", Value::Many(vec![expression]))],
    )
}

fn start(entry: &'static str, arguments: Vec<(&'static str, Value)>) -> Value {
    Value::Expression(Expression::from_parts(
        Start::Call(Call::from_parts(
            entry,
            arguments
                .into_iter()
                .map(|(name, value)| Given::new(name, value))
                .collect(),
        )),
        vec![],
    ))
}

/// A gate that allows the one step it is given, as a walk that cannot tell what the rows hold
/// would, so that what the engine does of a call the walk has not refused is what is asked.
struct Allows<'doc> {
    id: &'doc StepId,
    call: &'doc Call,
}

impl<'doc> DocumentGate<'doc> for Allows<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        Ok(StepDecision::Allow(AllowedStep {
            index: turn.index,
            id: self.id,
            ordinal: turn.ordinal,
            call: self.call,
            links: &[],
            unjudged: false,
        }))
    }
}

fn literal(value: i64) -> Box<TemporalConstant> {
    Box::new(TemporalConstant::Literal {
        value: LiteralValue::Integer(value),
        dtype: None,
        allow_object: false,
    })
}

fn moment(day: i64, hour: i64, microsecond: i64) -> RangeBound<Box<TemporalConstant>> {
    RangeBound::Constant(Box::new(TemporalConstant::Datetime {
        date: DateParts {
            year: literal(2000),
            month: literal(1),
            day: literal(day),
        },
        time: TimeParts {
            hour: Some(literal(hour)),
            minute: None,
            second: None,
            microsecond: Some(literal(microsecond)),
        },
        time_unit: None,
        time_zone: None,
        ambiguous: None,
    }))
}

#[test]
fn native_worker_refuses_a_range_a_repeat_and_a_padding_over_the_budget_and_keeps_answering() {
    let spill = SpillRoot::new("value-budget");
    let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
    let request = RequestContext::new(Instant::now() + Duration::from_secs(120));
    let ready = worker
        .readiness(&request)
        .expect("a verified Welcome from the native worker");

    // A range and a repeat, asked as the editor asks them, are refused from their count.
    let counts = [
        (
            "int_range",
            RangeRequest::Integer {
                start: RangeBound::Constant(0),
                end: RangeBound::Constant(2 * BUDGET),
                step: None,
                dtype: None,
            },
        ),
        (
            "repeat",
            RangeRequest::Repeat {
                count: RangeBound::Constant(2 * BUDGET),
            },
        ),
        (
            "linear_space",
            RangeRequest::LinearSpace {
                samples: RangeBound::Constant(2 * BUDGET),
            },
        ),
        (
            // A day of milliseconds is 86,400,000 values.
            "datetime_range",
            RangeRequest::Datetime {
                range: TemporalRange {
                    start: moment(1, 0, 0),
                    end: moment(2, 0, 0),
                    interval: Some("1ms".to_owned()),
                    closed: None,
                    eager: false,
                },
                time_unit: None,
                time_zone: None,
            },
        ),
    ];
    for (name, asked) in &counts {
        let error = match worker.range_count(&request, asked) {
            Err(QueryError::Rejected(error)) => error,
            other => panic!("{name}: more values than the budget are refused, not {other:?}"),
        };
        let RangeError::OverBudget(exceeded) = &error else {
            panic!("{name}: the refusal is of the budget, not {error:?}");
        };
        assert_eq!(exceeded.limit(), Limit::MadeValues, "{name}");
        assert!(exceeded.requested() > MAX_MADE_VALUES, "{name}");
        assert!(
            error.to_string().contains("budget"),
            "{name}: the refusal says the budget: {error}"
        );
        let again = worker
            .readiness(&request)
            .unwrap_or_else(|error| panic!("{name}: the worker no longer answers: {error}"));
        assert_eq!(again.epoch, ready.epoch, "{name}: the worker was replaced");
    }

    // A document of a call whose count a walk that cannot tell has allowed is refused by the
    // engine before Polars makes a value of it, wherever the count is typed or decided by rows.
    let source = spill.0.join("budget-source.parquet");
    let mut rows = df!(
        "s" => (0..ROWS).map(|at| ["a", "bb", "ccc"][at % 3]).collect::<Vec<_>>(),
        "n" => vec![2 * BUDGET; ROWS]
    )
    .unwrap();
    ParquetWriter::new(fs::File::create(&source).unwrap())
        .finish(&mut rows)
        .unwrap();
    let frame = worker
        .scan(&request, &source, FileFormat::Parquet)
        .expect("a scan of the source");
    let working = worker
        .working_rows(&request, &frame, ROWS, &|| false)
        .expect("the source's rows")
        .expect("working rows");
    let id = StepId::new("made").unwrap();
    let pad = |entry: &'static str, length: Value| {
        select(column(
            "s",
            vec![Call::from_parts(entry, vec![Given::new("length", length)])],
        ))
    };
    let first = |name: &str| column(name, vec![Call::from_parts("Expr.first", vec![])]);
    let documents = [
        (
            "pad_start of a typed length",
            pad("Expr.str.pad_start", whole(2 * BUDGET)),
            Limit::MadeCharacters,
        ),
        (
            "pad_end of a typed length",
            pad("Expr.str.pad_end", whole(2 * BUDGET)),
            Limit::MadeCharacters,
        ),
        (
            "zfill of a typed length",
            pad("Expr.str.zfill", whole(2 * BUDGET)),
            Limit::MadeZeros,
        ),
        (
            // A thousand texts of two hundred thousand characters are two hundred million bytes,
            // more than the bytes a call may make in all, though no one text passes its budget.
            "pad_start of a typed length over the rows",
            pad("Expr.str.pad_start", whole(200_000)),
            Limit::MadeBytes,
        ),
        (
            "pad_start of a length of the rows",
            pad("Expr.str.pad_start", column("n", vec![])),
            Limit::MadeCharacters,
        ),
        (
            "repeat of a typed count",
            select(start(
                "polars.repeat",
                vec![("value", whole(1)), ("n", whole(2 * BUDGET))],
            )),
            Limit::MadeValues,
        ),
        (
            "repeat of a count of the rows",
            select(start(
                "polars.repeat",
                vec![("value", whole(1)), ("n", first("n"))],
            )),
            Limit::MadeValues,
        ),
        (
            "int_range of a typed end",
            select(start(
                "polars.int_range",
                vec![("start", whole(0)), ("end", whole(2 * BUDGET))],
            )),
            Limit::MadeValues,
        ),
        (
            "int_range of an end of the rows",
            select(start(
                "polars.int_range",
                vec![("start", whole(0)), ("end", first("n"))],
            )),
            Limit::MadeValues,
        ),
    ];
    for (name, call, limit) in &documents {
        let mut gate = Allows { id: &id, call };
        let execution = worker
            .execute_document(
                &request,
                &Inputs::new(),
                DocumentMode::Counted(&working),
                std::slice::from_ref(&id),
                &mut gate,
            )
            .unwrap_or_else(|error| panic!("{name}: the request is answered: {error:?}"))
            .expect("a report");
        let DocumentExecution::Report { steps, .. } = execution else {
            panic!("{name}: a document run reports");
        };
        // A count typed in is refused where the call is built, and one the rows decide where the
        // run builds it, both with the limit of one call and what the call asked for.
        let refused = match (&steps[0].outcome, &steps[0].rows) {
            (NativeOutcome::Refused(refusal), _) => match refusal.cause() {
                RunCause::Build(BuildError::OverBudget { exceeded, .. }) => Some(*exceeded),
                other => panic!("{name}: refused for another cause: {other:?}"),
            },
            (NativeOutcome::Valid { .. }, StepRows::Failed(error)) => error.limit(),
            (_, _) => panic!("{name}: more values than the budget were made"),
        };
        let exceeded = refused.unwrap_or_else(|| panic!("{name}: the refusal is no limit"));
        assert_eq!(exceeded.limit(), *limit, "{name}");
        assert!(exceeded.requested() > MAX_MADE_VALUES, "{name}");
        let again = worker
            .readiness(&request)
            .unwrap_or_else(|error| panic!("{name}: the worker no longer answers: {error}"));
        assert_eq!(again.epoch, ready.epoch, "{name}: the worker was replaced");
    }

    // What is within the budget is still made.
    // A thousand texts of two thousand characters are two million characters and two megabytes,
    // far under the bytes a call may make in all.
    let small = pad("Expr.str.pad_start", whole(2_000));
    let mut gate = Allows {
        id: &id,
        call: &small,
    };
    let execution = worker
        .execute_document(
            &request,
            &Inputs::new(),
            DocumentMode::Counted(&working),
            std::slice::from_ref(&id),
            &mut gate,
        )
        .expect("the request is answered")
        .expect("a report");
    let DocumentExecution::Report { steps, .. } = execution else {
        panic!("a document run reports");
    };
    assert!(
        matches!(&steps[0].rows, StepRows::Counted(counted) if counted.kept() == ROWS),
        "a padding to two thousand characters is made: {:?}",
        steps[0].rows
    );
    worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}
