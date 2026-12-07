#!/usr/bin/env python3
"""Check the Polars allocator in the workspace targets that run the adapter."""

import json
import re
import subprocess
from pathlib import Path


ROOT = Path(__file__).resolve().parent.parent
PROBE = "polars_allocator_is_selected"
CARGO = ["cargo"]
FLAGS = ["--offline", "--locked"]
DECLARATION = "dageist_polars::declare_polars_allocator!();"
HOST_GUARD = '#[cfg(any(test, feature = "embedded-polars"))]'
CRATE_ATTRIBUTES = {
    "#![forbid(unsafe_code)]",
    "#![deny(clippy::dbg_macro, clippy::print_stderr, clippy::print_stdout)]",
}
HOST_SUBSYSTEM = [
    "#![cfg_attr(",
    'all(not(debug_assertions), not(feature = "embedded-polars")),',
    'windows_subsystem = "windows"',
    ")]",
]

ADAPTER = "dageist-polars"
# The allocator is declared by the macro the adapter exports, wherever an executable declares it.
INVOCATION = re.compile(r"\bdeclare_polars_allocator!\(\)")
# Executables that link the adapter and run no Polars in their own process, so they select no
# allocator: each starts the host as a child process, and the child's own check covers it.
EXEMPT = {
    ("dageist-tauri", "test", "real_worker"): "serves the sample through a worker child process",
    ("dageist-tauri", "test", "worker_dispatch"): "starts the host and its worker as children",
}
# The kinds of target that are executables the check can probe or find unselected.
EXECUTABLE_KINDS = {"bin", "test", "example"}
# The adapter's own library runs Polars in its unit tests, so its test build selects the allocator
# too, and dropping the declaration from it is found like dropping it from an executable.
TESTED_LIBRARIES = {(ADAPTER, "lib")}


def resolved_targets():
    metadata = subprocess.run(
        [*CARGO, "metadata", *FLAGS, "--format-version", "1", "--no-deps"],
        cwd=ROOT,
        check=True,
        encoding="utf-8",
        stdout=subprocess.PIPE,
    )
    packages = json.loads(metadata.stdout)["packages"]
    # Every package that is the adapter or depends on it, as a normal, optional or
    # development dependency, links Polars into its executables.
    linking = [
        package
        for package in packages
        if package["name"] == ADAPTER
        or any(dependency["name"] == ADAPTER for dependency in package["dependencies"])
    ]
    if not any(package["name"] == ADAPTER for package in linking):
        raise SystemExit(f"Missing the package {ADAPTER}")
    result = {}
    exempt_seen = set()
    for package in linking:
        name = package["name"]
        for target in package["targets"]:
            kind = target["kind"][0]
            slot = (kind, target["name"])
            source = Path(target["src_path"])
            if INVOCATION.search(source.read_text(encoding="utf-8")):
                result[(package["id"], *slot)] = (name, source)
            elif kind in EXECUTABLE_KINDS or (name, kind) in TESTED_LIBRARIES:
                if (name, *slot) not in EXEMPT:
                    raise SystemExit(
                        f"{name} {kind} {target['name']} runs the adapter and does not declare "
                        "the Polars allocator; declare it or list it in EXEMPT with its reason"
                    )
                exempt_seen.add((name, *slot))
    stale = EXEMPT.keys() - exempt_seen
    if stale:
        raise SystemExit(f"Exempt targets that are not in the workspace: {sorted(stale)}")
    return result


def build_probes(expected):
    packages = sorted({package for package, _ in expected.values()})
    command = [*CARGO, "test", *FLAGS, "--no-run", "--all-targets", "--message-format=json"]
    for package in packages:
        command.extend(("-p", package))
    probes = {}
    with subprocess.Popen(command, cwd=ROOT, encoding="utf-8", stdout=subprocess.PIPE) as build:
        for line in build.stdout:
            try:
                record = json.loads(line)
            except ValueError:
                continue
            if record.get("reason") == "compiler-message":
                rendered = record["message"].get("rendered")
                if rendered:
                    print(rendered, end="")
            if record.get("reason") != "compiler-artifact" or not record.get("executable"):
                continue
            if not record["profile"]["test"]:
                continue
            target = record["target"]
            key = (record["package_id"], target["kind"][0], target["name"])
            if key in expected:
                probes[key] = record["executable"]
        if build.wait() != 0:
            raise SystemExit("Failed to build the allocator probes")
    return probes


def check_declarations(expected):
    # Require the allocator at the top of the executable. The host uses it
    # only when its test or embedded feature links the adapter.
    for (_, kind, name), (package, source) in expected.items():
        if kind not in ("bin", "example"):
            continue
        items = [
            line.strip()
            for line in source.read_text(encoding="utf-8").splitlines()
            if line.strip()
            and not line.lstrip().startswith("//")
            and line.strip() not in CRATE_ATTRIBUTES
        ]
        host = (package, kind, name) == ("dageist-tauri", "bin", "dageist")
        if host and items[:len(HOST_SUBSYSTEM)] == HOST_SUBSYSTEM:
            items = items[len(HOST_SUBSYSTEM):]
        prefix = [HOST_GUARD, DECLARATION] if host else [DECLARATION]
        if items[:len(prefix)] != prefix or items.count(DECLARATION) != 1:
            label = f"{package} {kind} {name}"
            selection = "test/embedded-polars" if host else "unconditional"
            raise SystemExit(f"Missing {selection} allocator declaration for {label}")


def check_probes(expected, probes):
    for key, (package, source) in expected.items():
        _, kind, name = key
        label = f"{package} {kind} {name}"
        if key not in probes:
            raise SystemExit(f"Missing allocator probe executable for {label}")
        run = subprocess.run(
            [probes[key], "--ignored", "--exact", PROBE, "--test-threads=1"],
            cwd=ROOT,
            encoding="utf-8",
            capture_output=True,
            timeout=120,
        )
        if run.returncode or not re.search(r"test result: ok\. 1 passed; 0 failed;", run.stdout):
            print(run.stdout, end="")
            print(run.stderr, end="")
            raise SystemExit(f"Allocator probe did not pass for {label}")
        print(f"Verified {label}")


if __name__ == "__main__":
    targets = resolved_targets()
    check_declarations(targets)
    check_probes(targets, build_probes(targets))
