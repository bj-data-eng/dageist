//! Bounded properties of the wire codec, independent of transport I/O.

use dageist_engine_contract::wire::{
    ControlBody, ControlError, FrameError, FrameHeader, FrameKind, WireControl, WireFrame,
};
use dageist_fuzz::coverage_engine::{PropertyConfig, run_property};
use dageist_fuzz::generation::property;
use dageist_fuzz::{
    BuildRequirements, Capability, CaseFormat, CaseOutcome, CaseTarget, FailureClass, FailureKey,
    FuzzError, FuzzErrorKind, Generation, GeneratorIdentity, InputEncoding, InputLimits,
    PropertyId, Result, TargetDescriptor, TargetDescriptorSpec, TargetId,
};

const MARKER: &[u8; 8] = b"DAGEIST\0";
const VERSION: u16 = 1;
const MAX_CASE_BYTES: usize = 512;
const CASES: u32 = 1_024;

const KINDS: [(FrameKind, u8, usize); 2] = [
    (FrameKind::Control, 1, 8 * 1024 * 1024),
    (FrameKind::BinaryChunk, 2, 1024 * 1024),
];

type Check = std::result::Result<(), String>;
type Property = fn(&[u8]) -> Check;

const PROPERTIES: [(&str, Property); 5] = [
    ("reference-round-trip", valid_frames),
    ("header-admission", malformed_headers),
    ("payload-validation", malformed_payloads),
    ("arbitrary-header", arbitrary_headers),
    ("bounded-control", bounded_control),
];

fn property_id(name: &str) -> PropertyId {
    PropertyId::new(format!("dageist-engine-contract::{name}")).expect("a property identity")
}

// Bit-at-a-time CRC-32C with the reflected Castagnoli polynomial.
fn reference_checksum(payload: &[u8]) -> u32 {
    let mut remainder = u32::MAX;
    for &byte in payload {
        remainder ^= u32::from(byte);
        for _ in 0..8 {
            let low_bit = remainder & 1;
            remainder >>= 1;
            if low_bit != 0 {
                remainder ^= 0x82f6_3b78;
            }
        }
    }
    !remainder
}

fn reference_header(code: u8, payload: &[u8]) -> [u8; 20] {
    let length = u32::try_from(payload.len()).expect("a bounded test payload");
    let mut bytes = [0; 20];
    bytes[..8].copy_from_slice(MARKER);
    bytes[8] = code;
    bytes[10..12].copy_from_slice(&VERSION.to_be_bytes());
    bytes[12..16].copy_from_slice(&length.to_be_bytes());
    bytes[16..].copy_from_slice(&reference_checksum(payload).to_be_bytes());
    bytes
}

fn expect_refusal<T>(actual: std::result::Result<T, FrameError>, expected: FrameError) -> Check {
    match actual {
        Err(found) if found == expected => Ok(()),
        Err(found) => Err(format!("expected {expected:?}, got {found:?}")),
        Ok(_) => Err(format!(
            "expected {expected:?}, but the codec accepted the input"
        )),
    }
}

fn valid_frames(payload: &[u8]) -> Check {
    for (kind, code, limit) in KINDS {
        if kind.payload_limit() != limit {
            return Err(format!(
                "{kind:?} has payload limit {} instead of {limit}",
                kind.payload_limit()
            ));
        }
        let expected = reference_header(code, payload);
        let frame = WireFrame::new(kind, payload.to_vec()).map_err(|error| error.to_string())?;
        if frame.header().encode() != expected || frame.payload() != payload {
            return Err(format!("{kind:?} does not encode as the reference frame"));
        }
        let header = FrameHeader::decode(expected).map_err(|error| error.to_string())?;
        if header.kind() != kind
            || header.payload_len() != payload.len()
            || header.encode() != expected
        {
            return Err(format!(
                "{kind:?} changed while decoding the reference header"
            ));
        }
        let decoded = header
            .finish(payload.to_vec())
            .map_err(|error| error.to_string())?;
        if decoded.header() != header || decoded.into_payload().as_slice() != payload {
            return Err(format!(
                "{kind:?} changed while finishing the reference payload"
            ));
        }
    }
    Ok(())
}

fn malformed_headers(payload: &[u8]) -> Check {
    let first = payload.first().copied().unwrap_or_default();
    let last = payload.last().copied().unwrap_or_default();
    let unknown = if matches!(first, 1 | 2) { 0 } else { first };
    let reserved = first.max(1);
    let version = match u16::from_be_bytes([first, last]) {
        VERSION => 0,
        version => version,
    };

    for (kind, code, limit) in KINDS {
        let original = reference_header(code, payload);

        let mut bytes = original;
        bytes[usize::from(first) % MARKER.len()] ^= 1;
        expect_refusal(FrameHeader::decode(bytes), FrameError::BadMarker)?;

        let mut stray = [0; 20];
        stray[1..].copy_from_slice(&original[..19]);
        expect_refusal(FrameHeader::decode(stray), FrameError::BadMarker)?;

        let mut bytes = original;
        bytes[8] = unknown;
        expect_refusal(FrameHeader::decode(bytes), FrameError::UnknownKind(unknown))?;

        let mut bytes = original;
        bytes[9] = reserved;
        expect_refusal(
            FrameHeader::decode(bytes),
            FrameError::NonzeroReserved(reserved),
        )?;

        let mut bytes = original;
        bytes[10..12].copy_from_slice(&version.to_be_bytes());
        expect_refusal(
            FrameHeader::decode(bytes),
            FrameError::UnsupportedVersion(version),
        )?;

        // The declaration at the cap parses without constructing a body.
        bytes = original;
        bytes[12..16].copy_from_slice(&u32::try_from(limit).expect("a wire limit").to_be_bytes());
        let at_limit = FrameHeader::decode(bytes).map_err(|error| error.to_string())?;
        if at_limit.kind() != kind || at_limit.payload_len() != limit {
            return Err(format!(
                "the {kind:?} cap declaration decoded as {at_limit:?}"
            ));
        }
        for declared in [
            u32::try_from(limit + 1).expect("just past the cap"),
            u32::MAX,
        ] {
            bytes[12..16].copy_from_slice(&declared.to_be_bytes());
            expect_refusal(
                FrameHeader::decode(bytes),
                FrameError::Oversized {
                    kind,
                    length: usize::try_from(declared).expect("a 32-bit wire length"),
                    limit,
                },
            )?;
        }
    }
    Ok(())
}

fn malformed_payloads(payload: &[u8]) -> Check {
    let mut longer = payload.to_vec();
    longer.push(0xa5);

    for (_, code, _) in KINDS {
        for (declared, actual) in [(payload, longer.as_slice()), (longer.as_slice(), payload)] {
            let mut bytes = reference_header(code, declared);
            // Confirm the length diagnostic takes precedence even with a bad checksum.
            bytes[19] ^= 1;
            let header = FrameHeader::decode(bytes).map_err(|error| error.to_string())?;
            expect_refusal(
                header.finish(actual.to_vec()),
                FrameError::LengthMismatch {
                    expected: declared.len(),
                    actual: actual.len(),
                },
            )?;
        }

        let mut bytes = reference_header(code, payload);
        bytes[19] ^= 1;
        let header = FrameHeader::decode(bytes).map_err(|error| error.to_string())?;
        let actual = reference_checksum(payload);
        expect_refusal(
            header.finish(payload.to_vec()),
            FrameError::ChecksumMismatch {
                expected: actual ^ 1,
                actual,
            },
        )?;

        let header = FrameHeader::decode(reference_header(code, &longer))
            .map_err(|error| error.to_string())?;
        let mut changed = longer.clone();
        changed[payload.len()] ^= 1;
        let actual = reference_checksum(&changed);
        expect_refusal(
            header.finish(changed),
            FrameError::ChecksumMismatch {
                expected: reference_checksum(&longer),
                actual,
            },
        )?;
    }
    Ok(())
}

// Derive the accepted header or exact refusal from the wire fields alone.
fn reference_admission(bytes: [u8; 20]) -> std::result::Result<(FrameKind, usize), FrameError> {
    if &bytes[..8] != MARKER {
        return Err(FrameError::BadMarker);
    }
    let (kind, _, limit) = KINDS
        .into_iter()
        .find(|(_, code, _)| *code == bytes[8])
        .ok_or(FrameError::UnknownKind(bytes[8]))?;
    if bytes[9] != 0 {
        return Err(FrameError::NonzeroReserved(bytes[9]));
    }
    let version = u16::from_be_bytes([bytes[10], bytes[11]]);
    if version != VERSION {
        return Err(FrameError::UnsupportedVersion(version));
    }
    let length = u32::from_be_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    let length = usize::try_from(length).expect("a 32-bit wire length");
    if length > limit {
        return Err(FrameError::Oversized {
            kind,
            length,
            limit,
        });
    }
    Ok((kind, length))
}

fn check_arbitrary_header(bytes: [u8; 20]) -> Check {
    match reference_admission(bytes) {
        Err(expected) => expect_refusal(FrameHeader::decode(bytes), expected),
        Ok((kind, length)) => {
            let header = FrameHeader::decode(bytes).map_err(|error| error.to_string())?;
            if header.kind() == kind && header.payload_len() == length && header.encode() == bytes {
                Ok(())
            } else {
                Err(format!("the raw header {bytes:02x?} decoded as {header:?}"))
            }
        }
    }
}

fn arbitrary_headers(entropy: &[u8]) -> Check {
    let mut bytes = [0; 20];
    let count = entropy.len().min(bytes.len());
    bytes[..count].copy_from_slice(&entropy[..count]);
    check_arbitrary_header(bytes)?;
    bytes[..8].copy_from_slice(MARKER);
    check_arbitrary_header(bytes)?;
    for (_, code, _) in KINDS {
        // Keep the arbitrary length and checksum while bypassing early header rejections.
        bytes[8..12].copy_from_slice(&[code, 0, 0, 1]);
        check_arbitrary_header(bytes)?;
    }
    Ok(())
}

fn bounded_control(entropy: &[u8]) -> Check {
    use std::fmt::Write;

    let mut digest = [0_u8; 32];
    for (output, &input) in digest.iter_mut().zip(entropy) {
        *output = input;
    }
    let mut hex = String::new();
    for byte in digest {
        write!(hex, "{byte:02x}").expect("a string accepts formatting");
    }
    let payload = format!(
        r#"{{"epoch":39,"id":0,"body":{{"hello":{{"version":1,"compatibility":"{hex}","time_zone_policy":"validate"}}}}}}"#,
    );
    let decoded = WireControl::decode_payload(payload.as_bytes(), payload.len())
        .map_err(|error| error.to_string())?;
    if decoded.epoch().get() != 39
        || decoded.request_id().is_some()
        || !matches!(decoded.body(), ControlBody::Hello(hello) if hello.compatibility.as_bytes() == &digest)
    {
        return Err("the generated hello changed its typed identity".to_owned());
    }
    if decoded
        .encode_payload(payload.len())
        .map_err(|error| error.to_string())?
        != payload.as_bytes()
    {
        return Err("the generated hello changed its canonical JSON bytes".to_owned());
    }
    if !matches!(
        WireControl::decode_payload(payload.as_bytes(), payload.len() - 1),
        Err(ControlError::PayloadLimit { .. })
    ) {
        return Err("the payload limit did not precede control decoding".to_owned());
    }
    let duplicate = payload.replacen(r#""epoch":39"#, r#""epoch":39,"epoch":40"#, 1);
    if WireControl::decode_payload(duplicate.as_bytes(), duplicate.len()).is_ok() {
        return Err("a duplicate epoch entered the control model".to_owned());
    }
    Ok(())
}

struct WireTarget(TargetDescriptor);

impl WireTarget {
    fn new() -> Self {
        let id = "dageist-engine-contract::wire-codec";
        Self(
            TargetDescriptor::new(TargetDescriptorSpec {
                id: TargetId::new(id).expect("a target identity"),
                owner: "dageist-engine-contract".to_owned(),
                binary: "wire-fuzz".to_owned(),
                properties: PROPERTIES.map(|(name, _)| property_id(name)).to_vec(),
                source_references: vec![
                    "crates/dageist-engine-contract/src/wire/mod.rs".to_owned(),
                ],
                format: CaseFormat::new(id, 1).expect("a case format"),
                generator_identity: GeneratorIdentity::new(
                    "dageist-engine-contract::wire-bytes",
                    1,
                )
                .expect("a generator identity"),
                encoding: InputEncoding::RawBytes,
                limits: InputLimits::new(MAX_CASE_BYTES as u64, 0, 0, 0, 0)
                    .expect("a bounded byte budget"),
                requirements: BuildRequirements::new(vec![], vec![Capability::Property])
                    .expect("the property runner"),
                min_evaluated: 1,
                max_generation_rejections: 0,
            })
            .expect("a wire codec descriptor"),
        )
    }
}

impl CaseTarget for WireTarget {
    type Case = Vec<u8>;

    fn descriptor(&self) -> &TargetDescriptor {
        &self.0
    }

    fn decode(&self, input: &[u8]) -> Result<Vec<u8>> {
        if input.len() > MAX_CASE_BYTES {
            return Err(FuzzError::new(
                FuzzErrorKind::InvalidCase,
                "wire case",
                "too many bytes",
            ));
        }
        Ok(input.to_vec())
    }

    fn encode(&self, case: &Vec<u8>) -> Result<Vec<u8>> {
        self.decode(case)
    }

    fn generate(&self, input: &[u8]) -> Result<Generation<Vec<u8>>> {
        self.decode(input).map(Generation::Generated)
    }

    fn evaluate(&self, case: &Vec<u8>) -> Result<CaseOutcome> {
        for (name, check) in PROPERTIES {
            if let Err(detail) = check(case) {
                return CaseOutcome::failure(
                    FailureKey::new(property_id(name), FailureClass::PropertyViolation, None)?,
                    detail,
                );
            }
        }
        CaseOutcome::evaluated(PROPERTIES.map(|(name, _)| property_id(name)).to_vec())
    }
}

#[test]
fn reference_checksum_matches_the_castagnoli_check_vector() {
    assert_eq!(reference_checksum(b"123456789"), 0xe306_9283);
    valid_frames(b"123456789").expect("the codec matches the reference");
    valid_frames(b"").expect("the codec accepts empty bodies");
}

#[test]
fn wire_codec_agrees_with_the_reference_on_generated_bytes() {
    let target = WireTarget::new();
    let strategy = property::bytes(MAX_CASE_BYTES, target.descriptor().limits());
    let config = PropertyConfig {
        cases: CASES,
        max_rejections: 0,
        max_shrink_iterations: 2_000,
        seed: 0x0da9_0268,
    };
    let report = run_property(&target, &strategy, config, &mut |_| Ok(()))
        .expect("the property run completes");
    assert!(report.failure.is_none(), "{:?}", report.failure);
    assert_eq!(report.counts.evaluated(), u64::from(CASES));
}
