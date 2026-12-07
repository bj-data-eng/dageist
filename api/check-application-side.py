#!/usr/bin/env python3
"""Check that the application side of the workspace is free of Polars.

Polars is the engine's: the adapter and the harness that holds it to Polars build and run it, and
the host embeds the adapter. Every other package of the workspace is the application side: the
core, the contract, the catalogue, the editor, the client, the text form, the notation, the graph,
the workspace, the packs, the fuzz framework and the test support. None of them may have a package
built from `vendor/polars` in its dependency tree, so the application is written against the
engine's contract and a different engine fits behind it.

A package that is added to the workspace is on the application side until this check says
otherwise. What a package depends on is read from Cargo's metadata with every feature on:

- the normal and build dependencies of every application-side package;
- also the dev-dependencies of every application-side package. The core's integration tests
  inject the native adapter, so its one dev-dependency on the adapter is the only edge left out.
"""

import json
import subprocess
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parent.parent
VENDORED = ROOT / "vendor" / "polars"
CARGO = ["cargo"]
FLAGS = ["--offline", "--locked"]

# The packages that build, run or embed Polars. Every other workspace package is the application side.
POLARS_SIDE = {"dageist-polars", "dageist-polars-fuzz", "dageist-tauri"}
# The one development dependency that an application-side package may have on Polars' side: the
# core's integration tests inject the native adapter.
ALLOWED_DEV = {("dageist", "dageist-polars")}


def metadata():
    command = [*CARGO, "metadata", *FLAGS, "--format-version", "1", "--all-features"]
    try:
        result = subprocess.run(
            command,
            cwd=ROOT,
            check=True,
            encoding="utf-8",
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
    except (OSError, subprocess.CalledProcessError) as error:
        said = (getattr(error, "stderr", None) or str(error)).strip()
        print(f"Cannot read the workspace with `{' '.join(command)}`:\n{said}", file=sys.stderr)
        raise SystemExit(1) from None
    return json.loads(result.stdout)


def is_polars(package):
    """Whether the package is Polars: built from `vendor/polars`, or one of Polars' crates."""
    manifest = Path(package["manifest_path"]).resolve()
    if VENDORED in manifest.parents:
        return True
    name = package["name"]
    return name == "polars" or name.startswith("polars-")


def walk(start, nodes, packages):
    """The first path from `start` to a Polars package, or `None` when its tree has none.

    The first step follows normal, build and dev dependencies, but for the one in `ALLOWED_DEV`;
    a dependency's own dev-dependencies are never part of a tree.
    """
    seen = set()
    name = packages[start]["name"]

    def visit(identifier, trail, allowed):
        for dependency in nodes[identifier]["deps"]:
            kinds = {
                kind["kind"]
                for kind in dependency["dep_kinds"]
                if not (
                    kind["kind"] == "dev"
                    and identifier == start
                    and (name, packages[dependency["pkg"]]["name"]) in ALLOWED_DEV
                )
            }
            if not kinds & allowed:
                continue
            target = dependency["pkg"]
            step = [*trail, packages[target]["name"]]
            if is_polars(packages[target]):
                return step
            if target in seen:
                continue
            seen.add(target)
            found = visit(target, step, {None, "build"})
            if found:
                return found
        return None

    return visit(start, [name], {None, "build", "dev"})


def main():
    data = metadata()
    packages = {package["id"]: package for package in data["packages"]}
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    members = [packages[identifier] for identifier in data["workspace_members"]]
    names = {member["name"] for member in members}
    if not POLARS_SIDE <= names:
        raise SystemExit(f"Missing Polars-side packages: {sorted(POLARS_SIDE - names)}")
    application = sorted(
        (member for member in members if member["name"] not in POLARS_SIDE),
        key=lambda member: member["name"],
    )
    failures = []
    for member in application:
        trail = walk(member["id"], nodes, packages)
        if trail:
            failures.append(" -> ".join(trail))
    if failures:
        print("The application side has Polars in its dependency tree:", file=sys.stderr)
        for failure in failures:
            print(f"  {failure}", file=sys.stderr)
        raise SystemExit(1)
    print(
        "No application-side package has Polars in its tree: "
        + ", ".join(member["name"] for member in application)
    )


if __name__ == "__main__":
    main()
