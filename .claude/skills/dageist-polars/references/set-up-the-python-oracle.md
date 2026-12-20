# Set Up The Python Polars Oracle

The oracle uses the released Python Polars for the tag pinned in
`vendor/polars`. Use GIL-enabled CPython 3.11 or later on arm64 macOS 11 or
later or on Windows x64. At the repository root, put the shared wheel
`polars-2.2.0-py3-none-any.whl` and the runtime wheel for your platform in
`tmp/python-polars-oracle/wheels/`.

- macOS arm64 uses `polars_runtime_32-2.2.0-cp311-abi3-macosx_11_0_arm64.whl`.
- Windows x64 uses `polars_runtime_32-2.2.0-cp311-abi3-win_amd64.whl`.

The [setup script](../../../../crates/dageist-polars/fuzz/setup_python_oracle.py) pins
their names and SHA-256 hashes. It checks the vendored release tag and both
files before it creates a new virtual environment. It installs from the verified files with the package
index and dependency fetching disabled. On macOS, create the environment with
`python3`.

```sh
pisct run --timeout-seconds 300 -- python3 -I -B \
  crates/dageist-polars/fuzz/setup_python_oracle.py \
  --wheel-dir tmp/python-polars-oracle/wheels \
  --venv tmp/python-polars-oracle/venv
```

On Windows, run this from PowerShell with `python` pointing to a supported
interpreter.

```powershell
pisct run --timeout-seconds 300 -- python -I -B `
  crates/dageist-polars/fuzz/setup_python_oracle.py `
  --wheel-dir tmp/python-polars-oracle/wheels `
  --venv tmp/python-polars-oracle/venv
```

To verify an existing environment, run the check with that environment's
Python. It checks each package's version and local wheel provenance, checks
that Polars loads the native extension recorded by the pinned runtime wheel,
and runs a small Polars query. On macOS, the environment's interpreter is
under `bin/`.

```sh
pisct run --timeout-seconds 300 -- tmp/python-polars-oracle/venv/bin/python -I -B \
  crates/dageist-polars/fuzz/setup_python_oracle.py \
  --venv tmp/python-polars-oracle/venv --check
```

On Windows, the environment's interpreter is under `Scripts/`.

```powershell
pisct run --timeout-seconds 300 -- ./tmp/python-polars-oracle/venv/Scripts/python.exe -I -B `
  crates/dageist-polars/fuzz/setup_python_oracle.py `
  --venv tmp/python-polars-oracle/venv --check
```
