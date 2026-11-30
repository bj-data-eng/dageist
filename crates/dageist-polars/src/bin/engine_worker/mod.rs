//! The native worker's negotiation, request ownership and shutdown.

use std::fmt;
use std::io::{self, Write as _};
use std::process::{self, ExitCode};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::thread;
use std::time::{Duration, Instant};

use dageist_engine_contract::wire::{
    Capability, CompatibilityDigest, ControlBody, ControlError, Epoch, FrameError, ModelError,
    PROTOCOL_VERSION, RequestId, Welcome, WireControl, WireOperation, WireQuery, WireQueryAnswer,
    WireReply,
};
use dageist_engine_contract::{RequestContext, TimeZonePolicy, time_zone_policy};

mod build_identity;
mod lifecycle;
mod questions;
mod transport;

#[cfg(test)]
mod tests;

use lifecycle::{InputEnd, Lifecycle};

const MAX_QUESTIONS: usize = 256;
const EVENT_CAPACITY: usize = 4;
const PANIC_EXIT_STATUS: i32 = 70;

#[derive(Debug)]
enum WorkerError {
    Io(&'static str, io::Error),
    Frame(FrameError),
    Control(ControlError),
    Query(ModelError),
    Protocol(&'static str),
    LoggingEnvironment(&'static str),
    FatalInput(Arc<str>),
}

impl fmt::Display for WorkerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(action, error) => write!(formatter, "{action}: {error}"),
            Self::Frame(error) => error.fmt(formatter),
            Self::Control(error) => error.fmt(formatter),
            Self::Query(error) => error.fmt(formatter),
            Self::Protocol(message) => formatter.write_str(message),
            Self::LoggingEnvironment(key) => write!(formatter, "the launcher must remove {key}"),
            Self::FatalInput(message) => formatter.write_str(message),
        }
    }
}

enum Event {
    Received(WireControl, Instant),
    InputEnded,
    Answered(Result<Vec<WireQueryAnswer>, ModelError>),
}

pub(super) fn main() -> ExitCode {
    install_panic_hook();
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            diagnostic(format_args!("{error}"));
            ExitCode::FAILURE
        }
    }
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        diagnostic(format_args!("panic: {info}"));
        process::exit(PANIC_EXIT_STATUS);
    }));
}

fn diagnostic(message: fmt::Arguments<'_>) {
    let _ = writeln!(io::stderr().lock(), "dageist-polars-engine: {message}");
}

fn fail_process(message: impl fmt::Display) -> ! {
    diagnostic(format_args!("{message}"));
    process::exit(1);
}

fn exit_worker(result: Result<(), WorkerError>) -> ! {
    match result {
        Ok(()) => process::exit(0),
        Err(error) => fail_process(error),
    }
}

fn terminal_result(
    lifecycle: &Lifecycle,
    result: Result<(), WorkerError>,
) -> Result<(), WorkerError> {
    match lifecycle.input_failure() {
        Some(message) => Err(WorkerError::FatalInput(message)),
        None => result,
    }
}

fn check_environment() -> Result<(), WorkerError> {
    for key in [
        "POLARS_VERBOSE",
        "POLARS_VERBOSE_SENSITIVE",
        "POLARS_LOG_CONCURRENCY",
        "POLARS_LOG_METRICS",
        "POLARS_OOC_LOG_METRICS",
    ] {
        if std::env::var_os(key).is_some() {
            return Err(WorkerError::LoggingEnvironment(key));
        }
    }
    Ok(())
}

fn run() -> Result<(), WorkerError> {
    check_environment()?;
    let (events_tx, events) = mpsc::sync_channel(EVENT_CAPACITY);
    let lifecycle = Arc::new(Lifecycle::default());
    let read_events = events_tx.clone();
    let read_lifecycle = lifecycle.clone();
    thread::Builder::new()
        .name("engine-stdin".to_owned())
        .spawn(move || read_stdin(&read_events, &read_lifecycle))
        .map_err(|error| WorkerError::Io("starting the stdin reader", error))?;

    let result = run_connection(&events, events_tx, &lifecycle);
    terminal_result(&lifecycle, result)
}

fn run_connection(
    events: &Receiver<Event>,
    events_tx: SyncSender<Event>,
    lifecycle: &Arc<Lifecycle>,
) -> Result<(), WorkerError> {
    let first = match next_event(events)? {
        Event::Received(control, _) => control,
        Event::InputEnded => return Ok(()),
        Event::Answered(_) => return Err(WorkerError::Protocol("answer before negotiation")),
    };
    let policy = time_zone_policy();
    let compatibility = dageist_catalog::compatibility_digest();
    let mut stdout = io::stdout().lock();
    let Some(epoch) = negotiate(first, &mut stdout, lifecycle, compatibility, policy)? else {
        return Ok(());
    };

    let (jobs, job_rx) = mpsc::sync_channel(1);
    let work_lifecycle = Arc::clone(lifecycle);
    let native = thread::Builder::new()
        .name("engine-questions".to_owned())
        .spawn(move || questions::run(job_rx, &events_tx, &work_lifecycle, policy))
        .map_err(|error| WorkerError::Io("starting the native question thread", error))?;

    let result = serve(epoch, events, &jobs, lifecycle, &mut stdout);
    drop(jobs);
    if lifecycle.native_running() {
        // A native call is synchronous. Force retirement so session cleanup does not race it.
        exit_worker(terminal_result(lifecycle, result));
    }
    native
        .join()
        .map_err(|_| WorkerError::Protocol("native question thread panicked"))?;
    result
}

fn negotiate(
    first: WireControl,
    stdout: &mut impl io::Write,
    lifecycle: &Lifecycle,
    compatibility: CompatibilityDigest,
    policy: TimeZonePolicy,
) -> Result<Option<Epoch>, WorkerError> {
    let epoch = first.epoch();
    let ControlBody::Hello(hello) = first.into_body() else {
        return Err(WorkerError::Protocol("first control must be Hello"));
    };
    let mismatch = if hello.version != PROTOCOL_VERSION {
        Some("incompatible negotiation version")
    } else if hello.compatibility != compatibility {
        Some("incompatible engine compatibility digest")
    } else if hello.time_zone_policy != policy {
        Some("incompatible timezone policy")
    } else {
        None
    };
    // Return the actual identity even on mismatch so the peer can classify it.
    let welcome = WireControl::new(
        epoch,
        None,
        ControlBody::Welcome(Welcome {
            version: PROTOCOL_VERSION,
            compatibility,
            time_zone_policy: policy,
            capabilities: vec![Capability::Questions],
            build: build_identity::identity(compatibility),
        }),
    )
    .map_err(WorkerError::Control)?;
    if !transport::write_control(stdout, &welcome, lifecycle)? {
        return Ok(None);
    }
    if let Some(mismatch) = mismatch {
        return Err(WorkerError::Protocol(mismatch));
    }
    Ok(Some(epoch))
}

fn read_stdin(events: &SyncSender<Event>, lifecycle: &Lifecycle) {
    let mut stdin = io::stdin().lock();
    let end = loop {
        match transport::read_control(&mut stdin) {
            Ok(Some((control, received))) => {
                if !send_event(events, lifecycle, Event::Received(control, received)) {
                    return;
                }
            }
            Ok(None) => break InputEnd::Eof,
            Err(error) => break InputEnd::Failed(error.to_string().into()),
        }
    };
    if lifecycle.input_end_requires_exit(end) {
        exit_worker(terminal_result(lifecycle, Ok(())));
    }
    send_event(events, lifecycle, Event::InputEnded);
}

fn send_event(events: &SyncSender<Event>, lifecycle: &Lifecycle, event: Event) -> bool {
    match events.try_send(event) {
        Ok(()) => true,
        Err(TrySendError::Disconnected(_)) => false,
        Err(TrySendError::Full(_)) => exit_worker(terminal_result(
            lifecycle,
            Err(WorkerError::Protocol("the control event queue is full")),
        )),
    }
}

fn next_event(events: &Receiver<Event>) -> Result<Event, WorkerError> {
    events
        .recv()
        .map_err(|_| WorkerError::Protocol("worker event channel closed"))
}

struct Pending {
    id: RequestId,
    deadline: Instant,
    questions: Vec<WireQuery>,
}

impl Pending {
    fn accept(
        control: WireControl,
        received: Instant,
        epoch: Epoch,
        last_id: u64,
    ) -> Result<Self, WorkerError> {
        if control.epoch() != epoch {
            return Err(WorkerError::Protocol("control has the wrong epoch"));
        }
        let id = control
            .request_id()
            .ok_or(WorkerError::Protocol("expected a request ID"))?;
        if id.get() <= last_id {
            return Err(WorkerError::Protocol("request IDs must increase"));
        }
        let ControlBody::Request(request) = control.into_body() else {
            return Err(WorkerError::Protocol("expected a request"));
        };
        if request.parent_document.is_some() {
            return Err(WorkerError::Protocol("document requests are unavailable"));
        }
        let WireOperation::AskBatch(questions) = request.operation else {
            return Err(WorkerError::Protocol("only AskBatch is available"));
        };
        if questions.len() > MAX_QUESTIONS {
            return Err(WorkerError::Protocol("AskBatch has too many questions"));
        }
        let deadline = received
            .checked_add(Duration::from_millis(request.remaining_ms))
            .ok_or(WorkerError::Protocol("request deadline is out of range"))?;
        Ok(Self {
            id,
            deadline,
            questions,
        })
    }
}

fn serve(
    epoch: Epoch,
    events: &Receiver<Event>,
    jobs: &SyncSender<questions::Job>,
    lifecycle: &Lifecycle,
    stdout: &mut impl io::Write,
) -> Result<(), WorkerError> {
    let mut last_id = 0;
    loop {
        let (control, received) = match next_event(events)? {
            Event::Received(control, received) => (control, received),
            Event::InputEnded => return Ok(()),
            Event::Answered(_) => return Err(WorkerError::Protocol("unexpected native answer")),
        };
        let pending = Pending::accept(control, received, epoch, last_id)?;
        last_id = pending.id.get();
        let deadline_answers = questions::deadline_answers(&pending.questions);
        if Instant::now() >= pending.deadline {
            write_reply(stdout, lifecycle, epoch, pending.id, deadline_answers)?;
            return Ok(());
        }
        if pending.questions.is_empty() {
            if !write_reply(stdout, lifecycle, epoch, pending.id, Vec::new())? {
                return Ok(());
            }
            continue;
        }

        if !lifecycle.start_native() {
            return Ok(());
        }
        if jobs
            .send(questions::Job {
                questions: pending.questions,
                context: RequestContext::new(Some(pending.deadline)),
            })
            .is_err()
        {
            lifecycle.finish_native();
            return Err(WorkerError::Protocol("native question thread closed"));
        }
        let budget = pending.deadline.saturating_duration_since(Instant::now());
        let finished = events.recv_timeout(budget);
        let answers = match finished {
            Ok(Event::InputEnded) => return Ok(()),
            Ok(Event::Received(..)) => {
                return Err(WorkerError::Protocol(
                    "another control while a request is active",
                ));
            }
            Ok(Event::Answered(answers)) if Instant::now() < pending.deadline => {
                answers.map_err(WorkerError::Query)?
            }
            Ok(Event::Answered(_)) | Err(RecvTimeoutError::Timeout) => {
                write_reply(stdout, lifecycle, epoch, pending.id, deadline_answers)?;
                return Ok(());
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(WorkerError::Protocol("worker event channel closed"));
            }
        };
        if !write_reply(stdout, lifecycle, epoch, pending.id, answers)? {
            return Ok(());
        }
    }
}

fn write_reply(
    stdout: &mut impl io::Write,
    lifecycle: &Lifecycle,
    epoch: Epoch,
    id: RequestId,
    answers: Vec<WireQueryAnswer>,
) -> Result<bool, WorkerError> {
    let reply = WireControl::new(
        epoch,
        Some(id),
        ControlBody::Reply(WireReply::AskBatch(answers)),
    )
    .map_err(WorkerError::Control)?;
    transport::write_control(stdout, &reply, lifecycle)
}
