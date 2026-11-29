"""Measure edit responses from the host test executable on disposable workspaces."""

import argparse
from contextlib import contextmanager
import http.client
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


TEST = "bridge::tests::serve_edit_latency"
TESTS = Path(__file__).resolve().parent


class MeasurementError(Exception):
    pass


def require(condition, message):
    if not condition:
        raise MeasurementError(message)


@contextmanager
def bridge(binary, fixture, timeout, saved_log):
    with tempfile.TemporaryDirectory(prefix="dageist-edit-measure-") as directory:
        scratch = Path(directory).resolve()
        logfile = saved_log or scratch / "bridge.log"
        env = {
            **os.environ,
            "DAGEIST_EDIT_MEASURE_FIXTURE": str(fixture),
            "DAGEIST_EDIT_MEASURE_SCRATCH": str(scratch),
        }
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
                yield Bridge(port, timeout)
            finally:
                process.stdin.close()
                try:
                    status = process.wait(timeout=min(timeout, 5.0))
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
                    raise MeasurementError("the bridge did not stop when its input closed")
            require(status == 0, f"the bridge exited with status {status}")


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
        "place": {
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
        start = next(slot for slot in view["slots"] if slot["slot"]["kind"] == "start")
        require(
            start["from"] == {"kind": "table", "node": previous},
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
    require(value["kind"] in {"choice", "flag"}, "timed edits need an integer, choice or flag")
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


def measure(client, workload, spec, warmups, samples):
    node, state, index, edit = prepare(client, workload, spec)
    require(steps(state)[index]["call"]["entry"] == edit["entry"], "unexpected target operation")
    check_run(state)
    parameter = edit["parameter"]
    values = edit["values"]
    require(len(values) == 2 and values[0] != values[1], "expected two different edit values")
    before = argument(state, index, parameter)
    initial_revision = state["revision"]
    original_steps = [step["id"] for step in steps(state)]
    lengths = []
    for _ in range(warmups + samples):
        value = values[1] if displayed(values[0]) == before else values[0]
        state, elapsed = client.edit_document(node, state, set_argument(state, index, parameter, value))
        after = argument(state, index, parameter)
        require(after == displayed(value) and after != before, f"{parameter} did not change to {value}")
        require([step["id"] for step in steps(state)] == original_steps, "the edit changed the steps")
        check_run(state)
        lengths.append(elapsed)
        before = after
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


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, action="append", required=True,
                        help="host test executable (repeat to compare builds)")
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
    if args.bridge_logs is not None:
        args.bridge_logs.mkdir(parents=True, exist_ok=True)
    return args


def main():
    args = parse_args()
    fixture = args.fixture.resolve(strict=True)
    config = json.loads(args.workload_file.read_text())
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
