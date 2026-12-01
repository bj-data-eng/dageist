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

# Some application-side test targets still run the adapter through dev dependencies.
SELECTED = {
    "dageist": {("test", "sample"), ("test", "session")},
    "dageist-polars": {("bin", "dageist-polars-engine")},
}
BY_KIND = {
    "dageist-polars": {"lib", "bin", "test", "example"},
    "dageist-polars-fuzz": {"test"},
    "dageist-tauri": {"bin"},
}


def resolved_targets():
    metadata = subprocess.run(
        [*CARGO, "metadata", *FLAGS, "--format-version", "1", "--no-deps"],
        cwd=ROOT,
        check=True,
        text=True,
        stdout=subprocess.PIPE,
    )
    packages = {p["name"]: p for p in json.loads(metadata.stdout)["packages"]}
    result = {}
    for name in sorted(SELECTED.keys() | BY_KIND.keys()):
        package = packages[name]
        chosen = set()
        for target in package["targets"]:
            kind = target["kind"][0]
            slot = (kind, target["name"])
            if kind not in BY_KIND.get(name, ()) and slot not in SELECTED.get(name, ()):
                continue
            chosen.add(slot)
            result[(package["id"], *slot)] = (name, Path(target["src_path"]))
        if not chosen or SELECTED.get(name, set()) - chosen:
            raise SystemExit(f"Missing native targets for {name}")
    return result


def build_probes(expected):
    packages = sorted({package for package, _ in expected.values()})
    command = [*CARGO, "test", *FLAGS, "--no-run", "--all-targets", "--message-format=json"]
    for package in packages:
        command.extend(("-p", package))
    probes = {}
    with subprocess.Popen(command, cwd=ROOT, text=True, stdout=subprocess.PIPE) as build:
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
            for line in source.read_text().splitlines()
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
            text=True,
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
