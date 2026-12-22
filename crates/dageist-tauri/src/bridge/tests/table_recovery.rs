//! A controlled worker exits at an admitted block or holds an old block across a new selection.

use dageist_engine_contract::{SampleTables, StoredTables};
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::num::NonZeroU64;
use std::path::Path;
use std::sync::Arc;

use dageist_engine_client::{EngineClient, WorkerLaunch};
use dageist_engine_contract::wire::{
    BuildIdentity, Capability, ChunkAddress, ControlBody, Epoch, FRAME_HEADER_LEN, FrameHeader,
    HandleKind, PROTOCOL_VERSION, RequestId, StreamId, Welcome, WireBlockStream, WireChunk,
    WireControl, WireFrame, WireHandle, WireOperation, WireReply, WireResult, WireTableMetadata,
    WireTableRef,
};
use dageist_engine_contract::{
    Block, EnvironmentChange, ParquetTable, RequestContext, Table, TableRef, TimeZonePolicy,
};

use super::*;

const PEER_ENV: &str = "DAGEIST_TEST_TABLE_RECOVERY_PEER";
const PEER_TEST: &str = "bridge::tests::table_recovery::a_controlled_sample_table_worker";
const KEYS: u32 = 10;
const OFFSET: usize = 3;
const LENGTH: usize = 5;
const COLUMNS: [&str; 2] = ["document_id", "timestamp"];

#[cfg(unix)]
fn peer_command(root: &Path) -> (PathBuf, Vec<OsString>, Vec<EnvironmentChange>) {
    (
        PathBuf::from("/bin/sh"),
        vec![
            "-c".into(),
            format!(r#"root="$1"; shift; {PEER_ENV}="$root" exec "$@" 3>&1 1>&2"#).into(),
            "table-recovery-peer".into(),
            root.as_os_str().to_owned(),
            std::env::current_exe().unwrap().into_os_string(),
            "--exact".into(),
            PEER_TEST.into(),
            "--ignored".into(),
            "--nocapture".into(),
        ],
        Vec::new(),
    )
}

#[cfg(windows)]
const PEER_PIPE: &str = "DAGEIST_TEST_TABLE_RECOVERY_PIPE";

#[cfg(windows)]
fn peer_command(root: &Path) -> (PathBuf, Vec<OsString>, Vec<EnvironmentChange>) {
    // The peer inherits the request pipe as stdin. Send its libtest stdout to the
    // supervisor's diagnostics and relay only named-pipe bytes to protocol stdout.
    const RELAY: &str = r"
$ErrorActionPreference = 'Stop'
$env:DAGEIST_TEST_TABLE_RECOVERY_PIPE = 'dageist-table-recovery-' + [Guid]::NewGuid().ToString('N')
$pipe = [IO.Pipes.NamedPipeServerStream]::new(
    $env:DAGEIST_TEST_TABLE_RECOVERY_PIPE, 'In', 1, 'Byte', 'Asynchronous')
$owner = [IO.Pipes.NamedPipeServerStream]::new(
    ($env:DAGEIST_TEST_TABLE_RECOVERY_PIPE + '-owner'), 'Out', 1, 'Byte', 'Asynchronous')
$start = [Diagnostics.ProcessStartInfo]::new()
$start.FileName = $env:DAGEIST_TEST_TABLE_RECOVERY_EXE
$start.Arguments = '--exact ' + $env:DAGEIST_TEST_TABLE_RECOVERY_CASE + ' --ignored --nocapture'
$start.UseShellExecute = $false
$start.RedirectStandardOutput = $true
$peer = [Diagnostics.Process]::Start($start)
try {
    $diagnostics = $peer.StandardOutput.BaseStream.CopyToAsync([Console]::OpenStandardError())
    $connections = [Threading.Tasks.Task[]] @($pipe.WaitForConnectionAsync(), $owner.WaitForConnectionAsync())
    if (![Threading.Tasks.Task]::WaitAll($connections, 8000)) { throw 'The table recovery peer did not connect' }
    $protocol = $pipe.CopyToAsync([Console]::OpenStandardOutput())
    if (!$protocol.Wait(120000)) { throw 'The table recovery protocol did not finish' }
    if (!$peer.WaitForExit(8000)) { throw 'The table recovery peer did not exit' }
    if (!$diagnostics.Wait(8000)) { throw 'The table recovery diagnostics did not finish' }
    exit $peer.ExitCode
} finally {
    $owner.Dispose()
    $pipe.Dispose()
    if (!$peer.WaitForExit(8000)) {
        try { $peer.Kill() } catch { if (!$peer.HasExited) { throw } }
        if (!$peer.WaitForExit(8000)) { throw 'The table recovery peer could not be reaped' }
    }
    $peer.Dispose()
}
";
    let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("the Windows system root"));
    (
        windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
        [
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            RELAY,
        ]
        .into_iter()
        .map(OsString::from)
        .collect(),
        vec![
            EnvironmentChange::Set {
                name: PEER_ENV.into(),
                value: root.as_os_str().to_owned(),
            },
            EnvironmentChange::Set {
                name: "DAGEIST_TEST_TABLE_RECOVERY_EXE".into(),
                value: std::env::current_exe().unwrap().into_os_string(),
            },
            EnvironmentChange::Set {
                name: "DAGEIST_TEST_TABLE_RECOVERY_CASE".into(),
                value: PEER_TEST.into(),
            },
        ],
    )
}

#[cfg(windows)]
fn windows_peer_output() -> std::fs::File {
    let mut path = OsString::from(r"\\.\pipe\");
    path.push(std::env::var_os(PEER_PIPE).expect("the relay's named pipe"));
    let mut owner_path = path.clone();
    owner_path.push("-owner");
    let mut owner = std::fs::File::open(owner_path).expect("the relay's ownership pipe");
    // This isolated test process must exit when the relay dies, even during native work.
    // Keep the blocking read on a separate pipe so it cannot hold up protocol writes.
    std::thread::Builder::new()
        .name("table recovery relay owner".into())
        .spawn(move || {
            let _ = owner.read(&mut [0]);
            std::process::exit(1);
        })
        .expect("the relay ownership monitor");
    OpenOptions::new().write(true).open(path).unwrap()
}

fn fixture(mode: &str) -> (SampleFolder, Arc<EngineClient>, Bridge) {
    let folder = SampleFolder::new(mode);
    fs::create_dir(&folder.path).expect("the owned fixture root");
    fs::write(folder.path.join("scenario"), mode).unwrap();
    let data = folder.path.join("documents");
    crate::test_support::fixture_engine()
        .generate_sample(
            &RequestContext::within(std::time::Duration::from_secs(60)),
            &data,
            SMALL,
        )
        .expect("a small completed sample");
    let (executable, arguments, environment) = peer_command(&folder.path);
    let worker = Arc::new(
        EngineClient::new(WorkerLaunch {
            executable,
            arguments,
            environment,
            spill_root: folder.path.join("spill"),
            compatibility: dageist_catalog::compatibility_digest(),
            time_zone_policy: TimeZonePolicy::Validate,
        })
        .expect("the supervisor"),
    );
    let workspace =
        Workspace::sample_with_worker(&folder.path.join("workspace"), 1, worker.clone())
            .expect("a test workspace using the selected worker");
    let bridge = Bridge::new(
        PORT,
        Session::new(Sample::new(data, SMALL), workspace, Dialogs::none()),
    );
    (folder, worker, bridge)
}

fn block(bridge: &Bridge) -> Reply {
    call(
        bridge,
        "table_block",
        &json!({ "offset": OFFSET, "length": LENGTH, "columns": COLUMNS }),
    )
}

fn block_reply(reply: &Reply) -> (Value, &[u8]) {
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.header("content-type"),
        Some("application/vnd.dageist.block"),
    );
    let (view, arrow) = split_block(&reply.body);
    assert_eq!(view["numbers"], json!(["4", "5", "6", "7", "8"]));
    assert_eq!(&arrow[..4], &[0xff; 4]);
    (view, arrow)
}

fn wait_for(path: &Path) {
    let limit = Instant::now() + Duration::from_secs(8);
    while !path.is_file() {
        assert!(Instant::now() < limit, "the peer did not reach {path:?}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn launches(path: &Path) -> Vec<String> {
    fs::read_to_string(path.join("launches"))
        .expect("negotiated workers")
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_block_from_a_replaced_table_does_not_become_a_successful_response() {
    let (folder, worker, bridge) = fixture("change-selection");
    assert_eq!(
        call(
            &bridge,
            "open_sample_working_window",
            &json!({ "keys": KEYS })
        )
        .status,
        200
    );

    thread::scope(|scope| {
        let old = scope.spawn(|| block(&bridge));
        wait_for(&folder.path.join("old-block-admitted"));
        assert_eq!(call(&bridge, "open_sample_result", &json!({})).status, 200);
        fs::write(folder.path.join("new-table-selected"), []).unwrap();
        let old = old.join().unwrap();
        assert_eq!(old.status, 422, "a complete old block must be discarded");
        assert_eq!(old.json()["kind"], "stale");
    });

    block_reply(&block(&bridge));
    worker.shutdown().unwrap();
    assert_eq!(launches(&folder.path).len(), 1);
}

#[test]
fn a_block_from_a_retired_epoch_does_not_become_a_successful_response() {
    let (folder, worker, bridge) = fixture("retire-before-publication");
    assert_eq!(
        call(
            &bridge,
            "open_sample_working_window",
            &json!({ "keys": KEYS })
        )
        .status,
        200
    );
    let original = block(&bridge);
    let (_, original_arrow) = block_reply(&original);
    let initial = launches(&folder.path);
    assert_eq!(initial.len(), 1);

    let owned = worker.clone();
    let directory = folder.path.clone();
    crate::sample_table::before_next_block_publication(move || {
        // The preceding Block already returned all Arrow bytes. Retire its generation at
        // another exact admitted operation, then complete the explicit retry handshake.
        fs::write(directory.join("retire-on-open"), []).unwrap();
        owned
            .open_parquet(
                &RequestContext::within(std::time::Duration::from_secs(60)),
                &directory.join("documents"),
            )
            .expect_err("the prior epoch exits at an admitted open");
        owned
            .retry(&RequestContext::within(std::time::Duration::from_secs(60)))
            .expect("the next epoch is ready");
    });
    let retired = block(&bridge);
    let current = launches(&folder.path);
    assert_eq!(current.len(), 2);
    assert_eq!(current[0], initial[0]);
    assert_ne!(current[0], current[1]);
    assert_eq!(
        retired.status, 422,
        "the fully framed old block must be discarded"
    );
    assert_eq!(retired.json()["kind"], "engineStopped");
    assert_eq!(block_reply(&block(&bridge)).1, original_arrow);
    worker.shutdown().unwrap();
    assert_eq!(launches(&folder.path), current);
}

fn recovered_table_matches_selection(mode: &str, selection: &str, arguments: &Value) {
    let (folder, worker, bridge) = fixture(mode);
    assert_eq!(call(&bridge, selection, arguments).status, 200);
    let original = block(&bridge);
    let (_, original_arrow) = block_reply(&original);
    let initial = launches(&folder.path);
    assert_eq!(initial.len(), 1);

    fs::write(folder.path.join("retire-on-block"), []).unwrap();
    for _ in 0..2 {
        let stopped = block(&bridge);
        assert_eq!(stopped.status, 422);
        assert_eq!(stopped.json()["kind"], "engineStopped");
        assert_eq!(
            launches(&folder.path),
            initial,
            "a table read cannot spawn after a failure"
        );
    }

    // An ordinary unrelated demand can ask for the allowed automatic replacement. It also
    // exits at its first operation, before proving itself, so the supervisor latches failure.
    worker
        .open_parquet(
            &RequestContext::within(std::time::Duration::from_secs(60)),
            &folder.path.join("documents"),
        )
        .expect_err("the automatic replacement also exits");
    let failed = launches(&folder.path);
    assert_eq!(failed.len(), 2);
    assert_eq!(failed[0], initial[0]);
    let stopped = block(&bridge);
    assert_eq!(stopped.status, 422);
    assert_eq!(stopped.json()["kind"], "engineStopped");
    assert_eq!(
        launches(&folder.path),
        failed,
        "the latch prevents a third launch"
    );

    assert_eq!(call(&bridge, "retry_engine", &json!({})).status, 200);
    let recovered = block(&bridge);
    assert_eq!(
        recovered.status, 200,
        "a block after explicit retry needs a fresh grant"
    );
    let (_, recovered_arrow) = block_reply(&recovered);
    assert_eq!(
        recovered_arrow, original_arrow,
        "same selection and real Arrow rows"
    );
    // A second block can use the first recovered grant. The peer admits only one reopen.
    assert_eq!(block_reply(&block(&bridge)).1, original_arrow);
    worker.shutdown().unwrap();
    let all = launches(&folder.path);
    assert_eq!(all.len(), 3);
    assert_eq!(all[..2], failed);
    assert_ne!(all[2], all[1]);
}

#[test]
fn a_working_window_reopens_with_the_same_keys_after_explicit_retry() {
    recovered_table_matches_selection(
        "retry-window",
        "open_sample_working_window",
        &json!({ "keys": KEYS }),
    );
}

#[test]
fn a_stored_sample_reopens_with_the_same_rows_after_explicit_retry() {
    recovered_table_matches_selection("retry-stored", "open_sample_result", &json!({}));
}

enum Resource {
    WorkingWindow(Table),
    Stored(ParquetTable),
}

impl Resource {
    fn table_ref(&self) -> TableRef<'_> {
        match self {
            Self::WorkingWindow(table) => TableRef::WorkingWindow(table),
            Self::Stored(table) => TableRef::Stored(table),
        }
    }
}

fn read_control(input: &mut impl Read) -> Option<WireControl> {
    let mut bytes = [0; FRAME_HEADER_LEN];
    if input.read(&mut bytes[..1]).expect("read control") == 0 {
        return None;
    }
    input.read_exact(&mut bytes[1..]).unwrap();
    let header = FrameHeader::decode(bytes).unwrap();
    let mut payload = vec![0; header.payload_len()];
    input.read_exact(&mut payload).unwrap();
    Some(WireControl::decode(&header.finish(payload).unwrap()).unwrap())
}

fn frame_out(output: &mut impl Write, frame: &WireFrame) {
    output.write_all(&frame.header().encode()).unwrap();
    output.write_all(frame.payload()).unwrap();
    output.flush().unwrap();
}

fn control_out(output: &mut impl Write, epoch: Epoch, id: Option<RequestId>, body: ControlBody) {
    let control = WireControl::new(epoch, id, body).unwrap().encode().unwrap();
    frame_out(output, &control);
}

fn send_block(output: &mut impl Write, epoch: Epoch, id: RequestId, block: &Block) {
    let stream = StreamId::new(id.get()).unwrap();
    control_out(
        output,
        epoch,
        Some(id),
        ControlBody::Reply(WireReply::Block(WireResult::Value(WireBlockStream::new(
            stream,
            u64::try_from(block.ipc().len()).unwrap(),
            block.rows(),
            block.columns(),
            Duration::ZERO,
        )))),
    );
    let address = ChunkAddress::new(epoch, id, stream, 0);
    frame_out(output, &WireChunk::encode(address, block.ipc()).unwrap());
}

fn find_table(table: WireTableRef, resources: &HashMap<WireHandle, Resource>) -> TableRef<'_> {
    match table {
        WireTableRef::WorkingWindow(handle) => {
            let table @ TableRef::WorkingWindow(_) = resources[&handle].table_ref() else {
                panic!("the handle belongs to a key window");
            };
            table
        }
        WireTableRef::Stored(handle) => {
            let table @ TableRef::Stored(_) = resources[&handle].table_ref() else {
                panic!("the handle belongs to the stored sample");
            };
            table
        }
    }
}

#[test]
#[ignore = "runs only as the owned table recovery peer"]
fn a_controlled_sample_table_worker() {
    let Some(root) = std::env::var_os(PEER_ENV).map(PathBuf::from) else {
        return;
    };
    let mode = fs::read_to_string(root.join("scenario")).unwrap();
    let data = root.join("documents");
    let mut input = std::io::stdin().lock();
    // On Unix the shell puts the supervisor's stdout pipe on descriptor 3.
    #[cfg(unix)]
    let mut output = OpenOptions::new().write(true).open("/dev/fd/3").unwrap();
    #[cfg(windows)]
    let mut output = windows_peer_output();
    let opening = read_control(&mut input).expect("the client sends Hello");
    let epoch = opening.epoch();
    let ControlBody::Hello(hello) = opening.into_body() else {
        panic!("expected Hello");
    };
    assert_eq!(hello.version, PROTOCOL_VERSION);
    let file = root.join("launches");
    let ordinal = fs::read_to_string(&file).map_or(1, |prior| prior.lines().count() + 1);
    writeln!(
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(file)
            .unwrap(),
        "{}",
        epoch.get()
    )
    .unwrap();
    control_out(
        &mut output,
        epoch,
        None,
        ControlBody::Welcome(Welcome {
            version: PROTOCOL_VERSION,
            compatibility: hello.compatibility,
            time_zone_policy: hello.time_zone_policy,
            capabilities: vec![
                Capability::Questions,
                Capability::Frames,
                Capability::Tables,
                Capability::Documents,
            ],
            build: BuildIdentity::from_bytes([1; 32]),
        }),
    );

    let native = crate::test_support::fixture_engine();
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let mut next = NonZeroU64::MIN;
    let mut resources = HashMap::new();
    let mut held = None;
    while let Some(control) = read_control(&mut input) {
        assert_eq!(control.epoch(), epoch);
        let id = control.request_id();
        let body = control.into_body();
        if let ControlBody::Release(handles) = body {
            for handle in handles {
                assert!(resources.remove(&handle).is_some());
            }
            continue;
        }
        let ControlBody::Request(message) = body else {
            panic!("expected one actual table request");
        };
        let id = id.expect("a request is scoped");
        assert!(message.remaining_ms > 0);
        assert!(message.parent_document.is_none());
        if ordinal == 2 && mode.starts_with("retry-") {
            assert!(matches!(
                message.operation,
                WireOperation::OpenParquet { .. }
            ));
            return;
        }
        let reply = match message.operation {
            WireOperation::LoadKeys {
                directory,
                key_column,
                keys,
            } => {
                assert_ne!(mode, "retry-stored");
                assert_eq!(directory.into_path().unwrap(), data);
                assert_eq!((key_column.as_str(), keys), ("document_id", KEYS));
                assert_eq!(
                    next.get(),
                    1,
                    "open each selected key window once per epoch"
                );
                let handle = WireHandle::new(epoch, next, HandleKind::Table);
                next = next.checked_add(1).unwrap();
                let table = native
                    .load_keys(&request, &data, &key_column, keys)
                    .unwrap();
                resources.insert(handle, Resource::WorkingWindow(table));
                WireReply::LoadKeys(WireResult::Value(handle))
            }
            WireOperation::OpenParquet { directory } => {
                if mode == "retire-before-publication" {
                    assert_eq!(ordinal, 1);
                    assert!(root.join("retire-on-open").is_file());
                    assert_eq!(directory.into_path().unwrap(), data);
                    return;
                }
                assert_ne!(mode, "retry-window");
                assert_eq!(directory.into_path().unwrap(), data);
                assert_eq!(next.get(), if mode == "change-selection" { 2 } else { 1 });
                let handle = WireHandle::new(epoch, next, HandleKind::ParquetTable);
                next = next.checked_add(1).unwrap();
                let table = native.open_parquet(&request, &data).unwrap();
                resources.insert(handle, Resource::Stored(table));
                WireReply::OpenParquet(WireResult::Value(handle))
            }
            WireOperation::TableMetadata { table } => {
                assert_eq!(
                    ordinal, 1,
                    "reopening a descriptor needs no new selection metadata"
                );
                let table = find_table(table, &resources);
                let metadata = native.table_metadata(&request, table).unwrap();
                control_out(
                    &mut output,
                    epoch,
                    Some(id),
                    ControlBody::Reply(WireReply::TableMetadata(WireResult::Value(
                        WireTableMetadata::from_model(&metadata).unwrap(),
                    ))),
                );
                if let Some((old_id, block)) = held.take() {
                    wait_for(&root.join("new-table-selected"));
                    send_block(&mut output, epoch, old_id, &block);
                }
                continue;
            }
            WireOperation::Block {
                table,
                offset,
                length,
                columns,
            } => {
                assert_eq!(usize::try_from(offset).unwrap(), OFFSET);
                assert_eq!(usize::try_from(length).unwrap(), LENGTH);
                assert_eq!(columns, COLUMNS);
                if ordinal == 1 && root.join("retire-on-block").is_file() {
                    return;
                }
                let table = find_table(table, &resources);
                let rows = native
                    .block(&request, table, OFFSET, LENGTH, &columns)
                    .unwrap();
                if mode == "change-selection" && matches!(table, TableRef::WorkingWindow(_)) {
                    assert!(held.replace((id, rows)).is_none());
                    fs::write(root.join("old-block-admitted"), []).unwrap();
                } else {
                    send_block(&mut output, epoch, id, &rows);
                }
                continue;
            }
            other => panic!("unexpected sample table operation: {other:?}"),
        };
        control_out(&mut output, epoch, Some(id), ControlBody::Reply(reply));
    }
}
