use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dageist_engine_contract::Block;
use dageist_engine_contract::RequestContext;
use dageist_engine_contract::SampleSpec;
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::test::{INVOKE_KEY, MockRuntime, mock_builder, mock_context, noop_assets};
use tauri::webview::InvokeRequest;
use tauri::{WebviewWindow, WebviewWindowBuilder};

use super::{
    ErrorKind, ErrorView, OpenTable, Opened, Sample, SampleGate, sample_result_view,
    sample_window_view,
};
use crate::block::frame;
use crate::graph::Workspace;
use crate::test_support::split_block;

const REFRESH: &str = "DAGEIST_REFRESH_TABLE_SNAPSHOTS";
const REFRESH_COMMAND: &str = "cargo test --offline --locked -p dageist-tauri sample_table::tests::the_snapshots_are_what_the_commands_return";

const SMALL: SampleSpec = SampleSpec {
    keys: 40,
    filler_columns: 4,
};
const SMALL_COLUMNS: usize = dageist_engine_contract::sample::DOCUMENT_COLUMNS.len() + 4;

struct SampleDirectory {
    root: PathBuf,
    path: PathBuf,
}

impl SampleDirectory {
    fn empty(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("dageist-tauri-{}-{name}", std::process::id()));
        fs::create_dir(&root).expect("an owned temporary root");
        let path = root.join("published");
        Self { root, path }
    }
}

impl Drop for SampleDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn open_window(
    gate: &SampleGate,
    directory: &Path,
    spec: SampleSpec,
    keys: u32,
) -> Result<Opened, ErrorView> {
    super::open_window(
        crate::test_support::fixture_engine().as_ref(),
        &RequestContext::within(std::time::Duration::from_secs(60)),
        gate,
        directory,
        spec,
        keys,
    )
}

fn open_stored(gate: &SampleGate, directory: &Path, spec: SampleSpec) -> Result<Opened, ErrorView> {
    super::open_stored(
        crate::test_support::fixture_engine().as_ref(),
        &RequestContext::within(std::time::Duration::from_secs(60)),
        gate,
        directory,
        spec,
    )
}

fn native_block(table: &Opened, offset: usize, length: usize, columns: &[String]) -> Block {
    let engine = crate::test_support::fixture_engine();
    match table {
        Opened::Window { table, .. } => engine
            .table_native(table)
            .expect("the fixture engine owns the window")
            .block(offset, length, columns),
        Opened::Stored { table, .. } => engine
            .parquet_table_native(table)
            .expect("the fixture engine owns the stored table")
            .block(offset, length, columns),
    }
    .expect("the native table returns its block")
}

fn workspace() -> Workspace {
    Workspace::of(
        dageist::Session::new(1),
        crate::test_support::fixture_engine().clone(),
    )
}

fn rows_and_columns(table: &Opened) -> (u64, Vec<serde_json::Value>) {
    let view = table
        .view(
            crate::test_support::fixture_engine().as_ref(),
            &RequestContext::within(std::time::Duration::from_secs(60)),
            Duration::from_millis(12),
        )
        .expect("the engine gives the table metadata");
    let view = serde_json::to_value(view).expect("the view serializes");
    (
        view["rows"].as_u64().expect("a row count"),
        view["columns"].as_array().expect("a column list").clone(),
    )
}

fn webview(table: Option<Opened>) -> WebviewWindow<MockRuntime> {
    let open = OpenTable::default();
    if let Some(table) = table {
        open.replace(table)
            .expect("the fixture selects the native table");
    }
    let app = mock_builder()
        .manage(open)
        .manage(workspace())
        .invoke_handler(tauri::generate_handler![super::table_block])
        .build(mock_context(noop_assets()))
        .expect("the mock application builds");
    WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .build()
        .expect("the mock window builds")
}

fn block_request(arguments: serde_json::Value) -> InvokeRequest {
    InvokeRequest {
        cmd: "table_block".into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: "tauri://localhost".parse().expect("a valid origin"),
        body: InvokeBody::Json(arguments),
        headers: tauri::http::HeaderMap::default(),
        invoke_key: INVOKE_KEY.to_owned(),
    }
}

#[test]
fn empty_directory_gets_a_sample_and_a_window_of_whole_keys() {
    let sample = SampleDirectory::empty("generate");

    let table =
        open_window(&SampleGate::default(), &sample.path, SMALL, 10).expect("the window opens");

    let (rows, columns) = rows_and_columns(&table);
    assert_eq!(columns.len(), SMALL_COLUMNS);
    assert_eq!(
        columns[0],
        serde_json::json!({ "name": "document_id", "dataType": "str", "numeric": false })
    );
    // Ten keys of two to eight step rows each.
    assert!((20..=80).contains(&rows), "{rows} rows for ten keys");
}

#[test]
fn stored_result_reports_every_row_of_the_sample() {
    let sample = SampleDirectory::empty("stored");

    let table = open_stored(&SampleGate::default(), &sample.path, SMALL).expect("the result opens");

    let (rows, columns) = rows_and_columns(&table);
    assert_eq!(columns.len(), SMALL_COLUMNS);
    // Forty keys of two to eight step rows each.
    assert!((80..=320).contains(&rows), "{rows} rows for forty keys");
}

#[test]
fn existing_sample_is_opened_without_being_rewritten() {
    let sample = SampleDirectory::empty("reuse");
    open_window(&SampleGate::default(), &sample.path, SMALL, 5).expect("the sample is generated");
    let file = sample.path.join("documents-0000.parquet");
    let written = fs::metadata(&file)
        .and_then(|metadata| metadata.modified())
        .expect("the sample file has a modification time");

    // A different size would produce different files if it were generated.
    let bigger = SampleSpec {
        keys: 400,
        filler_columns: 9,
    };
    let table =
        open_stored(&SampleGate::default(), &sample.path, bigger).expect("the sample reopens");

    let reopened = fs::metadata(&file)
        .and_then(|metadata| metadata.modified())
        .expect("the sample file still exists");
    assert_eq!(reopened, written);
    assert_eq!(rows_and_columns(&table).1.len(), SMALL_COLUMNS);
}

/// Checks that `text` is the size `bytes` as a block's report writes it: the bytes
/// themselves below a kilobyte of 1,024 bytes, and the kilobytes to one decimal below a
/// megabyte. The decimal may be rounded either way, so it is held to within half a tenth.
fn assert_size(text: &str, bytes: usize) {
    if let Some(whole) = text.strip_suffix(" B") {
        assert_eq!(whole.parse::<usize>().expect("a whole number"), bytes);
        return;
    }
    let kilobytes: f64 = text
        .strip_suffix(" KB")
        .unwrap_or_else(|| panic!("{text:?} is not a size in bytes or kilobytes"))
        .parse()
        .expect("a number of kilobytes");
    assert!(bytes >= 1024, "{text:?} for {bytes} bytes");
    assert!(
        (bytes as f64 / 1024.0 - kilobytes).abs() <= 0.05 + 1e-9,
        "{text:?} is not {bytes} bytes to a tenth of a kilobyte"
    );
}

/// Checks a block's report: its rows and columns, the size of its Arrow
/// bytes, and a time that ends in a unit.
fn assert_report(report: &serde_json::Value, rows: &str, columns: &str, arrow: usize) {
    let report = report.as_str().expect("a report is text");
    let counts = format!("{rows} × {columns} · ");
    let rest = report
        .strip_prefix(&counts)
        .unwrap_or_else(|| panic!("{report:?} does not start with {counts:?}"));
    let (size, time) = rest
        .split_once(" · built in ")
        .unwrap_or_else(|| panic!("{report:?} does not say how long it was built in"));
    assert_size(size, arrow);
    assert!(
        ["µs", "ms", " s"].iter().any(|unit| time.ends_with(unit)),
        "{time:?} is not a time"
    );
}

fn block_of(response: Result<InvokeResponseBody, serde_json::Value>) -> Vec<u8> {
    match response {
        Ok(InvokeResponseBody::Raw(bytes)) => bytes,
        other => panic!("expected raw bytes, got {other:?}"),
    }
}

#[test]
fn block_command_answers_a_window_block_with_its_row_numbers_and_arrow_bytes() {
    let sample = SampleDirectory::empty("window-block");
    let table =
        open_window(&SampleGate::default(), &sample.path, SMALL, 10).expect("the window opens");
    let columns = ["document_id".to_owned(), "timestamp".to_owned()];
    let expected = native_block(&table, 3, 7, &columns);

    let response = tauri::test::get_ipc_response(
        &webview(Some(table)),
        block_request(serde_json::json!({
            "offset": 3,
            "length": 7,
            "columns": columns,
        })),
    );

    let bytes = block_of(response);
    let (header, arrow) = split_block(&bytes);
    assert_eq!(arrow, expected.ipc());
    // The numbers of rows 4 to 10, counting from 1.
    assert_eq!(
        header["numbers"],
        serde_json::json!(["4", "5", "6", "7", "8", "9", "10"])
    );
    assert_report(&header["report"], "7 rows", "2 columns", arrow.len());
    assert_eq!(header.as_object().expect("an object").len(), 2);
}

#[test]
fn block_command_answers_a_stored_block_with_its_row_numbers_and_arrow_bytes() {
    let sample = SampleDirectory::empty("stored-block");
    let table = open_stored(&SampleGate::default(), &sample.path, SMALL).expect("the result opens");
    let columns = ["document_id".to_owned(), "measure_002".to_owned()];
    let expected = native_block(&table, 50, 12, &columns);

    let response = tauri::test::get_ipc_response(
        &webview(Some(table)),
        block_request(serde_json::json!({
            "offset": 50,
            "length": 12,
            "columns": columns,
        })),
    );

    let bytes = block_of(response);
    let (header, arrow) = split_block(&bytes);
    assert_eq!(arrow, expected.ipc());
    let numbers: Vec<String> = (51..=62).map(|number| number.to_string()).collect();
    assert_eq!(header["numbers"], serde_json::json!(numbers));
    assert_report(&header["report"], "12 rows", "2 columns", arrow.len());
}

#[test]
fn block_past_the_end_is_numbered_only_as_far_as_it_has_rows() {
    let sample = SampleDirectory::empty("numbers-end");
    let table = open_stored(&SampleGate::default(), &sample.path, SMALL).expect("the result opens");
    let rows = rows_and_columns(&table).0;
    let columns = ["document_id".to_owned()];
    let webview = webview(Some(table));

    let last = block_of(tauri::test::get_ipc_response(
        &webview,
        block_request(serde_json::json!({
            "offset": rows - 2,
            "length": 10,
            "columns": columns,
        })),
    ));
    let beyond = block_of(tauri::test::get_ipc_response(
        &webview,
        block_request(serde_json::json!({
            "offset": rows + 5,
            "length": 10,
            "columns": columns,
        })),
    ));

    assert_eq!(
        split_block(&last).0["numbers"],
        serde_json::json!([(rows - 1).to_string(), rows.to_string()])
    );
    assert_report(
        &split_block(&last).0["report"],
        "2 rows",
        "1 column",
        split_block(&last).1.len(),
    );
    assert_eq!(split_block(&beyond).0["numbers"], serde_json::json!([]));
    assert_report(
        &split_block(&beyond).0["report"],
        "0 rows",
        "1 column",
        split_block(&beyond).1.len(),
    );
}

#[test]
fn an_opened_table_reports_its_figures_as_text() {
    let sample = SampleDirectory::empty("figures");
    let sample = Sample::new(sample.path.clone(), SMALL);
    let gate = SampleGate::default();

    let window = sample_window_view(
        crate::test_support::fixture_engine().as_ref(),
        &gate,
        &OpenTable::default(),
        &sample,
        10,
    )
    .expect("the window opens");
    let stored = sample_result_view(
        crate::test_support::fixture_engine().as_ref(),
        &gate,
        &OpenTable::default(),
        &sample,
    )
    .expect("the result opens");

    for view in [window, stored] {
        let view = serde_json::to_value(view).expect("the view serializes");
        let rows = view["rows"].as_u64().expect("a row count");
        // Below a thousand rows a count has no separator.
        assert!(rows < 1000);
        let figures = &view["figures"];
        assert_eq!(figures["rows"], format!("{rows} rows"));
        assert_eq!(figures["columns"], format!("{SMALL_COLUMNS} columns"));
        let opened = figures["opened"].as_str().expect("the open time is text");
        assert!(
            ["µs", "ms", " s"].iter().any(|unit| opened.ends_with(unit)),
            "{opened:?} is not a time"
        );
        assert_eq!(figures.as_object().expect("an object").len(), 3);
    }
}

#[test]
fn columns_say_which_of_them_hold_numbers() {
    let sample = SampleDirectory::empty("numeric");
    let table =
        open_window(&SampleGate::default(), &sample.path, SMALL, 5).expect("the window opens");

    let (_, columns) = rows_and_columns(&table);

    let numeric: Vec<(&str, bool)> = columns
        .iter()
        .map(|column| {
            (
                column["dataType"].as_str().expect("a dtype"),
                column["numeric"].as_bool().expect("a flag"),
            )
        })
        .collect();
    assert!(numeric.contains(&("i32", true)), "{numeric:?}");
    assert!(numeric.contains(&("f64", true)), "{numeric:?}");
    assert!(numeric.contains(&("str", false)), "{numeric:?}");
    assert!(numeric.contains(&("date", false)), "{numeric:?}");
    assert!(
        numeric
            .iter()
            .all(|(dtype, flag)| *flag == (*dtype == "i32" || *dtype == "f64")),
        "{numeric:?}"
    );
}

/// The bytes as lowercase hexadecimal text.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A block as the view's fixture holds it: what was asked for and the frame
/// answered, with the time the engine took fixed so that the frame is the same
/// on every run.
fn block_snapshot(
    table: &Opened,
    offset: usize,
    length: usize,
    columns: &[&str],
) -> serde_json::Value {
    let columns: Vec<String> = columns.iter().map(|name| (*name).to_owned()).collect();
    let block = native_block(table, offset, length, &columns);
    let frame = frame(offset, &block, Duration::from_micros(850)).expect("the block is framed");
    serde_json::json!({
        "request": { "offset": offset, "length": length, "columns": columns },
        "frame": hex(&frame),
    })
}

#[test]
fn the_snapshots_are_what_the_commands_return() {
    let sample = SampleDirectory::empty("snapshots");
    let gate = SampleGate::default();
    let window = open_window(&gate, &sample.path, SMALL, 10).expect("the window opens");
    let stored = open_stored(&gate, &sample.path, SMALL).expect("the result opens");
    let opened = Duration::from_millis(12);
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let table_view = |table: &Opened| {
        let view = table
            .view(
                crate::test_support::fixture_engine().as_ref(),
                &request,
                opened,
            )
            .expect("the engine gives the table metadata");
        serde_json::to_value(view).expect("the view serializes")
    };
    let columns = [
        "document_id",
        "timestamp",
        "date_of_receipt",
        "measure_001",
        "measure_003",
    ];
    let snapshots = [
        ("table-window.json", table_view(&window)),
        ("table-result.json", table_view(&stored)),
        (
            "table-block-window.json",
            block_snapshot(&window, 3, 7, &columns),
        ),
        (
            "table-block-result.json",
            block_snapshot(&stored, 78, 10, &columns),
        ),
    ];
    for (file, returned) in &snapshots {
        crate::snapshot::check(file, returned, REFRESH, REFRESH_COMMAND);
    }
}

/// The kind that follows `kind` in the list the view's contract gives, or `None` after the
/// last. A list cannot be checked against the enum it lists, which Rust does not let a
/// program enumerate, so this names every variant: adding one does not compile until it has
/// a place here, and the test below walks the chain and expects it to be `ErrorKind::ALL`.
/// The walk reaches only the kinds linked from the first, so add a new kind inside or at the
/// end of the chain.
const fn next_kind(kind: ErrorKind) -> Option<ErrorKind> {
    match kind {
        ErrorKind::NoSuchStep => Some(ErrorKind::NotRun),
        ErrorKind::NotRun => Some(ErrorKind::Refused),
        ErrorKind::Refused => Some(ErrorKind::Limit),
        ErrorKind::Limit => Some(ErrorKind::Stale),
        ErrorKind::Stale => Some(ErrorKind::UnknownName),
        ErrorKind::UnknownName => Some(ErrorKind::Failed),
        ErrorKind::Failed => Some(ErrorKind::EngineStopped),
        ErrorKind::EngineStopped => Some(ErrorKind::EngineOutOfMemory),
        ErrorKind::EngineOutOfMemory => Some(ErrorKind::EnginePanicked),
        ErrorKind::EnginePanicked => Some(ErrorKind::EngineUnavailable),
        ErrorKind::EngineUnavailable => None,
    }
}

#[test]
fn an_ended_engine_and_an_engine_that_cannot_start_have_their_own_error_kinds() {
    use dageist_engine_client::WorkerFailure;
    use dageist_engine_contract::polars::QueryError;
    use dageist_engine_contract::{EngineError, StaleHandle};

    for error in [
        EngineError::from(WorkerFailure::Exited {
            status: None,
            stderr: Vec::new(),
        }),
        EngineError::from(WorkerFailure::GenerationRetired),
        EngineError::from(WorkerFailure::ReleaseDeadline),
        EngineError::stale_handle("engine handle", StaleHandle::Frame),
    ] {
        let view = ErrorView::from(&error);
        assert_eq!(view.kind, ErrorKind::EngineStopped);
        assert_eq!(view.message, error.to_string());
        assert_eq!(
            ErrorView::from(QueryError::Rejected(error)).kind,
            ErrorKind::Failed
        );
    }

    let ran_out = EngineError::out_of_memory("engine subprocess", WorkerFailure::GenerationRetired);
    let view = ErrorView::from(&ran_out);
    assert_eq!(view.kind, ErrorKind::EngineOutOfMemory);
    assert_eq!(view.message, ran_out.to_string());
    assert_eq!(
        serde_json::to_value(&view).unwrap()["kind"],
        "engineOutOfMemory"
    );

    for error in [
        EngineError::from(WorkerFailure::Compatibility),
        EngineError::from(WorkerFailure::QuestionsUnavailable),
        EngineError::unavailable("engine subprocess", WorkerFailure::TablesUnavailable),
    ] {
        let view = ErrorView::from(&error);
        assert_eq!(view.kind, ErrorKind::EngineUnavailable);
        assert_eq!(view.message, error.to_string());
    }

    for error in [
        EngineError::cancelled("engine request"),
        EngineError::deadline_exceeded("engine request"),
        EngineError::request("engine handle", "no such table"),
        EngineError::from(WorkerFailure::Unexpected("a reply")),
    ] {
        let view = ErrorView::from(&error);
        assert_eq!(view.kind, ErrorKind::Failed);
        assert_eq!(view.message, error.to_string());
    }
}

#[test]
fn a_panic_of_polars_has_its_own_error_kind_and_carries_what_polars_said() {
    use dageist_editor::document::RunError;
    use dageist_engine_contract::{EngineError, PolarsPanic};

    let panicked = || {
        EngineError::panicked(PolarsPanic::new(
            "cannot get ref Float64 from Boolean",
            Some("vendor/polars/crates/polars-core/src/series/mod.rs:10:5"),
        ))
    };
    let view = ErrorView::from(&panicked());
    assert_eq!(
        serde_json::to_value(&view).unwrap()["kind"],
        "enginePanicked"
    );
    assert!(view.message.contains("Polars panicked"), "{}", view.message);
    assert!(
        view.message.contains("cannot get ref Float64 from Boolean"),
        "{}",
        view.message
    );
    let run = ErrorView::from(RunError::Engine(panicked()));
    assert_eq!(
        serde_json::to_value(&run).unwrap()["kind"],
        "enginePanicked"
    );
}

#[test]
fn a_refusal_past_an_engine_limit_has_the_limit_kind_however_it_arrives() {
    use dageist_engine_contract::limits;
    use dageist_engine_contract::polars::QueryError;

    let refusal = limits::check_block_rows(limits::MAX_BLOCK_ROWS + 1).unwrap_err();
    let message = "a block holds at most 10000 rows";
    for view in [
        ErrorView::from(&refusal),
        ErrorView::from(refusal),
        ErrorView::from(QueryError::Rejected(
            limits::check_block_rows(limits::MAX_BLOCK_ROWS + 1).unwrap_err(),
        )),
    ] {
        assert_eq!(view, ErrorView::of(ErrorKind::Limit, message));
    }
}

#[test]
fn the_list_of_error_kinds_is_every_kind_in_order() {
    let mut walked = vec![ErrorKind::NoSuchStep];
    while let Some(following) = next_kind(walked[walked.len() - 1]) {
        // More than the list has, so a chain that loops fails and does not hang.
        assert!(walked.len() < 64, "the chain does not end");
        walked.push(following);
    }
    assert_eq!(walked, ErrorKind::ALL);
}

#[test]
fn block_command_without_an_open_table_reports_it() {
    let response = tauri::test::get_ipc_response(
        &webview(None),
        block_request(serde_json::json!({ "offset": 0, "length": 5, "columns": [] })),
    );

    match response {
        Err(error) => assert_eq!(
            error,
            serde_json::json!({ "kind": "failed", "message": "no table is open" })
        ),
        Ok(body) => panic!("expected an error, got {body:?}"),
    }
}

#[test]
fn block_command_with_an_unknown_column_reports_it() {
    let sample = SampleDirectory::empty("unknown");
    let table =
        open_window(&SampleGate::default(), &sample.path, SMALL, 5).expect("the window opens");

    let response = tauri::test::get_ipc_response(
        &webview(Some(table)),
        block_request(serde_json::json!({
            "offset": 0,
            "length": 5,
            "columns": ["no_such_column"],
        })),
    );

    let error = response.expect_err("an unknown column is refused");
    assert_eq!(error["kind"], "failed");
    let message = error["message"].as_str().expect("a message");
    assert!(
        message.starts_with("selecting block columns"),
        "unexpected message: {message}"
    );
}

#[test]
fn window_command_refuses_more_keys_than_a_window_may_hold() {
    let app = mock_builder()
        .manage(SampleGate::default())
        .manage(OpenTable::default())
        .manage(workspace())
        .invoke_handler(tauri::generate_handler![super::open_sample_window])
        .build(mock_context(noop_assets()))
        .expect("the mock application builds");
    let window = WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .build()
        .expect("the mock window builds");
    let mut request = block_request(serde_json::json!({ "keys": 50_001 }));
    request.cmd = "open_sample_window".into();

    // The limit is checked before any sample is looked for or generated.
    let response = tauri::test::get_ipc_response(&window, request);

    match response {
        Err(error) => assert_eq!(
            error,
            serde_json::json!({
                "kind": "limit",
                "message": "a working window holds at most 50000 keys"
            })
        ),
        Ok(body) => panic!("expected an error, got {body:?}"),
    }
}

#[test]
fn block_command_refuses_more_rows_than_a_block_may_hold() {
    let sample = SampleDirectory::empty("too-long");
    let table =
        open_window(&SampleGate::default(), &sample.path, SMALL, 5).expect("the window opens");

    let response = tauri::test::get_ipc_response(
        &webview(Some(table)),
        block_request(serde_json::json!({ "offset": 0, "length": 10_001, "columns": [] })),
    );

    match response {
        Err(error) => assert_eq!(
            error,
            serde_json::json!({
                "kind": "limit",
                "message": "a block holds at most 10000 rows"
            })
        ),
        Ok(body) => panic!("expected an error, got {body:?}"),
    }
}

#[test]
fn commands_arriving_together_open_the_same_complete_sample() {
    let sample = SampleDirectory::empty("together");
    let gate = SampleGate::default();
    let start = std::sync::Barrier::new(4);

    let rows: Vec<u64> = std::thread::scope(|scope| {
        let openers: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    let table = open_stored(&gate, &sample.path, SMALL).expect("the result opens");
                    rows_and_columns(&table).0
                })
            })
            .collect();
        openers
            .into_iter()
            .map(|opener| opener.join().expect("an opener finishes"))
            .collect()
    });

    // Read afterwards, alone, the sample holds what every opener saw.
    let settled = open_stored(&gate, &sample.path, SMALL).expect("the result reopens");
    let expected = rows_and_columns(&settled).0;
    assert!(
        (80..=320).contains(&expected),
        "{expected} rows for forty keys"
    );
    assert_eq!(rows, [expected; 4]);
    let lock = sample.root.join("published.lock");
    assert!(lock.is_file(), "the sample generation lock remains");
    let left_over = fs::read_dir(&sample.root)
        .expect("the fixture root is listed")
        .map(|entry| entry.expect("the fixture entry is readable").path())
        .any(|path| path != sample.path && path != lock);
    assert!(
        !left_over,
        "no partly written sample is left beside the sample"
    );
}
