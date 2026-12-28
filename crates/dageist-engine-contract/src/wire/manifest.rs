//! Source records owned by the wire and engine contract.
//!
//! The digest hashes the raw contents of each listed source file, bytes as written, so an edit that
//! changes only a comment or the formatting changes the digest too. A file of this crate's `src`
//! tree is either listed in [`WIRE`] or [`CONTRACT`] or excluded by name, with its reason, in the
//! tests beside this module, which fail on a file that is neither.

use super::{CompatibilityDomain, CompatibilityEntry};

/// The wire's source files, named by their path under `src`; the raw contents of each is hashed.
const WIRE: &[(&str, &[u8])] = &[
    ("wire/calls.rs", include_bytes!("calls.rs")),
    ("wire/chunks.rs", include_bytes!("chunks.rs")),
    ("wire/compatibility.rs", include_bytes!("compatibility.rs")),
    ("wire/control.rs", include_bytes!("control.rs")),
    ("wire/diagnostics.rs", include_bytes!("diagnostics.rs")),
    ("wire/document.rs", include_bytes!("document.rs")),
    ("wire/dtypes.rs", include_bytes!("dtypes.rs")),
    ("wire/frame.rs", include_bytes!("frame.rs")),
    ("wire/identifiers.rs", include_bytes!("identifiers.rs")),
    ("wire/locations.rs", include_bytes!("locations.rs")),
    ("wire/manifest.rs", include_bytes!("manifest.rs")),
    ("wire/mod.rs", include_bytes!("mod.rs")),
    ("wire/model.rs", include_bytes!("model.rs")),
    ("wire/numbers.rs", include_bytes!("numbers.rs")),
    ("wire/operations.rs", include_bytes!("operations.rs")),
    ("wire/queries.rs", include_bytes!("queries.rs")),
    ("wire/results.rs", include_bytes!("results.rs")),
    ("wire/scalars.rs", include_bytes!("scalars.rs")),
    ("wire/transfers.rs", include_bytes!("transfers.rs")),
];

/// The engine contract's source files, named by their path under `src`; the raw contents of each is
/// hashed.
///
/// `sample.rs` is listed because it fixes the layout of the generated documents table that the
/// worker writes and the host reads, so a worker built before a change to it must be refused.
const CONTRACT: &[(&str, &[u8])] = &[
    ("build_error.rs", include_bytes!("../build_error.rs")),
    ("call.rs", include_bytes!("../call.rs")),
    ("categories.rs", include_bytes!("../categories.rs")),
    ("dtype.rs", include_bytes!("../dtype.rs")),
    ("engine.rs", include_bytes!("../engine.rs")),
    ("environment.rs", include_bytes!("../environment.rs")),
    ("error.rs", include_bytes!("../error.rs")),
    ("execution.rs", include_bytes!("../execution.rs")),
    ("handles.rs", include_bytes!("../handles.rs")),
    ("inputs.rs", include_bytes!("../inputs.rs")),
    ("lib.rs", include_bytes!("../lib.rs")),
    ("limits.rs", include_bytes!("../limits.rs")),
    ("location.rs", include_bytes!("../location.rs")),
    ("memory.rs", include_bytes!("../memory.rs")),
    ("number.rs", include_bytes!("../number.rs")),
    ("observations.rs", include_bytes!("../observations.rs")),
    ("operation.rs", include_bytes!("../operation.rs")),
    ("refusal.rs", include_bytes!("../refusal.rs")),
    ("request.rs", include_bytes!("../request.rs")),
    ("sample.rs", include_bytes!("../sample.rs")),
    ("scalar.rs", include_bytes!("../scalar.rs")),
    ("settings.rs", include_bytes!("../settings.rs")),
    ("timezone.rs", include_bytes!("../timezone.rs")),
    ("types.rs", include_bytes!("../types.rs")),
    ("values.rs", include_bytes!("../values.rs")),
    (
        "polars/duration.rs",
        include_bytes!("../polars/duration.rs"),
    ),
    (
        "polars/environment.rs",
        include_bytes!("../polars/environment.rs"),
    ),
    (
        "polars/interface.rs",
        include_bytes!("../polars/interface.rs"),
    ),
    ("polars/literal.rs", include_bytes!("../polars/literal.rs")),
    ("polars/mod.rs", include_bytes!("../polars/mod.rs")),
    ("polars/pattern.rs", include_bytes!("../polars/pattern.rs")),
    ("polars/range.rs", include_bytes!("../polars/range.rs")),
];

#[cfg(test)]
mod tests;

const MANIFEST: &str = include_str!("../../Cargo.toml");

fn pin(name: &str) -> &'static [u8] {
    MANIFEST
        .lines()
        .find(|line| {
            line.split_once('=')
                .is_some_and(|(key, _)| key.trim() == name)
        })
        .expect("a compatibility dependency has an explicit manifest declaration")
        .as_bytes()
}

fn entry(
    domain: CompatibilityDomain,
    (name, contents): (&'static str, &'static [u8]),
) -> CompatibilityEntry<'static> {
    CompatibilityEntry::new(domain, name, contents).expect("a source record has a name")
}

/// Lists the wire and engine-contract contributions to the compatibility digest.
///
/// The catalogue supplies the remaining domains and calculates the complete identity.
pub fn compatibility_entries() -> impl Iterator<Item = CompatibilityEntry<'static>> {
    let wire = WIRE.iter().copied().chain([
        ("dependencies/crc", pin("crc")),
        ("dependencies/sha2", pin("sha2")),
        ("dependencies/serde", pin("serde")),
        ("dependencies/serde_json", pin("serde_json")),
    ]);
    let contract = CONTRACT
        .iter()
        .copied()
        .chain([("dependencies/chrono-tz", pin("chrono-tz"))]);
    wire.map(|record| entry(CompatibilityDomain::Wire, record))
        .chain(contract.map(|record| entry(CompatibilityDomain::Contract, record)))
}
