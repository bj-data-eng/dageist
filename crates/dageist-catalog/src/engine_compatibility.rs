//! The shared catalogue and measured artifacts used for wire compatibility.

use dageist_engine_contract::wire::{
    CompatibilityDigest, CompatibilityDomain, CompatibilityEntry, compatibility_entries,
};

/// The catalogue's source files, named by their path under `src`; the raw text of each is hashed,
/// so an edit that changes only a comment or the formatting changes the digest too.
///
/// A file of this crate's `src` tree is either listed here or in [`RULES`] or excluded by name,
/// with its reason, in the tests of this module, which fail on a file that is neither.
const CATALOGUE: &[(&str, &[u8])] = &[
    ("lib.rs", include_bytes!("lib.rs")),
    ("aggregations.rs", include_bytes!("aggregations.rs")),
    ("entries.rs", include_bytes!("entries.rs")),
    ("group_values.rs", include_bytes!("group_values.rs")),
    ("defaults.rs", include_bytes!("defaults.rs")),
    ("choices.rs", include_bytes!("choices.rs")),
    ("comparison.rs", include_bytes!("comparison.rs")),
    ("counting.rs", include_bytes!("counting.rs")),
    ("decay.rs", include_bytes!("decay.rs")),
    ("arguments.rs", include_bytes!("arguments.rs")),
    ("kind_name.rs", include_bytes!("kind_name.rs")),
    (
        "allowed/categories.rs",
        include_bytes!("allowed/categories.rs"),
    ),
    ("allowed/dtype.rs", include_bytes!("allowed/dtype.rs")),
    ("allowed/table.rs", include_bytes!("allowed/table.rs")),
    ("allowed/spelling.rs", include_bytes!("allowed/spelling.rs")),
    (
        "allowed/text_form.rs",
        include_bytes!("allowed/text_form.rs"),
    ),
    ("allowed/packed.rs", include_bytes!("allowed/packed.rs")),
    ("allowed/pack.rs", include_bytes!("allowed/pack.rs")),
    ("allowed/columns.rs", include_bytes!("allowed/columns.rs")),
    ("allowed/mod.rs", include_bytes!("allowed/mod.rs")),
];

/// The source files of the shared rules, named by their path under `src`; the raw text of each is
/// hashed, as for [`CATALOGUE`].
const RULES: &[(&str, &[u8])] = &[
    ("binning.rs", include_bytes!("binning.rs")),
    ("call.rs", include_bytes!("call.rs")),
    ("constant_body.rs", include_bytes!("constant_body.rs")),
    ("height.rs", include_bytes!("height.rs")),
    ("kept_dtype.rs", include_bytes!("kept_dtype.rs")),
    ("struct_body.rs", include_bytes!("struct_body.rs")),
    ("datetime.rs", include_bytes!("datetime.rs")),
    ("fill.rs", include_bytes!("fill.rs")),
    ("interval.rs", include_bytes!("interval.rs")),
    ("joined.rs", include_bytes!("joined.rs")),
    ("parsing.rs", include_bytes!("parsing.rs")),
    ("temporal_format.rs", include_bytes!("temporal_format.rs")),
    ("allowed/adapt.rs", include_bytes!("allowed/adapt.rs")),
    ("allowed/context.rs", include_bytes!("allowed/context.rs")),
    ("allowed/count.rs", include_bytes!("allowed/count.rs")),
    (
        "allowed/eligibility.rs",
        include_bytes!("allowed/eligibility.rs"),
    ),
    (
        "allowed/measuring_frame.rs",
        include_bytes!("allowed/measuring_frame.rs"),
    ),
    ("allowed/rules.rs", include_bytes!("allowed/rules.rs")),
    (
        "allowed/list_literal.rs",
        include_bytes!("allowed/list_literal.rs"),
    ),
    (
        "allowed/several_tables.rs",
        include_bytes!("allowed/several_tables.rs"),
    ),
    (
        "allowed/struct_nulls.rs",
        include_bytes!("allowed/struct_nulls.rs"),
    ),
];

/// The measured tables: the digest of the path and the text of each of their files, which the
/// build script takes.
const TABLES: &[(&str, &[u8])] = &[(
    "api/catalogue",
    include_bytes!(concat!(env!("OUT_DIR"), "/tables.digest")),
)];

fn entries(
    domain: CompatibilityDomain,
    records: &'static [(&'static str, &'static [u8])],
) -> impl Iterator<Item = CompatibilityEntry<'static>> {
    records.iter().map(move |&(name, bytes)| {
        CompatibilityEntry::new(domain, name, bytes).expect("a catalogue record has a name")
    })
}

fn stock_entries() -> Vec<CompatibilityEntry<'static>> {
    compatibility_entries()
        .chain(entries(CompatibilityDomain::Catalogue, CATALOGUE))
        .chain(entries(CompatibilityDomain::Rules, RULES))
        .chain(entries(CompatibilityDomain::Tables, TABLES))
        .collect()
}

/// The compatibility digest compiled from the shared wire, model, catalogue and measured tables.
///
/// Use this value on both ends of the connection. Worker build identity is measured separately.
#[must_use]
pub fn compatibility_digest() -> CompatibilityDigest {
    CompatibilityDigest::calculate(&stock_entries())
        .expect("the compiled manifest contains each domain without repeated labels")
}

#[cfg(test)]
mod tests {
    use super::*;
    use dageist_engine_contract::wire::ManifestError;
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::{Path, PathBuf};

    /// Source files, or directories when the path ends in `/`, that the digest leaves out.
    const EXCLUDED: &[(&str, &str)] = &[
        (
            "engine_compatibility.rs",
            "It composes the lists; its entries are the digest's input, and its tests sit beside them.",
        ),
        (
            "left_out.rs",
            "It words why a Polars item has no entry; the text reader quotes it, the worker is never asked of such an item and no entry, rule or table is decided here.",
        ),
        (
            "omitted.rs",
            "It records why the catalogue omits a deprecated form; the refusal of that form is the rule it names, in allowed/rules.rs, which is listed.",
        ),
        (
            "height/tests.rs",
            "Tests of the planned heights; they define nothing the engine and the editor agree on.",
        ),
        (
            "constant_body/tests.rs",
            "Tests of the judge; they define nothing the engine and the editor agree on.",
        ),
        (
            "kept_dtype/tests.rs",
            "Tests of the parts of a condition; they define nothing the engine and the editor agree on.",
        ),
        (
            "allowed/tests.rs",
            "Tests of the rules; they define nothing the engine and the editor agree on.",
        ),
        (
            "allowed/ownership_nested_tests.rs",
            "Tests of the rules; they define nothing the engine and the editor agree on.",
        ),
        (
            "allowed/measuring_frame_tests.rs",
            "Tests of the rules; they define nothing the engine and the editor agree on.",
        ),
        (
            "tests/",
            "Tests of the catalogue; they define nothing the engine and the editor agree on.",
        ),
    ];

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
        let listed: BTreeSet<&str> = CATALOGUE
            .iter()
            .chain(RULES)
            .map(|&(name, _)| name)
            .collect();

        let unaccounted: Vec<&String> = found
            .iter()
            .filter(|path| !listed.contains(path.as_str()) && !excluded(path))
            .collect();
        assert!(
            unaccounted.is_empty(),
            "list these in CATALOGUE or RULES, or exclude them with a reason: {unaccounted:?}"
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
        for &(name, bytes) in CATALOGUE.iter().chain(RULES) {
            let on_disk = fs::read(root.join(name)).expect("a listed file can be read");
            assert!(on_disk == bytes, "{name} holds the bytes of another file");
        }
    }

    #[test]
    fn the_stock_digest_covers_each_domain_and_ignores_manifest_order() {
        let original = compatibility_digest();
        let mut entries = stock_entries();
        entries.reverse();
        assert_eq!(CompatibilityDigest::calculate(&entries).unwrap(), original);
        for domain in [
            CompatibilityDomain::Wire,
            CompatibilityDomain::Contract,
            CompatibilityDomain::Catalogue,
            CompatibilityDomain::Rules,
            CompatibilityDomain::Tables,
        ] {
            entries
                .push(CompatibilityEntry::new(domain, "an independent record", b"change").unwrap());
            assert_ne!(CompatibilityDigest::calculate(&entries).unwrap(), original);
            entries.pop();
        }
    }

    #[test]
    fn the_compiled_table_names_and_direct_pins_are_unique() {
        let mut entries = stock_entries();
        for (domain, name) in [
            (CompatibilityDomain::Tables, "api/catalogue"),
            (CompatibilityDomain::Contract, "dependencies/chrono-tz"),
            (CompatibilityDomain::Wire, "dependencies/serde"),
            (CompatibilityDomain::Wire, "dependencies/serde_json"),
        ] {
            entries.push(CompatibilityEntry::new(domain, name, b"replace").unwrap());
            assert!(
                matches!(CompatibilityDigest::calculate(&entries), Err(ManifestError::DuplicateEntry { domain: found, name: duplicate }) if found == domain && duplicate == name)
            );
            entries.pop();
        }
    }
}
