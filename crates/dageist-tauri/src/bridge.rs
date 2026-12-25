//! The bridge: the host's commands served over HTTP to a browser.
//!
//! A plain browser runs without Tauri, so the engine is out of its reach. The command
//! `dageist bridge [--port N]` serves the view's commands on the loopback address instead. It runs
//! as a server that is independent of a window and of Tauri. A browser preview then shows what the
//! application shows, and the application need not be built. The bridge is a development tool. Its
//! one access control is that it is local, so do not expose any of its commands further.
//!
//! # What it serves
//!
//! The bridge adds no behavior. It calls the plain function of each command, which the comment of
//! the crate describes, with the arguments that it decodes from the request. The bridge serves
//! each command that [`crate::commands`] registers, except `open_view_window`. A window belongs to
//! the application, so a browser opens a tab where the application opens a window. The tests hold
//! the served commands equal to the registered ones.
//!
//! The bridge keeps for as long as it runs what Tauri keeps as managed state. This state is the
//! sample gate that lets one command at a time generate the sample, the open table, the workspace
//! and the file dialogs. The platform runs a dialog on the main thread, so [`run`] serves
//! connections on other threads and leaves the main thread to the dialogs.
//!
//! The bridge finds the sample table in the cache folder of the application. It takes the folder
//! from the platform's cache folder and the identifier in `tauri.conf.json`, as Tauri does, and a
//! test holds the two equal. The browser and the application therefore share one sample. The
//! command line is read in [`crate::cli`]. The port is 7878 unless `--port` gives one, and
//! `--port 0` lets the system choose. The bridge prints
//! `dageist bridge listening on http://127.0.0.1:<port>` when it is ready.
//!
//! # The request and its answer
//!
//! A command is a `POST` to `/bridge/<command>`. The body is the arguments as a JSON object, by
//! their Tauri names, and `{}` for a command that takes none. An unknown field makes the
//! arguments invalid. A connection holds one request. The answers are:
//!
//! - `200`: the command's JSON. For `table_block`, the answer is the bytes of a
//!   [frame](crate::block) with the content type `application/vnd.dageist.block`.
//! - `400`: the request or its body is not a request or the command's arguments.
//! - `403`: the `Host` header is missing, or it is not `127.0.0.1` or `localhost` with the bridge's
//!   own port.
//! - `404`: the path is not `/bridge/<command>` of a command that the bridge serves.
//! - `405`: the method is not `POST`. The answer carries `Allow: POST`, and a preflight `OPTIONS`
//!   gets this answer.
//! - `408`: the request took too long. The `DEADLINES` and `READ_TIMEOUT` of this module set the
//!   limits.
//! - `413`: the head or the body is longer than the limits of [`http`].
//! - `415`: the content type is not `application/json`. A parameter such as `charset` is allowed.
//! - `422`: the command failed.
//! - `501`: the body has a transfer encoding, which the bridge does not take.
//!
//! Each other answer carries the error view of a failed command,
//! `{ "kind": string, "message": string }`. For a refusal that the bridge makes itself, the `kind`
//! is `failed`. Every answer has `Cache-Control: no-store`, `X-Content-Type-Options: nosniff` and
//! `Connection: close`. No answer has an `Access-Control` header.
//!
//! The bridge reads the request first, which can end in `400`, `408`, `413` or `501`. Then it
//! checks, in this order, the `Host` (`403`), the command (`404`), the method (`405`), the content
//! type (`415`) and the arguments (`400`). A command runs after all of these checks pass. The
//! bridge closes the connection of a client that is too slow to take the answer.
//!
//! # Why a page on another site cannot drive it
//!
//! The bridge listens on `127.0.0.1`. It closes in silence the connection of a peer outside the
//! loopback range. A web page on another site in the same browser can still send requests to that
//! address. Three measures stop such a page:
//!
//! - The bridge requires the `Host` to name its own loopback address and port. A name that another
//!   site points at `127.0.0.1` fails this check.
//! - The bridge requires the content type `application/json` for a body. A page on another site
//!   needs a preflight to send this type, and the bridge answers a preflight with `405`.
//! - The bridge leaves the cross-origin headers out of every answer, which keeps the answers
//!   unreadable to a page on another site.
//!
//! The development server of Vite and `vite preview` forward `/bridge` to the bridge, so the view
//! calls its own origin. The forwarded request carries the bridge's own `Host`, or the bridge will
//! refuse it. Behind Vite, the `Host` check therefore cannot tell one page from another.
//! `ui/apps/desktop/vite.config.ts` holds the settings that protect that path and the reason for
//! each. The view reaches the bridge through `ui/packages/host/src/bridge.ts`, and the shell uses
//! it when Tauri is absent.

mod http;
#[cfg(test)]
pub(crate) mod tests;

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::block::CONTENT_TYPE;
use crate::catalogue::english_catalogue;
use crate::dialog::{Dialogs, Purpose, serve_dialogs};
use crate::document::{EditRequest, document_state_view, edit_view};
use crate::failure::ErrorView;
use crate::graph::workspace::Workspace;
use crate::graph::{
    BoundsView, GraphEditRequest, edit_graph_view, graph_view, open_workspace_view, set_bounds_view,
};
use crate::identity::identity_view;
use crate::node::{node_view, rows_view};
use crate::offers::{
    AfterRequest, ArgumentRequest, CandidateRequest, ChosenOptionRequest, ContextPositionRequest,
    LiteralTargetRequest, fits_answer, offers_answer, options_view, readings_answer,
    step_entries_view, wraps_answer,
};
use crate::sample_table::open_table::OpenTable;
use crate::sample_table::{
    Sample, SampleGate, sample_result_view, sample_working_window_view, table_block_bytes,
};
use http::{ReadError, Request, Response, Status};

/// The path every command is under.
const COMMAND_PATH: &str = "/bridge/";
/// The content type the arguments of a command must be sent as.
const JSON: &str = "application/json";
/// How long a client may take between the bytes of a request.
const READ_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a client may take to take a part of an answer.
const WRITE_TIMEOUT: Duration = Duration::from_secs(60);
/// How long each part of one connection may take in all, so that a client that sends or takes
/// a byte before every timeout cannot hold its thread for as long as it likes.
const DEADLINES: Deadlines = Deadlines {
    request: Duration::from_secs(30),
    response: Duration::from_secs(60),
    drain: Duration::from_secs(5),
};
/// The most a client may still send after it was answered, which is read and dropped so that the
/// answer is not lost to a reset of the connection.
const MAX_DRAIN_BYTES: u64 = 1024 * 1024;

/// What the commands keep between calls, which the Tauri commands keep as managed state.
#[derive(Debug)]
pub struct Session {
    sample: Sample,
    gate: SampleGate,
    open: OpenTable,
    workspace: Workspace,
    dialogs: Dialogs,
}

impl Session {
    /// A session with no table open, over the sample table `sample` and the graph `workspace`,
    /// whose file dialogs are run by `dialogs`.
    pub fn new(sample: Sample, workspace: Workspace, dialogs: Dialogs) -> Self {
        Self {
            sample,
            gate: SampleGate::default(),
            open: workspace.open_table(),
            workspace,
            dialogs,
        }
    }
}

/// The arguments of a command that takes none: an empty object.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArguments {}

/// The arguments of a command on one transform: its id.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeArguments {
    node: String,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct EditArguments {
    node: String,
    revision: u64,
    edits: Vec<EditRequest>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RowsArguments {
    node: String,
    revision: u64,
    step: String,
    limit: usize,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct GraphEditArguments {
    revision: u64,
    edit: GraphEditRequest,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BoundsArguments {
    revision: u64,
    node: String,
    bounds: BoundsView,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ChooseArguments {
    purpose: Purpose,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct FolderArguments {
    folder: String,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct OffersArguments {
    #[serde(rename = "contextPositions")]
    context_positions: Vec<ContextPositionRequest>,
    after: AfterRequest,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct FitsArguments {
    #[serde(rename = "rootContextPositions")]
    root_context_positions: Option<Vec<ContextPositionRequest>>,
    argument: Option<ArgumentRequest>,
    candidates: Vec<CandidateRequest>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadLiteralArguments {
    text: String,
    target: LiteralTargetRequest,
    #[serde(rename = "rootContextPositions")]
    root_context_positions: Option<Vec<ContextPositionRequest>>,
    argument: Option<ArgumentRequest>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct OptionsArguments {
    entry: String,
    chosen: Vec<ChosenOptionRequest>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct StepEntriesArguments {
    columns: Vec<String>,
    tables: Vec<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkingWindowArguments {
    keys: u32,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockArguments {
    offset: usize,
    length: usize,
    columns: Vec<String>,
}

/// Why a command did not answer.
enum Failure {
    /// The body is not the command's arguments.
    Arguments(String),
    /// The command ran and failed.
    Refused(ErrorView),
}

impl From<ErrorView> for Failure {
    fn from(error: ErrorView) -> Self {
        Self::Refused(error)
    }
}

/// What a command answered with.
enum Answer {
    Json(Vec<u8>),
    Block(Vec<u8>),
}

/// Reads `body` as the arguments `A` of a command.
fn arguments<A: DeserializeOwned>(body: &[u8]) -> Result<A, Failure> {
    serde_json::from_slice(body)
        .map_err(|error| Failure::Arguments(format!("the arguments are not valid: {error}")))
}

/// Answers with `view` as JSON.
fn json(view: &impl Serialize) -> Result<Answer, Failure> {
    serde_json::to_vec(view)
        .map(Answer::Json)
        .map_err(|error| ErrorView::new(format!("writing the answer: {error}")).into())
}

/// A command of the view the bridge serves. A window command is the application's own, so
/// the bridge has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    CoreIdentity,
    OperationCatalogue,
    Graph,
    RetryEngine,
    EngineMemory,
    EditGraph,
    SetNodeBounds,
    OpenWorkspace,
    ChooseFile,
    ChooseFolder,
    NodeInputs,
    NodeDocument,
    EditDocument,
    RowsAfterStep,
    OffersAt,
    WrapsAt,
    CandidateFits,
    ReadLiteral,
    OptionOffers,
    StepEntries,
    OpenSampleWorkingWindow,
    OpenSampleResult,
    TableBlock,
}

impl Command {
    /// Every command the bridge serves.
    const ALL: [Self; 23] = [
        Self::CoreIdentity,
        Self::OperationCatalogue,
        Self::Graph,
        Self::RetryEngine,
        Self::EngineMemory,
        Self::EditGraph,
        Self::SetNodeBounds,
        Self::OpenWorkspace,
        Self::ChooseFile,
        Self::ChooseFolder,
        Self::NodeInputs,
        Self::NodeDocument,
        Self::EditDocument,
        Self::RowsAfterStep,
        Self::OffersAt,
        Self::WrapsAt,
        Self::CandidateFits,
        Self::ReadLiteral,
        Self::OptionOffers,
        Self::StepEntries,
        Self::OpenSampleWorkingWindow,
        Self::OpenSampleResult,
        Self::TableBlock,
    ];

    /// The name Tauri registers the command under, and the view invokes it by.
    const fn name(self) -> &'static str {
        match self {
            Self::CoreIdentity => "core_identity",
            Self::OperationCatalogue => "operation_catalogue",
            Self::Graph => "graph",
            Self::RetryEngine => "retry_engine",
            Self::EngineMemory => "engine_memory",
            Self::EditGraph => "edit_graph",
            Self::SetNodeBounds => "set_node_bounds",
            Self::OpenWorkspace => "open_workspace",
            Self::ChooseFile => "choose_file",
            Self::ChooseFolder => "choose_folder",
            Self::NodeInputs => "node_inputs",
            Self::NodeDocument => "node_document",
            Self::EditDocument => "edit_document",
            Self::RowsAfterStep => "rows_after_step",
            Self::OffersAt => "offers_at",
            Self::WrapsAt => "wraps_at",
            Self::CandidateFits => "candidate_fits",
            Self::ReadLiteral => "read_literal",
            Self::OptionOffers => "option_offers",
            Self::StepEntries => "step_entries",
            Self::OpenSampleWorkingWindow => "open_sample_working_window",
            Self::OpenSampleResult => "open_sample_result",
            Self::TableBlock => "table_block",
        }
    }

    /// The command called `name`, by the name Tauri registers it under.
    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|command| command.name() == name)
    }

    /// Runs the command on `arguments`, the JSON the view sent, through the shared command code.
    fn run(self, session: &Session, body: &[u8]) -> Result<Answer, Failure> {
        match self {
            Self::CoreIdentity => {
                arguments::<NoArguments>(body)?;
                json(&identity_view())
            }
            Self::OperationCatalogue => {
                arguments::<NoArguments>(body)?;
                json(&english_catalogue()?)
            }
            Self::Graph => {
                arguments::<NoArguments>(body)?;
                json(&graph_view(&session.workspace)?)
            }
            Self::RetryEngine => {
                arguments::<NoArguments>(body)?;
                crate::startup::retry_engine_view(session.workspace.supervised_engine()?)?;
                json(&())
            }
            Self::EngineMemory => {
                arguments::<NoArguments>(body)?;
                json(&crate::memory::engine_memory_view(&session.workspace)?)
            }
            Self::EditGraph => {
                let GraphEditArguments { revision, edit } = arguments(body)?;
                json(&edit_graph_view(&session.workspace, revision, &edit)?)
            }
            Self::SetNodeBounds => {
                let BoundsArguments {
                    revision,
                    node,
                    bounds,
                } = arguments(body)?;
                json(&set_bounds_view(
                    &session.workspace,
                    revision,
                    &node,
                    bounds,
                )?)
            }
            Self::OpenWorkspace => {
                let FolderArguments { folder } = arguments(body)?;
                json(&open_workspace_view(&session.workspace, &folder)?)
            }
            Self::ChooseFile => {
                let ChooseArguments { purpose } = arguments(body)?;
                json(&session.dialogs.choose(purpose))
            }
            Self::ChooseFolder => {
                arguments::<NoArguments>(body)?;
                json(&session.dialogs.choose_folder())
            }
            Self::NodeInputs => {
                let NodeArguments { node } = arguments(body)?;
                json(&node_view(&session.workspace, &node)?)
            }
            Self::NodeDocument => {
                let NodeArguments { node } = arguments(body)?;
                json(&document_state_view(&session.workspace, &node)?)
            }
            Self::EditDocument => {
                let EditArguments {
                    node,
                    revision,
                    edits,
                } = arguments(body)?;
                json(&edit_view(&session.workspace, &node, revision, &edits)?)
            }
            Self::RowsAfterStep => {
                let RowsArguments {
                    node,
                    revision,
                    step,
                    limit,
                } = arguments(body)?;
                json(&rows_view(
                    &session.workspace,
                    &node,
                    revision,
                    &step,
                    limit,
                )?)
            }
            Self::OffersAt => {
                let OffersArguments {
                    context_positions: positions,
                    after,
                } = arguments(body)?;
                json(&offers_answer(&session.workspace, &positions, after)?)
            }
            Self::WrapsAt => {
                let OffersArguments {
                    context_positions: positions,
                    after,
                } = arguments(body)?;
                json(&wraps_answer(&session.workspace, &positions, after)?)
            }
            Self::CandidateFits => {
                let FitsArguments {
                    root_context_positions,
                    argument,
                    candidates,
                } = arguments(body)?;
                json(&fits_answer(
                    &session.workspace,
                    root_context_positions.as_deref(),
                    argument.as_ref(),
                    &candidates,
                )?)
            }
            Self::ReadLiteral => {
                let ReadLiteralArguments {
                    text: entered,
                    target,
                    root_context_positions,
                    argument,
                } = arguments(body)?;
                json(&readings_answer(
                    &session.workspace,
                    &entered,
                    target,
                    root_context_positions.as_deref(),
                    argument.as_ref(),
                )?)
            }
            Self::OptionOffers => {
                let OptionsArguments { entry, chosen } = arguments(body)?;
                json(&options_view(&entry, &chosen)?)
            }
            Self::StepEntries => {
                let StepEntriesArguments { columns, tables } = arguments(body)?;
                json(&step_entries_view(&columns, &tables))
            }
            Self::OpenSampleWorkingWindow => {
                let WorkingWindowArguments { keys } = arguments(body)?;
                json(&sample_working_window_view(
                    session.workspace.engine(),
                    &session.gate,
                    &session.open,
                    &session.sample,
                    keys,
                )?)
            }
            Self::OpenSampleResult => {
                arguments::<NoArguments>(body)?;
                json(&sample_result_view(
                    session.workspace.engine(),
                    &session.gate,
                    &session.open,
                    &session.sample,
                )?)
            }
            Self::TableBlock => {
                let BlockArguments {
                    offset,
                    length,
                    columns,
                } = arguments(body)?;
                Ok(Answer::Block(table_block_bytes(
                    session.workspace.engine(),
                    &session.open,
                    offset,
                    length,
                    &columns,
                )?))
            }
        }
    }
}

/// A response of `status` that carries `error` as a command's error is carried.
fn failure(status: Status, error: &ErrorView) -> Response {
    let body = serde_json::to_vec(error)
        .unwrap_or_else(|_unwritable| br#"{"kind":"failed","message":"refused"}"#.to_vec());
    Response::new(status, JSON, body)
}

/// A response that says why the request was refused, in the shape of a command's error.
fn refusal(status: Status, message: &str) -> Response {
    failure(status, &ErrorView::new(message))
}

/// Whether a connection from `peer` may be served: only a loopback peer may.
fn admits(peer: IpAddr) -> bool {
    peer.is_loopback()
}

/// Whether the content type says the body is JSON, whatever parameters follow it.
fn is_json(content_type: Option<&str>) -> bool {
    content_type
        .and_then(|value| value.split(';').next())
        .is_some_and(|media| media.trim().eq_ignore_ascii_case(JSON))
}

/// The bridge: a session and the port its requests must name.
#[derive(Debug)]
pub struct Bridge {
    port: u16,
    session: Session,
}

impl Bridge {
    /// A bridge that serves on `port` and keeps `session`. Only a request whose `Host` is the
    /// loopback address or `localhost` with this port is served.
    pub const fn new(port: u16, session: Session) -> Self {
        Self { port, session }
    }

    /// Whether `host`, a request's `Host` header, names this bridge's own loopback address and
    /// port. A page on another site reaches the bridge under its own name, which this refuses,
    /// even when that name resolves to the loopback address.
    fn is_own_host(&self, host: Option<&str>) -> bool {
        let Some((name, port)) = host.and_then(|host| host.rsplit_once(':')) else {
            return false;
        };
        port == self.port.to_string()
            && (name == Ipv4Addr::LOCALHOST.to_string() || name.eq_ignore_ascii_case("localhost"))
    }

    /// Answers `request`: refuses what is not a command of the bridge, and otherwise runs the
    /// command it names.
    pub fn handle(&self, request: &Request) -> Response {
        if !self.is_own_host(request.header("host")) {
            return refusal(
                Status::Forbidden,
                "the Host header is not the bridge's own loopback address and port",
            );
        }
        let Some(name) = request.target.strip_prefix(COMMAND_PATH) else {
            return refusal(Status::NotFound, "the path names no command");
        };
        let Some(command) = Command::named(name) else {
            return refusal(Status::NotFound, &format!("unknown command `{name}`"));
        };
        if request.method != "POST" {
            return refusal(Status::MethodNotAllowed, "a command is a POST").allowing("POST");
        }
        if !is_json(request.header("content-type")) {
            return refusal(
                Status::UnsupportedMediaType,
                "the body must be sent as application/json",
            );
        }
        match command.run(&self.session, &request.body) {
            Ok(Answer::Json(body)) => Response::new(Status::Ok, JSON, body),
            Ok(Answer::Block(body)) => Response::new(Status::Ok, CONTENT_TYPE, body),
            Err(Failure::Arguments(message)) => refusal(Status::BadRequest, &message),
            Err(Failure::Refused(error)) => failure(Status::Unprocessable, &error),
        }
    }

    /// Reads one request from `reader`, answers it on `writer` and has nothing more to say. A
    /// connection that sends nothing, or breaks, gets no answer.
    ///
    /// # Errors
    ///
    /// Returns the writer's error.
    pub fn exchange(&self, reader: &mut impl BufRead, writer: &mut impl Write) -> io::Result<()> {
        let response = match http::read_request(reader) {
            Ok(request) => self.handle(&request),
            Err(ReadError::Closed | ReadError::Io) => return Ok(()),
            Err(ReadError::Malformed(reason)) => refusal(Status::BadRequest, reason),
            Err(ReadError::HeadTooLarge) => {
                refusal(Status::PayloadTooLarge, "the request's head is too long")
            }
            Err(ReadError::BodyTooLarge) => {
                refusal(Status::PayloadTooLarge, "the request's body is too long")
            }
            Err(ReadError::Unsupported(what)) => refusal(
                Status::NotImplemented,
                &format!("the bridge takes no {what}"),
            ),
            Err(ReadError::TimedOut) => refusal(
                Status::RequestTimeout,
                "the request took too long to arrive",
            ),
        };
        response.write_to(writer)
    }
}

/// Listens on the loopback address and `port`; port 0 lets the system choose.
///
/// # Errors
///
/// Returns why the port cannot be listened on, such as being in use.
pub fn bind(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))
}

/// How long each part of a connection may take in all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Deadlines {
    /// Reading the whole request, its head and its body, from the first byte asked for.
    request: Duration,
    /// Writing the whole answer, from its first byte. The command that makes the answer takes
    /// as long as it takes and is not counted.
    response: Duration,
    /// Reading what the client still sends after it was answered.
    drain: Duration,
}

/// A connection that gives up at a deadline: each read and write waits for the time that is left,
/// at most a timeout, and fails with `TimedOut` once none is.
struct Bounded<'a> {
    stream: &'a TcpStream,
    within: Duration,
    /// When the time is up; it is set at the first read or write.
    deadline: Option<Instant>,
}

impl<'a> Bounded<'a> {
    const fn new(stream: &'a TcpStream, within: Duration) -> Self {
        Self {
            stream,
            within,
            deadline: None,
        }
    }

    /// The time that is left, or the error that says it is up.
    fn left(&mut self) -> io::Result<Duration> {
        let within = self.within;
        let deadline = *self.deadline.get_or_insert_with(|| Instant::now() + within);
        deadline
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "the connection's time is up"))
    }
}

impl Read for Bounded<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.left()?;
        self.stream.set_read_timeout(Some(left.min(READ_TIMEOUT)))?;
        let mut stream = self.stream;
        stream.read(buffer)
    }
}

impl Write for Bounded<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let left = self.left()?;
        self.stream
            .set_write_timeout(Some(left.min(WRITE_TIMEOUT)))?;
        let mut stream = self.stream;
        stream.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut stream = self.stream;
        stream.flush()
    }
}

/// Serves one connection: one request, one answer, then closes. A peer that is not loopback is
/// closed on without a word. A client that is too slow for `deadlines` is answered `408`, or
/// closed on when it takes the answer too slowly.
fn serve_connection(stream: &TcpStream, bridge: &Bridge, deadlines: Deadlines) -> io::Result<()> {
    if !stream.peer_addr().is_ok_and(|peer| admits(peer.ip())) {
        return Ok(());
    }
    let mut reader = BufReader::new(Bounded::new(stream, deadlines.request));
    let mut writer = Bounded::new(stream, deadlines.response);
    bridge.exchange(&mut reader, &mut writer)?;
    stream.shutdown(Shutdown::Write)?;
    // What the client still sends is read and dropped: closing on unread bytes resets the
    // connection, and the client could lose the answer, which is what refuses a body that is
    // too large without reading it. A client that sends more than that, or is too slow, is
    // closed on, as it was told what it needs to know.
    let _ = io::copy(
        &mut Bounded::new(stream, deadlines.drain).take(MAX_DRAIN_BYTES),
        &mut io::sink(),
    );
    Ok(())
}

/// Serves connections on `listener` for as long as the process runs, each on a thread of its own.
///
/// # Errors
///
/// Returns the error that stopped the listener accepting.
pub fn serve(listener: &TcpListener, bridge: Bridge) -> io::Result<()> {
    let bridge = Arc::new(bridge);
    loop {
        let stream = match listener.accept() {
            Ok((stream, _peer)) => stream,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::ConnectionAborted | io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(error) => return Err(error),
        };
        let bridge = Arc::clone(&bridge);
        // A connection that cannot get a thread is closed; the client asks again.
        let _ = thread::Builder::new()
            .name("bridge-connection".to_owned())
            .spawn(move || {
                // A connection that breaks has no one left to tell.
                let _ = serve_connection(&stream, &bridge, DEADLINES);
            });
    }
}

/// Runs the bridge for the application whose Tauri identifier is `identifier`, over the sample
/// table kept in that application's cache and the graph `workspace`, until the process is
/// stopped. Prints the address it listens on.
///
/// The bridge leaves its workspace open when the process stops. The workspace will then pack after
/// every [`Options::pack_every`](dageist::workspace::Options::pack_every) commits, 100 by default.
///
/// The bridge serves its connections from other threads, and this thread runs the file dialogs
/// they ask for, because the platform runs a dialog on the main thread.
///
/// # Errors
///
/// Returns why the bridge cannot start or stops.
pub fn run(port: u16, identifier: &str, workspace: Workspace) -> io::Result<()> {
    let cache = crate::folders::application_cache(identifier).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "the platform's cache folder is not known",
        )
    })?;
    let listener = bind(port)?;
    let address = listener.local_addr()?;
    println!("dageist bridge listening on http://{address}");
    let (requests, asked) = mpsc::channel();
    let session = Session::new(Sample::in_cache(&cache), workspace, Dialogs::to(requests));
    let server = thread::Builder::new()
        .name("bridge".to_owned())
        .spawn(move || serve(&listener, Bridge::new(address.port(), session)))?;
    serve_dialogs(&asked);
    server
        .join()
        .unwrap_or_else(|_| Err(io::Error::other("the bridge's thread panicked")))
}
