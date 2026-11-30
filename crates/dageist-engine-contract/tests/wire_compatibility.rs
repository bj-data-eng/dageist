//! Compatibility manifest identity and validation.

use dageist_engine_contract::wire::{
    CompatibilityDigest, CompatibilityDomain as Domain, CompatibilityEntry, ManifestError,
};

const RECORDS: [(Domain, &str, &[u8]); 5] = [
    (Domain::Tables, "counts.txt", b"x"),
    (Domain::Wire, "frame", b"v1"),
    (Domain::Rules, "rule", &[0, 255]),
    (Domain::Contract, "schema", b""),
    (Domain::Catalogue, "entries", b"col"),
];

fn entry<'a>(domain: Domain, name: &'a str, contents: &'a [u8]) -> CompatibilityEntry<'a> {
    CompatibilityEntry::new(domain, name, contents).expect("a nonempty name")
}

fn manifest() -> Vec<CompatibilityEntry<'static>> {
    RECORDS
        .into_iter()
        .map(|(domain, name, contents)| entry(domain, name, contents))
        .collect()
}

#[test]
fn the_manifest_has_an_exact_versioned_digest_and_byte_round_trip() {
    // Independent SHA-256 of the 231-byte encoding using Python's hashlib and struct.
    let expected = [
        0x04, 0x93, 0xc7, 0x5f, 0x8c, 0xb2, 0xa9, 0x56, 0x22, 0xe1, 0x9c, 0x12, 0x7f, 0x9b, 0x21,
        0x57, 0x80, 0x75, 0x0c, 0x3c, 0x30, 0x01, 0x12, 0xc9, 0x5d, 0xdf, 0xe3, 0x82, 0xb1, 0x2e,
        0x29, 0xe4,
    ];
    let actual = CompatibilityDigest::calculate(&manifest()).expect("all domains are present");
    assert_eq!(actual.as_bytes(), &expected);
    assert_eq!(CompatibilityDigest::from_bytes(expected), actual);
    assert_eq!(
        CompatibilityDigest::from_bytes([0; 32]).as_bytes(),
        &[0; 32]
    );
}

#[test]
fn entries_sort_by_utf8_tag_and_name_independent_of_input_order() {
    let mut entries = manifest();
    entries.extend([
        entry(Domain::Catalogue, "é", &[255, 0]),
        entry(Domain::Catalogue, "e\u{301}", b"a"),
        entry(Domain::Catalogue, "z", b"aa"),
        entry(Domain::Catalogue, "ß", b""),
        entry(Domain::Catalogue, "a", b"aaa"),
    ]);
    // Independent encoding of the base and five added records with distinct UTF-8 names.
    let expected = CompatibilityDigest::from_bytes([
        0x49, 0x54, 0xa0, 0x0b, 0xe9, 0xa8, 0x38, 0x4f, 0x89, 0x08, 0x8a, 0xd0, 0xa7, 0x50, 0x5c,
        0x10, 0x71, 0x2a, 0x3b, 0x1d, 0x7e, 0x4f, 0xcf, 0xe2, 0xfb, 0x95, 0x69, 0xc2, 0xf2, 0x6a,
        0xa0, 0x9a,
    ]);
    for _ in 0..entries.len() {
        assert_eq!(CompatibilityDigest::calculate(&entries), Ok(expected));
        entries.rotate_left(1);
    }
    entries.reverse();
    assert_eq!(CompatibilityDigest::calculate(&entries), Ok(expected));
}

#[test]
fn every_domain_contributes_its_tag_name_and_payload() {
    let original = CompatibilityDigest::calculate(&manifest()).expect("a complete manifest");
    for (index, (domain, name, contents)) in RECORDS.into_iter().enumerate() {
        let mut entries = manifest();
        entries[index] = entry(domain, "renamed entry", contents);
        assert_ne!(
            CompatibilityDigest::calculate(&entries),
            Ok(original),
            "{domain:?} name"
        );

        entries[index] = entry(domain, name, b"new payload");
        assert_ne!(
            CompatibilityDigest::calculate(&entries),
            Ok(original),
            "{domain:?} contents"
        );

        let next = (index + 1) % RECORDS.len();
        let (another, other_name, other_contents) = RECORDS[next];
        entries[index] = entry(another, name, contents);
        entries[next] = entry(domain, other_name, other_contents);
        assert_ne!(
            CompatibilityDigest::calculate(&entries),
            Ok(original),
            "{domain:?} tag"
        );
    }
}

#[test]
fn names_and_contents_are_framed_separately() {
    let mut left = manifest();
    left.push(entry(Domain::Contract, "a", b"bc"));
    let mut right = manifest();
    right.push(entry(Domain::Contract, "ab", b"c"));
    assert_ne!(
        CompatibilityDigest::calculate(&left).expect("complete left manifest"),
        CompatibilityDigest::calculate(&right).expect("complete right manifest"),
    );
}

#[test]
fn an_empty_name_is_invalid_and_other_names_keep_their_bytes() {
    let domain = Domain::Tables;
    assert_eq!(
        CompatibilityEntry::new(domain, "", b"x").expect_err("a name is required"),
        ManifestError::EmptyName { domain },
    );
    let mut left = manifest();
    let mut right = manifest();
    left.push(entry(domain, " ", b""));
    right.push(entry(domain, " \0", b""));
    assert_ne!(
        CompatibilityDigest::calculate(&left).expect("a space is a name"),
        CompatibilityDigest::calculate(&right).expect("a NUL byte is valid in a name"),
    );
}

#[test]
fn all_domains_are_required_and_the_first_missing_tag_is_reported() {
    for (index, (domain, _, _)) in RECORDS.into_iter().enumerate() {
        let mut entries = manifest();
        entries.remove(index);
        assert_eq!(
            CompatibilityDigest::calculate(&entries),
            Err(ManifestError::MissingDomain { domain }),
        );
    }
    assert_eq!(
        CompatibilityDigest::calculate(&[]),
        Err(ManifestError::MissingDomain {
            domain: Domain::Catalogue,
        }),
    );
}

#[test]
fn equal_names_across_domains_are_valid_and_duplicate_keys_within_one_are_not() {
    let mut entries = manifest();
    entries.push(entry(Domain::Rules, "frame", b"v1"));
    assert!(CompatibilityDigest::calculate(&entries).is_ok());

    for payload in [&b"v1"[..], &b"different"[..]] {
        entries.push(entry(Domain::Wire, "frame", payload));
        assert_eq!(
            CompatibilityDigest::calculate(&entries),
            Err(ManifestError::DuplicateEntry {
                domain: Domain::Wire,
                name: "frame".to_owned(),
            }),
        );
        entries.pop();
    }
}

#[test]
fn duplicate_errors_take_precedence_and_select_the_first_tag_and_name() {
    let mut entries = [
        entry(Domain::Wire, "first", b"x"),
        entry(Domain::Wire, "first", b"y"),
        entry(Domain::Rules, "z", b"x"),
        entry(Domain::Rules, "a", b"x"),
        entry(Domain::Rules, "z", b"y"),
        entry(Domain::Rules, "a", b"y"),
    ];
    for _ in 0..entries.len() {
        assert_eq!(
            CompatibilityDigest::calculate(&entries),
            Err(ManifestError::DuplicateEntry {
                domain: Domain::Rules,
                name: "a".to_owned(),
            }),
        );
        entries.rotate_left(1);
    }
}
