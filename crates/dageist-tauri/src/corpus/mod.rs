//! A corpus of step documents, with the report the host gives for each, written for the view's
//! tests.
//!
//! The view's grid test takes one part at a time, such as an entry at an insertion point, a root or
//! a parameter. A document puts those parts together as a person builds them. This module makes
//! documents with the engine's own edits and runs each one on the engine. The view's test,
//! `model/corpus.test.ts` in `ui/packages/steps/src/`, rebuilds every part of every document. It
//! uses the offers that its model makes at the location of the part.
//!
//! The module is part of the host's tests only: `main.rs` compiles it under `cfg(test)`.
//!
//! # What it holds
//!
//! The corpus is five files in `ui/packages/host/fixtures/`. [The page of host
//! snapshots](../../../../docs/reference/host-snapshots.md) says what each file holds and gives the
//! command that writes the files. Each file has the `inputs` that the node is connected to and the
//! `documents`. A document has a name that says what it is for, the document as the host sends it
//! and the report of its run. The view reads the report with its decoders. A file has one document
//! on each line, and the view's formatter skips it.
//!
//! These details are not on that page:
//!
//! - A root that is a literal is an integer, a float, a string or a Boolean. Each stands alone, and
//!   each has a method after it where the engine allows one.
//! - A method stands in the first context where the walk of the document allows it. A context where
//!   an expression may end at the method comes first.
//! - An expression goes on with up to seven more methods. Each of these needs no argument, and no
//!   earlier expression held it.
//! - A parameter of columns and dtypes is also given as one dtype for every column.
//! - Each call of a group by is made the same way, in a step that groups.
//!
//! # How it is made
//!
//! A step is added with `add_step`. An expression's root is set with `set_root_function` or
//! `set_root`. A method is added with `insert_method` at the location that the engine reports. Each
//! argument that is still to be picked gets a column or a numeric value that the walk allows the
//! call with. A condition is built from the engine's constructors, because its parts come in orders
//! that no single edit makes. The module [`refused`] makes the documents that the engine refuses.
//!
//! The planner reads the offers of the engine at every location from [`grid`], and [`reach`] treats
//! them as a graph in each context. The module comments of the two say how. The documents run on
//! the node of [`source`]. A report lists the columns of the table it ran on, so each document runs
//! on the columns that it reads.
//!
//! Nothing is drawn at random. Every list is in the order of the catalogue, the contexts and the
//! classes, so each run writes the same files. [`seeded`] and [`steady`] keep two details the same.
//!
//! # What keeps it complete
//!
//! A test that read the plan back would hold nothing, because the planner reads the same tables as
//! the tests. The tests in `tests.rs` therefore read the documents and their reports back through
//! [`facts`]. They hold the result against the engine's tables, the catalogue and the census, and
//! check these facts:
//!
//! - The corpus holds each method that the engine allows after a result length of value, except the
//!   pairs that `NOT_REACHED` declares with a reason.
//! - The corpus holds each top-level function and each part of a condition where the engine allows
//!   it.
//! - Each context holds an expression, and each context that allows a method holds one.
//! - The corpus holds each step of the catalogue. Each parameter that the engine offers is given in
//!   a document that calls its entry.
//! - The corpus holds each kind of root, outcome, state of the rows and cause in the census.
//! - The corpus holds each source of a refusal that the tables give a call. It holds each rule or
//!   declares the rule in `NOT_HELD` with its reason.
//! - The corpus holds a call that the walk cannot tell for each reason, or `UNKNOWN_NOT_HELD`
//!   declares the reason as not held.
//! - What the walk says of each call is what the tables say at the location that it reports.
//! - Each document written as text reads back as the same document.
//! - Each sample has a seed.
//! - Each sample gives `n` and `fraction` a numeric value of at most 3, because the tables have
//!   three rows.
//!
//! The view's test reads the committed files and repeats the check of what they hold. A file that
//! has lost a document will then fail and name the missing entry, step, parameter, context or root.
//! A new entry, step, parameter, context or root in the catalogue or the tables makes the host's
//! snapshot test fail first, until the files are written again.
//!
//! # How the view uses it
//!
//! The view's test rebuilds each part of each document with the functions that its components call.
//! It holds the result against the gaps that the view declares. [The reference of the editor's
//! gaps][gaps] says how the three tests of the view share that work.
//!
//! [gaps]: ../../../../.agents/skills/dageist-view/references/what-the-editor-cannot-express.md

mod arguments;
mod documents;
mod expressions;
mod facts;
mod grid;
mod parameters;
mod reach;
mod refused;
mod source;
mod steps;
mod tests;

use dageist_editor::document::Document;

/// One document of the corpus, with the name that says what it is for.
pub(crate) struct Case {
    pub name: String,
    pub document: Document,
}

/// One document of the corpus with what the host reports of it.
pub(crate) struct Reported {
    pub name: String,
    pub model: Document,
    pub document: serde_json::Value,
    pub run: serde_json::Value,
}

/// A file of the corpus: its name, and the documents it holds.
pub(crate) struct Part {
    pub file: &'static str,
    pub documents: Vec<Reported>,
}

/// Sets the number of every temporary column of Polars that a string names to 0. Polars numbers the
/// temporary columns it makes by how many it has made in the process, so a reason that quotes one,
/// such as the plan a failure at execution prints, would otherwise differ with what else the
/// process has run, and the files would differ from one run to the next.
fn steady(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::String(string) => {
            let mut steadied = String::with_capacity(string.len());
            let mut rest = string.as_str();
            while let Some(at) = rest.find("_POLARS_") {
                let (before, from) = rest.split_at(at);
                steadied.push_str(before);
                let name_len = from
                    .find(|letter: char| !(letter.is_ascii_alphanumeric() || letter == '_'))
                    .unwrap_or(from.len());
                let (name, after) = from.split_at(name_len);
                let stem = name.trim_end_matches(|letter: char| letter.is_ascii_digit());
                steadied.push_str(stem);
                if stem.len() < name.len() {
                    steadied.push('0');
                }
                rest = after;
            }
            steadied.push_str(rest);
            *string = steadied;
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(steady),
        serde_json::Value::Object(fields) => fields.values_mut().for_each(steady),
        serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {}
    }
}

/// Runs each case on the corpus node and reports it as the host does.
fn reported(cases: Vec<Case>) -> Vec<Reported> {
    cases
        .into_iter()
        .map(|case| Reported {
            model: case.document.clone(),
            run: {
                let mut run =
                    serde_json::to_value(source::run(&case.document)).expect("a report serializes");
                steady(&mut run);
                run
            },
            document: serde_json::to_value(crate::document::document_view(&case.document))
                .expect("a document serializes"),
            name: case.name,
        })
        .collect()
}

/// The documents of the corpus as the planner makes them, by the file each is written to, before
/// any of them is run.
fn planned() -> Vec<(&'static str, Vec<Case>)> {
    let mut planner = expressions::Planner::new(grid::grid());
    let mut coverage = expressions::Coverage::default();
    let mut roots = expressions::root_cases(&mut planner);
    let (mut methods, functions) = expressions::entry_cases(&mut planner, None, &mut coverage);
    methods.extend(expressions::context_method_cases(&mut planner));
    roots.extend(functions);
    roots.extend(expressions::condition_cases(&planner));
    roots.extend(expressions::context_cases(&planner));
    let parameters = expressions::parameter_cases(&mut planner, &mut coverage);
    let mut refused = refused::cause_cases();
    refused.extend(refused::call_cases(&mut planner));
    refused.extend(refused::rule_cases(&mut planner));
    let mut parts = vec![
        ("corpus-roots.json", roots),
        ("corpus-methods.json", methods),
        ("corpus-parameters.json", parameters),
        ("corpus-steps.json", steps::step_cases()),
        ("corpus-refused.json", refused),
    ];
    for (_, cases) in &mut parts {
        for case in cases {
            case.document = seeded(&case.document);
        }
    }
    parts
}

/// The document with a seed on each call that draws values at random and is given none, so that
/// what the host reports of it, and the files it is written to, are the same from one run to the
/// next: a sample of the connected list, whose values the corpus does hold, would differ otherwise.
fn seeded(document: &Document) -> Document {
    fn seed_in(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(fields) => {
                let draws = fields
                    .get("entry")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|entry| matches!(entry, "Expr.sample" | "Expr.list.sample"));
                if draws
                    && let Some(serde_json::Value::Object(arguments)) = fields.get_mut("arguments")
                    && !arguments.contains_key("seed")
                {
                    arguments.insert("seed".to_owned(), serde_json::json!({ "integer": 1 }));
                }
                fields.values_mut().for_each(seed_in);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(seed_in),
            _ => {}
        }
    }
    let mut json: serde_json::Value =
        serde_json::from_str(&document.write()).expect("a document is JSON");
    seed_in(&mut json);
    Document::read(
        &json.to_string(),
        dageist_engine_contract::TimeZonePolicy::Validate,
    )
    .expect("a document with a seed is a document")
}

/// The corpus, in the files it is written to.
pub(crate) fn corpus() -> Vec<Part> {
    let parts: Vec<Part> = planned()
        .into_iter()
        .map(|(file, cases)| Part {
            file,
            documents: reported(cases),
        })
        .collect();
    let mut names = std::collections::BTreeSet::new();
    for part in &parts {
        for held in &part.documents {
            assert!(
                names.insert(held.name.clone()),
                "{} is made twice",
                held.name
            );
        }
    }
    parts
}
