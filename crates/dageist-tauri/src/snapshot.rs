//! The snapshots of what the host's commands return, and the registry of the tests that write
//! them.
//!
//! The snapshots are the fixtures in `ui/packages/host/fixtures/`, which the view's tests decode.
//! A snapshot test compares each committed file with what the host returns. If its refresh
//! variable is set, the test writes the file instead. Thus a change of shape in the host shows in
//! the view's tests.
//!
//! [`SNAPSHOTS`] lists each snapshot test with the files that it writes. The tests take their
//! refresh variables and commands from it. The tests of this module write
//! `docs/reference/host-snapshots.md` from it.
//!
//! One file in the folder goes the other way. A test of the view writes the requests that the view
//! sends to the file of [`REQUESTS`], and tests of the host read them with [`view_requests`].

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Map, Value};

/// The folder of the view's fixtures.
const FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../ui/packages/host/fixtures"
);

/// The command that formats the view's files.
const FORMAT: &str = "npm --prefix ui run format";

/// The command that runs the view's tests.
const VIEW_TESTS: &str = "npm --prefix ui run test";

/// A snapshot test of the host and the fixture files that it writes.
pub(crate) struct Snapshot {
    /// The name of the constant that holds the entry. The test passes this constant to [`check`].
    name: &'static str,
    /// The path of the test in the crate, such as
    /// `graph::tests::the_snapshot_is_what_the_command_returns`.
    test: &'static str,
    /// The environment variable that makes the test write its files.
    refresh: &'static str,
    /// The changes that make the test fail, as the end of the phrase "a change to".
    fails_after: &'static str,
    /// The files that the test writes, in the order that the test writes them.
    files: &'static [Fixture],
    /// How the test writes each file.
    layout: Layout,
    /// The view test that can fail after a refresh, if there is one.
    follow: Option<Follow>,
}

/// A fixture file and what it holds.
struct Fixture {
    /// The name of the file in `ui/packages/host/fixtures/`.
    name: &'static str,
    /// What the file holds, in one or two sentences.
    holds: &'static str,
}

/// How a snapshot test writes a file.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    /// Indented JSON. The view's formatter lays the file out after a refresh.
    Indented,
    /// The field `inputs` on the first line, then each item of `documents` on a line of its own.
    /// If the file is indented, it is several times as long. The view's formatter ignores these
    /// files.
    DocumentLines,
}

/// A view test that can fail after a refresh, until the view follows the change.
struct Follow {
    /// The path of the view test from the repository root.
    test: &'static str,
    /// The change that makes the view test fail.
    when: &'static str,
    /// What makes the view test pass again.
    until: &'static str,
}

/// The test of the catalogue view.
pub(crate) const CATALOGUE: Snapshot = Snapshot {
    name: "CATALOGUE",
    test: "catalogue::tests::the_snapshot_is_what_the_command_returns",
    refresh: "DAGEIST_REFRESH_CATALOGUE",
    fails_after: "the catalogue, its language file or its view",
    files: &[Fixture {
        name: "catalogue.json",
        holds: "The view of the catalogue that `operation_catalogue` returns, with the words of \
                the language file.",
    }],
    layout: Layout::Indented,
    follow: None,
};

/// The test of the census of the variants that the step editor handles.
pub(crate) const CENSUS: Snapshot = Snapshot {
    name: "CENSUS",
    test: "report::census::tests::the_snapshot_is_what_the_host_reports",
    refresh: "DAGEIST_REFRESH_CENSUS",
    fails_after: "a variant that the step editor has to handle, such as a kind of `root`, a \
                  kind of parameter, a class of dtype, a cause or \
                  rule of a refusal, a state of a step or of its rows, or a kind of input",
    files: &[Fixture {
        name: "census.json",
        holds: "Every variant that the step editor has to handle, listed from the Rust types.",
    }],
    layout: Layout::Indented,
    follow: Some(Follow {
        test: "ui/packages/steps/src/model/census.test.ts",
        when: "the census gets a variant that the editor does not draw",
        until: "the editor draws the variant, or `ui/packages/steps/src/model/limits.ts` declares \
                it as a gap with its reason",
    }),
};

/// The test of the corpus of step documents.
pub(crate) const CORPUS: Snapshot = Snapshot {
    name: "CORPUS",
    test: "corpus::tests::the_snapshot_is_what_the_host_reports",
    refresh: "DAGEIST_REFRESH_CORPUS",
    fails_after: "the catalogue, the tables of allowed combinations, a part that an edit of the \
                  engine adds to a document, the walk or a report",
    files: &[
        Fixture {
            name: "corpus-roots.json",
            holds: "Each root of an expression: a column, a connected value or list, a literal, \
                    a hole and each function. The file also holds the conditions and one in each \
                    context.",
        },
        Fixture {
            name: "corpus-methods.json",
            holds: "Each method after a value of each result length that the engine allows before \
                    it. The file also holds one method in each context.",
        },
        Fixture {
            name: "corpus-parameters.json",
            holds: "Each entry with every parameter that the engine offers and that no other \
                    document gives it.",
        },
        Fixture {
            name: "corpus-steps.json",
            holds: "Each step of the catalogue as it is added, and with each parameter that the \
                    engine offers.",
        },
        Fixture {
            name: "corpus-refused.json",
            holds: "A refusal for each cause, and for each stage of Polars that refuses a call in \
                    the tables. The file also holds one for each rule that the tables give a call or \
                    that the walk applies.",
        },
    ],
    layout: Layout::DocumentLines,
    follow: Some(Follow {
        test: "ui/packages/steps/src/model/corpus.test.ts",
        when: "the corpus gets a document with a part that the editor cannot build",
        until: "the editor draws the part, or `ui/packages/steps/src/model/limits.ts` declares it \
                as a gap with its reason",
    }),
};

/// The test of the gallery of the step editor.
pub(crate) const GALLERY: Snapshot = Snapshot {
    name: "GALLERY",
    test: "gallery::tests::the_snapshot_is_what_the_host_reports_of_each_example",
    refresh: "DAGEIST_REFRESH_GALLERY",
    fails_after: "an example in `samples/gallery`, the view of a document, or how a step of an \
                  example ends",
    files: &[Fixture {
        name: "gallery.json",
        holds: "The document of each transform of the gallery workspace in `samples/gallery`, and \
                how each of its steps ends. The gallery page of the view draws these examples.",
    }],
    layout: Layout::DocumentLines,
    follow: Some(Follow {
        test: "ui/packages/steps/src/model/gallery.test.ts",
        when: "a part has no example left, an example that the test names is gone or does not draw \
               the parts that the test expects of it, two examples have one name, an example \
               stands in no group, the examples that do not run stand in other groups than \
               `Waiting parts` and `Refusals and failures` or in only one of them, or an example of \
               `Refusals and failures` runs",
        until: "an example draws each part of `ui/packages/steps/src/model/parts.ts`, the test names \
                examples that exist and expects the parts they draw, each example has a name of its \
                own and a group, and the two groups for examples that do not run hold them",
    }),
};

/// The test of the answers to edits of a step document.
pub(crate) const EDITS: Snapshot = Snapshot {
    name: "EDITS",
    test: "document::tests::the_snapshots_are_what_the_commands_return",
    refresh: "DAGEIST_REFRESH_EDITS",
    fails_after: "the edits of the engine, their requests, or the views of a document and of \
                  the answer of `edit_document`",
    files: &[
        Fixture {
            name: "edit-edited.json",
            holds: "The answer of `edit_document` to an edit that the engine made.",
        },
        Fixture {
            name: "edit-refused.json",
            holds: "The answer of `edit_document` to a list of two edits. The engine refuses the \
                    second one.",
        },
    ],
    layout: Layout::Indented,
    follow: None,
};

/// The test of the graph view.
pub(crate) const GRAPH: Snapshot = Snapshot {
    name: "GRAPH",
    test: "graph::tests::the_snapshot_is_what_the_command_returns",
    refresh: "DAGEIST_REFRESH_GRAPH",
    fails_after: "the timing corpus, working a graph out or the graph view",
    files: &[Fixture {
        name: "graph.json",
        holds: "The graph view of the timing corpus in \
                `crates/dageist-test-support/corpus/timing`, as the command `graph` returns it. \
                The test writes the folder of each file as `/sample`, so the snapshot is the same \
                on each machine.",
    }],
    layout: Layout::Indented,
    follow: None,
};

/// The test of the memory views.
pub(crate) const MEMORY: Snapshot = Snapshot {
    name: "MEMORY",
    test: "memory::tests::the_snapshot_is_what_the_host_reports",
    refresh: "DAGEIST_REFRESH_MEMORY",
    fails_after: "what the host writes of the memory of the machine and of the engine worker, \
                  the string of a size, or the command `engine_memory`",
    files: &[Fixture {
        name: "memory.json",
        holds: "The views of the memory of the machine and of the engine worker. The test builds \
                their readings by hand, so the file is the same wherever it is written.",
    }],
    layout: Layout::Indented,
    follow: None,
};

/// The test of the node commands and the step reports.
pub(crate) const STEP_REPORTS: Snapshot = Snapshot {
    name: "STEP_REPORTS",
    test: "node::tests::the_snapshots_are_what_the_commands_return",
    refresh: "DAGEIST_REFRESH_STEP_REPORTS",
    fails_after: "the timing corpus, the step document or its run, the walk of the tables, the \
                  laziness of the catalogue, or the views of what they report",
    files: &[
        Fixture {
            name: "node-inputs.json",
            holds: "What `node_inputs` returns for the transform of the timing corpus.",
        },
        Fixture {
            name: "node-document.json",
            holds: "What `node_document` returns: the steps of the timing corpus as the host \
                    holds them, with the report of their run.",
        },
        Fixture {
            name: "step-report.json",
            holds: "The report of a run of the steps of the timing corpus.",
        },
        Fixture {
            name: "step-report-refused.json",
            holds: "The report of a document whose second step the tables refuse, with the words \
                    of Polars that they record. The third does not run.",
        },
        Fixture {
            name: "step-report-incomplete.json",
            holds: "The report of a document whose second step holds a part still to pick. The \
                    third waits for that part.",
        },
        Fixture {
            name: "step-report-variants.json",
            holds: "A report that the host builds by hand, with the variants that no real \
                    document gives together.",
        },
        Fixture {
            name: "vocabulary.json",
            holds: "The words of each closed list in a report, an edit and the catalogue, from \
                    the lists of variants of the engine.",
        },
        Fixture {
            name: "step-rows.json",
            holds: "What `rows_after_step` returns: the rows after the step `days_open`.",
        },
    ],
    layout: Layout::Indented,
    follow: Some(Follow {
        test: "ui/packages/host/src/vocabulary.test.ts",
        when: "the engine adds a variant to a closed list in `vocabulary.json`",
        until: "the contract and the decoders in `ui/packages/host/src/` name the variant",
    }),
};

/// The test of the offers commands.
pub(crate) const OFFERS: Snapshot = Snapshot {
    name: "OFFERS",
    test: "offers::tests::the_snapshots_are_what_the_commands_return",
    refresh: "DAGEIST_REFRESH_OFFERS",
    fails_after: "the tables of allowed combinations, the rules, the offers or their views",
    files: &[
        Fixture {
            name: "offers-root.json",
            holds: "What `offers_at` returns at the root of an expression in `select`.",
        },
        Fixture {
            name: "offers-value.json",
            holds: "What `offers_at` returns in `select` after an expression that gives one \
                    `Datetime` value per row.",
        },
        Fixture {
            name: "offers-condition.json",
            holds: "What `offers_at` returns in `select` after the `then` of a condition.",
        },
        Fixture {
            name: "wraps-value.json",
            holds: "What `wraps_at` returns in `select` after an expression that gives one `Int64` \
                    value per row. These are the functions that can take it in a parameter.",
        },
        Fixture {
            name: "wraps-root.json",
            holds: "What `wraps_at` returns in `select` for an expression that has no value yet.",
        },
        Fixture {
            name: "fits-root.json",
            holds: "What `candidate_fits` returns for three columns and two inputs, one of them a \
                    list, as the root of an expression in `filter`.",
        },
        Fixture {
            name: "fits-argument.json",
            holds: "What `candidate_fits` returns for columns and an input as the argument `by` \
                    of `Expr.dt.offset_by`.",
        },
        Fixture {
            name: "literal-expression.json",
            holds: "What `read_literal` reads from `1.5` as the argument `by` of \
                    `Expr.dt.offset_by`.",
        },
        Fixture {
            name: "literal-root-and-argument.json",
            holds: "What `read_literal` reads from `1.5` as a root in `filter` and as the \
                    argument `n` of `Expr.shift`.",
        },
        Fixture {
            name: "literal-boolean.json",
            holds: "What `read_literal` reads from `True`. In a parameter that takes an integer, \
                    a float or a string, the result is a Boolean and a string.",
        },
        Fixture {
            name: "literal-list.json",
            holds: "What `read_literal` reads from `[1, 2]` as the argument `other` of \
                    `Expr.is_in`, with what the tables say of it there.",
        },
        Fixture {
            name: "literal-list-unread.json",
            holds: "What `read_literal` answers for `[1, \"a\"]`, with the words that say why it \
                    cannot read the list. Python finds no common dtype for the items.",
        },
        Fixture {
            name: "literal-integer.json",
            holds: "What `read_literal` reads from `12` as an integer value.",
        },
        Fixture {
            name: "literal-date.json",
            holds: "What `read_literal` reads from `10-03-2026` as a `Date` value.",
        },
        Fixture {
            name: "literal-unread.json",
            holds: "What `read_literal` answers for `1x` as a `Duration`, which it cannot read.",
        },
        Fixture {
            name: "literal-sample-values.json",
            holds: "What `read_literal` reads from each numeric and string literal that the \
                    starting steps of the editor hold.",
        },
        Fixture {
            name: "options.json",
            holds: "What `option_offers` returns for the parameter `how` of `LazyFrame.join` \
                    with `cross` picked.",
        },
        Fixture {
            name: "step-entries.json",
            holds: "What `step_entries` returns for a node with five columns and two connected \
                    tables. These are the steps that can be added.",
        },
        Fixture {
            name: "offers-grid.json",
            holds: "Every call in every context, after every state of the expression so far. The \
                    view's grid test runs it through the functions of the editor to find what they \
                    cannot express.",
        },
    ],
    layout: Layout::Indented,
    follow: Some(Follow {
        test: "ui/packages/steps/src/model/grid.test.ts",
        when: "`offers-grid.json` changes",
        until: "the declared gaps in `ui/packages/steps/src/model/limits.ts` follow the change, or \
                the editor draws what the engine allows",
    }),
};

/// The test of the views of an opened table and of its blocks.
pub(crate) const TABLES: Snapshot = Snapshot {
    name: "TABLES",
    test: "sample_table::tests::the_snapshots_are_what_the_commands_return",
    refresh: "DAGEIST_REFRESH_TABLE_SNAPSHOTS",
    fails_after: "the views of an opened table or the frame of a block",
    files: &[
        Fixture {
            name: "table-working-window.json",
            holds: "The view of an opened working window, at a fixed open time.",
        },
        Fixture {
            name: "table-result.json",
            holds: "The view of a stored result, at a fixed open time.",
        },
        Fixture {
            name: "table-block-working-window.json",
            holds: "A block of the working window as its frame in hexadecimal, at a fixed build \
                    time.",
        },
        Fixture {
            name: "table-block-result.json",
            holds: "A block of the stored result as its frame in hexadecimal, at a fixed build \
                    time.",
        },
    ],
    layout: Layout::Indented,
    follow: None,
};

/// Every snapshot test of the host.
pub(crate) const SNAPSHOTS: [&Snapshot; 10] = [
    &CATALOGUE,
    &CENSUS,
    &CORPUS,
    &EDITS,
    &GALLERY,
    &GRAPH,
    &MEMORY,
    &STEP_REPORTS,
    &OFFERS,
    &TABLES,
];

/// The file of the requests that the view sends, and the tests on both sides of it.
pub(crate) struct Requests {
    /// The name of the file.
    file: &'static str,
    /// The path of the view test that writes the file, from the repository root.
    written_by: &'static str,
    /// The paths in the crate of the tests that read the file.
    read_by: [&'static str; 4],
}

/// The requests of the view.
pub(crate) const REQUESTS: Requests = Requests {
    file: "requests.json",
    written_by: "ui/packages/host/src/requests.test.ts",
    read_by: [
        "bridge::tests::the_bridge_reads_each_request_the_view_sends",
        "commands::tests::the_view_sends_every_command_the_application_registers_and_no_other",
        "commands::tests::each_command_reads_each_argument_the_view_sends_it",
        "commands::tests::each_window_command_serves_the_requests_the_view_sends",
    ],
};

impl Requests {
    /// The command that writes the file again.
    fn command(&self) -> String {
        format!(
            "{VIEW_TESTS} -- {} --update",
            self.written_by.trim_start_matches("ui/")
        )
    }
}

/// A command as the view sends it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ViewRequest {
    /// The name that the view gives the command.
    pub(crate) command: String,
    /// The arguments, by the names that the view gives them.
    pub(crate) arguments: Map<String, Value>,
}

/// The requests that the view sends, from the file that the view's test writes.
pub(crate) fn view_requests() -> Vec<ViewRequest> {
    serde_json::from_value(committed(REQUESTS.file)).expect("the file holds requests")
}

impl Snapshot {
    /// The command that writes the files of the test again.
    fn command(&self) -> String {
        format!(
            "{}=1 cargo test --offline --locked -p dageist-tauri {}",
            self.refresh, self.test
        )
    }

    /// The commands to run after a refresh, in order.
    fn then(&self) -> &'static [&'static str] {
        match self.layout {
            Layout::Indented => &[FORMAT, VIEW_TESTS],
            Layout::DocumentLines => &[VIEW_TESTS],
        }
    }
}

/// The path of the fixture `file`.
fn path(file: &str) -> PathBuf {
    Path::new(FIXTURES).join(file)
}

/// Writes the fixture `file` of `snapshot` from `returned` when the refresh variable of
/// `snapshot` is set. Otherwise it checks that the committed file holds `returned`.
///
/// The check compares values, not text, because the view's formatter lays out a file after it is
/// written. A failure shows the refresh command and the commands to run after it.
pub(crate) fn check(snapshot: &Snapshot, file: &str, returned: &Value) {
    assert!(
        snapshot.files.iter().any(|fixture| fixture.name == file),
        "`{file}` is not a file of `{}` in the registry of snapshot.rs",
        snapshot.test
    );
    let path = path(file);
    if std::env::var_os(snapshot.refresh).is_some() {
        let contents = match snapshot.layout {
            Layout::Indented => {
                let mut contents = serde_json::to_string_pretty(returned).expect("it serializes");
                contents.push('\n');
                contents
            }
            Layout::DocumentLines => document_lines(returned),
        };
        std::fs::create_dir_all(FIXTURES).expect("the fixtures folder exists");
        std::fs::write(&path, contents).expect("the snapshot is written");
        return;
    }
    let committed: Option<Value> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|contents| serde_json::from_str(&contents).ok());
    assert!(
        committed.as_ref() == Some(returned),
        "ui/packages/host/fixtures/{file} differs from what the host returns. Refresh it with \
         `{}`, then run `{}`. See docs/reference/host-snapshots.md.",
        snapshot.command(),
        snapshot.then().join(" && ")
    );
}

/// The text of a file of [`Layout::DocumentLines`]: the field `inputs` on the first line, then
/// each item of `documents` on a line of its own.
fn document_lines(returned: &Value) -> String {
    let documents = returned["documents"]
        .as_array()
        .expect("a fixture of documents holds a list of them");
    let lines: Vec<String> = documents
        .iter()
        .map(|document| serde_json::to_string(document).expect("it serializes"))
        .collect();
    let inputs = serde_json::to_string(&returned["inputs"]).expect("it serializes");
    format!(
        "{{\"inputs\":{inputs},\"documents\":[\n{}\n]}}\n",
        lines.join(",\n")
    )
}

/// The committed fixture `file`, as JSON. A test reads it to compare what one command returns with
/// the snapshot of another.
pub(crate) fn committed(file: &str) -> Value {
    let contents = std::fs::read_to_string(path(file))
        .unwrap_or_else(|error| panic!("ui/packages/host/fixtures/{file} is not read: {error}"));
    serde_json::from_str(&contents).expect("a fixture is JSON")
}

#[cfg(test)]
mod tests;
