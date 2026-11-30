//! The shared catalogue and measured artifacts used for wire compatibility.

use dageist_engine_contract::wire::{
    CompatibilityDigest, CompatibilityDomain, CompatibilityEntry, compatibility_entries,
};

use crate::allowed::table::{CONTEXTS, COUNTS, DTYPES, OPTIONS};

const CATALOGUE: &[(&str, &[u8])] = &[
    ("lib.rs", include_bytes!("lib.rs")),
    ("entries.rs", include_bytes!("entries.rs")),
    ("defaults.rs", include_bytes!("defaults.rs")),
    ("choices.rs", include_bytes!("choices.rs")),
    ("comparison.rs", include_bytes!("comparison.rs")),
    ("counting.rs", include_bytes!("counting.rs")),
    ("arguments.rs", include_bytes!("arguments.rs")),
    ("allowed/dtype.rs", include_bytes!("allowed/dtype.rs")),
    ("allowed/table.rs", include_bytes!("allowed/table.rs")),
    ("allowed/columns.rs", include_bytes!("allowed/columns.rs")),
    ("allowed/mod.rs", include_bytes!("allowed/mod.rs")),
];

const RULES: &[(&str, &[u8])] = &[
    ("call.rs", include_bytes!("call.rs")),
    ("allowed/adapt.rs", include_bytes!("allowed/adapt.rs")),
    ("allowed/context.rs", include_bytes!("allowed/context.rs")),
    ("allowed/count.rs", include_bytes!("allowed/count.rs")),
    (
        "allowed/eligibility.rs",
        include_bytes!("allowed/eligibility.rs"),
    ),
    ("allowed/rules.rs", include_bytes!("allowed/rules.rs")),
];

const TABLES: &[(&str, &[u8])] = &[
    ("contexts.txt", CONTEXTS.as_bytes()),
    ("counts.txt", COUNTS.as_bytes()),
    ("dtypes.txt", DTYPES.as_bytes()),
    ("options.txt", OPTIONS.as_bytes()),
];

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
            (CompatibilityDomain::Tables, "contexts.txt"),
            (CompatibilityDomain::Tables, "counts.txt"),
            (CompatibilityDomain::Tables, "dtypes.txt"),
            (CompatibilityDomain::Tables, "options.txt"),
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
