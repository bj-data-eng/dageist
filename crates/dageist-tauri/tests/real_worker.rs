//! The host, as the application runs it, serves the sample workspace through a real engine worker.
//!
//! The host here is the binary Cargo builds for this test with the `embedded-polars` feature: it
//! starts itself as `dageist engine polars` and talks to that child over pipes, as a release
//! does. Each test runs `dageist bridge` on a port the system chooses, in a home folder of its
//! own, and sends it the commands the view sends over loopback HTTP. Nothing is injected: the
//! engine client, the worker and the Polars behind it are the production ones.
//!
//! The expected values are worked out by hand from the sample's rows, as `tests/sample.rs` of the
//! core does: the orders of two or more, each with its product's price.

#![cfg(feature = "embedded-polars")]

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const HOST: &str = env!("CARGO_BIN_EXE_dageist");

/// The transform of the sample, `Order lines`: the orders joined to their products, each line's
/// total worked out, and the lines of at least the parameter's quantity kept.
const ORDER_LINES: &str = "0198b1a0-4c21-7a10-9e01-3f5d2a7c0106";

/// How long the host may take to say where it listens, and how long a command may take to answer.
const STARTUP: Duration = Duration::from_secs(120);
const COMMAND: Duration = Duration::from_secs(120);
/// How long a process that was asked to end may take to.
const ENDING: Duration = Duration::from_secs(30);

/// A running `dageist bridge` and the folder it keeps its files in. Dropping it ends the host,
/// which closes the worker's stdin and ends the worker with it.
struct Host {
    child: Child,
    port: u16,
    folder: PathBuf,
}

impl Host {
    fn start(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("dageist-real-worker-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("a folder of the test's own");
        let home = folder.join("home");
        fs::create_dir(&home).expect("a home folder of the test's own");
        let mut command = Command::new(HOST);
        command
            .args(["bridge", "--port", "0"])
            .env_clear()
            // The host keeps its cache and its data under the platform's folders, which these
            // name: the test never touches the folders of the application a person runs.
            .env("HOME", &home)
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env("APPDATA", home.join("data"))
            .env("LOCALAPPDATA", home.join("cache"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(File::create(folder.join("stderr")).expect("a file for the host's log"));
        #[cfg(windows)]
        command.env(
            "SystemRoot",
            std::env::var_os("SystemRoot").expect("Windows system root"),
        );
        let mut child = command.spawn().expect("start the host's bridge");
        let output = child.stdout.take().expect("the host's output");
        let (sent, received) = mpsc::channel();
        // The reader ends with the host, which closes its output.
        thread::spawn(move || {
            let mut lines = BufReader::new(output).lines();
            let _ = sent.send(lines.next().and_then(Result::ok));
            for _ in lines {}
        });
        let mut host = Self {
            child,
            port: 0,
            folder,
        };
        let said = received
            .recv_timeout(STARTUP)
            .unwrap_or_else(|_| panic!("the host did not say where it listens\n{}", host.log()))
            .unwrap_or_else(|| panic!("the host ended before it listened\n{}", host.log()));
        host.port = said
            .rsplit(':')
            .next()
            .and_then(|port| port.parse().ok())
            .unwrap_or_else(|| panic!("the host said {said:?}, which names no port"));
        host
    }

    /// What the host wrote to its log.
    fn log(&self) -> String {
        fs::read_to_string(self.folder.join("stderr")).unwrap_or_default()
    }

    /// Sends `command` its arguments as the view does and reads the answer.
    fn call(&self, command: &str, arguments: &Value) -> Reply {
        let body = arguments.to_string();
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let mut stream = TcpStream::connect_timeout(&address, COMMAND)
            .unwrap_or_else(|error| panic!("connect to the host: {error}\n{}", self.log()));
        stream.set_read_timeout(Some(COMMAND)).unwrap();
        stream.set_write_timeout(Some(COMMAND)).unwrap();
        write!(
            stream,
            "POST /bridge/{command} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.port,
            body.len()
        )
        .expect("send the command");
        let mut bytes = Vec::new();
        stream
            .read_to_end(&mut bytes)
            .unwrap_or_else(|error| panic!("{command} was not answered: {error}\n{}", self.log()));
        let split = bytes
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("an answer has a head");
        let head = String::from_utf8_lossy(&bytes[..split]).into_owned();
        let status = head
            .split_whitespace()
            .nth(1)
            .and_then(|status| status.parse().ok())
            .expect("an answer has a status");
        Reply {
            status,
            body: bytes[split + 4..].to_vec(),
        }
    }

    /// The processes the host started, which here is the engine worker alone.
    #[cfg(any(unix, windows))]
    fn workers(&self) -> Vec<WorkerProcess> {
        children_of(self.child.id())
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

struct Reply {
    status: u16,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "{error}: {}",
                String::from_utf8_lossy(&self.body[..self.body.len().min(400)])
            )
        })
    }
}

/// The processes whose parent is `parent`, from the system's process table.
#[cfg(unix)]
fn children_of(parent: u32) -> Vec<WorkerProcess> {
    let table = Command::new("ps")
        .args(["-A", "-o", "pid=", "-o", "ppid="])
        .output()
        .expect("list the processes");
    String::from_utf8_lossy(&table.stdout)
        .lines()
        .filter_map(|line| {
            let mut numbers = line.split_whitespace().map(str::parse::<u32>);
            match (numbers.next(), numbers.next()) {
                (Some(Ok(process)), Some(Ok(of))) if of == parent => Some(process),
                _ => None,
            }
        })
        .collect()
}

#[cfg(unix)]
type WorkerProcess = u32;

/// Whether the process `process` is still there.
#[cfg(unix)]
fn is_running(process: WorkerProcess) -> bool {
    Command::new("kill")
        .args(["-0", &process.to_string()])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(unix)]
fn stop_worker(host: &Host, worker: WorkerProcess) {
    assert_eq!(host.workers(), [worker], "the worker belongs to this host");
    let killed = Command::new("kill")
        .args(["-KILL", &worker.to_string()])
        .status()
        .expect("run kill");
    assert!(killed.success(), "the worker was killed");
}

#[cfg(windows)]
use windows_process::{WorkerProcess, children_of, is_running, stop_worker};

#[cfg(windows)]
mod windows_process {
    use super::{Command, Duration, Host, Instant, PathBuf, Stdio, thread};

    /// The start time distinguishes the observed process from later reuse of its PID.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(super) struct WorkerProcess {
        pid: u32,
        created: u64,
    }

    const OWNED_WORKERS: &str = r#"
        function Get-OwnedWorker {
            $parent = [uint32]$env:DAGEIST_TEST_PARENT
            $owner = Get-CimInstance Win32_Process -Filter "ProcessId = $parent"
            if (-not $owner.ExecutablePath) { throw 'Cannot identify the host executable' }
            Get-CimInstance Win32_Process -Filter "ParentProcessId = $parent" |
                Where-Object { $_.ExecutablePath -eq $owner.ExecutablePath -and
                    $_.CommandLine -match '\sengine\s+polars\s*$' }
        }
    "#;

    pub(super) fn children_of(parent: u32) -> Vec<WorkerProcess> {
        let output = probe(
            "list the host's workers",
            &format!(
                "{OWNED_WORKERS}\nGet-OwnedWorker | ForEach-Object {{ \
                    '{{0}} {{1}}' -f $_.ProcessId, $_.CreationDate.ToUniversalTime().Ticks }}"
            ),
            &[("DAGEIST_TEST_PARENT", parent.to_string())],
        );
        output
            .lines()
            .map(|line| {
                let (pid, created) = line.split_once(' ').expect("worker PID and start time");
                WorkerProcess {
                    pid: pid.parse().expect("numeric worker PID"),
                    created: created.parse().expect("numeric worker start time"),
                }
            })
            .collect()
    }

    pub(super) fn is_running(worker: WorkerProcess) -> bool {
        let output = probe(
            "find the observed worker",
            r#"
                $pidToCheck = [uint32]$env:DAGEIST_TEST_WORKER
                $process = Get-CimInstance Win32_Process -Filter "ProcessId = $pidToCheck"
                if ($process -and $process.CreationDate.ToUniversalTime().Ticks -eq
                    [long]$env:DAGEIST_TEST_CREATED) { 'running' }
            "#,
            &[
                ("DAGEIST_TEST_WORKER", worker.pid.to_string()),
                ("DAGEIST_TEST_CREATED", worker.created.to_string()),
            ],
        );
        output.trim() == "running"
    }

    pub(super) fn stop_worker(host: &Host, worker: WorkerProcess) {
        probe(
            "stop the observed worker",
            &format!(
                r#"{OWNED_WORKERS}
                $process = Get-Process -Id ([uint32]$env:DAGEIST_TEST_WORKER)
                # Hold the process handle across the ownership check and termination.
                $null = $process.SafeHandle
                $owned = Get-OwnedWorker | Where-Object {{ $_.ProcessId -eq $process.Id -and
                    $_.CreationDate.ToUniversalTime().Ticks -eq [long]$env:DAGEIST_TEST_CREATED }}
                if (-not $owned) {{ throw 'The observed process no longer belongs to the host' }}
                $process.Kill()
                "#
            ),
            &[
                ("DAGEIST_TEST_PARENT", host.child.id().to_string()),
                ("DAGEIST_TEST_WORKER", worker.pid.to_string()),
                ("DAGEIST_TEST_CREATED", worker.created.to_string()),
            ],
        );
    }

    fn probe(what: &str, script: &str, variables: &[(&str, String)]) -> String {
        const PROBE_BUDGET: Duration = Duration::from_secs(10);
        let powershell =
            PathBuf::from(std::env::var_os("SystemRoot").expect("Windows system root"))
                .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let mut child = Command::new(powershell)
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!("$ErrorActionPreference = 'Stop'\n{script}"))
            .envs(variables.iter().map(|(name, value)| (*name, value)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| panic!("{what}: {error}"));
        let deadline = Instant::now() + PROBE_BUDGET;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    assert!(status.success(), "{what}: PowerShell exited with {status}");
                    let output = child.wait_with_output().expect("read the process probe");
                    return String::from_utf8(output.stdout).expect("ASCII process probe output");
                }
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
                result => {
                    let _ = child.kill();
                    child.wait().expect("reap the process probe");
                    panic!("{what} did not finish within {PROBE_BUDGET:?}: {result:?}");
                }
            }
        }
    }
}

/// Waits for `ended` to hold, and says so with `what` when it does not within [`ENDING`].
#[cfg(any(unix, windows))]
fn wait_until(what: &str, mut ended: impl FnMut() -> bool) {
    let deadline = Instant::now() + ENDING;
    while !ended() {
        assert!(Instant::now() < deadline, "{what} within {ENDING:?}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// A cell of a step's rows, as a string.
fn cell<'a>(rows: &'a Value, column: &str, row: usize) -> &'a str {
    let at = rows["columns"]
        .as_array()
        .expect("columns")
        .iter()
        .position(|candidate| candidate["name"] == column)
        .unwrap_or_else(|| panic!("no column {column}"));
    rows["rows"][row][at].as_str().expect("a value")
}

/// The line totals of the nine lines the document keeps, in order, as the sample's hand-worked
/// totals say: desks 2 × 250, chairs 4 × 120 and 6 × 120, staplers 2 × 15, notebooks 10 × 4.5,
/// pens 25 × 1.2, lamps 3 × 45, notebooks 12 × 4.5 and staplers 3 × 15.
const LINE_TOTALS: [f64; 9] = [30.0, 30.0, 45.0, 45.0, 54.0, 135.0, 480.0, 500.0, 720.0];

/// What the view sends to read the rows after the last step of `ORDER_LINES`.
fn rows_after_last_step(host: &Host, revision: u64) -> Reply {
    host.call(
        "rows_after_step",
        &json!({ "node": ORDER_LINES, "revision": revision, "step": "enough", "limit": 20 }),
    )
}

/// Asserts that `rows` hold the nine lines the document keeps, with their totals.
fn assert_nine_lines(rows: &Reply, host: &Host) {
    assert_eq!(rows.status, 200, "{}\n{}", rows.json(), host.log());
    let rows = rows.json();
    assert_eq!(rows["rows"].as_array().unwrap().len(), 9);
    let mut totals: Vec<f64> = (0..9)
        .map(|row| cell(&rows, "line_total", row).parse().expect("a number"))
        .collect();
    totals.sort_by(f64::total_cmp);
    for (found, expected) in totals.iter().zip(LINE_TOTALS) {
        assert!((found - expected).abs() < 1e-9, "{totals:?}");
    }
}

/// What the view asks to read the document of `ORDER_LINES`, and the answer worked out by the
/// worker: its steps are valid and the lines of two or more orders are nine.
fn assert_order_lines_document(host: &Host) -> u64 {
    let document = host.call("node_document", &json!({ "node": ORDER_LINES }));
    assert_eq!(document.status, 200, "{}\n{}", document.json(), host.log());
    let value = document.json();
    let run = &value["run"];
    assert!(
        run["source"]
            .as_array()
            .unwrap()
            .iter()
            .any(|field| field["name"] == "product_id")
    );
    let steps = run["steps"].as_array().unwrap();
    assert_eq!(
        steps
            .iter()
            .map(|step| step["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["products", "line_total", "enough"]
    );
    assert!(
        steps
            .iter()
            .all(|step| step["outcome"]["status"] == "valid")
    );
    assert!(
        steps[1]["outcome"]["changes"]
            .as_array()
            .unwrap()
            .contains(&json!({ "name": "line_total", "change": "added" }))
    );
    // Every step is counted by the worker: the filter keeps the nine lines of two or more.
    assert_eq!(steps[2]["count"]["kind"], "counted");
    assert_eq!(steps[2]["count"]["kept"], 9);
    assert_eq!(steps[1]["count"]["received"], steps[2]["count"]["received"]);
    value["revision"].as_u64().expect("a revision")
}

#[test]
fn the_host_works_out_a_document_through_its_embedded_worker() {
    let host = Host::start("document");
    assert_eq!(host.call("core_identity", &json!({})).status, 200);
    let revision = assert_order_lines_document(&host);

    // The rows after the last step are the lines the document keeps.
    assert_nine_lines(&rows_after_last_step(&host, revision), &host);

    // The worker answered it all as one process, which the host did not start twice.
    #[cfg(any(unix, windows))]
    assert_eq!(host.workers().len(), 1);
}

#[test]
fn the_host_reads_the_tables_of_the_sample_through_its_embedded_worker() {
    let host = Host::start("tables");
    let graph = host.call("graph", &json!({}));
    assert_eq!(graph.status, 200, "{}\n{}", graph.json(), host.log());
    let graph = graph.json();
    let nodes = graph["nodes"].as_array().expect("the graph's nodes");
    let named = |name: &str| {
        nodes
            .iter()
            .find(|node| node["name"] == name)
            .unwrap_or_else(|| panic!("the sample has no node {name}: {graph}"))
    };
    // A source's columns are the worker's schema of its file: Parquet for the orders, CSV for
    // the customers.
    let columns = |node: &Value| -> Vec<String> {
        node["columns"]
            .as_array()
            .unwrap_or_else(|| panic!("a node with columns: {node}"))
            .iter()
            .map(|column| {
                format!(
                    "{}: {}",
                    column["name"].as_str().unwrap(),
                    column["dtype"].as_str().unwrap()
                )
            })
            .collect()
    };
    assert_eq!(
        columns(named("Orders")),
        [
            "order_id: Int64",
            "customer_id: Int64",
            "product_id: Int64",
            "quantity: Int64",
            "ordered_at: Datetime(us)",
        ]
    );
    assert_eq!(
        columns(named("Customers")),
        ["customer_id: Int64", "customer: String", "region: String"]
    );
    assert_eq!(
        columns(named("Categories")),
        ["category: String", "description: String"]
    );

    // The tables a transform reads are the worker's too: the one its steps start from, and what
    // each input it takes holds.
    let inputs = host.call("node_inputs", &json!({ "node": ORDER_LINES }));
    assert_eq!(inputs.status, 200, "{}\n{}", inputs.json(), host.log());
    let inputs = inputs.json();
    assert_eq!(
        columns(&inputs["source"]),
        columns(named("Orders")),
        "the steps start from the orders"
    );
    let inputs = inputs["inputs"]
        .as_array()
        .expect("the inputs of the transform");
    let table = inputs
        .iter()
        .find(|input| input["name"] == "products")
        .unwrap_or_else(|| panic!("the transform takes the products: {inputs:?}"));
    assert_eq!(table["kind"], "table");
    assert_eq!(
        columns(table),
        [
            "product_id: Int64",
            "product: String",
            "category: String",
            "unit_price: Float64",
        ]
    );
    let value = inputs
        .iter()
        .find(|input| input["name"] == "min_quantity")
        .unwrap_or_else(|| panic!("the transform takes a minimum quantity: {inputs:?}"));
    assert_eq!(
        (value["dtype"].as_str(), value["value"].as_str()),
        (Some("Int64"), Some("2"))
    );
}

/// A worker that is killed is no loss to the person: the host's next read starts the worker that
/// replaces it, and the same document is served from that one. The view's Retry starts no worker
/// where one is healthy, before the worker is killed and after.
#[cfg(any(unix, windows))]
#[test]
fn the_host_serves_the_same_rows_from_a_new_worker_when_the_worker_is_killed() {
    let host = Host::start("recovery");
    let revision = assert_order_lines_document(&host);
    assert_nine_lines(&rows_after_last_step(&host, revision), &host);
    let [first] = host.workers()[..] else {
        panic!("the host runs one worker: {:?}", host.workers());
    };

    // The view's Retry on a worker that is healthy starts no other: the same process serves on.
    assert_eq!(host.call("retry_engine", &json!({})).status, 200);
    assert_eq!(host.workers(), [first]);

    stop_worker(&host, first);
    wait_until("the killed worker is gone", || !is_running(first));

    assert_nine_lines(&rows_after_last_step(&host, revision), &host);
    let [second] = host.workers()[..] else {
        panic!("the host runs one worker: {:?}", host.workers());
    };
    assert_ne!(
        first, second,
        "the rows came from a worker that replaced the first"
    );

    // The view's Retry asks for a worker where there is none and leaves the one there.
    assert_eq!(host.call("retry_engine", &json!({})).status, 200);
    assert_eq!(host.workers(), [second]);
    assert_nine_lines(&rows_after_last_step(&host, revision), &host);
}

/// The worker lives and ends with the host that started it: where the host ends without asking,
/// as a crash does, the worker finds its input closed and ends too.
#[cfg(any(unix, windows))]
#[test]
fn the_worker_ends_when_the_host_that_started_it_does() {
    let mut host = Host::start("ending");
    assert_order_lines_document(&host);
    let [worker] = host.workers()[..] else {
        panic!("the host runs one worker: {:?}", host.workers());
    };
    host.child.kill().expect("end the host");
    host.child.wait().expect("reap the host");
    wait_until("the worker ends with its host", || !is_running(worker));
}
