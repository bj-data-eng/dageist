#!/usr/bin/env python3
"""Set up or check the isolated environment for the Python Polars oracle."""

import argparse
import base64
import hashlib
from importlib import import_module
from importlib.metadata import distribution
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import sysconfig
import tempfile
from urllib.parse import unquote, urlparse


VERSION = "2.2.0"
POLARS_WHEEL = (
    "polars-2.2.0-py3-none-any.whl",
    "892770de126ceb0233e7dee9084c69bd49dd3c8939f90c4a53eb7b5dc735d60f",
)
RUNTIMES = {
    "darwin": (
        "polars_runtime_32-2.2.0-cp311-abi3-macosx_11_0_arm64.whl",
        "d4a718a61f58fe852c7770c7a706966d1830518dcb57aac9527eb7fa33924684",
        "_polars_runtime_32/_polars_runtime.abi3.so",
    ),
    "win32": (
        "polars_runtime_32-2.2.0-cp311-abi3-win_amd64.whl",
        "3f2d5e0a7d9e03aef11d382b36dc94246ab481b183ec3607a5d92c587f58dacf",
        "_polars_runtime_32/_polars_runtime.pyd",
    ),
}
# URL-safe base64 without padding, as stored in the Windows wheel's RECORD.
WINDOWS_NATIVE_SHA256 = "TU0odUInQmlPzVld7gUV6Hn5O35Nijp_tHBHXKgx5PA"


def require_supported_host():
    """The pinned native wheels use the CPython 3.11 ABI on macOS arm64 and Windows x64."""
    machine = platform.machine()
    macos = platform.mac_ver()[0] if sys.platform == "darwin" else ""
    supported_platform = (
        sys.platform == "darwin" and machine == "arm64" and macos
        and int(macos.split(".")[0]) >= 11
    ) or (
        sys.platform == "win32" and machine.lower() in ("amd64", "x86_64")
        and sysconfig.get_platform() == "win-amd64"
    )
    if (
        sys.implementation.name != "cpython"
        or sys.version_info.major != 3
        or sys.version_info.minor < 11
        or sysconfig.get_config_var("Py_GIL_DISABLED")
        or not supported_platform
    ):
        raise ValueError(
            "The pinned oracle wheels require standard (GIL-enabled) CPython 3.11+ "
            "on arm64 macOS 11+ or Windows x64"
        )


def pinned_wheels():
    filename, digest, _ = RUNTIMES[sys.platform]
    return {"polars": POLARS_WHEEL, "polars-runtime-32": (filename, digest)}


def require_pinned_release():
    expected = f"py-{VERSION}"
    result = subprocess.run(
        ["git", "-C", "vendor/polars", "describe", "--tags", "--exact-match", "--match", "py-*"],
        capture_output=True, text=True,
    )
    if result.returncode != 0 or result.stdout.strip() != expected:
        raise ValueError(f"Expected vendor/polars at {expected}; run from the repository root")


def run(python, *args):
    env = {
        key: value
        for key, value in os.environ.items()
        if not key.startswith(("PIP_", "POLARS_", "PYTHON"))
    }
    env["PIP_CONFIG_FILE"] = os.devnull
    subprocess.run([python, "-I", "-B", *args], env=env, check=True)


def resolved_path(path):
    path = Path(path).resolve()
    if sys.platform == "win32":
        text = str(path)
        # Python preserves the verbatim prefix when the launcher supplies it.
        if not text.startswith("\\\\?\\"):
            if text.startswith("\\\\"):
                return Path("\\\\?\\UNC\\" + text[2:])
            return Path("\\\\?\\" + text)
    return path


def check_environment(environment):
    prefix = resolved_path(environment)
    if not sys.flags.isolated or resolved_path(sys.prefix) != prefix:
        raise ValueError("Run --check with the oracle environment's Python and -I")
    if sys.prefix == sys.base_prefix:
        raise ValueError("Expected an oracle virtual environment")
    for name, (filename, digest) in pinned_wheels().items():
        installed = distribution(name)
        if installed.version != VERSION:
            raise ValueError(f"Expected {name} {VERSION}, found {installed.version}")
        if not resolved_path(installed.locate_file("")).is_relative_to(prefix):
            raise ValueError(f"{name} is installed outside the oracle environment")
        origin = json.loads(installed.read_text("direct_url.json") or "{}")
        url = urlparse(origin.get("url", ""))
        archive = origin.get("archive_info", {})
        actual = archive.get("hashes", {}).get("sha256")
        if actual is None:
            actual = archive.get("hash", "").removeprefix("sha256=")
        if url.scheme != "file" or Path(unquote(url.path)).name != filename or actual != digest:
            raise ValueError(f"{name} was not installed from the pinned local wheel: {filename}")

    runtime = distribution("polars-runtime-32")
    _, _, native_extension = RUNTIMES[sys.platform]
    record = next((file for file in runtime.files or () if file.as_posix() == native_extension), None)
    if record is None or record.hash is None or record.hash.mode != "sha256":
        raise ValueError("The pinned runtime's RECORD does not identify its native extension")
    if sys.platform == "win32" and record.hash.value != WINDOWS_NATIVE_SHA256:
        raise ValueError("The native extension's RECORD hash does not match the pinned wheel")
    extension = resolved_path(runtime.locate_file("")) / native_extension
    if not extension.is_relative_to(prefix) or resolved_path(extension) != extension:
        raise ValueError("The pinned native extension is outside the oracle environment")
    with extension.open("rb") as content:
        digest = hashlib.file_digest(content, "sha256").digest()
    encoded = base64.urlsafe_b64encode(digest).rstrip(b"=").decode("ascii")
    if encoded != record.hash.value:
        raise ValueError("The pinned native extension does not match its RECORD hash")

    import polars

    if not resolved_path(polars.__file__).is_relative_to(prefix):
        raise ValueError("Polars was imported from outside the oracle environment")
    selected = import_module("polars._plr")
    if resolved_path(selected.__file__) != extension:
        raise ValueError("Polars selected a native extension outside the pinned runtime-32 RECORD")
    if polars.__version__ != VERSION:
        raise ValueError(f"Expected imported Polars {VERSION}, found {polars.__version__}")
    if polars.LazyFrame({"n": [1, 2]}).select(polars.col("n").sum()).collect().item() != 3:
        raise ValueError("The pinned Polars runtime did not return the expected result")
    return polars


def install(wheel_dir, environment):
    with tempfile.TemporaryDirectory(prefix="dageist-python-oracle-") as stage:
        verified = []
        for filename, digest in pinned_wheels().values():
            source = wheel_dir / filename
            if not source.is_file():
                raise ValueError(f"Missing pinned wheel: {filename}")
            wheel = Path(stage) / filename
            shutil.copyfile(source, wheel)
            with wheel.open("rb") as content:
                actual = hashlib.file_digest(content, "sha256").hexdigest()
            if actual != digest:
                raise ValueError(f"SHA-256 mismatch for {filename}: expected {digest}, got {actual}")
            verified.append(wheel)

        environment.mkdir(parents=True)
        try:
            run(Path(sys.executable), "-m", "venv", str(environment))
            python = environment / ("Scripts/python.exe" if sys.platform == "win32" else "bin/python")
            run(
                python,
                "-m", "pip", "--isolated", "--disable-pip-version-check", "install",
                "--no-index", "--no-deps", "--no-cache-dir", *verified,
            )
            run(
                python,
                Path(__file__).absolute(), "--venv", str(environment), "--check",
            )
        except BaseException:
            shutil.rmtree(environment)
            raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--venv", type=Path, required=True, help="oracle virtual environment")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--wheel-dir", type=Path, help="directory containing both pinned wheels")
    mode.add_argument("--check", action="store_true", help="verify an existing environment")
    args = parser.parse_args()
    try:
        require_supported_host()
        require_pinned_release()
        environment = args.venv.absolute()
        if args.check:
            check_environment(environment)
            print(f"Python Polars oracle ready: Polars {VERSION}, CPython {platform.python_version()}")
        else:
            install(args.wheel_dir, environment)
    except (ImportError, OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"Python oracle setup: {error}\n")


if __name__ == "__main__":
    main()
