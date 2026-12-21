# Set Up The Python Polars Oracle

The oracle uses the released Python Polars for the tag pinned in
`vendor/polars`. Use GIL-enabled CPython 3.11 or later on arm64 macOS 11 or
later, or on Windows x64. At the repository root, put the shared wheel
`polars-2.2.0-py3-none-any.whl` and the runtime wheel for your platform in
`tmp/python-polars-oracle/wheels/`.

- macOS arm64 uses `polars_runtime_32-2.2.0-cp311-abi3-macosx_11_0_arm64.whl`.
- Windows x64 uses `polars_runtime_32-2.2.0-cp311-abi3-win_amd64.whl`.

The [setup script](../../../../crates/dageist-polars/fuzz/setup_python_oracle.py)
pins the names and SHA-256 hashes of these wheels. Before it creates a new
virtual environment, it checks the vendored release tag and both files. Then it
installs from the verified wheels. During this step, it disables the package
index and dependency fetching. On macOS, create the environment with `python3`.

```sh
pisct run --timeout-seconds 300 -- python3 -I -B \
  crates/dageist-polars/fuzz/setup_python_oracle.py \
  --wheel-dir tmp/python-polars-oracle/wheels \
  --venv tmp/python-polars-oracle/venv
```

On Windows, make sure that `python` points to a supported interpreter. Then run
the next command from PowerShell.

```powershell
pisct run --timeout-seconds 300 -- python -I -B `
  crates/dageist-polars/fuzz/setup_python_oracle.py `
  --wheel-dir tmp/python-polars-oracle/wheels `
  --venv tmp/python-polars-oracle/venv
```

To check an existing environment, use the Python inside it to run the script
with `--check`. In this mode, the script checks the version and the local wheel
provenance of each package. It makes sure that Polars loads the native
extension that the pinned runtime wheel records. It also runs a small Polars
query. On macOS, the interpreter of the environment is under `bin/`.

```sh
pisct run --timeout-seconds 300 -- tmp/python-polars-oracle/venv/bin/python -I -B \
  crates/dageist-polars/fuzz/setup_python_oracle.py \
  --venv tmp/python-polars-oracle/venv --check
```

On Windows, the interpreter of the environment is under `Scripts/`.

```powershell
pisct run --timeout-seconds 300 -- ./tmp/python-polars-oracle/venv/Scripts/python.exe -I -B `
  crates/dageist-polars/fuzz/setup_python_oracle.py `
  --venv tmp/python-polars-oracle/venv --check
```
