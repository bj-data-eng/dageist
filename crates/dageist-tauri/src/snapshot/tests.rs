//! The registry of the snapshot tests, held against the fixtures folder and the test sources, and
//! the reference page written from it.
//!
//! The expected file list is the fixtures folder itself, and the expected test names are the
//! sources of the tests. Neither comes from the registry.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::json;

use super::{FIXTURES, Layout, REQUESTS, SNAPSHOTS, Snapshot};

/// Set to write the reference page instead of checking it.
const REFRESH: &str = "DAGEIST_REFRESH_HOST_SNAPSHOTS_REFERENCE";

/// The test that writes the reference page.
const TEST: &str = "snapshot::tests::the_reference_page_is_what_the_registry_holds";

/// The reference page, from the root of the repository.
const PAGE: &str = "docs/reference/host-snapshots.md";

/// The folder of this crate.
const CRATE: &str = env!("CARGO_MANIFEST_DIR");

/// The path of `relative` from the root of the repository.
fn from_root(relative: &str) -> std::path::PathBuf {
    Path::new(CRATE).join("../..").join(relative)
}

/// The source file of the test at the path `test`, relative to this crate. The file is the module
/// of the test, or the parent of that module when the test module is inline.
fn source(test: &str) -> String {
    let segments: Vec<&str> = test.split("::").collect();
    let modules = &segments[..segments.len() - 1];
    (1..=modules.len())
        .rev()
        .map(|end| format!("src/{}.rs", modules[..end].join("/")))
        .find(|candidate| Path::new(CRATE).join(candidate).is_file())
        .unwrap_or_else(|| panic!("no source file holds the module of `{test}`"))
}

#[test]
fn each_fixture_file_has_one_test_that_writes_it() {
    let mut registered: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for snapshot in SNAPSHOTS {
        for fixture in snapshot.files {
            registered
                .entry(fixture.name)
                .or_default()
                .push(snapshot.test);
        }
    }
    registered
        .entry(REQUESTS.file)
        .or_default()
        .push(REQUESTS.written_by);
    let mut problems = Vec::new();
    let mut on_disk = Vec::new();
    for entry in std::fs::read_dir(FIXTURES).expect("the fixtures folder is read") {
        let name = entry
            .expect("an entry is read")
            .file_name()
            .into_string()
            .expect("a fixture name is UTF-8");
        match registered.get(name.as_str()).map(Vec::len) {
            Some(1) => {}
            Some(count) => problems.push(format!("{name} is written by {count} tests")),
            None => problems.push(format!("{name} is written by no registered test")),
        }
        on_disk.push(name);
    }
    for name in registered.keys() {
        if !on_disk.iter().any(|file| file == name) {
            problems.push(format!("{name} is in the registry and not in the folder"));
        }
    }
    assert!(
        problems.is_empty(),
        "the registry in snapshot.rs disagrees with ui/packages/host/fixtures/: {}",
        problems.join("; ")
    );
}

#[test]
fn each_test_that_the_registry_names_is_in_its_source_file() {
    let tests = SNAPSHOTS
        .iter()
        .map(|snapshot| snapshot.test)
        .chain(REQUESTS.read_by)
        .chain([TEST]);
    for test in tests {
        let file = source(test);
        let text =
            std::fs::read_to_string(Path::new(CRATE).join(&file)).expect("the source is read");
        let name = test.rsplit("::").next().expect("a test has a name");
        assert!(
            text.contains(&format!("fn {name}()")),
            "{file} holds no test `{name}`, which the registry names as `{test}`"
        );
    }
}

#[test]
fn the_source_file_of_each_snapshot_passes_its_entry_to_check() {
    for snapshot in SNAPSHOTS {
        let file = source(snapshot.test);
        let text =
            std::fs::read_to_string(Path::new(CRATE).join(&file)).expect("the source is read");
        let entry = format!("snapshot::{}", snapshot.name);
        assert!(
            text.contains(&entry),
            "{file} does not use `{entry}`, which the registry names as the entry of `{}`",
            snapshot.test
        );
    }
}

#[test]
fn each_path_that_the_registry_names_is_in_the_repository() {
    for snapshot in SNAPSHOTS {
        let mut texts = vec![snapshot.fails_after];
        texts.extend(snapshot.files.iter().map(|fixture| fixture.holds));
        if let Some(follow) = &snapshot.follow {
            texts.extend([follow.when, follow.until]);
            assert!(
                from_root(follow.test).is_file(),
                "the view test {} of `{}` is not in the repository",
                follow.test,
                snapshot.test
            );
        }
        for path in texts.into_iter().flat_map(repository_paths) {
            assert!(
                from_root(path).exists(),
                "the path `{path}` in the entry of `{}` is not in the repository",
                snapshot.test
            );
        }
    }
}

#[test]
fn the_view_test_that_writes_the_requests_names_their_file() {
    let text = std::fs::read_to_string(from_root(REQUESTS.written_by)).expect("the test is read");
    assert!(
        text.contains(&format!("fixtures/{}", REQUESTS.file)),
        "{} does not write {}",
        REQUESTS.written_by,
        REQUESTS.file
    );
}

/// The spans in code font in `text` that are paths from the root of the repository: the spans
/// with a `/` after their first character.
fn repository_paths(text: &str) -> impl Iterator<Item = &str> {
    text.split('`')
        .skip(1)
        .step_by(2)
        .filter(|span| span.get(1..).is_some_and(|rest| rest.contains('/')))
        .filter(|span| !span.starts_with('/'))
}

#[test]
fn the_files_with_a_document_on_each_line_are_in_the_ignore_list_of_the_formatter() {
    let settings: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(from_root("ui/.oxfmtrc.json")).expect("the settings are read"),
    )
    .expect("the settings are JSON");
    let patterns: Vec<&str> = settings["ignorePatterns"]
        .as_array()
        .expect("the settings list the ignored files")
        .iter()
        .map(|pattern| pattern.as_str().expect("a pattern is a string"))
        .collect();
    let lines = SNAPSHOTS
        .iter()
        .filter(|snapshot| snapshot.layout == Layout::DocumentLines);
    for fixture in lines.flat_map(|snapshot| snapshot.files) {
        let path = format!("packages/host/fixtures/{}", fixture.name);
        assert!(
            patterns.iter().any(|pattern| matches(pattern, &path)),
            "ui/.oxfmtrc.json does not ignore {path}, which has a document on each line"
        );
    }
}

/// Whether `path` matches `pattern`, in which one `*` stands for any text.
fn matches(pattern: &str, path: &str) -> bool {
    match pattern.split_once('*') {
        Some((start, end)) => {
            path.len() >= start.len() + end.len() && path.starts_with(start) && path.ends_with(end)
        }
        None => pattern == path,
    }
}

#[test]
#[should_panic(expected = "`catalogue.json` is not a file of `graph::tests::")]
fn a_snapshot_refuses_a_file_of_another_snapshot() {
    super::check(&super::GRAPH, "catalogue.json", &json!({}));
}

#[test]
fn the_reference_page_is_what_the_registry_holds() {
    let page = page();
    let path = from_root(PAGE);
    if std::env::var_os(REFRESH).is_some() {
        std::fs::create_dir_all(path.parent().expect("the page has a folder"))
            .expect("the folder is made");
        std::fs::write(&path, page).expect("the page is written");
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == page,
        "{PAGE} differs from the registry in snapshot.rs. Refresh it with `{}`.",
        refresh_command()
    );
}

/// The command that writes the reference page again.
fn refresh_command() -> String {
    format!("{REFRESH}=1 cargo test --offline --locked -p dageist-tauri {TEST}")
}

/// `text` as the text of a cell of a Markdown table.
fn cell(text: &str) -> String {
    text.replace('|', "\\|")
}

/// The module of the test `test`, such as `offers` for
/// `offers::tests::the_snapshots_are_what_the_commands_return`.
fn module(test: &str) -> &str {
    test.split_once("::tests::")
        .map_or(test, |(module, _)| module)
}

/// The link to the source of the test `test`, from the folder of the page.
fn test_link(test: &str) -> String {
    format!("[`{test}`](../../crates/dageist-tauri/{})", source(test))
}

/// The reference page of the snapshot tests.
fn page() -> String {
    let mut snapshots: Vec<&Snapshot> = SNAPSHOTS.to_vec();
    snapshots.sort_by_key(|snapshot| snapshot.test);
    let mut page = String::new();
    let mut line = |text: &str| {
        page.push_str(text);
        page.push('\n');
    };

    line("# Host Snapshots");
    line("");
    line(
        "This page lists the snapshot tests of the host and the fixture files that they write in \
         `ui/packages/host/fixtures/`.",
    );
    line("");
    line(&format!(
        "> Written by `{TEST}` of `dageist-tauri` from the registry in \
         [`snapshot.rs`](../../crates/dageist-tauri/src/snapshot.rs). Do not edit."
    ));
    line(">");
    line(&format!("> Refresh command: `{}`", refresh_command()));

    line("");
    line("## Snapshot Tests");
    line("");
    line(
        "Each test compares the values in its committed files with what the host returns. If a \
         value differs, the test fails, and the message gives the refresh command.",
    );
    line("");
    line(
        "The column \"Snapshot\" gives the module of each test. The other tables use this short \
         name in place of the full path of the test.",
    );
    line("");
    line("| Snapshot | Test | Refresh variable | Files | Fails after a change to |");
    line("| --- | --- | --- | --- | --- |");
    for snapshot in &snapshots {
        line(&format!(
            "| `{}` | {} | `{}` | {} | {} |",
            module(snapshot.test),
            test_link(snapshot.test),
            snapshot.refresh,
            snapshot.files.len(),
            cell(snapshot.fails_after)
        ));
    }

    line("");
    line("## Fixture Files");
    line("");
    line("The tests of the view decode these files.");
    line("");
    line("| File | Snapshot | Holds |");
    line("| --- | --- | --- |");
    let mut fixtures: Vec<(&str, &str, &str)> = snapshots
        .iter()
        .flat_map(|snapshot| {
            snapshot
                .files
                .iter()
                .map(|fixture| (fixture.name, module(snapshot.test), fixture.holds))
        })
        .collect();
    fixtures.sort_unstable();
    for (name, module, holds) in fixtures {
        line(&format!(
            "| [`{name}`](../../ui/packages/host/fixtures/{name}) | `{module}` | {} |",
            cell(holds)
        ));
    }

    line("");
    line("## Refresh A Snapshot");
    line("");
    line("To refresh the files of a test, do these steps:");
    line("");
    line("1. Run the refresh command of the test.");
    line("2. Run the commands in the column \"Then\", in the given order.");
    line(
        "3. Examine the diff. If the decoders refuse a changed file, change the contract and the \
         decoders in `ui/packages/host/src/` to agree with the host.",
    );
    line("");
    line("Do not edit a fixture file by hand.");
    line("");
    line("| Snapshot | Refresh command | Then |");
    line("| --- | --- | --- |");
    for snapshot in &snapshots {
        let then: Vec<String> = snapshot
            .then()
            .iter()
            .map(|command| format!("`{command}`"))
            .collect();
        line(&format!(
            "| `{}` | `{}` | {} |",
            module(snapshot.test),
            snapshot.command(),
            then.join("<br>")
        ));
    }
    for snapshot in &snapshots {
        if snapshot.layout == Layout::DocumentLines {
            line("");
            line(&format!(
                "The files of `{}` have one document on each line. The view's formatter ignores \
                 them, because [`ui/.oxfmtrc.json`](../../ui/.oxfmtrc.json) lists them.",
                module(snapshot.test)
            ));
        }
    }

    line("");
    line("## Requests Of The View");
    line("");
    line(&format!(
        "The file [`{0}`](../../ui/packages/host/fixtures/{0}) goes the other way. The view test \
         [`{1}`](../../{2}) writes it, and tests of the host read it. The file holds each command \
         that the view sends, with every kind of request in \
         [`contract.ts`](../../ui/packages/host/src/contract.ts).",
        REQUESTS.file,
        REQUESTS
            .written_by
            .rsplit('/')
            .next()
            .expect("a path has a name"),
        REQUESTS.written_by,
    ));
    line("");
    line(
        "The view test compares the file with what the two transports of the view send. If they \
         differ, the view test fails. These tests of the host fail when the host does not serve a \
         command in the file or cannot read its arguments:",
    );
    line("");
    for test in REQUESTS.read_by {
        line(&format!("- {}", test_link(test)));
    }
    line("");
    line("After a change to a request in the view, do these steps:");
    line("");
    line(&format!("1. Run `{}`.", REQUESTS.command()));
    line("2. Examine the diff.");
    line("3. Run the tests of the host.");
    line("");
    line(
        "If a test of the host fails, the two sides differ. Change the side that is wrong: the \
         command or its request in `crates/dageist-tauri/src/`, or the view in \
         `ui/packages/host/src/`. After a change to the view, do the steps again.",
    );

    line("");
    line("## View Tests That Follow");
    line("");
    line("After a refresh, these tests can fail until the view follows the change.");
    line("");
    line("| Snapshot | View test | Fails when | Until |");
    line("| --- | --- | --- | --- |");
    for snapshot in &snapshots {
        if let Some(follow) = &snapshot.follow {
            let name = follow.test.rsplit('/').next().expect("a path has a name");
            line(&format!(
                "| `{}` | [`{name}`](../../{}) | {} | {} |",
                module(snapshot.test),
                follow.test,
                cell(follow.when),
                cell(follow.until)
            ));
        }
    }
    page
}
