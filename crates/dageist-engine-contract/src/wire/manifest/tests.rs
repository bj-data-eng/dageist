//! Holds the contract's compatibility lists to the source tree they describe.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::{CONTRACT, WIRE};

/// Source files, or directories when the path ends in `/`, that the digest leaves out.
const EXCLUDED: &[(&str, &str)] = &[(
    "wire/manifest/tests.rs",
    "These tests only check the lists above; they define nothing the engine and the editor agree on.",
)];

fn source_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn source_files(directory: &Path, prefix: &str, found: &mut BTreeSet<String>) {
    for entry in fs::read_dir(directory).expect("the source directory can be listed") {
        let entry = entry.expect("a source directory entry can be read");
        let name = entry
            .file_name()
            .into_string()
            .expect("source names are UTF-8");
        let path = format!("{prefix}{name}");
        if entry
            .file_type()
            .expect("a source entry has a type")
            .is_dir()
        {
            source_files(&entry.path(), &format!("{path}/"), found);
        } else {
            found.insert(path);
        }
    }
}

fn names(excluded: &str, path: &str) -> bool {
    path == excluded || (excluded.ends_with('/') && path.starts_with(excluded))
}

fn excluded(path: &str) -> bool {
    EXCLUDED.iter().any(|&(excluded, _)| names(excluded, path))
}

#[test]
fn every_source_file_is_in_the_digest_or_excluded_by_name_with_a_reason() {
    let mut found = BTreeSet::new();
    source_files(&source_root(), "", &mut found);
    let listed: BTreeSet<&str> = WIRE.iter().chain(CONTRACT).map(|&(name, _)| name).collect();

    let unaccounted: Vec<&String> = found
        .iter()
        .filter(|path| !listed.contains(path.as_str()) && !excluded(path))
        .collect();
    assert!(
        unaccounted.is_empty(),
        "list these in WIRE or CONTRACT, or exclude them with a reason: {unaccounted:?}"
    );
    let both: Vec<&str> = listed
        .iter()
        .copied()
        .filter(|path| excluded(path))
        .collect();
    assert!(both.is_empty(), "listed and excluded: {both:?}");
    let missing: Vec<&str> = listed
        .iter()
        .copied()
        .filter(|path| !found.contains(*path))
        .collect();
    assert!(
        missing.is_empty(),
        "listed but not in the source tree: {missing:?}"
    );
    let stale: Vec<&str> = EXCLUDED
        .iter()
        .map(|&(path, _)| path)
        .filter(|&path| !found.iter().any(|file| names(path, file)))
        .collect();
    assert!(
        stale.is_empty(),
        "excluded but not in the source tree: {stale:?}"
    );
    assert!(
        EXCLUDED
            .iter()
            .all(|&(_, reason)| !reason.trim().is_empty())
    );
}

#[test]
fn each_listed_record_holds_the_bytes_of_the_file_it_is_named_for() {
    let root = source_root();
    for &(name, bytes) in WIRE.iter().chain(CONTRACT) {
        let on_disk = fs::read(root.join(name)).expect("a listed file can be read");
        assert!(on_disk == bytes, "{name} holds the bytes of another file");
    }
}
