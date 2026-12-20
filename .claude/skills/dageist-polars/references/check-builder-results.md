# Check Builder Results Against Python Polars

[Set up the Python Polars oracle](set-up-the-python-oracle.md), then run
the ignored test from the repository root. Use the virtual environment's
absolute Python path.

```sh
DAGEIST_POLARS_PYTHON="$PWD/tmp/python-polars-oracle/venv/bin/python" \
  pisct run --timeout-seconds 1800 -- cargo test --offline --locked --profile measure \
  -p dageist-polars-fuzz --test python_builder_oracle \
  generated_documents_agree_with_released_python -- --ignored --exact --nocapture
```

In PowerShell on Windows, use the interpreter under `Scripts/`.

```powershell
$env:DAGEIST_POLARS_PYTHON = (Resolve-Path ./tmp/python-polars-oracle/venv/Scripts/python.exe).Path
pisct run --timeout-seconds 7200 -- cargo test --offline --locked --profile measure `
  -p dageist-polars-fuzz --test python_builder_oracle `
  generated_documents_agree_with_released_python -- --ignored --exact --nocapture
```

An ordinary test run leaves the oracle ignored. When requested, it fails if
the interpreter is missing or the released wheel installation cannot be verified.

The test writes the generated grid cases and the saved Orders category
document as Python and runs them in one isolated process. It compares ordered schemas, typed values in row order, and ordinary
Polars refusals. A refusal agrees when both sides refuse at the same stage.
For a refusal on rows, they must also agree on the planned schema.
The comparison keeps diagnostic wording out of equality.

The test prints a JSON census for every catalogue entry, including when a
comparison disagrees. A checked ID has at least one successful row comparison
and an explicit invocation of its Python API on the matching receiver. For example, a bare numeric argument
does not check a direct `polars.lit` call. An uncovered ID records the missing evidence. A disagreeing case earns no
credit. The test reports the case and both observations before failing. Save
the test output under `tmp/` to retain the census and any disagreements.

To cover another entry, add a deterministic case in the
[case supplier](../../../../crates/dageist-polars/fuzz/tests/python_builder_oracle/cases.rs)
using the catalogue axes and the small World table. Include only the IDs the
case actually invokes. Extend the Python runner's receiver and typed value
support as the case needs it. Keep an ordinary refusal as a named negative
case. Report an observed difference with the case ID and both outcomes.
