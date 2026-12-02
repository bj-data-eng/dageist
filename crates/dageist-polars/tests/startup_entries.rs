//! Whatever runs Polars through the engine finds Polars set up, as the Python
//! Polars release sets it up when it loads, without being asked to start it.
//!
//! The set-up is observed through the SQL resolver. A query written in SQL is
//! planned without being resolved, and Polars resolves it when the plan is
//! collected, which it can do only once the resolver is registered. Nothing in
//! Polars registers it but the set-up. So a plan collected after an engine entry
//! has run shows that the entry started Polars. Each entry runs in a process of
//! its own, since once any entry has started Polars it stays started.

dageist_polars::declare_polars_allocator!();

#[path = "support/startup_fixture.rs"]
mod startup_fixture;
mod support;

use std::fs;
use std::path::PathBuf;

use dageist_engine_contract::{Engine, Inputs, RequestContext, SampleSpec};
use dageist_polars::catalog::{Argument, Arguments, Build, builder};
use dageist_polars::{InProcessEngine, ParquetTable, Table, generate_documents};
use polars::prelude::*;
use startup_fixture::{plan_variables, small_table, sql_resolves};
use support::in_fresh_process;

/// The variable that gives a process the directory its test made for it.
const DIRECTORY: &str = "DAGEIST_TEST_DIRECTORY";
const KEYS: u32 = 20;
const SPEC: SampleSpec = SampleSpec {
    keys: KEYS,
    filler_columns: 0,
};

/// A directory of the test's own, removed when the test ends.
struct Directory(PathBuf);

impl Directory {
    fn named(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("dageist-startup-{}-{name}", std::process::id()));
        fs::create_dir(&root).expect("an owned temporary root");
        Self(root)
    }

    fn published(&self) -> PathBuf {
        self.0.join("published")
    }

    /// The variables for a process, after a sample is generated in the directory.
    ///
    /// Only the process that starts the test calls it. Generating a sample runs
    /// Polars through the engine, so a process that did would find Polars set up
    /// before the entry it is meant to try.
    fn variables_with_sample(&self) -> Vec<(&'static str, String)> {
        generate_documents(
            &dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(600)),
            &self.published(),
            SPEC,
        )
        .expect("the sample is generated");
        self.variables()
    }

    fn variables(&self) -> Vec<(&'static str, String)> {
        let mut variables = plan_variables();
        variables.push((DIRECTORY, self.published().display().to_string()));
        variables
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn directory_given() -> PathBuf {
    PathBuf::from(std::env::var(DIRECTORY).expect("the process is given a directory"))
}

#[test]
fn generating_a_sample_starts_polars() {
    let directory = Directory::named("generate");
    in_fresh_process(
        "generating_a_sample_starts_polars",
        || directory.variables(),
        || {
            generate_documents(
                &dageist_engine_contract::RequestContext::within(std::time::Duration::from_secs(
                    600,
                )),
                &directory_given(),
                SPEC,
            )
            .expect("the sample is generated");
            sql_resolves();
        },
    );
}

#[test]
fn loading_a_working_window_starts_polars() {
    let directory = Directory::named("window");
    in_fresh_process(
        "loading_a_working_window_starts_polars",
        || directory.variables_with_sample(),
        || {
            Table::load_keys(&directory_given(), "document_id", KEYS).expect("the window loads");
            sql_resolves();
        },
    );
}

#[test]
fn opening_a_stored_table_starts_polars() {
    let directory = Directory::named("stored");
    in_fresh_process(
        "opening_a_stored_table_starts_polars",
        || directory.variables_with_sample(),
        || {
            ParquetTable::open(&directory_given()).expect("the table opens");
            sql_resolves();
        },
    );
}

#[test]
fn describing_an_input_table_starts_polars() {
    in_fresh_process(
        "describing_an_input_table_starts_polars",
        plan_variables,
        || {
            let engine = InProcessEngine::new();
            let request = RequestContext::within(std::time::Duration::from_secs(60));
            let mut inputs = Inputs::new();
            inputs
                .add_frame(
                    "other",
                    "Other",
                    &engine.frame_from_lazy(small_table().lazy()),
                )
                .expect("an input");
            engine
                .describe_inputs(&request, &inputs)
                .expect("the input is described");
            sql_resolves();
        },
    );
}

#[test]
fn building_a_pivot_directly_starts_polars() {
    in_fresh_process(
        "building_a_pivot_directly_starts_polars",
        plan_variables,
        || {
            let table =
                df!("i" => [1_i64, 2], "s" => ["a", "b"], "f" => [0.5_f64, 1.5]).expect("a table");
            let pivot = dageist_catalog::entry("LazyFrame.pivot").expect("the pivot entry");
            let Build::Frame(build) = builder(&pivot.id()).expect("catalogue entry has a builder")
            else {
                panic!("a pivot builds a frame");
            };
            let given = Arguments::for_entry(
                pivot,
                [
                    ("on", Argument::Columns(vec!["s".to_owned()])),
                    (
                        "on_columns",
                        Argument::Table(df!("s" => ["a", "b"]).expect("the values").lazy()),
                    ),
                    ("index", Argument::Columns(vec!["i".to_owned()])),
                    ("values", Argument::Columns(vec!["f".to_owned()])),
                ],
            )
            .expect("the arguments fit");
            let pivoted = build(table.lazy(), &given).expect("the pivot builds");
            drop(pivoted);
            sql_resolves();
        },
    );
}
