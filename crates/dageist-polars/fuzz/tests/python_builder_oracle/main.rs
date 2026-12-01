//! Bounded, independent released-Python execution of generated native oracle cases.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use dageist_catalog::{Applies, entries};
use dageist_polars_fuzz::ask::{self, Connected};
use dageist_polars_fuzz::judge::{Case, Connections};
use dageist_polars_fuzz::{axes, doc, world::World};
use polars::prelude::{AnyValue, DataFrame, DataType, Schema};
use serde_json::{Value, json};

dageist_polars::declare_polars_allocator!();

const LIMIT: usize = 64 * 1024;
const MAX_ROWS: usize = 4;
const WAIT: Duration = Duration::from_secs(20);
const RUNNER: &str = include_str!("oracle.py");
const SETUP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/setup_python_oracle.py");

struct Fixture {
    id: &'static str,
    case: Case,
    calls: BTreeSet<&'static str>,
    refused_on_rows: bool,
}

fn make_fixtures(source: &DataFrame) -> Vec<Fixture> {
    let frames = axes::entries("step", Applies::Frame);
    let expressions = axes::entries("expression method", Applies::Expression);
    let functions = axes::entries("expression start", Applies::Function);
    let parameters = axes::expression_parameters("operand");
    let slice = frames.get("LazyFrame.slice").unwrap().id().as_str();
    let select = frames.get("LazyFrame.select").unwrap().id().as_str();
    let cast = expressions.get("Expr.cast").unwrap().id().as_str();
    let column = functions.get("polars.col").unwrap().id().as_str();
    let count = parameters.get("Expr.shift(n)").unwrap();
    let shift = count.method();
    let fixture = |id, entry, arguments, calls, refused_on_rows| Fixture {
        id,
        case: Case::of_step(entry, arguments, source.clone(), Connections::new())
            .expect("the bounded catalogue case is representable"),
        calls,
        refused_on_rows,
    };

    let mut cases = Vec::new();
    for (id, offset) in [("slice-forward", 1), ("slice-tail", -1)] {
        cases.push(fixture(
            id,
            slice,
            json!({ "offset": doc::integer(offset) }),
            BTreeSet::from([slice]),
            false,
        ));
    }
    for (id, amount) in [("shift-forward", 1), ("shift-backward", -1)] {
        let expression = doc::column_then(
            "n",
            vec![doc::call(
                shift,
                json!({ (count.name()): doc::whole(amount) }),
            )],
        );
        cases.push(fixture(
            id,
            select,
            json!({ "exprs": doc::many(vec![expression]) }),
            BTreeSet::from([column, select, shift]),
            false,
        ));
    }
    for (id, name, dtype, refused) in [
        ("float-cast", "m", "Float64", false),
        ("strict-string-cast", "k", "Int64", true),
    ] {
        let expression = doc::column_then(
            name,
            vec![doc::call(
                cast,
                json!({ "dtype": doc::dtype(dtype), "strict": doc::flag(true) }),
            )],
        );
        cases.push(fixture(
            id,
            select,
            json!({ "exprs": doc::many(vec![expression]) }),
            BTreeSet::from([cast, column, select]),
            refused,
        ));
    }
    cases
}

fn fields(schema: &Schema) -> Value {
    Value::Array(
        schema
            .iter()
            .map(|(name, dtype)| {
                let name_dtype = match dtype {
                    DataType::String => "String",
                    DataType::Int64 => "Int64",
                    DataType::Boolean => "Boolean",
                    DataType::Float64 => "Float64",
                    dtype => panic!("dtype outside the fixture transfer subset: {dtype:?}"),
                };
                json!([name.as_str(), name_dtype])
            })
            .collect(),
    )
}

fn scalar(value: AnyValue<'_>) -> Value {
    match value {
        AnyValue::Null => Value::Null,
        AnyValue::String(value) => json!({ "string": value }),
        AnyValue::StringOwned(value) => json!({ "string": value.as_str() }),
        AnyValue::Int64(value) => json!({ "i64": value.to_string() }),
        AnyValue::Boolean(value) => json!({ "bool": value }),
        AnyValue::Float64(value) => json!({ "f64": format!("{:016x}", value.to_bits()) }),
        value => panic!("scalar outside the fixture transfer subset: {value:?}"),
    }
}

fn rows(table: &DataFrame) -> Value {
    assert!(table.height() <= MAX_ROWS);
    Value::Array(
        (0..table.height())
            .map(|row| {
                Value::Array(
                    table
                        .columns()
                        .iter()
                        .map(|column| scalar(column.get(row).expect("in-bounds row")))
                        .collect(),
                )
            })
            .collect(),
    )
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
            Ok(table) => {
                assert_eq!(fields(table.schema().as_ref()), schema);
                json!({ "kind": "rows", "schema": schema, "rows": rows(&table) })
            }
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
    let mut child = Command::new(python)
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
        .stderr(File::create(&stderr).unwrap())
        .spawn()
        .expect("start the pinned Python oracle");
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

fn reason(id: &str, applies: Applies) -> &'static str {
    if id == "polars.lit" {
        return "the numeric shift argument is emitted bare, so this slice exercises implicit coercion";
    }
    if id.starts_with("dageist.") {
        return "Dageist extension with no released Python Polars call";
    }
    match applies {
        Applies::Frame => {
            "no frame operation other than slice and select is in the initial fixture slice"
        }
        Applies::Expression => {
            "only the three-row shift and cast expression cases have qualified here"
        }
        Applies::Function => {
            "the initial fixture slice has no explicit Python expression start other than col"
        }
        Applies::Grouped => "the initial fixture slice has no grouped step",
        Applies::Condition => "the initial fixture slice has no complete conditional chain",
    }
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
    let source = World::get().of(&[]);
    let fixtures = make_fixtures(&source);
    let cases: Vec<_> = fixtures
        .iter()
        .map(|fixture| {
            let text = dageist_text::write(&fixture.case.document)
                .expect("the bounded fixture can be written as Python text");
            json!({ "id": fixture.id, "document": text })
        })
        .collect();
    let result = python(
        interpreter,
        &json!({
            "release": release,
            "source": { "schema": fields(source.schema().as_ref()), "rows": rows(&source) },
            "cases": cases,
        }),
    );
    assert_eq!(result.len(), fixtures.len());
    let mut checked: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (fixture, answer) in fixtures.iter().zip(result) {
        assert_eq!(answer["id"], fixture.id);
        assert_eq!(answer["calls"], json!(fixture.calls));
        let observed = native(fixture);
        assert_eq!(
            comparable(&observed),
            comparable(&answer["result"]),
            "{}: Rust {observed:?}; Python {:?}",
            fixture.id,
            answer["result"]
        );
        if fixture.refused_on_rows {
            assert_eq!(observed["kind"], "refused", "{observed:?}");
            assert_eq!(observed["phase"], "rows", "{observed:?}");
        } else {
            assert_eq!(observed["kind"], "rows", "{observed:?}");
            assert!(!observed["rows"].as_array().unwrap().is_empty());
            for &id in &fixture.calls {
                checked.entry(id).or_default().push(fixture.id);
            }
        }
    }
    assert_eq!(checked.len(), 5);
    let catalogue: BTreeSet<_> = entries().iter().map(|entry| entry.id().as_str()).collect();
    assert_eq!(catalogue.len(), entries().len());
    assert!(checked.keys().all(|id| catalogue.contains(id)));
    let census: Vec<_> = entries()
        .iter()
        .map(|entry| {
            let id = entry.id().as_str();
            match checked.get(id) {
                Some(cases) => json!({ "entry": id, "status": "checked", "cases": cases }),
                None => json!({ "entry": id, "status": "uncovered", "reason": reason(id, entry.applies()) }),
            }
        })
        .collect();
    assert_eq!(census.len(), entries().len());
    println!("{}", serde_json::to_string_pretty(&census).unwrap());
}
