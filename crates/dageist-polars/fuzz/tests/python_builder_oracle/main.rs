//! Bounded, independent released-Python execution of generated native oracle cases.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use dageist_catalog::{Applies, Entry, entries};
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::judge::{Case, Connections};
use dageist_polars_fuzz::{axes, doc, world::World};
use polars::prelude::{AnyValue, DataFrame, DataType, Schema};
use serde_json::{Value, json};

dageist_polars::declare_polars_allocator!();

mod cases;
mod corpus;

const LIMIT: usize = 64 * 1024;
const MAX_ROWS: usize = 4;
const WAIT: Duration = Duration::from_secs(20);
const RUNNER: &str = include_str!("oracle.py");
const SETUP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/setup_python_oracle.py");

struct Fixture {
    id: &'static str,
    case: Case,
    calls: BTreeSet<&'static str>,
    expected: Expected,
}

enum Expected {
    NonemptyRows,
    ConstructRefusal,
    RowsRefusal,
}

fn make_fixtures(source: &DataFrame) -> Vec<Fixture> {
    let frames = axes::entries("step", Applies::Frame);
    let expressions = axes::entries("expression method", Applies::Expression);
    let functions = axes::entries("root function", Applies::Function);
    let parameters = axes::expression_parameters("operand");
    let slice = frames.get("LazyFrame.slice").unwrap().id().as_str();
    let select = frames.get("LazyFrame.select").unwrap().id().as_str();
    let cast = expressions.get("Expr.cast").unwrap().id().as_str();
    let column = functions.get("polars.col").unwrap().id().as_str();
    let count = parameters.get("Expr.shift(n)").unwrap();
    let shift = count.method();
    let fixture = |id, entry, arguments, calls, expected| Fixture {
        id,
        case: Case::of_step(entry, arguments, source.clone(), Connections::new())
            .expect("the bounded catalogue case is representable"),
        calls,
        expected,
    };

    let mut cases = Vec::new();
    for (id, offset) in [("slice-forward", 1), ("slice-tail", -1)] {
        cases.push(fixture(
            id,
            slice,
            json!({ "offset": doc::integer(offset) }),
            BTreeSet::from([slice]),
            Expected::NonemptyRows,
        ));
    }
    cases.push(fixture(
        "slice-negative-length",
        slice,
        json!({ "offset": doc::integer(0), "length": doc::integer(-1) }),
        BTreeSet::from([slice]),
        Expected::ConstructRefusal,
    ));
    for (id, amount) in [("shift-forward", 1), ("shift-backward", -1)] {
        let expression = doc::column_then(
            "n",
            vec![doc::call(
                shift,
                json!({ (count.name()): doc::integer_literal(amount) }),
            )],
        );
        cases.push(fixture(
            id,
            select,
            json!({ "exprs": doc::many(vec![expression]) }),
            BTreeSet::from([column, select, shift]),
            Expected::NonemptyRows,
        ));
    }
    for (id, name, dtype, expected) in [
        ("float-cast", "m", "Float64", Expected::NonemptyRows),
        ("strict-string-cast", "k", "Int64", Expected::RowsRefusal),
    ] {
        let expression = doc::column_then(
            name,
            vec![doc::call(
                cast,
                json!({ "dtype": doc::dtype(dtype), "strict": doc::boolean(true) }),
            )],
        );
        cases.push(fixture(
            id,
            select,
            json!({ "exprs": doc::many(vec![expression]) }),
            BTreeSet::from([cast, column, select]),
            expected,
        ));
    }
    cases
}

fn dtype_tag(dtype: &DataType) -> Option<&'static str> {
    match dtype {
        DataType::String => Some("String"),
        DataType::Int64 => Some("Int64"),
        DataType::Boolean => Some("Boolean"),
        DataType::Float64 => Some("Float64"),
        _ => None,
    }
}

fn fields(schema: &Schema) -> Value {
    Value::Array(
        schema
            .iter()
            .map(|(name, dtype)| {
                let name_dtype =
                    dtype_tag(dtype).map_or_else(|| format!("{dtype:?}"), str::to_owned);
                json!([name.as_str(), name_dtype])
            })
            .collect(),
    )
}

fn scalar(value: AnyValue<'_>) -> Option<Value> {
    Some(match value {
        AnyValue::Null => Value::Null,
        AnyValue::String(value) => json!({ "string": value }),
        AnyValue::StringOwned(value) => json!({ "string": value.as_str() }),
        AnyValue::Int64(value) => json!({ "i64": value.to_string() }),
        AnyValue::Boolean(value) => json!({ "bool": value }),
        AnyValue::Float64(value) => json!({ "f64": format!("{:016x}", value.to_bits()) }),
        _ => return None,
    })
}

fn rows(table: &DataFrame) -> Option<Value> {
    assert!(table.height() <= MAX_ROWS);
    let schema = table.schema();
    if schema.iter().any(|(_, dtype)| dtype_tag(dtype).is_none()) {
        return None;
    }
    (0..table.height())
        .map(|row| {
            table
                .columns()
                .iter()
                .map(|column| scalar(column.get(row).expect("in-bounds row")))
                .collect::<Option<Vec<_>>>()
                .map(Value::Array)
        })
        .collect::<Option<Vec<_>>>()
        .map(Value::Array)
}

fn observed_rows(schema: Value, table: &DataFrame) -> Value {
    let rows_schema = fields(table.schema().as_ref());
    let reason = if rows_schema != schema {
        "runtime-schema"
    } else if let Some(rows) = rows(table) {
        return json!({
            "kind": "rows", "schema": schema, "rows_schema": rows_schema, "rows": rows,
        });
    } else {
        "unsupported-rows"
    };
    json!({
        "kind": "incomparable", "reason": reason, "schema": schema, "rows_schema": rows_schema,
    })
}

fn native(fixture: &Fixture) -> Value {
    let step = &fixture.case.document.steps()[0];
    let source = &fixture.case.working;
    let tables = Connected::tables(&|_| None);
    ask::guarded(step, || {
        let planned = ask::schema_of(step, 0, source, tables)
            .expect("the selected native fixture can be asked");
        let schema = match planned {
            Ok(schema) => fields(schema.as_ref()),
            Err(refused) => {
                let phase = if refused.at_build {
                    "construct"
                } else {
                    "schema"
                };
                return json!({
                    "kind": "refused", "phase": phase, "schema": null,
                    "diagnostic": refused.reason,
                });
            }
        };
        match ask::collect(step, 0, source, tables, MAX_ROWS) {
            Ok(table) => observed_rows(schema, &table),
            Err(reason) => {
                assert_ne!(reason, "the step cannot be asked");
                json!({ "kind": "refused", "phase": "rows", "schema": schema, "diagnostic": reason })
            }
        }
    })
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "dageist-python-oracle-{}-{suffix}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("create scratch for the isolated Python run");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn read_bounded(path: &Path) -> Vec<u8> {
    let mut bytes = Vec::new();
    File::open(path)
        .unwrap()
        .take(u64::try_from(LIMIT + 1).unwrap())
        .read_to_end(&mut bytes)
        .unwrap();
    assert!(
        bytes.len() <= LIMIT,
        "Python oracle output exceeded its bound"
    );
    bytes
}

fn python(python: OsString, batch: &Value) -> Vec<Value> {
    let python = PathBuf::from(python);
    assert!(
        python.is_absolute() && python.is_file(),
        "use the verified virtual environment's absolute Python path"
    );
    let scratch = Scratch::new();
    let script = scratch.0.join("oracle.py");
    let input = scratch.0.join("batch.json");
    let stdout = scratch.0.join("stdout");
    let stderr = scratch.0.join("stderr");
    let payload = serde_json::to_vec(batch).unwrap();
    assert!(payload.len() <= LIMIT);
    fs::write(&input, payload).unwrap();
    fs::write(&script, RUNNER).unwrap();
    let mut command = Command::new(python);
    command
        .args(["-I", "-B"])
        .arg(script)
        .arg(SETUP)
        .env_clear()
        .env("TMPDIR", &scratch.0)
        .env("TMP", &scratch.0)
        .env("TEMP", &scratch.0)
        .current_dir(&scratch.0)
        .stdin(File::open(input).unwrap())
        .stdout(File::create(&stdout).unwrap())
        .stderr(File::create(&stderr).unwrap());
    #[cfg(windows)]
    for key in ["PROCESSOR_ARCHITECTURE", "PROCESSOR_ARCHITEW6432"] {
        // Python's Windows machine detection can fall back to these variables.
        // The released wheel uses that detection to perform its CPU feature check.
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    let mut child = command.spawn().expect("start the pinned Python oracle");
    let deadline = Instant::now() + WAIT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::park_timeout(Duration::from_millis(5)),
            outcome => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("Python oracle did not complete within its budget: {outcome:?}");
            }
        }
    };
    let errors = read_bounded(&stderr);
    assert!(
        status.success() && errors.is_empty(),
        "Python oracle setup or protocol failed: {}",
        String::from_utf8_lossy(&errors)
    );
    serde_json::from_slice(&read_bounded(&stdout)).expect("the bounded Python result batch")
}

fn comparable(observation: &Value) -> Value {
    let mut observation = observation.clone();
    observation.as_object_mut().unwrap().remove("diagnostic");
    observation
}

fn reason(entry: &Entry) -> &'static str {
    if entry.id().as_str().starts_with("dageist.") {
        return "Dageist extension with no released Python Polars call";
    }
    if let Some(reason) = cases::awaiting(entry) {
        return reason;
    }
    match entry.applies() {
        Applies::Frame => "no representative of this remaining frame operation is in the batch",
        Applies::Expression => {
            "no representative of this remaining expression method is in the batch"
        }
        Applies::Function => "no explicit call of this root function is in the batch",
        Applies::Grouped => "the batch has no complete grouped step",
        Applies::Condition => "the batch has no complete conditional expression",
        Applies::Reader => "the batch reads no file",
        Applies::Writer => "the batch writes no file",
    }
}

#[test]
fn native_observation_keeps_unsupported_and_changed_schema() {
    use polars::prelude::{NamedFrom, Series};

    let frame = DataFrame::new(1, vec![Series::new("value".into(), [1_i32]).into()]).unwrap();
    let int32 = json!([["value", "Int32"]]);
    let prior = json!([["value", "Float64"]]);
    assert_eq!(
        observed_rows(int32.clone(), &frame),
        json!({ "kind": "incomparable", "reason": "unsupported-rows", "schema": int32, "rows_schema": int32 })
    );
    assert_eq!(
        observed_rows(prior.clone(), &frame),
        json!({ "kind": "incomparable", "reason": "runtime-schema", "schema": prior, "rows_schema": int32 })
    );
}

#[test]
#[ignore = "requires the verified offline Python Polars wheel environment"]
fn generated_documents_agree_with_released_python() {
    let interpreter = std::env::var_os("DAGEIST_POLARS_PYTHON")
        .expect("set DAGEIST_POLARS_PYTHON to the documented verified wheel environment");
    let project: toml::Table =
        include_str!("../../../../../vendor/polars/py-polars/pyproject.toml")
            .parse()
            .expect("the vendored Polars Python release metadata");
    let release = project["project"]["version"].as_str().unwrap();
    let source = World::get().of(cases::EXTRA_COLUMNS);
    let mut fixtures = make_fixtures(&source);
    fixtures.extend(cases::positives(&source));
    fixtures.push(corpus::category(&source));
    let cases: Vec<_> = fixtures
        .iter()
        .map(|fixture| {
            let text = dageist_text::write(&fixture.case.document)
                .expect("the bounded fixture can be written as Python text");
            let input = &fixture.case.working;
            json!({
                "id": fixture.id,
                "document": text,
                "source": {
                    "schema": fields(input.schema().as_ref()),
                    "rows": rows(input).expect("a transferable authored source"),
                },
            })
        })
        .collect();
    let result = python(
        interpreter,
        &json!({
            "release": release,
            "cases": cases,
        }),
    );
    assert_eq!(result.len(), fixtures.len());
    let mut checked: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut differed: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut disagreements = Vec::new();
    for (fixture, answer) in fixtures.iter().zip(result) {
        assert_eq!(answer["id"], fixture.id);
        let observed = native(fixture);
        let (kind_matches, expected_observation) = match fixture.expected {
            Expected::NonemptyRows => (
                observed["kind"] == "rows"
                    && observed["rows"]
                        .as_array()
                        .is_some_and(|rows| !rows.is_empty()),
                "nonempty rows",
            ),
            Expected::ConstructRefusal => (
                observed["kind"] == "refused" && observed["phase"] == "construct",
                "construction refusal",
            ),
            Expected::RowsRefusal => (
                observed["kind"] == "refused" && observed["phase"] == "rows",
                "rows refusal",
            ),
        };
        if answer["calls"] != json!(fixture.calls)
            || comparable(&observed) != comparable(&answer["result"])
            || !kind_matches
        {
            disagreements.push(json!({
                "case": fixture.id,
                "expected_calls": fixture.calls,
                "expected_observation": expected_observation,
                "rust": observed,
                "python": answer,
            }));
            for &id in &fixture.calls {
                differed.entry(id).or_default().push(fixture.id);
            }
        } else if matches!(fixture.expected, Expected::NonemptyRows) {
            for &id in &fixture.calls {
                checked.entry(id).or_default().push(fixture.id);
            }
        }
    }
    let catalogue: BTreeSet<_> = entries().iter().map(|entry| entry.id().as_str()).collect();
    assert_eq!(catalogue.len(), entries().len());
    assert!(checked.keys().all(|id| catalogue.contains(id)));
    let census: Vec<_> = entries()
        .iter()
        .map(|entry| {
            let id = entry.id().as_str();
            match checked.get(id) {
                Some(cases) => json!({ "entry": id, "status": "checked", "cases": cases }),
                None => match differed.get(id) {
                    Some(cases) => json!({
                        "entry": id,
                        "status": "uncovered",
                        "reason": "the selected cases disagree with released Python",
                        "cases": cases,
                    }),
                    None => json!({ "entry": id, "status": "uncovered", "reason": reason(entry) }),
                },
            }
        })
        .collect();
    assert_eq!(census.len(), entries().len());
    println!("{}", serde_json::to_string_pretty(&census).unwrap());
    if !disagreements.is_empty() {
        eprintln!(
            "Builder oracle discrepancies:\n{}",
            serde_json::to_string_pretty(&disagreements).unwrap()
        );
        panic!("{} builder oracle cases disagree", disagreements.len());
    }
    assert_eq!(checked.len(), 35);
}
