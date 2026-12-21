# Check Builder Results Against Python Polars

[Set up the Python Polars oracle](set-up-the-python-oracle.md). Then run the
ignored test from the repository root. Use the absolute path of the Python
interpreter in the virtual environment.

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

A usual test run ignores the oracle. When you request it, it fails if the
interpreter is missing. It also fails if it cannot verify the installation of
the released wheel.

The test writes the generated grid cases and the saved Orders category document
as Python. It runs all of them in one isolated process. It compares ordered
schemas, typed values in row order and ordinary Polars refusals. A refusal
agrees when both sides refuse at the same stage. If that stage is execution,
the results of schema resolution must also agree. The comparison ignores the
wording of diagnostics.

The test prints a JSON census for every catalogue entry. This also occurs when
the two sides disagree. A checked ID has at least one successful row comparison
and an explicit call of its Python API on the matching receiver. For example, a
bare numeric argument does not check a direct `polars.lit` call. An uncovered
ID records the missing evidence.

A case that disagrees does not count toward a checked ID. Before the test
fails, it reports the case and both observations. To keep the census and the
disagreements, save the test output under `tmp/`.

To cover another entry, add a deterministic case in the
[case supplier](../../../../crates/dageist-polars/fuzz/tests/python_builder_oracle/cases.rs).
Build it from the catalogue axes and the small World table. Include only the
IDs that it calls. If the case needs more receivers or typed values, extend the
support for them in the Python runner. Keep an ordinary refusal as a named
negative case. Report an observed difference with its case ID and both outcomes.
