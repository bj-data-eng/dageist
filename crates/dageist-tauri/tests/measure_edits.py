"""Measure edit responses from the host test executable on disposable workspaces.

The driver starts the ignored test `bridge::tests::serve_edit_latency` of the host test
executable. The test serves the real edit routes on a loopback port from a disposable copy of the
workspace in `--fixture`. The driver sends edits through these routes and times each one through
the whole response. It owns the workspace and the server and closes both after the run.

Build the view, then build the host test executable in the `measure` profile:

    npm --prefix ui run build
    cargo test --offline --locked --profile measure -p dageist-tauri --bin dageist --no-run

Pass the path of that executable to `--binary`. The recipe in `corpus/edit-latency.json` names two
workloads. `sample` changes an argument of the join in the orders sample. `generated` builds a chain
of transforms from the orders source and changes an argument of one step in the last transform.
Each accepted reply must carry the next revision, the same step identifiers, the requested value
and a complete run report. The driver runs `--warmups` untimed edits and `--samples` timed edits.
It reports the minimum, median, 95th percentile and maximum of the timed edits.

With `--worker`, each trial runs each workload twice, in alternating order. One run uses the
in-process engine, and one run uses the standalone worker at that path. Both runs must give the same
replies. The `sample` workload then needs `--oracle-python`, an interpreter with the pinned Python
Polars, to check the rows of the unordered join. `--parity-dir` keeps the complete replies of each
run. Build the standalone worker in the same profile as the host test executable:

    cargo build --offline --locked --profile measure -p dageist-polars --bin dageist-polars-engine

Run the driver with `--help` for every option.
"""

import argparse
from collections import Counter
from contextlib import contextmanager
from copy import deepcopy
import hashlib
import http.client
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time
import uuid


TEST = "bridge::tests::serve_edit_latency"
TESTS = Path(__file__).resolve().parent


class MeasurementError(Exception):
    pass


def require(condition, message):
    if not condition:
        raise MeasurementError(message)


@contextmanager
def bridge(binary, fixture, timeout, saved_log, *, matched=False, worker=None):
    with tempfile.TemporaryDirectory(prefix="dageist-edit-measure-") as directory:
        scratch = Path(directory).resolve()
        logfile = saved_log or scratch / "bridge.log"
        env = {
            **os.environ,
            "DAGEIST_EDIT_MEASURE_FIXTURE": str(fixture),
            "DAGEIST_EDIT_MEASURE_SCRATCH": str(scratch),
        }
        env.pop("DAGEIST_EDIT_MEASURE_WORKER", None)
        if worker is not None:
            env["DAGEIST_EDIT_MEASURE_WORKER"] = str(worker)
        with logfile.open("xb") as log, subprocess.Popen(
            [binary, "--exact", TEST, "--ignored", "--nocapture"],
            env=env,
            stdin=subprocess.PIPE,
            stdout=log,
            stderr=subprocess.STDOUT,
        ) as process:
            try:
                port_file = scratch / "port"
                deadline = time.monotonic() + timeout
                while not port_file.is_file():
                    require(process.poll() is None, f"{binary.name} exited before bridge readiness")
                    require(time.monotonic() < deadline, "waiting for the bridge timed out")
                    time.sleep(0.02)
                port = int(port_file.read_text())
                require(0 < port < 65536, "the bridge reported an invalid port")
                client = Bridge(port, timeout)
                client.workspace = scratch / "workspace"
                client.pid = process.pid
                yield client
            finally:
                process.stdin.close()
                try:
                    status = process.wait(timeout=min(timeout, 5.0))
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
                    raise MeasurementError("the bridge did not stop when its input closed")
            require(status == 0, f"the bridge exited with status {status}")
            if matched:
                client.engine = json.loads((scratch / "engine.json").read_text())
                expected = "in-process" if worker is None else "worker"
                require(client.engine.get("mode") == expected, f"expected the {expected} engine")
                if worker is not None:
                    identity = client.engine
                    require(identity["initial_epoch"] == identity["final_epoch"] > 0,
                            "the worker changed during the trial")
                    welcome = identity["welcome"]
                    require(set(welcome["capabilities"]) == {"questions", "frames", "tables", "documents"}
                            and all(len(welcome[field]) == 64 and int(welcome[field], 16) > 0
                                    for field in ("build", "compatibility")),
                            "the worker did not report its verified build and capabilities")


class Bridge:
    def __init__(self, port, timeout):
        self.port = port
        self.timeout = timeout

    def call(self, command, arguments):
        payload = json.dumps(arguments, separators=(",", ":")).encode()
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=self.timeout)
        try:
            start = time.perf_counter_ns()
            connection.request(
                "POST", f"/bridge/{command}", payload, {"Content-Type": "application/json"}
            )
            response = connection.getresponse()
            body = response.read()
            elapsed = time.perf_counter_ns() - start
        finally:
            connection.close()
        answer = json.loads(body)
        require(response.status == 200, f"{command}: HTTP {response.status}: {answer}")
        require(isinstance(answer, dict), f"{command} returned no JSON object")
        return answer, elapsed

    def graph(self):
        return self.call("graph", {})[0]

    def edit_graph(self, graph, edit):
        answer, _ = self.call("edit_graph", {"revision": graph["revision"], "edit": edit})
        require(answer.get("kind") == "edited", f"graph edit was refused: {answer}")
        changed = answer["graph"]
        require(changed["revision"] == graph["revision"] + 1, "graph revision did not advance")
        return changed, answer["added"]

    def document(self, node):
        return self.call("node_document", {"node": node})[0]

    def edit_document(self, node, state, edit):
        revision = state["revision"]
        answer, elapsed = self.call("edit_document", {"node": node, "revision": revision, "edit": edit})
        require(answer.get("status") == "edited", f"document edit was refused: {answer}")
        require(answer["revision"] == revision + 1, f"revision did not advance from {revision}")
        return answer, elapsed


def steps(state):
    return state["document"]["steps"]


def check_run(state):
    document = steps(state)
    reports = state["run"]["steps"]
    require(
        [step["id"] for step in document] == [report["id"] for report in reports],
        "run report did not cover the document's steps in order",
    )
    for report in reports:
        require(
            report["outcome"]["status"] == "valid" and report["count"]["kind"] == "counted",
            f"step {report['id']} did not run successfully: {report['outcome']}, {report['count']}",
        )


def set_argument(state, index, parameter, value):
    return {
        "kind": "setArgument",
        "location": {
            "stepIndex": index,
            "stepId": steps(state)[index]["id"],
            "path": [{"kind": "parameter", "name": parameter}],
        },
        "value": value,
    }


def unique_node(graph, name, kind):
    matches = [node for node in graph["nodes"] if node["name"] == name and node["kind"] == kind]
    require(len(matches) == 1, f"expected one {kind} named {name!r}")
    return matches[0]["id"]


def generate(client, spec):
    graph = client.graph()
    source = unique_node(graph, spec["source"], "source")
    # Keep the source from the checked-in fixture and replace the graph that uses it.
    for node in reversed(graph["nodes"]):
        if node["id"] != source:
            graph, _ = client.edit_graph(graph, {"edit": "remove", "node": node["id"]})

    previous = source
    count = spec["transforms"]
    require(count > 0, "the generated graph needs at least one transform")
    for index in range(count):
        graph, node = client.edit_graph(
            graph, {"edit": "add", "kind": "transform", "follows": previous,
                    "name": f"Transform {index + 1:02d}"}
        )
        require(isinstance(node, str), "the added transform has no id")
        view = next(candidate for candidate in graph["nodes"] if candidate["id"] == node)
        table_slot = next(slot for slot in view["slots"] if slot["slot"]["kind"] == "table")
        require(
            table_slot["from"] == {"kind": "table", "node": previous},
            "the added transform is not connected to the previous node",
        )
        state = client.document(node)
        require(not steps(state), "an added transform did not start empty")
        for step_index, spec_step in enumerate(spec["steps"]):
            entry = spec_step["entry"]
            state, _ = client.edit_document(
                node, state, {"kind": "addStep", "at": step_index, "entry": entry,
                              "frame": {"columns": [], "tables": []}}
            )
            require(steps(state)[step_index]["call"]["entry"] == entry, f"missing step {entry}")
            for parameter, value in spec_step.get("arguments", {}).items():
                state, _ = client.edit_document(
                    node, state, set_argument(state, step_index, parameter, value)
                )
        check_run(state)
        previous = node
    require(
        len(steps(state)) == len(spec["steps"]) and len(graph["nodes"]) == count + 1,
        "the generated graph does not have the requested shape",
    )
    return previous, state, spec["edit"]["stepIndex"], spec["edit"]


def prepare(client, workload, spec):
    if workload == "generated":
        return generate(client, spec)
    node = unique_node(client.graph(), spec["node"], "transform")
    state = client.document(node)
    indices = [index for index, step in enumerate(steps(state)) if step["id"] == spec["step"]]
    require(len(indices) == 1, f"expected one step with id {spec['step']!r}")
    return node, state, indices[0], spec


def displayed(value):
    if value["kind"] == "integer":
        return {"kind": "integer", "shown": str(value["value"])}
    require(value["kind"] in {"choice", "boolean"}, "timed edits need an integer, choice or boolean")
    return value


def argument(state, index, parameter):
    given = steps(state)[index]["call"]["arguments"]
    return next((arg["value"] for arg in given if arg["parameter"] == parameter), None)


def distribution(ns):
    if not ns:
        return {"count": 0, "samples_ms": []}
    millis = [length / 1_000_000 for length in ns]
    ordered = sorted(millis)
    return {
        "count": len(millis),
        "min_ms": ordered[0],
        "median_ms": statistics.median(millis),
        "p95_ms": ordered[math.ceil(0.95 * len(ordered)) - 1],
        "max_ms": ordered[-1],
        "samples_ms": millis,
    }


def measure(client, workload, spec, warmups, samples, *, replies=None):
    node, state, index, edit = prepare(client, workload, spec)
    require(steps(state)[index]["call"]["entry"] == edit["entry"], "unexpected target operation")
    check_run(state)
    parameter = edit["parameter"]
    values = edit["values"]
    require(len(values) == 2 and values[0] != values[1], "expected two different edit values")
    before = argument(state, index, parameter)
    initial_revision = state["revision"]
    original_steps = [step["id"] for step in steps(state)]
    if replies is not None:
        replies["initial_document"] = state
        replies["edits"] = []
    lengths = []
    for _ in range(warmups + samples):
        value = values[1] if displayed(values[0]) == before else values[0]
        state, elapsed = client.edit_document(node, state, set_argument(state, index, parameter, value))
        after = argument(state, index, parameter)
        require(after == displayed(value) and after != before, f"{parameter} did not change to {value}")
        require([step["id"] for step in steps(state)] == original_steps, "the edit changed the steps")
        check_run(state)
        lengths.append(elapsed)
        if replies is not None:
            replies["edits"].append({"value": value, "answer": state})
        before = after
    if replies is not None:
        replies["graph"] = client.graph()
        replies["inputs"] = client.call("node_inputs", {"node": node})[0]
        replies["target"] = node
    return {
        "workload": workload,
        "entry": edit["entry"],
        "parameter": parameter,
        "values": values,
        "initial_revision": initial_revision,
        "final_revision": state["revision"],
        "warmup": distribution(lengths[:warmups]),
        "sample": distribution(lengths[warmups:]),
    }


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def declared_files(fixture):
    files = {}
    for record in (fixture / "nodes").glob("*/node.json"):
        node = json.loads(record.read_text())
        if node["kind"] in {"source", "output"} and node.get("file") is not None:
            file = node["file"]
            path = Path(file["path"])
            require(not path.is_absolute() and ".." not in path.parts,
                    f"benchmark file is outside its declared workspace: {path}")
            files[record.parent.name] = (node["kind"], file)
    return files


def file_state(path):
    if not os.path.lexists(path):
        return None
    require(path.is_file() and path == path.resolve(strict=True), f"expected a resolved regular file: {path}")

    def stamp():
        facts = path.stat()
        return {"device": facts.st_dev, "inode": facts.st_ino, "bytes": facts.st_size,
                "modified_ns": facts.st_mtime_ns, "changed_ns": facts.st_ctime_ns}

    before = stamp()
    sha256 = digest(path)
    require(stamp() == before, f"the benchmark file changed while being hashed: {path}")
    return {**before, "sha256": sha256}


def workspace_files(workspace, fixture, files):
    states = {}
    for node, (kind, file) in files.items():
        relative = file["path"]
        path = workspace / relative
        expected = file_state(fixture / relative)
        copy = file_state(path)
        require(kind != "source" or expected is not None, f"configured source is absent: {relative}")
        require((copy is None and expected is None)
                or (copy is not None and expected is not None and copy["sha256"] == expected["sha256"]),
                f"configured {kind} presence or bytes differ: {relative}")
        states[node] = {"path": str(path), "file": copy}
    return states


def process_identity(host_pid, worker, selected):
    children = subprocess.run(["ps", "-axww", "-o", "pid=,ppid=,command="],
                              capture_output=True, text=True, check=True, timeout=5)
    matches = []
    for row in children.stdout.splitlines():
        fields = row.split(maxsplit=2)
        if len(fields) == 3 and int(fields[1]) == host_pid and fields[2] == str(worker):
            matches.append(int(fields[0]))
    require(len(matches) == int(selected), "the bridge has an unexpected stock child process")
    return {"host_pid": host_pid, "worker_pid": matches[0] if matches else None}


def resolve_inputs(replies, workspace, files, states, workload, spec):
    """Check the exact graph, then translate only fresh transform IDs and copy paths."""
    nodes = replies["graph"]["nodes"]
    ids = {node["id"]: node["id"] for node in nodes}
    names = {node["name"]: node for node in nodes}
    require(len(nodes) == len(ids) == len(names), "the graph has duplicate identities")
    if workload == "generated":
        previous = names[spec["source"]]["id"]
        for index in range(1, spec["transforms"] + 1):
            name = f"Transform {index:02d}"
            node = names[name]
            id_ = uuid.UUID(node["id"])
            require(node["kind"] == "transform" and id_.version == 7 and str(id_) == node["id"],
                    f"expected a fresh transform UUID for {name}")
            table_slots = [slot["from"] for slot in node["slots"] if slot["slot"]["kind"] == "table"]
            require(table_slots == [{"kind": "table", "node": previous}], f"wrong input for {name}")
            ids[node["id"]] = name
            previous = node["id"]
        require(len(nodes) == spec["transforms"] + 1 and replies["target"] == previous,
                "the measured edit did not reach the complete generated chain")
    else:
        require(replies["target"] == names[spec["node"]]["id"], "wrong Orders target")

    resolved = []
    for node in nodes:
        original_id = node["id"]
        node["id"] = ids[original_id]
        for slot in node["slots"]:
            if slot["from"] is not None:
                slot["from"]["node"] = ids[slot["from"]["node"]]
            for fit in slot["feeds"]:
                fit["node"] = ids[fit["node"]]
        for fit in node["newInput"] or []:
            fit["node"] = ids[fit["node"]]
        if node["kind"] in {"source", "output"} and node["file"] is not None:
            kind, declared = files[original_id]
            absolute = workspace / declared["path"]
            require(node["kind"] == kind and node["file"] == {**declared, "path": str(absolute)},
                    f"the graph resolved a different {kind} location for {node['name']}")
            file = states[original_id]["file"]
            resolved.append({"node": node["id"], **declared,
                             "bytes": file["bytes"] if file else None,
                             "sha256": file["sha256"] if file else None})
            node["file"]["path"] = declared["path"]
        else:
            require(original_id not in files, f"the graph lost the file declared for {node['name']}")
    replies["target"] = ids[replies["target"]]
    replies["resolved_files"] = resolved
    return {name: id_ for id_, name in ids.items() if name != id_}


def encode(replies):
    return json.dumps(replies, ensure_ascii=True, sort_keys=True, separators=(",", ":"))


def orders_oracle(args, fixture):
    source = TESTS.parents[2] / "vendor" / "polars"
    tag = subprocess.check_output(["git", "-C", source, "describe", "--tags", "--exact-match", "HEAD"],
                                  text=True, timeout=5).strip()
    require(tag.startswith("py-"), "the Orders oracle needs the pinned Python Polars release tag")
    return json.loads(subprocess.check_output([
        str(args.oracle_python.absolute()), "-I", str(TESTS / "measure_orders_rows.py"),
        str(fixture), str(args.workload_file.resolve(strict=True)), tag.removeprefix("py-"),
    ], text=True, timeout=30))


def qualify_unordered_samples(replies, oracle):
    """Verify positional samples jointly against all rows, retaining their raw copies."""
    qualified = 0
    for edit in replies["edits"]:
        if edit["value"] != {"kind": "choice", "word": "none"}:
            continue
        report = edit["answer"]["run"]["steps"]
        require([step["id"] for step in report] == [step["id"] for step in oracle["steps"]],
                "the unordered Orders report has different steps from the oracle")
        received = oracle["source_rows"]
        for step, expected in zip(report, oracle["steps"], strict=True):
            count = step["count"]
            rows = expected["rows"]
            require(count["received"] == received and count["kept"] == len(rows),
                    f"the unordered Orders row counts differ at {step['id']}")
            received = len(rows)
            if not count["first"]:
                continue
            fields = {field["name"]: index for index, field in enumerate(expected["columns"])}
            indices = [fields[entry["name"]] for entry in count["first"]]
            require(len(set(indices)) == len(indices), "duplicate first-value column")
            shown = [entry["values"]["shown"] for entry in count["first"]]
            samples = min(4, len(rows))
            require(all(len(values) == samples for values in shown)
                    and all(entry["values"]["more"] == len(rows) - samples for entry in count["first"]),
                    f"unexpected first-value bounds at {step['id']}")
            valid = Counter(tuple(row[index] for index in indices) for row in rows)
            require(Counter(zip(*shown, strict=True)) <= valid,
                    f"unordered first-value tuples do not occur with that multiplicity at {step['id']}")
            for entry in count["first"]:
                del entry["values"]["shown"]
        qualified += 1
    return qualified


def prove_orders_rows(args, fixture, spec, binary, worker, oracle):
    for mode, selected in (("in-process", None), ("worker", worker)):
        log = args.bridge_logs / f"orders-full-rows-{mode}.log" if args.bridge_logs else None
        resolved = []
        with bridge(binary, fixture, args.timeout, log, matched=True, worker=selected) as client:
            node, state, index, _ = prepare(client, "sample", spec)
            value = {"kind": "choice", "word": "none"}
            state, _ = client.edit_document(node, state, set_argument(state, index, spec["parameter"], value))
            check_run(state)
            require(argument(state, index, spec["parameter"]) == value, "the unordered join is not selected")
            for expected in oracle["steps"]:
                answer, _ = client.call("rows_after_step", {"node": node, "revision": state["revision"],
                                                             "step": expected["id"], "limit": len(expected["rows"]) + 1})
                require(answer["columns"] == expected["columns"]
                        and Counter(map(tuple, answer["rows"])) == Counter(map(tuple, expected["rows"])),
                        f"{mode} full unordered rows differ from Polars at {expected['id']}")
                resolved.append({"step": expected["id"], "preview": answer})
        if selected is not None and args.worker_build is not None:
            require(client.engine["welcome"]["build"] == args.worker_build, "the preview worker build differs")
        if args.parity_dir:
            (args.parity_dir / f"orders-full-rows-{mode}.json").write_text(encode({
                "engine": client.engine, "revision": state["revision"], "steps": resolved,
            }) + "\n")


def matched_runs(args, fixture, config, binary, worker):
    require(binary != worker and os.access(worker, os.X_OK), "an executable stock worker is required")
    files = declared_files(fixture)
    identities = {"host_sha256": digest(binary), "worker_sha256": digest(worker),
                  "recipe_sha256": digest(args.workload_file)}
    workloads = args.workload or ("sample", "generated")
    oracle = orders_oracle(args, fixture) if "sample" in workloads else None
    result, build = [], None
    for trial in range(1, args.trials + 1):
        for workload in workloads:
            lanes = [("in-process", None), ("worker", worker)]
            if trial % 2 == 0:
                lanes.reverse()
            proofs = {}
            for mode, selected in lanes:
                label = f"{trial:02d}-{workload}-{mode}"
                log = args.bridge_logs / f"{label}.log" if args.bridge_logs else None
                replies = {}
                with bridge(binary, fixture, args.timeout, log, matched=True, worker=selected) as client:
                    initial_processes = process_identity(client.pid, worker, selected is not None)
                    before = workspace_files(client.workspace, fixture, files)
                    measured = measure(client, workload, config[workload], args.warmups, args.samples,
                                       replies=replies)
                    after = workspace_files(client.workspace, fixture, files)
                    final_processes = process_identity(client.pid, worker, selected is not None)
                    require(before == after, "configured workspace files changed across the timed edit run")
                    require(initial_processes == final_processes, "the child process changed during edits")
                    normalized = deepcopy(replies)
                    generated = resolve_inputs(normalized, client.workspace, files, after, workload,
                                               config[workload])
                qualified = qualify_unordered_samples(normalized, oracle) if workload == "sample" else 0
                proof = encode(normalized)
                proofs[mode] = proof
                record = {"binary": str(binary), "trial": trial, "engine": client.engine,
                          "processes": initial_processes, "unordered_samples_qualified": qualified,
                          "answers_sha256": hashlib.sha256(proof.encode()).hexdigest(), **measured}
                if args.parity_dir:
                    (args.parity_dir / f"{label}.json").write_text(encode({
                        "measurement": record, "generated_node_ids": generated, "raw_replies": replies,
                        "replies": normalized, "files_before": before, "files_after": after,
                    }) + "\n")
                if selected is not None:
                    welcome = client.engine["welcome"]
                    if args.worker_build is not None:
                        require(welcome["build"] == args.worker_build, "the worker differs from the attested build")
                    if build is None:
                        build = welcome
                    require(welcome == build, "the verified worker build changed between trials")
                result.append(record)
            require(proofs["in-process"] == proofs["worker"],
                    f"complete graph, inputs or edit replies differ for {workload} trial {trial}")
    if oracle is not None:
        prove_orders_rows(args, fixture, config["sample"], binary, worker, oracle)
        if args.parity_dir:
            (args.parity_dir / "orders-oracle.json").write_text(encode(oracle) + "\n")
    require(identities["host_sha256"] == digest(binary) and identities["worker_sha256"] == digest(worker)
            and identities["recipe_sha256"] == digest(args.workload_file),
            "a benchmark executable or recipe changed during the trials")
    return {"fixture": str(fixture), "worker": str(worker), "artifacts": identities, "runs": result,
            "unordered_orders_oracle": oracle["version"] if oracle else None}


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, action="append", required=True,
                        help="host test executable (repeat to compare builds)")
    parser.add_argument("--worker", type=Path,
                        help="compare both engines using one host test executable and this stock worker")
    parser.add_argument("--worker-build", help="verified build identity from a separate stock handshake")
    parser.add_argument("--oracle-python", type=Path, help="interpreter with pinned Polars for matched Orders")
    parser.add_argument("--trials", type=int, default=1,
                        help="number of fresh matched runs of each workload and engine")
    parser.add_argument("--parity-dir", type=Path, help="new directory for complete matched replies")
    parser.add_argument("--fixture", type=Path, default=TESTS.parents[2] / "samples/orders",
                        help="raw workspace copied separately for every run")
    parser.add_argument("--workload-file", type=Path, default=TESTS / "corpus/edit-latency.json")
    parser.add_argument("--workload", choices=("sample", "generated"), action="append",
                        help="run only the specified workload (repeat for both)")
    parser.add_argument("--warmups", type=int, default=10)
    parser.add_argument("--samples", type=int, default=100)
    parser.add_argument("--timeout", type=float, default=60.0,
                        help="startup and per-request timeout in seconds")
    parser.add_argument("--bridge-logs", type=Path,
                        help="save each bridge's output, including diagnostics from counting builds")
    args = parser.parse_args()
    if args.warmups < 0 or args.samples < 1 or not math.isfinite(args.timeout) or args.timeout <= 0:
        parser.error("need nonnegative warmups, positive samples, and a positive finite timeout")
    if args.trials < 1 or (args.worker is None and (args.trials != 1 or args.parity_dir is not None
                                                    or args.worker_build is not None or args.oracle_python)):
        parser.error("matched trials and parity receipts require a worker")
    if args.worker is not None and len(args.binary) != 1:
        parser.error("matched trials use exactly one host test executable")
    if args.worker is not None and "sample" in (args.workload or ("sample",)) and not args.oracle_python:
        parser.error("matched Orders require --oracle-python with the pinned Python Polars")
    if args.bridge_logs is not None:
        args.bridge_logs.mkdir(parents=True, exist_ok=True)
    if args.parity_dir is not None:
        args.parity_dir.mkdir(parents=True)
    return args


def main():
    args = parse_args()
    fixture = args.fixture.resolve(strict=True)
    config = json.loads(args.workload_file.read_text())
    if args.worker is not None:
        print(json.dumps(matched_runs(args, fixture, config, args.binary[0].resolve(strict=True),
                                      args.worker.resolve(strict=True)), indent=2))
        return
    result = []
    for index, requested_binary in enumerate(args.binary, start=1):
        binary = requested_binary.resolve(strict=True)
        for workload in args.workload or ("sample", "generated"):
            log = None
            if args.bridge_logs is not None:
                log = args.bridge_logs / f"{index:02d}-{workload}.log"
            with bridge(binary, fixture, args.timeout, log) as client:
                measured = measure(client, workload, config[workload], args.warmups, args.samples)
            result.append({"binary": str(binary), **measured})
    print(json.dumps({"fixture": str(fixture), "runs": result}, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (MeasurementError, OSError, http.client.HTTPException, ValueError, KeyError) as error:
        raise SystemExit(str(error)) from error
