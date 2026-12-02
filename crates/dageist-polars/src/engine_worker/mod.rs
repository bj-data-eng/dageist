//! The native worker's negotiation, request ownership and shutdown.

use std::fmt;
use std::io::{self, Write as _};
use std::process::{self, ExitCode};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;
use std::time::Instant;

use dageist_engine_contract::wire::{
    Capability, CompatibilityDigest, ControlBody, ControlError, ControlTransfer, Epoch, FrameError,
    MAX_OUTSTANDING_REQUESTS, ModelError, PROTOCOL_VERSION, RequestId, TransferError, Welcome,
    WireControl,
};
use dageist_engine_contract::{TimeZonePolicy, time_zone_policy};

mod build_identity;
mod dispatch;
mod document;
mod input_bindings;
mod lifecycle;
mod lookup;
mod operations;
mod output;
mod questions;
mod resources;
mod transport;

#[cfg(test)]
mod tests;

use lifecycle::{InputEnd, Lifecycle};

// One completion per open request, plus one ingress, writer receipt and input end.
const EVENT_CAPACITY: usize = MAX_OUTSTANDING_REQUESTS + 3;
const PANIC_EXIT_STATUS: i32 = 70;

#[derive(Debug)]
enum WorkerError {
    Io(&'static str, io::Error),
    Frame(FrameError),
    Control(ControlError),
    Transfer(TransferError),
    Model(ModelError),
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
            Self::Transfer(error) => error.fmt(formatter),
            Self::Model(error) => error.fmt(formatter),
            Self::Protocol(message) => formatter.write_str(message),
            Self::LoggingEnvironment(key) => write!(formatter, "the launcher must remove {key}"),
            Self::FatalInput(message) => formatter.write_str(message),
        }
    }
}

struct ResumeInput(SyncSender<()>);

impl ResumeInput {
    fn pause() -> (Self, Receiver<()>) {
        let (resume, wait) = mpsc::sync_channel(1);
        (Self(resume), wait)
    }

    fn resume(self) {
        let _ = self.0.try_send(());
    }

    #[cfg(test)]
    fn detached() -> Self {
        Self::pause().0
    }
}

enum Event {
    Received(WireControl, Instant, ResumeInput),
    Announced(WireControl, Instant, SyncSender<ControlTransfer>),
    Reassembled(WireControl, ResumeInput),
    InputEnded,
    Answered {
        id: RequestId,
        answer: Result<operations::Outcome, ModelError>,
    },
    WalkReady {
        parent: RequestId,
        observation: dageist_engine_contract::wire::WireWalkTurn,
    },
    LookupAnswered {
        scope: dageist_engine_contract::wire::WireDocumentTurn,
        id: RequestId,
        answer: Result<dageist_engine_contract::wire::WireReply, ModelError>,
    },
    ArrowBoundary {
        id: RequestId,
        next_is_final: bool,
    },
    Written {
        scope: transport::WriteScope,
        written: Result<transport::WriteStatus, WorkerError>,
    },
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

    let result = run_connection(events, events_tx, &lifecycle);
    terminal_result(&lifecycle, result)
}

fn run_connection(
    events: Receiver<Event>,
    events_tx: SyncSender<Event>,
    lifecycle: &Arc<Lifecycle>,
) -> Result<(), WorkerError> {
    let (first, resumed) = match next_event(&events)? {
        Event::Received(control, _, resume) => (control, resume),
        Event::InputEnded => return Ok(()),
        _ => return Err(WorkerError::Protocol("first control must be Hello")),
    };
    let policy = time_zone_policy();
    let compatibility = dageist_catalog::compatibility_digest();
    let (epoch, welcome, mismatch) = negotiate(first, compatibility, policy)?;

    let (writes, write_rx) = mpsc::sync_channel(1);
    let write_events = events_tx.clone();
    let write_lifecycle = Arc::clone(lifecycle);
    thread::Builder::new()
        .name("engine-stdout".to_owned())
        .spawn(move || {
            transport::run_writer(
                &mut io::stdout().lock(),
                write_rx,
                &write_events,
                &write_lifecycle,
            );
        })
        .map_err(|error| WorkerError::Io("starting the stdout writer", error))?;
    let welcome_scope = dispatch::send_control(&writes, welcome)?;
    if let Some(mismatch) = mismatch {
        dispatch::wait_for_write(
            &events,
            Instant::now() + dispatch::TERMINAL_WRITE_GRACE,
            welcome_scope,
        )?;
        return Err(WorkerError::Protocol(mismatch));
    }

    resumed.resume();
    let mut native = operations::NativePool::new(events_tx, policy);
    let result = dispatch::serve(
        epoch,
        &events,
        |job| native.launch(job),
        lifecycle,
        &writes,
        true,
        Some(policy),
    );
    drop(events);
    if lifecycle.native_running() {
        // A native call is synchronous. Force retirement so session cleanup does not race it.
        exit_worker(terminal_result(lifecycle, result));
    }
    native.join()?;
    result
}

type Greeting = (Epoch, WireControl, Option<&'static str>);

fn negotiate(
    first: WireControl,
    compatibility: CompatibilityDigest,
    policy: TimeZonePolicy,
) -> Result<Greeting, WorkerError> {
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
    // Report the actual identity even on mismatch so the peer can classify it.
    let welcome = WireControl::new(
        epoch,
        None,
        ControlBody::Welcome(Welcome {
            version: PROTOCOL_VERSION,
            compatibility,
            time_zone_policy: policy,
            capabilities: vec![
                Capability::Questions,
                Capability::Frames,
                Capability::Tables,
                Capability::Documents,
            ],
            build: build_identity::identity(compatibility, policy),
        }),
    )
    .map_err(WorkerError::Control)?;
    Ok((epoch, welcome, mismatch))
}

fn read_stdin(events: &SyncSender<Event>, lifecycle: &Lifecycle) {
    let end = match read_input(&mut io::stdin().lock(), events) {
        Ok(Some(end)) => end,
        Ok(None) => return,
        Err(error) => InputEnd::Failed(error.to_string().into()),
    };
    if lifecycle.input_end_requires_exit(end) {
        exit_worker(terminal_result(lifecycle, Ok(())));
    }
    send_event(events, Event::InputEnded);
}

fn read_input(
    input: &mut impl io::Read,
    events: &SyncSender<Event>,
) -> Result<Option<InputEnd>, WorkerError> {
    while let Some((control, received)) = transport::read_control(input)? {
        let (resume, wait) = ResumeInput::pause();
        let event = if matches!(control.body(), ControlBody::Transfer(_)) {
            let (approve, grant) = mpsc::sync_channel(1);
            if !send_event(events, Event::Announced(control, received, approve)) {
                return Ok(None);
            }
            let Ok(transfer) = grant.recv() else {
                return Ok(None);
            };
            Event::Reassembled(transport::read_transfer(input, transfer)?, resume)
        } else {
            Event::Received(control, received, resume)
        };
        if !send_event(events, event) || wait.recv().is_err() {
            return Ok(None);
        }
    }
    Ok(Some(InputEnd::Eof))
}

fn send_event(events: &SyncSender<Event>, event: Event) -> bool {
    events.send(event).is_ok()
}

fn next_event(events: &Receiver<Event>) -> Result<Event, WorkerError> {
    events
        .recv()
        .map_err(|_| WorkerError::Protocol("worker event channel closed"))
}
