mod document;
mod expectations;
mod process;
mod reader;
mod writer;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};

use dageist_engine_contract::wire::{
    Epoch, FrameKind, RequestId, StreamId, WireContinuation, WireControl,
};
use dageist_engine_contract::wire::{StoppableCall, WireDocumentTurn};
use tokio::process::Child;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::block_stream::{BlockAssembly, ReceivedBlock};
use crate::failure::{Failure, WorkerFailure};
use crate::request::CallState;

pub(crate) struct Pipes {
    child: Child,
    stdout: mpsc::Receiver<Result<Incoming, WorkerFailure>>,
    stdout_eof: Option<tokio::time::Instant>,
    stop_writes: Arc<AtomicBool>,
    expected_replies: ReplyExpectations,
    stdin: mpsc::Sender<Write>,
    stderr_tail: Arc<Mutex<VecDeque<u8>>>,
    reader: JoinHandle<()>,
    writer: JoinHandle<()>,
    stderr: Option<JoinHandle<()>>,
}

pub(crate) enum Incoming {
    Control(WireControl),
    Block {
        epoch: Epoch,
        id: RequestId,
        block: ReceivedBlock,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ReplyScope {
    pub(crate) epoch: Epoch,
    pub(crate) id: RequestId,
}

struct ExpectedReply {
    /// Whether the reply is to the question of the worker's memory, which has a slot beside the
    /// calls' rather than one of them.
    probe: bool,
    state: Arc<CallState>,
    opening: Option<ReplyOpening>,
    document: Option<Arc<PreparedRequest>>,
    hosted: Option<WireDocumentTurn>,
}

enum ReplyOpening {
    Control,
    Block(ExpectedBlock),
}

struct OpenedReply {
    opening: ReplyOpening,
    sent_stream: Option<StreamId>,
    document: Option<OpenedDocument>,
    hosted: Option<WireDocumentTurn>,
}

struct OpenedDocument {
    request: Arc<PreparedRequest>,
    state: Arc<CallState>,
}

struct ExpectedBlock {
    row_limit: u64,
    projection_width: Option<usize>,
    progress: Arc<BlockProgress>,
}

#[derive(Default)]
struct BlockProgress(Mutex<Option<(usize, usize)>>);

#[derive(Clone, Default)]
struct ReplyExpectations(Arc<Mutex<HashMap<ReplyScope, ExpectedReply>>>);

pub(crate) struct ReplyReservation {
    expected: ReplyExpectations,
    scope: ReplyScope,
    block: Option<Arc<BlockProgress>>,
}

pub(crate) enum Outgoing {
    Control(WireControl),
    Signal {
        request: Arc<PreparedRequest>,
        state: Arc<CallState>,
        signal: CallSignal,
    },
    DocumentChild {
        request: Arc<PreparedRequest>,
        state: Arc<CallState>,
        parent_state: Arc<CallState>,
    },
    DocumentDecision {
        scope: ReplyScope,
        continuation: Box<WireContinuation>,
        state: Arc<CallState>,
        claimed: Arc<DecisionClaim>,
    },
    Operation {
        request: Arc<PreparedRequest>,
        state: Arc<CallState>,
    },
}

#[derive(Default)]
pub(crate) struct DecisionClaim(OnceLock<Option<StreamId>>);

pub(crate) struct PreparedRequest {
    scope: ReplyScope,
    control: WireControl,
    document: Option<Mutex<DocumentRead>>,
}

struct DocumentRead {
    phase: DocumentReadPhase,
    stop_claimed: bool,
    // Inbound identities are bounded by the eligible Walks and one terminal.
    streams: HashSet<StreamId>,
}

enum DocumentReadPhase {
    BeforeWalk,
    Waiting(u64),
    Deciding {
        ordinal: u64,
        decision: DocumentDecisionKind,
        claimed: Arc<DecisionClaim>,
    },
}

#[derive(Clone, Copy)]
enum DocumentDecisionKind {
    Allow,
    Stop,
    Engine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallSignal {
    Stop(StoppableCall),
    Settle(StoppableCall),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteReceipt {
    Hello(Epoch),
    Release(Epoch),
    Open(ReplyScope),
    OpenChild(ReplyScope, WireDocumentTurn, Option<StreamId>),
    Signal(ReplyScope, CallSignal),
    Decide(ReplyScope, u64, Option<StreamId>),
    Stopped(ReplyScope),
    ChildStopped(ReplyScope, WireDocumentTurn),
    DecideStopped(ReplyScope, u64),
}

type WriteOutcome = Result<WriteReceipt, Failure>;

struct Write {
    outgoing: Outgoing,
    completion: oneshot::Sender<WriteOutcome>,
}

#[derive(Clone)]
pub(crate) struct WorkerWriter(mpsc::Sender<Write>);

struct ReplyReader<'a, Input> {
    input: &'a mut Input,
    expected_replies: &'a ReplyExpectations,
    epoch: Epoch,
    block: Option<ActiveBlock>,
}

struct ActiveBlock {
    scope: ReplyScope,
    assembly: BlockAssembly,
    progress: Arc<BlockProgress>,
}

enum ExpectedFrame<'a> {
    Control,
    ControlChunk,
    BlockOrReply(&'a ReplyExpectations),
}

enum FrameReadError {
    Other(WorkerFailure),
    PayloadIo {
        kind: FrameKind,
        error: std::io::Error,
    },
}

#[cfg(test)]
mod tests;
