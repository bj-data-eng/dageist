//! The calls Polars panics on because of a size or a count, through the real worker process: each
//! is refused in a typed way and the worker goes on answering, where Polars would have ended the
//! run it is asked in.
//!
//! The sizes here are the least that Polars panics on, so that the test never asks it for more than
//! a few hundred thousand characters even where a refusal were missing.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use dageist_editor::document::{Document, Outcome};
use dageist_engine_client::{EngineClient, WorkerLaunch};
use dageist_engine_contract::polars::{LocalPolarsQuestions as _, QueryError, worker_environment};
use dageist_engine_contract::wire::CompatibilityDigest;
use dageist_engine_contract::{
    AllowedStep, Call, DocumentExecution, DocumentGate, DocumentMode, EngineContext, EngineError,
    EngineSettings, Expression, FileFormat, Inputs, NamedArgument, NativeOutcome, RefusalSource,
    RequestContext, Root, RunCause, Segment, StepDecision, StepId, StepRefusal, StepRows,
    TimeZonePolicy, Value, WalkTurn, WorkingRows,
};
use polars::prelude::{ParquetWriter, df};

dageist_polars::declare_polars_allocator!();

/// The rows of the source the documents are executed on.
const ROWS: usize = 3;

/// The most characters a string is padded with zeros to that Polars writes.
const MOST_ZFILL: i64 = 65_535;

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
        environment: worker_environment(
            &spill.0,
            TimeZonePolicy::Validate,
            &EngineSettings::default(),
        ),
        compatibility,
        time_zone_policy: TimeZonePolicy::Validate,
    })
    .expect("a client for the native worker")
}

fn integer_literal(integer: i64) -> Value {
    Value::Expression(Expression::from_parts(
        Root::Call(Call::from_parts(
            "polars.lit",
            vec![NamedArgument::new("value", Value::Integer(integer))],
        )),
        vec![],
    ))
}

fn column(name: &str, methods: Vec<Call>) -> Value {
    Value::Expression(Expression::from_parts(
        Root::Call(Call::from_parts(
            "polars.col",
            vec![NamedArgument::new(
                "name",
                Value::Columns(vec![name.to_owned()]),
            )],
        )),
        methods,
    ))
}

/// The step `select(expression)`.
fn select(expression: Value) -> Call {
    Call::from_parts(
        "LazyFrame.select",
        vec![NamedArgument::new("exprs", Value::List(vec![expression]))],
    )
}

/// A gate that allows the one step it is given, as a walk that cannot tell what the rows hold
/// would, so that what the engine does of a call the walk has not refused is what is asked.
struct Allows<'doc> {
    id: &'doc StepId,
    call: &'doc Call,
    methods: &'doc [Call],
}

impl<'doc> DocumentGate<'doc> for Allows<'doc> {
    fn decide(&mut self, turn: WalkTurn<'_>) -> Result<StepDecision<'doc>, EngineError> {
        Ok(StepDecision::Allow(AllowedStep {
            index: turn.index,
            id: self.id,
            ordinal: turn.ordinal,
            call: self.call,
            methods: self.methods,
            unjudged: false,
        }))
    }
}

/// A worker, the rows of a source it scanned, and the epoch it started in.
struct Running {
    worker: EngineClient,
    working: WorkingRows,
    request: RequestContext,
    epoch: dageist_engine_contract::wire::Epoch,
    _spill: SpillRoot,
}

impl Running {
    /// A worker over a source of `ROWS` strings, `s`, and the widths `w`, `n` and `rows` of them.
    fn over(test: &str, columns: polars::prelude::DataFrame) -> Self {
        let spill = SpillRoot::new(test);
        let worker = launch_worker(&spill, dageist_catalog::compatibility_digest());
        let request = RequestContext::new(Instant::now() + Duration::from_secs(120));
        let ready = worker
            .readiness(&request)
            .expect("a verified Welcome from the native worker");
        let source = spill.0.join("source.parquet");
        let mut rows = columns;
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
        Self {
            worker,
            working,
            request,
            epoch: ready.epoch,
            _spill: spill,
        }
    }

    /// What the worker answers of the one step `call`, as a walk that allows it asks.
    fn run(&self, name: &str, call: &Call) -> (NativeOutcome, StepRows) {
        self.run_with_methods(name, call, &[])
    }

    /// What the worker answers of the one step `call` followed by the methods `methods`, as a walk
    /// that allows it asks.
    fn run_with_methods(
        &self,
        name: &str,
        call: &Call,
        methods: &[Call],
    ) -> (NativeOutcome, StepRows) {
        let id = StepId::new("made").unwrap();
        let mut gate = Allows {
            id: &id,
            call,
            methods,
        };
        let execution = self
            .worker
            .execute_document(
                &self.request,
                &Inputs::new(),
                DocumentMode::Counted(&self.working),
                std::slice::from_ref(&id),
                &mut gate,
            )
            .unwrap_or_else(|error| panic!("{name}: the request is answered: {error:?}"))
            .expect("a report");
        let DocumentExecution::Report { mut steps, .. } = execution else {
            panic!("{name}: a document run reports");
        };
        let step = steps.remove(0);
        (step.outcome, step.rows)
    }

    /// What the worker answers of the one step `call`, as a walk that allows it asks, where the
    /// request itself is answered with a failure.
    fn try_run(&self, call: &Call) -> Result<Option<DocumentExecution>, QueryError<EngineError>> {
        let id = StepId::new("made").unwrap();
        let mut gate = Allows {
            id: &id,
            call,
            methods: &[],
        };
        self.worker.execute_document(
            &self.request,
            &Inputs::new(),
            DocumentMode::Counted(&self.working),
            std::slice::from_ref(&id),
            &mut gate,
        )
    }

    /// Checks that the worker answers, and is the one that started.
    fn still_runs(&self, name: &str) {
        let again = self
            .worker
            .readiness(&self.request)
            .unwrap_or_else(|error| panic!("{name}: the worker no longer answers: {error}"));
        assert_eq!(again.epoch, self.epoch, "{name}: the worker was replaced");
    }
}

/// The refusal of the call where the engine builds it: its cause.
fn built_refusal<'a>(name: &str, outcome: &'a NativeOutcome) -> &'a StepRefusal {
    match outcome {
        NativeOutcome::Refused(refusal) => refusal,
        NativeOutcome::Valid { .. } => panic!("{name}: the call was built and planned"),
    }
}

#[test]
fn native_worker_refuses_a_string_padded_with_zeros_past_what_polars_writes_and_keeps_answering() {
    let running = Running::over(
        "zfill-width",
        df!(
            "s" => ["a", "bb", "ccc"],
            "w" => [MOST_ZFILL + 5; ROWS]
        )
        .unwrap(),
    );
    let pad = |length: Value| {
        select(column(
            "s",
            vec![Call::from_parts(
                "Expr.str.zfill",
                vec![NamedArgument::new("length", length)],
            )],
        ))
    };

    // A width given as a literal is refused where the call is built, naming the width and the most.
    let name = "zfill of a literal width";
    let (outcome, _) = running.run(name, &pad(integer_literal(MOST_ZFILL + 5)));
    let refusal = built_refusal(name, &outcome);
    let RunCause::Build(error) = refusal.cause() else {
        panic!("{name}: refused for another cause: {:?}", refusal.cause());
    };
    let words = error.to_string();
    assert!(
        words.contains("65540") && words.contains("65535"),
        "{name}: the width and the most are in the words: {words}"
    );
    running.still_runs(name);

    // A width from a column is refused where execution builds the call, with the limit it exceeded.
    let name = "zfill of a width of the rows";
    let (outcome, rows) = running.run(name, &pad(column("w", vec![])));
    assert!(
        matches!(outcome, NativeOutcome::Valid { .. }),
        "{name}: the plan is made"
    );
    let StepRows::Failed(error) = rows else {
        panic!("{name}: a string was padded past what Polars writes: {rows:?}");
    };
    let exceeded = error
        .limit()
        .unwrap_or_else(|| panic!("{name}: the refusal is no limit: {error}"));
    assert_eq!(exceeded.limit().maximum(), MOST_ZFILL as u64, "{name}");
    assert_eq!(exceeded.requested(), (MOST_ZFILL + 5) as u64, "{name}");
    running.still_runs(name);

    // The most Polars writes is still made.
    let name = "zfill of the most";
    let (_, rows) = running.run(name, &pad(integer_literal(MOST_ZFILL)));
    assert!(
        matches!(&rows, StepRows::Counted(counted) if counted.kept() == ROWS),
        "{name}: a string padded to the most is made: {rows:?}"
    );
    running.still_runs(name);
    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

/// The report of the document `source` executed on the rows of the worker, which the walk judges
/// first.
fn run_document(running: &Running, source: &str) -> dageist_editor::document::Report {
    Document::read(source, TimeZonePolicy::Validate)
        .expect("a document")
        .run_on(
            &Inputs::new(),
            &running.working,
            EngineContext::new(&running.worker, &running.request),
        )
        .expect("the worker answers the run")
}

#[test]
fn native_worker_run_refuses_a_group_by_of_the_literal_keys_that_counts_its_groups_and_keeps_answering()
 {
    use dageist_test_support::document_json::{
        call, col_then, document, expression_from, grouping, integer_literal, many,
    };
    use serde_json::json;

    let running = Running::over(
        "group-keys",
        df!("s" => ["a", "bb", "ccc"], "n" => [1_i64, 2, 3]).unwrap(),
    );
    let range = expression_from(
        call(
            "polars.int_range",
            json!({ "start": integer_literal(0), "end": integer_literal(3) }),
        ),
        vec![],
    );
    let group_by = |then: Vec<serde_json::Value>| {
        document(vec![grouping(
            "g",
            json!({ "by": many(vec![range.clone()]) }),
            then,
        )])
    };

    // The count of the groups of keys that read no column is refused by its rule, which the host
    // names, and Polars is never asked: its streaming engine panics on the plan of such a group by.
    // The worker's engine refuses it where it builds the group by.
    let name = "a count of the groups of literal keys";
    let report = run_document(
        &running,
        &group_by(vec![call("LazyGroupBy.len", json!({}))]),
    );
    let Outcome::Refused(refusal) = report.steps()[0].outcome() else {
        panic!(
            "{name}: the group by was not refused: {:?}",
            report.steps()[0].outcome()
        );
    };
    let RunCause::NotAllowed(refused) = refusal.cause() else {
        panic!("{name}: refused for another cause: {:?}", refusal.cause());
    };
    let RefusalSource::Rule(rule) = refused.source() else {
        panic!("{name}: refused by no rule: {refused:?}");
    };
    assert_eq!(rule.name(), "group-keys-depend-on-the-table", "{name}");
    running.still_runs(name);

    // The same keys with an aggregate of a column are made.
    let name = "an aggregate of a column of the groups of literal keys";
    let aggregate = call(
        "LazyGroupBy.agg",
        json!({ "aggs": many(vec![col_then("n", vec![call("Expr.sum", json!({}))])]) }),
    );
    let report = run_document(&running, &group_by(vec![aggregate]));
    assert!(
        matches!(report.steps()[0].rows(), StepRows::Counted(counted) if counted.kept() == ROWS),
        "{name}: {:?}",
        report.steps()[0].rows()
    );
    running.still_runs(name);
    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

#[test]
fn native_worker_refuses_a_repeat_by_a_count_the_rows_decide_that_polars_panics_on_and_keeps_answering()
 {
    let running = Running::over(
        "repeat-count",
        df!(
            "three" => [3_i64; ROWS],
            "below" => [-1_i64; ROWS],
            "nulls" => [None::<i64>; ROWS],
            "float" => [3.0_f64; ROWS],
            "float_below" => [-1.0_f64; ROWS]
        )
        .unwrap(),
    );
    let repeat = |count: &str| {
        select(Value::Expression(Expression::from_parts(
            Root::Call(Call::from_parts(
                "polars.repeat",
                vec![
                    NamedArgument::new("value", integer_literal(1)),
                    NamedArgument::new(
                        "n",
                        column(count, vec![Call::from_parts("Expr.first", vec![])]),
                    ),
                ],
            )),
            vec![],
        )))
    };

    // A negative or null count is refused in the words of Polars' in-memory engine, which the
    // streaming engine panics on, and no limit is its cause.
    for (name, count, words) in [
        (
            "a negative count",
            "below",
            "could not parse value '-1' as a size",
        ),
        (
            "a null count",
            "nulls",
            "could not parse value 'null' as a size",
        ),
        (
            "a negative float",
            "float_below",
            "expected expression of dtype 'integer'",
        ),
    ] {
        let (outcome, rows) = running.run(name, &repeat(count));
        assert!(
            matches!(outcome, NativeOutcome::Valid { .. }),
            "{name}: the plan is made"
        );
        let StepRows::Failed(error) = rows else {
            panic!("{name}: the repeat was made: {rows:?}");
        };
        assert!(error.limit().is_none(), "{name}: {error}");
        assert!(
            error.to_string().contains(words),
            "{name}: the words of Polars are in the refusal: {error}"
        );
        running.still_runs(name);
    }

    // A count Polars takes is made, a float that casts to a size too.
    for (name, count) in [("a count of three", "three"), ("a float of three", "float")] {
        let (_, rows) = running.run(name, &repeat(count));
        assert!(
            matches!(&rows, StepRows::Counted(counted) if counted.kept() == 3),
            "{name}: {rows:?}"
        );
        running.still_runs(name);
    }
    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

#[test]
fn native_worker_refuses_a_group_by_of_keys_that_are_not_a_scalar_where_it_counts_and_keeps_answering()
 {
    let running = Running::over(
        "group-keys-engine",
        df!("s" => ["a", "bb", "ccc"], "n" => [1_i64, 2, 3]).unwrap(),
    );
    let literal = |integer: i64| {
        Call::from_parts(
            "polars.lit",
            vec![NamedArgument::new("value", Value::Integer(integer))],
        )
    };
    let expression = |root: Call, methods: Vec<Call>| {
        Value::Expression(Expression::from_parts(Root::Call(root), methods))
    };
    let range = || {
        Call::from_parts(
            "polars.int_range",
            vec![
                NamedArgument::new("start", integer_literal(0)),
                NamedArgument::new("end", integer_literal(3)),
            ],
        )
    };
    let method = |entry: &'static str, arguments: Vec<(&'static str, Value)>| {
        Call::from_parts(
            entry,
            arguments
                .into_iter()
                .map(|(name, value)| NamedArgument::new(name, value))
                .collect(),
        )
    };
    let group_by = |key: Value| {
        Call::from_parts(
            "LazyFrame.group_by",
            vec![NamedArgument::new("by", Value::List(vec![key]))],
        )
    };
    let count = [Call::from_parts("LazyGroupBy.len", vec![])];

    // The engine asks Polars' own analysis of the keys where it builds a group by that counts its
    // groups, and refuses one whose keys read no column and are not scalars, by its rule, where
    // Polars' streaming engine would panic on the plan of the groups.
    for (name, key) in [
        ("a range", expression(range(), vec![])),
        (
            "a literal clipped by a range",
            expression(
                literal(1),
                vec![method(
                    "Expr.clip",
                    vec![
                        ("lower_bound", integer_literal(0)),
                        ("upper_bound", expression(range(), vec![])),
                    ],
                )],
            ),
        ),
        (
            "the head of a literal",
            expression(
                literal(1),
                vec![method("Expr.head", vec![("n", integer_literal(1))])],
            ),
        ),
        // Polars cannot say whether the value counts of a literal are a scalar without the table
        // they unnest into, so the engine resolves each key against the table the step reads.
        (
            "the unnested value counts of a literal",
            expression(
                literal(1),
                vec![
                    method("Expr.value_counts", vec![]),
                    method("Expr.struct.unnest", vec![]),
                ],
            ),
        ),
    ] {
        let (outcome, _) = running.run_with_methods(name, &group_by(key), &count);
        let refusal = built_refusal(name, &outcome);
        let RunCause::NotAllowed(refused) = refusal.cause() else {
            panic!("{name}: refused for another cause: {:?}", refusal.cause());
        };
        let RefusalSource::Rule(rule) = refused.source() else {
            panic!("{name}: refused by no rule: {refused:?}");
        };
        assert_eq!(rule.name(), "group-keys-depend-on-the-table", "{name}");
        running.still_runs(name);
    }

    // Keys that are scalars, and a group by that reads a column, are made.
    for (name, key, methods) in [
        (
            "a sum of literals",
            expression(
                literal(1),
                vec![method("Expr.add", vec![("other", integer_literal(2))])],
            ),
            &count[..],
        ),
        (
            "the sum of a range",
            expression(range(), vec![method("Expr.sum", vec![])]),
            &count[..],
        ),
        (
            "a literal over a literal",
            expression(
                literal(1),
                vec![method(
                    "Expr.over",
                    vec![("partition_by", Value::List(vec![integer_literal(2)]))],
                )],
            ),
            &count[..],
        ),
        (
            "a range beside an aggregate of a column",
            expression(range(), vec![]),
            &[method(
                "LazyGroupBy.agg",
                vec![(
                    "aggs",
                    Value::List(vec![column("n", vec![method("Expr.sum", vec![])])]),
                )],
            )][..],
        ),
    ] {
        let (_, rows) = running.run_with_methods(name, &group_by(key), methods);
        assert!(
            matches!(&rows, StepRows::Counted(counted) if counted.kept() > 0),
            "{name}: {rows:?}"
        );
        running.still_runs(name);
    }
    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

#[test]
fn native_worker_refuses_a_literal_looked_up_in_a_list_of_dynamic_literals_and_keeps_answering() {
    use dageist_test_support::document_json::{
        call, col_call, document, expression_from, grouping, integer_literal, many, named, step,
    };
    use serde_json::json;

    let running = Running::over(
        "lookup-without-dtype",
        df!("s" => ["a", "bb", "ccc"], "n" => [1_i64, 2, 3]).unwrap(),
    );
    let repeat = |dtype: Option<&str>| {
        let mut arguments = json!({ "value": integer_literal(1), "n": integer_literal(3) });
        if let Some(word) = dtype {
            arguments["dtype"] = json!({ "dtype": word });
        }
        expression_from(
            call("polars.repeat", arguments),
            vec![call("Expr.implode", json!({}))],
        )
    };
    let looked_up = |list: serde_json::Value| {
        document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(
                call("polars.lit", json!({ "value": { "integer": 1 } })),
                vec![call("Expr.is_in", json!({ "other": list }))],
            )]) }),
        )])
    };

    // A numeric literal, looked up in the values of a `repeat` of one, is refused by its rule,
    // which the host names, and Polars is never asked: it panics in the in-memory and the
    // streaming engine.
    let name = "an integer literal looked up in a repeat of one";
    let report = run_document(&running, &looked_up(repeat(None)));
    let refusal = report.steps()[0]
        .walk()
        .refusal()
        .unwrap_or_else(|| panic!("{name}: the walk did not refuse it"));
    let RefusalSource::Rule(rule) = refusal.refusal().source() else {
        panic!("{name}: refused by no rule: {:?}", refusal.refusal());
    };
    assert_eq!(rule.name(), "lookup-list-is-typed", "{name}");
    running.still_runs(name);

    // The same repeat given a dtype is made.
    let name = "an integer literal looked up in a repeat of a dtype";
    let report = run_document(&running, &looked_up(repeat(Some("Int64"))));
    assert!(
        matches!(report.steps()[0].rows(), StepRows::Counted(counted) if counted.kept() == 1),
        "{name}: {:?}",
        report.steps()[0].rows()
    );
    running.still_runs(name);

    // The sum of an integer column, which is an Int64, looked up in the same list in the
    // aggregation of a group by is refused by the same rule: the dynamic literals fall back to
    // Int32, and Polars panics in its in-memory engine where the group by has no group. Cast to
    // Int32 the sum is made.
    let grouped = |sum: Vec<serde_json::Value>| {
        document(vec![grouping(
            "g",
            json!({ "by": many(vec![expression_from(col_call("s"), vec![])]) }),
            vec![call(
                "LazyGroupBy.agg",
                json!({ "named_aggs": named(vec![("x", expression_from(
                    col_call("n"),
                    [
                        sum,
                        vec![call(
                            "Expr.is_in",
                            json!({ "other": repeat(None) }),
                        )],
                    ]
                    .concat(),
                ))]) }),
            )],
        )])
    };
    let name = "the sum of a column of Int64 looked up in a repeat of one";
    let report = run_document(&running, &grouped(vec![call("Expr.sum", json!({}))]));
    let Outcome::Refused(refusal) = report.steps()[0].outcome() else {
        panic!("{name}: not refused: {:?}", report.steps()[0].outcome());
    };
    let RunCause::NotAllowed(refused) = refusal.cause() else {
        panic!("{name}: refused for another cause: {:?}", refusal.cause());
    };
    let RefusalSource::Rule(rule) = refused.source() else {
        panic!("{name}: refused by no rule: {refused:?}");
    };
    assert_eq!(rule.name(), "lookup-list-is-typed", "{name}");
    running.still_runs(name);

    let name = "the sum of a column cast to Int32 looked up in a repeat of one";
    let report = run_document(
        &running,
        &grouped(vec![
            call("Expr.cast", json!({ "dtype": { "dtype": "Int32" } })),
            call("Expr.sum", json!({})),
        ]),
    );
    assert!(
        matches!(report.steps()[0].rows(), StepRows::Counted(counted) if counted.kept() == 3),
        "{name}: {:?}",
        report.steps()[0].rows()
    );
    running.still_runs(name);

    // The same sum looked up in the first value of the list in the body of a window panics Polars
    // in the in-memory and the streaming engine, and the walk refuses it where it judges the
    // lookup. Cast to Int32 it is made.
    let first_of_repeat = expression_from(
        call(
            "polars.repeat",
            json!({ "value": integer_literal(1), "n": integer_literal(3) }),
        ),
        vec![
            call("Expr.implode", json!({})),
            call("Expr.first", json!({})),
        ],
    );
    let windowed = |sum: Vec<serde_json::Value>| {
        document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![expression_from(
                col_call("n"),
                [
                    sum,
                    vec![
                        call("Expr.is_in", json!({ "other": first_of_repeat })),
                        call(
                            "Expr.over",
                            json!({ "partition_by": many(vec![expression_from(col_call("s"), vec![])]) }),
                        ),
                    ],
                ]
                .concat(),
            )]) }),
        )])
    };
    let name = "the sum of a column of Int64 looked up in a list's first value, in a window";
    let report = run_document(&running, &windowed(vec![call("Expr.sum", json!({}))]));
    let refusal = report.steps()[0]
        .walk()
        .refusal()
        .unwrap_or_else(|| panic!("{name}: the walk did not refuse it"));
    let RefusalSource::Rule(rule) = refusal.refusal().source() else {
        panic!("{name}: refused by no rule: {:?}", refusal.refusal());
    };
    assert_eq!(rule.name(), "lookup-list-is-typed", "{name}");
    running.still_runs(name);

    let name = "the sum of a column cast to Int32 looked up in a list's first value, in a window";
    let report = run_document(
        &running,
        &windowed(vec![
            call("Expr.cast", json!({ "dtype": { "dtype": "Int32" } })),
            call("Expr.sum", json!({})),
        ]),
    );
    assert!(
        matches!(report.steps()[0].rows(), StepRows::Counted(counted) if counted.kept() == 3),
        "{name}: {:?}",
        report.steps()[0].rows()
    );
    running.still_runs(name);
    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

#[test]
fn native_worker_refuses_a_window_in_a_group_by_that_reads_no_column_and_keeps_answering() {
    use dageist_test_support::document_json::{
        call, col_then, document, expression_from, grouping, integer_literal, many, named,
    };
    use serde_json::json;

    let running = Running::over(
        "group-window",
        df!("s" => ["a", "bb", "ccc"], "n" => [1_i64, 2, 3]).unwrap(),
    );
    let range = |end: i64| {
        expression_from(
            call(
                "polars.int_range",
                json!({ "start": integer_literal(0), "end": integer_literal(end) }),
            ),
            vec![],
        )
    };
    let window = |input: serde_json::Value| {
        let mut methods = input["expression"]["methods"].as_array().cloned().unwrap();
        methods.push(call("Expr.sum", json!({})));
        methods.push(call(
            "Expr.over",
            json!({ "partition_by": many(vec![integer_literal(2)]) }),
        ));
        expression_from(input["expression"]["root"].clone(), methods)
    };
    let rule_of = |name: &str, source: &str| {
        let report = run_document(&running, source);
        let Outcome::Refused(refusal) = report.steps()[0].outcome() else {
            panic!(
                "{name}: the group by was not refused: {:?}",
                report.steps()[0].outcome()
            );
        };
        let RunCause::NotAllowed(refused) = refusal.cause() else {
            panic!("{name}: refused for another cause: {:?}", refusal.cause());
        };
        let RefusalSource::Rule(rule) = refused.source() else {
            panic!("{name}: refused by no rule: {refused:?}");
        };
        rule.name().to_owned()
    };
    let kept = |name: &str, source: &str| {
        let report = run_document(&running, source);
        match report.steps()[0].rows() {
            StepRows::Counted(counted) => counted.kept(),
            other => panic!("{name}: the group by was not made: {other:?}"),
        }
    };

    // A window function over a numeric literal in an aggregation, of keys that make more groups
    // than the table has rows, ends Polars' process, so it is refused by its rule before Polars
    // is asked.
    let name = "a window in an aggregate of keys that make more groups than the rows";
    let aggregate = call(
        "LazyGroupBy.agg",
        json!({ "named_aggs": named(vec![("x", window(integer_literal(1)))]) }),
    );
    let source = document(vec![grouping(
        "g",
        json!({ "by": many(vec![range(4)]) }),
        vec![aggregate.clone()],
    )]);
    assert_eq!(
        rule_of(name, &source),
        "group-window-reads-the-table",
        "{name}"
    );
    running.still_runs(name);

    // The same window of keys that are scalars is made.
    let name = "a window in an aggregate of a literal key";
    let source = document(vec![grouping(
        "g",
        json!({ "by": many(vec![integer_literal(2)]) }),
        vec![aggregate],
    )]);
    assert_eq!(kept(name, &source), 1, "{name}");
    running.still_runs(name);

    // A key that is a window function of a count of values over a numeric literal is given
    // values Polars never wrote where no aggregation reads a column, so it is refused by the
    // same rule.
    let name = "a key that is a window of a range";
    let key = window(range(3));
    let source = document(vec![grouping(
        "g",
        json!({ "by": many(vec![key.clone()]) }),
        vec![call("LazyGroupBy.len", json!({}))],
    )]);
    assert_eq!(
        rule_of(name, &source),
        "group-window-reads-the-table",
        "{name}"
    );
    running.still_runs(name);

    // The same key with an aggregate of a column is made, for the plan then reads the table.
    let name = "a key that is a window of a range, beside an aggregate of a column";
    let source = document(vec![grouping(
        "g",
        json!({ "by": many(vec![key]) }),
        vec![call(
            "LazyGroupBy.agg",
            json!({ "aggs": many(vec![col_then("n", vec![call("Expr.sum", json!({}))])]) }),
        )],
    )]);
    assert_eq!(kept(name, &source), 1, "{name}");
    running.still_runs(name);
    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

#[test]
fn native_worker_locates_the_refusal_of_a_window_in_a_group_by_at_the_location_of_the_window() {
    use dageist_test_support::document_json::{
        call, document, expression_from, grouping, integer_literal, many, named,
    };
    use serde_json::json;

    let running = Running::over(
        "group-window-locations",
        df!("s" => ["a", "bb", "ccc"], "n" => [1_i64, 2, 3]).unwrap(),
    );
    let range = |end: i64| {
        expression_from(
            call(
                "polars.int_range",
                json!({ "start": integer_literal(0), "end": integer_literal(end) }),
            ),
            vec![],
        )
    };
    let window = |input: serde_json::Value| {
        let mut methods = input["expression"]["methods"].as_array().cloned().unwrap();
        methods.push(call("Expr.sum", json!({})));
        methods.push(call(
            "Expr.over",
            json!({ "partition_by": many(vec![integer_literal(2)]) }),
        ));
        expression_from(input["expression"]["root"].clone(), methods)
    };
    let refusal_location = |name: &str, source: &str| {
        let report = run_document(&running, source);
        let Outcome::Refused(refusal) = report.steps()[0].outcome() else {
            panic!(
                "{name}: the group by was not refused: {:?}",
                report.steps()[0].outcome()
            );
        };
        let RunCause::NotAllowed(refused) = refusal.cause() else {
            panic!("{name}: refused for another cause: {:?}", refusal.cause());
        };
        let RefusalSource::Rule(rule) = refused.source() else {
            panic!("{name}: refused by no rule: {refused:?}");
        };
        assert_eq!(rule.name(), "group-window-reads-the-table", "{name}");
        refusal.location().path().to_vec()
    };
    let parameter = |name: &str| Segment::Parameter(name.to_owned());

    // A window as a key given by position and by name.
    let by_position = document(vec![grouping(
        "g",
        json!({ "by": many(vec![window(range(3))]) }),
        vec![call("LazyGroupBy.len", json!({}))],
    )]);
    assert_eq!(
        refusal_location("a window as a key given by position", &by_position),
        vec![parameter("by"), Segment::Item(0)]
    );
    let by_name = document(vec![grouping(
        "g",
        json!({ "named_by": named(vec![("k", window(range(3)))]) }),
        vec![call("LazyGroupBy.len", json!({}))],
    )]);
    assert_eq!(
        refusal_location("a window as a key given by name", &by_name),
        vec![parameter("named_by"), Segment::Value(0)]
    );

    // A window in an aggregate given by position and by name.
    let aggregates = |arguments: serde_json::Value| {
        document(vec![grouping(
            "g",
            json!({ "named_by": named(vec![("k", range(3))]) }),
            vec![call("LazyGroupBy.agg", arguments)],
        )])
    };
    assert_eq!(
        refusal_location(
            "a window in an aggregate given by position",
            &aggregates(json!({ "aggs": many(vec![window(integer_literal(1))]) })),
        ),
        vec![Segment::Method(0), parameter("aggs"), Segment::Item(0)]
    );
    assert_eq!(
        refusal_location(
            "a window in an aggregate given by name",
            &aggregates(json!({ "named_aggs": named(vec![("x", window(integer_literal(1)))]) })),
        ),
        vec![
            Segment::Method(0),
            parameter("named_aggs"),
            Segment::Value(0)
        ]
    );

    // A window in the second aggregate, given by name after one given by position.
    assert_eq!(
        refusal_location(
            "a window in an aggregate given by name beside one given by position",
            &aggregates(json!({
                "aggs": many(vec![integer_literal(1)]),
                "named_aggs": named(vec![("x", window(integer_literal(1)))]),
            })),
        ),
        vec![
            Segment::Method(0),
            parameter("named_aggs"),
            Segment::Value(0)
        ]
    );

    // A window in the condition of `having`.
    let having = document(vec![grouping(
        "g",
        json!({ "named_by": named(vec![("k", range(3))]) }),
        vec![
            call(
                "LazyGroupBy.having",
                json!({ "predicates": many(vec![expression_from(
                    window(integer_literal(1))["expression"]["root"].clone(),
                    {
                        let mut methods = window(integer_literal(1))["expression"]["methods"]
                            .as_array()
                            .cloned()
                            .unwrap();
                        methods.push(call("Expr.gt", json!({ "other": integer_literal(0) })));
                        methods
                    },
                )]) }),
            ),
            call(
                "LazyGroupBy.agg",
                json!({ "named_aggs": named(vec![("x", integer_literal(1))]) }),
            ),
        ],
    )]);
    assert_eq!(
        refusal_location("a window in the condition of having", &having),
        vec![
            Segment::Method(0),
            parameter("predicates"),
            Segment::Item(0)
        ]
    );

    // A group by that a call finishes that aggregates every column reads the table, whatever the
    // window of its keys is made of: it is made.
    for finish in [
        "LazyGroupBy.max",
        "LazyGroupBy.first",
        "LazyGroupBy.all",
        "LazyGroupBy.head",
    ] {
        let name = format!("a window as a key, finished by {finish}");
        let source = document(vec![grouping(
            "g",
            json!({ "by": many(vec![window(range(3))]) }),
            vec![call(finish, json!({}))],
        )]);
        let report = run_document(&running, &source);
        assert!(
            matches!(report.steps()[0].rows(), StepRows::Counted(_)),
            "{name}: {:?}",
            report.steps()[0].outcome()
        );
        running.still_runs(&name);
    }
    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

/// The step `select(out = <receiver>.floordiv(<divisor>))` as a document, for a receiver that is
/// one call with no methods.
fn floor_division(receiver: serde_json::Value, divisor: serde_json::Value) -> String {
    use dageist_test_support::document_json::{call, document, expression_from, named, step};
    use serde_json::json;

    let division = expression_from(
        receiver["expression"]["root"].clone(),
        vec![call("Expr.floordiv", json!({ "other": divisor }))],
    );
    document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "named_exprs": named(vec![("out", division)]) }),
    )])
}

#[test]
fn native_worker_refuses_a_dynamic_literal_floor_divided_by_a_null_and_keeps_answering() {
    use dageist_test_support::document_json::{call, col_call, expression_from, integer_literal};
    use serde_json::json;

    let running = Running::over(
        "floor-division",
        df!("s" => ["a", "bb", "ccc"], "n" => [1_i64, 2, 3]).unwrap(),
    );
    let null = |dtype: Option<&str>| {
        let mut arguments = json!({ "value": { "boolean": null } });
        if let Some(word) = dtype {
            arguments["dtype"] = json!({ "dtype": word });
        }
        expression_from(call("polars.lit", arguments), vec![])
    };
    let refused_by_the_rule = |name: &str, source: &str| {
        let report = run_document(&running, source);
        let refusal = report.steps()[0]
            .walk()
            .refusal()
            .unwrap_or_else(|| panic!("{name}: the walk did not refuse it"));
        let RefusalSource::Rule(rule) = refusal.refusal().source() else {
            panic!("{name}: refused by no rule: {:?}", refusal.refusal());
        };
        assert_eq!(
            rule.name(),
            "open-number-is-not-floor-divided-by-a-null",
            "{name}"
        );
        running.still_runs(name);
    };
    let made = |name: &str, source: &str| {
        let report = run_document(&running, source);
        assert!(
            matches!(report.steps()[0].rows(), StepRows::Counted(_)),
            "{name}: {:?}",
            report.steps()[0].rows()
        );
        running.still_runs(name);
    };

    // A numeric literal without an explicit dtype, divided by a null literal without one or given
    // the dtype Null, is refused by its rule, which the host names, and Polars is never asked: its
    // kernel panics in the in-memory and the streaming engine.
    refused_by_the_rule(
        "a dynamic integer divided by a null",
        &floor_division(integer_literal(1), null(None)),
    );
    refused_by_the_rule(
        "a dynamic integer divided by a null of the dtype Null",
        &floor_division(integer_literal(1), null(Some("Null"))),
    );

    // A numeric literal given a dtype, a literal whose dtype a sum resolves and a column are
    // divided by the same null and give a null, as is a dynamic literal divided by a null given a
    // numeric dtype.
    made(
        "an integer of a dtype divided by a null",
        &floor_division(
            expression_from(
                call(
                    "polars.lit",
                    json!({ "value": { "integer": 1 }, "dtype": { "dtype": "Int32" } }),
                ),
                vec![],
            ),
            null(None),
        ),
    );
    made(
        "a column divided by a null",
        &floor_division(expression_from(col_call("n"), vec![]), null(None)),
    );
    made(
        "a dynamic integer divided by a null of `Int64`",
        &floor_division(integer_literal(1), null(Some("Int64"))),
    );
    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

/// The step `select(out = <column>.shift(fill_value = <fill>))` as a document.
fn shifted_with(name: &str, fill: serde_json::Value) -> String {
    use dageist_test_support::document_json::{
        call, col_call, document, expression_from, named, step,
    };
    use serde_json::json;

    let shift = expression_from(
        col_call(name),
        vec![call("Expr.shift", json!({ "fill_value": fill }))],
    );
    document(vec![step(
        "s",
        "LazyFrame.select",
        json!({ "named_exprs": named(vec![("out", shift)]) }),
    )])
}

#[test]
fn native_worker_refuses_a_temporal_shift_filled_with_a_dynamic_literal_and_keeps_answering() {
    use dageist_test_support::document_json::{call, expression_from, integer_literal};
    use polars::prelude::{DataType, NamedFrom, Series};
    use serde_json::json;

    let table = polars::prelude::DataFrame::new(
        3,
        vec![
            Series::new("d".into(), [18_000_i32, 19_000, 20_000])
                .cast(&DataType::Date)
                .unwrap()
                .into(),
            Series::new("t".into(), [1_000_i64, 2_000, 3_000])
                .cast(&DataType::Time)
                .unwrap()
                .into(),
            Series::new("n".into(), [1_i64, 2, 3]).into(),
        ],
    )
    .unwrap();
    let running = Running::over("shift-fill", table);
    let refused_by_the_rule = |name: &str, source: &str| {
        let report = run_document(&running, source);
        let refusal = report.steps()[0]
            .walk()
            .refusal()
            .unwrap_or_else(|| panic!("{name}: the walk did not refuse it"));
        let RefusalSource::Rule(rule) = refusal.refusal().source() else {
            panic!("{name}: refused by no rule: {:?}", refusal.refusal());
        };
        assert_eq!(
            rule.name(),
            "moment-is-not-shifted-in-an-open-number",
            "{name}"
        );
        running.still_runs(name);
    };
    let made = |name: &str, source: &str| {
        let report = run_document(&running, source);
        assert!(
            matches!(report.steps()[0].rows(), StepRows::Counted(_)),
            "{name}: {:?}",
            report.steps()[0].rows()
        );
        running.still_runs(name);
    };

    // A `Date` and a `Time` filled with an integer or a float literal without an explicit
    // dtype are refused by their rule, which the host names, and Polars is never asked: it
    // panics at execution.
    refused_by_the_rule(
        "a date shifted in an integer",
        &shifted_with("d", integer_literal(1)),
    );
    refused_by_the_rule(
        "a date shifted in a float",
        &shifted_with(
            "d",
            expression_from(
                call("polars.lit", json!({ "value": { "float": 0.5 } })),
                vec![],
            ),
        ),
    );
    refused_by_the_rule(
        "a time shifted in an integer",
        &shifted_with("t", integer_literal(1)),
    );

    // A numeric column shifted with a numeric fill, and a `Date` shifted with a null of its own
    // dtype, are made.
    made(
        "an integer shifted in an integer",
        &shifted_with("n", integer_literal(1)),
    );
    made(
        "a date shifted in a null of a dtype",
        &shifted_with(
            "d",
            expression_from(
                call(
                    "polars.lit",
                    json!({ "value": { "boolean": null }, "dtype": { "dtype": "Date" } }),
                ),
                vec![],
            ),
        ),
    );
    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

/// Polars 2.2.0 resolves a `Binary` shifted with a numeric fill as an unknown dtype and panics at
/// execution, where a `Binary` shifted with a string, or a numeric column shifted with a numeric
/// fill, is made.
#[test]
fn native_worker_refuses_a_binary_shifted_in_an_integer_and_keeps_answering() {
    use dageist_test_support::document_json::integer_literal;
    use polars::prelude::{NamedFrom, Series};

    let table = polars::prelude::DataFrame::new(
        3,
        vec![
            Series::new("b".into(), [b"a".as_ref(), b"b", b"c"]).into(),
            Series::new("n".into(), [1_i64, 2, 3]).into(),
        ],
    )
    .unwrap();
    let running = Running::over("shift-fill-binary", table);
    let report = run_document(&running, &shifted_with("b", integer_literal(1)));
    let refusal = report.steps()[0]
        .walk()
        .refusal()
        .expect("the walk refuses a binary shifted in an integer");
    let RefusalSource::Rule(rule) = refusal.refusal().source() else {
        panic!("refused by no rule: {:?}", refusal.refusal());
    };
    assert_eq!(rule.name(), "shift-fill-meets-the-shifted-dtype");
    running.still_runs("a binary shifted in an integer");
    let report = run_document(&running, &shifted_with("n", integer_literal(1)));
    assert!(
        matches!(report.steps()[0].rows(), StepRows::Counted(_)),
        "{:?}",
        report.steps()[0].rows()
    );
    running.still_runs("an integer shifted in an integer");
    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

#[test]
fn native_worker_refuses_a_literal_clipped_by_a_struct_and_keeps_answering() {
    use dageist_test_support::document_json::{
        call, col_call, document, expression_from, integer_literal, named, step,
    };
    use polars::prelude::{IntoSeries, NamedFrom, Series, StructChunked};
    use serde_json::json;

    let structs = StructChunked::from_series(
        "st".into(),
        3,
        [Series::new("x".into(), [Some(1_i64), None, Some(3)])].iter(),
    )
    .unwrap()
    .into_series();
    let table = polars::prelude::DataFrame::new(
        3,
        vec![
            structs.into(),
            Series::new("n".into(), [1_i64, 2, 3]).into(),
        ],
    )
    .unwrap();
    let running = Running::over("clip-struct", table);
    let clipped = |bound: &str, receiver: serde_json::Value, by: &str| {
        let item = expression_from(
            receiver["expression"]["root"].clone(),
            vec![call(
                "Expr.clip",
                json!({ bound: expression_from(col_call(by), vec![]) }),
            )],
        );
        document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "named_exprs": named(vec![("out", item)]) }),
        )])
    };
    let refused_by_the_rule = |name: &str, source: &str| {
        let report = run_document(&running, source);
        let refusal = report.steps()[0]
            .walk()
            .refusal()
            .unwrap_or_else(|| panic!("{name}: the walk did not refuse it"));
        let RefusalSource::Rule(rule) = refusal.refusal().source() else {
            panic!("{name}: refused by no rule: {:?}", refusal.refusal());
        };
        assert_eq!(rule.name(), "struct-is-no-bound-of-a-literal", "{name}");
        running.still_runs(name);
    };

    // A numeric literal, clipped by a `Struct` as either bound, is refused by its rule, which
    // the host names, and Polars is never asked: it panics, in the in-memory and the streaming
    // engine.
    refused_by_the_rule(
        "an integer clipped by a struct as its lower bound",
        &clipped("lower_bound", integer_literal(5), "st"),
    );
    refused_by_the_rule(
        "an integer clipped by a struct as its upper bound",
        &clipped("upper_bound", integer_literal(5), "st"),
    );

    // The same integer clipped by a numeric column is made.
    let report = run_document(&running, &clipped("lower_bound", integer_literal(5), "n"));
    assert!(
        matches!(report.steps()[0].rows(), StepRows::Counted(_)),
        "an integer clipped by a column: {:?}",
        report.steps()[0].rows()
    );
    running.still_runs("an integer clipped by a column");
    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

#[test]
fn native_worker_refuses_a_struct_key_filled_with_an_integer_and_keeps_answering() {
    use dageist_test_support::document_json::{
        call, col_call, document, expression_from, grouping, integer_literal, many,
    };
    use polars::prelude::{IntoSeries, NamedFrom, Series, StructChunked};
    use serde_json::json;

    let structs = StructChunked::from_series(
        "st".into(),
        3,
        [Series::new("x".into(), [Some(1_i64), None, Some(3)])].iter(),
    )
    .unwrap()
    .into_series();
    let table = polars::prelude::DataFrame::new(
        3,
        vec![
            structs.into(),
            Series::new("n".into(), [1_i64, 2, 3]).into(),
        ],
    )
    .unwrap();
    let running = Running::over("struct-key", table);
    let grouped_by = |fill: serde_json::Value| {
        let key = expression_from(
            col_call("st"),
            vec![call("Expr.fill_null", json!({ "value": fill }))],
        );
        document(vec![grouping(
            "g",
            json!({ "by": many(vec![key]) }),
            vec![call("LazyGroupBy.len", json!({}))],
        )])
    };

    // A `Struct` filled with a numeric literal without an explicit dtype, as the key of a group
    // by, is refused by its rule, which the host names, and Polars is never asked: its streaming
    // engine panics.
    let report = run_document(&running, &grouped_by(integer_literal(1)));
    let refusal = report.steps()[0]
        .walk()
        .refusal()
        .expect("the walk refuses a struct filled with an integer as a key");
    let RefusalSource::Rule(rule) = refusal.refusal().source() else {
        panic!("refused by no rule: {:?}", refusal.refusal());
    };
    assert_eq!(rule.name(), "struct-key-is-not-filled-with-a-number");
    running.still_runs("a struct key filled with an integer");

    // The same struct filled with a string is asked of Polars, which answers with a refusal of its
    // own rows, no rule's.
    let report = run_document(
        &running,
        &grouped_by(dageist_test_support::document_json::string_literal("a")),
    );
    let refusal = report.steps()[0]
        .walk()
        .refusal()
        .expect("Polars refuses the string it cannot fill a struct with");
    assert!(
        !matches!(refusal.refusal().source(), RefusalSource::Rule(_)),
        "a struct key filled with a string: {:?}",
        refusal.refusal()
    );
    running.still_runs("a struct key filled with a string");
    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

/// A float literal floor divided by a `Boolean` column: Polars borrows the column as a `Series` of
/// floats and panics, whatever the values are, which no rule of the walk refuses yet, so the step
/// is given to the worker as a walk that allows it would give it.
fn floor_division_by_a_boolean() -> Call {
    select(Value::Expression(Expression::from_parts(
        Root::Call(Call::from_parts(
            "polars.lit",
            vec![NamedArgument::new("value", Value::Float(1.5))],
        )),
        vec![Call::from_parts(
            "Expr.floordiv",
            vec![NamedArgument::new("other", column("b", vec![]))],
        )],
    )))
}

/// The longest the questions asked beside a step are asked for, whatever else happens.
const QUESTIONS_END_BY: Duration = Duration::from_secs(120);

/// Tells the loops of a scope to end when it is dropped, however the scope is left.
struct EndsTheLoops<'a>(&'a AtomicBool);

impl Drop for EndsTheLoops<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Waits until `done`, for at most thirty seconds, and fails saying what was waited for and the
/// state `state` gives where it is not.
fn wait_until(what: &str, done: impl Fn() -> bool, state: impl Fn() -> String) {
    let until = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(
            Instant::now() < until,
            "gave up waiting for {what}: {}",
            state()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn native_worker_answers_a_panic_of_polars_and_is_replaced_without_failing_the_questions_beside_it()
{
    let running = Running::over("panic-answered", df!("b" => [true, false, true]).unwrap());

    // Questions that need no table are asked in a loop on other threads while the step runs, each
    // a new one so that none is answered from what the client remembers. Each question is kept
    // with when it began and ended, so that the test says that some ran beside the step and not
    // that some probably did.
    let stop = AtomicBool::new(false);
    let asked = AtomicUsize::new(0);
    let failed = std::sync::Mutex::new(Vec::new());
    let spans = std::sync::Mutex::new(Vec::new());
    let (error, step_span) = std::thread::scope(|scope| {
        // However the scope is left, the loops are told to end, so that it ends too.
        let _ends_the_loops = EndsTheLoops(&stop);
        for thread in 0..3 {
            let (worker, stop, asked, failed, spans) =
                (&running.worker, &stop, &asked, &failed, &spans);
            scope.spawn(move || {
                let mut number = 0_u64;
                let until = Instant::now() + QUESTIONS_END_BY;
                while !stop.load(Ordering::Relaxed) && Instant::now() < until {
                    number += 1;
                    let request = RequestContext::new(Instant::now() + Duration::from_secs(60));
                    let pattern = format!("a{thread}b{number}c");
                    let began = Instant::now();
                    let answer = worker.check_pattern(&request, &pattern);
                    spans.lock().unwrap().push((began, Instant::now()));
                    match answer {
                        Ok(()) => {
                            asked.fetch_add(1, Ordering::Relaxed);
                        }
                        Err(error) => failed.lock().unwrap().push(format!("{pattern}: {error:?}")),
                    }
                }
            });
        }
        let state = || {
            format!(
                "{} questions answered, failed: {:?}",
                asked.load(Ordering::Relaxed),
                failed.lock().unwrap()
            )
        };
        // Let the questions be running before the step is.
        wait_until(
            "six questions answered before the step runs",
            || asked.load(Ordering::Relaxed) >= 6,
            state,
        );
        let began = Instant::now();
        let answer = running.try_run(&floor_division_by_a_boolean());
        let step_span = (began, Instant::now());
        // And let some be asked after it has been answered, behind the panic.
        let before = asked.load(Ordering::Relaxed);
        wait_until(
            "six questions answered after the step was answered",
            || asked.load(Ordering::Relaxed) >= before + 6,
            state,
        );
        (answer, step_span)
    });
    let beside = spans
        .into_inner()
        .unwrap()
        .into_iter()
        .filter(|(began, ended)| *began < step_span.1 && *ended > step_span.0)
        .count();
    assert!(
        beside > 0,
        "no question was in flight while the step ran, so none was asked beside it"
    );

    let error =
        error.expect_err("the step panics Polars, so its request is answered with a failure");
    assert!(
        error.to_string().contains("Polars panicked"),
        "the failure says Polars panicked: {error}"
    );
    assert!(
        error
            .to_string()
            .contains("cannot get ref Float64 from Boolean"),
        "the failure carries Polars' message: {error}"
    );
    assert_eq!(
        failed.into_inner().unwrap(),
        Vec::<String>::new(),
        "no question that ran beside the step or waited behind it failed"
    );

    // The next question is answered by a new worker.
    let ready = running
        .worker
        .readiness(&running.request)
        .expect("a new worker answers");
    assert_ne!(
        ready.epoch, running.epoch,
        "the worker that panicked was replaced"
    );
    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

/// Polars 2.2.0 resolves the schema of an unpivot of a `Binary` and an integer column by
/// unwrapping a failure to find a supertype, which panics where it is meant to refuse. The walk
/// refuses it by its rule, which the host names, and Polars is never asked; the same unpivot of
/// two columns that have a supertype is made.
#[test]
fn native_worker_refuses_an_unpivot_of_a_binary_and_an_integer_by_its_rule_and_keeps_answering() {
    use dageist_test_support::document_json::{document, step};
    use polars::prelude::{NamedFrom, Series};
    use serde_json::json;

    let table = polars::prelude::DataFrame::new(
        3,
        vec![
            Series::new("b".into(), [b"a".as_ref(), b"b", b"c"]).into(),
            Series::new("n".into(), [1_i64, 2, 3]).into(),
            Series::new("m".into(), [4_i64, 5, 6]).into(),
        ],
    )
    .unwrap();
    let running = Running::over("unpivot-binary", table);
    let unpivot = |names: &[&str]| {
        document(vec![step(
            "s",
            "LazyFrame.unpivot",
            json!({ "on": { "columns": names } }),
        )])
    };

    let name = "an unpivot of a binary and an integer";
    let report = run_document(&running, &unpivot(&["b", "n"]));
    let refusal = report.steps()[0]
        .walk()
        .refusal()
        .unwrap_or_else(|| panic!("{name}: the walk did not refuse it"));
    let RefusalSource::Rule(rule) = refusal.refusal().source() else {
        panic!("{name}: refused by no rule: {:?}", refusal.refusal());
    };
    assert_eq!(rule.name(), "unpivot-values-share-a-dtype", "{name}");
    running.still_runs(name);

    let name = "an unpivot of two integers";
    let report = run_document(&running, &unpivot(&["n", "m"]));
    assert!(
        matches!(report.steps()[0].rows(), StepRows::Counted(counted) if counted.kept() == 6),
        "{name}: {:?}",
        report.steps()[0].rows()
    );
    running.still_runs(name);

    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

#[test]
fn native_worker_refuses_a_reshape_that_polars_panics_on_and_keeps_answering() {
    use dageist_test_support::document_json::{
        call, col_then, document, expression_from, grouping, many, step,
    };
    use serde_json::json;

    let running = Running::over("reshape", df!("n" => [1_i64, 2, 3]).unwrap());
    let reshape = |dimensions: &[i64]| {
        let list: Vec<_> = dimensions
            .iter()
            .map(|dimension| json!({ "integer": dimension }))
            .collect();
        call("Expr.reshape", json!({ "dimensions": { "list": list } }))
    };
    let selecting = |dimensions: &[i64]| {
        document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![col_then("n", vec![reshape(dimensions)])]) }),
        )])
    };

    // Polars panics on no dimension as it resolves the schema, and on dimensions whose product
    // wraps to 1 in the 64 bits of its index as it makes the arrays.
    for (name, dimensions) in [
        ("no dimension", &[][..]),
        ("a product that wraps", &[274_177, 67_280_421_310_721]),
    ] {
        let report = run_document(&running, &selecting(dimensions));
        let Outcome::Refused(refusal) = report.steps()[0].outcome() else {
            panic!(
                "{name}: the step was not refused: {:?}",
                report.steps()[0].outcome()
            );
        };
        let RunCause::NotAllowed(refused) = refusal.cause() else {
            panic!("{name}: refused for another cause: {:?}", refusal.cause());
        };
        let RefusalSource::Rule(rule) = refused.source() else {
            panic!("{name}: refused by no rule: {refused:?}");
        };
        assert_eq!(rule.name(), "reshape-dimensions-are-valid", "{name}");
        running.still_runs(name);
    }

    // A literal given another shape reads no column, so a count of its groups is refused before
    // Polars' streaming engine plans it, which panics on it.
    let name = "a count of the groups of a reshaped literal";
    let key = expression_from(
        call("polars.lit", json!({ "value": { "integer": 1 } })),
        vec![reshape(&[-1])],
    );
    let report = run_document(
        &running,
        &document(vec![grouping(
            "g",
            json!({ "by": many(vec![key]) }),
            vec![call("LazyGroupBy.len", json!({}))],
        )]),
    );
    let Outcome::Refused(refusal) = report.steps()[0].outcome() else {
        panic!(
            "{name}: the group by was not refused: {:?}",
            report.steps()[0].outcome()
        );
    };
    let RunCause::NotAllowed(refused) = refusal.cause() else {
        panic!("{name}: refused for another cause: {:?}", refusal.cause());
    };
    let RefusalSource::Rule(rule) = refused.source() else {
        panic!("{name}: refused by no rule: {refused:?}");
    };
    assert_eq!(rule.name(), "group-keys-depend-on-the-table", "{name}");
    running.still_runs(name);

    // Dimensions that Polars takes are made.
    let name = "a reshape that Polars takes";
    let report = run_document(&running, &selecting(&[3, 1]));
    assert!(
        matches!(report.steps()[0].rows(), StepRows::Counted(counted) if counted.kept() == ROWS),
        "{name}: {:?}",
        report.steps()[0].rows()
    );
    running.still_runs(name);
    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}

#[test]
fn native_worker_refuses_the_bins_of_a_hist_that_polars_panics_on_and_keeps_answering() {
    use dageist_test_support::document_json::{
        call, col_then, document, expression_from, many, step,
    };
    use serde_json::json;

    let running = Running::over(
        "hist",
        df!("n" => [1_i64, 2, 3], "s" => ["a", "b", "c"]).unwrap(),
    );
    let binned = |bins: serde_json::Value| {
        document(vec![step(
            "s",
            "LazyFrame.select",
            json!({ "exprs": many(vec![col_then(
                "n",
                vec![call("Expr.hist", json!({ "bins": bins }))],
            )]) }),
        )])
    };

    // Polars panics as it reads edges from a string that holds no numeric value and from a struct.
    for (name, bins) in [
        ("string bins", col_then("s", Vec::new())),
        (
            "struct bins",
            expression_from(
                call(
                    "polars.struct",
                    json!({ "exprs": many(vec![col_then("n", Vec::new())]) }),
                ),
                Vec::new(),
            ),
        ),
    ] {
        let report = run_document(&running, &binned(bins));
        let Outcome::Refused(refusal) = report.steps()[0].outcome() else {
            panic!(
                "{name}: the step was not refused: {:?}",
                report.steps()[0].outcome()
            );
        };
        let RunCause::NotAllowed(refused) = refusal.cause() else {
            panic!("{name}: refused for another cause: {:?}", refusal.cause());
        };
        let RefusalSource::Rule(rule) = refused.source() else {
            panic!("{name}: refused by no rule: {refused:?}");
        };
        assert_eq!(rule.name(), "hist-bins-are-no-string-or-struct", "{name}");
        running.still_runs(name);
    }

    // Edges that Polars takes give the counts.
    let name = "bins that Polars takes";
    let report = run_document(&running, &binned(col_then("n", Vec::new())));
    assert!(
        matches!(report.steps()[0].rows(), StepRows::Counted(counted) if counted.kept() == 2),
        "{name}: {:?}",
        report.steps()[0].rows()
    );
    running.still_runs(name);
    running
        .worker
        .shutdown()
        .expect("close the pipes and reap the worker");
}
