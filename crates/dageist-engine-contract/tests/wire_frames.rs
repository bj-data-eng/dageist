use dageist_engine_contract::wire::{
    FRAME_HEADER_LEN, FrameError, FrameHeader, FrameKind, WireFrame,
};

const CHECK_TEXT: &[u8] = b"123456789";
const CHECK_CRC: u32 = 0xe306_9283;
const CHECK_HEADER: [u8; 20] = [
    b'D', b'A', b'G', b'E', b'I', b'S', b'T', 0, 1, 0, 0, 1, 0, 0, 0, 9, 0xe3, 0x06, 0x92, 0x83,
];

fn header(kind: u8, len: u32, crc: u32) -> [u8; 20] {
    let mut bytes = CHECK_HEADER;
    bytes[8] = kind;
    bytes[12..16].copy_from_slice(&len.to_be_bytes());
    bytes[16..20].copy_from_slice(&crc.to_be_bytes());
    bytes
}

#[test]
fn control_header_uses_wire_order_and_the_castagnoli_reference() {
    assert_eq!(FRAME_HEADER_LEN, 20);

    let outgoing =
        WireFrame::new(FrameKind::Control, CHECK_TEXT.to_vec()).expect("a control frame");
    assert_eq!(outgoing.header().encode(), CHECK_HEADER);
    assert_eq!(outgoing.payload(), CHECK_TEXT);

    let incoming = FrameHeader::decode(CHECK_HEADER).expect("a valid header");
    assert_eq!(incoming.kind(), FrameKind::Control);
    assert_eq!(incoming.payload_len(), 9);
    assert_eq!(
        incoming
            .finish(CHECK_TEXT.to_vec())
            .expect("a good checksum")
            .into_payload(),
        CHECK_TEXT,
    );
}

#[test]
fn header_rejections_follow_the_wire_field_order() {
    let mut bytes = header(7, u32::MAX, 0);
    bytes[7] = 42;
    bytes[9] = 3;
    bytes[10..12].copy_from_slice(&[2, 1]);

    assert_eq!(FrameHeader::decode(bytes), Err(FrameError::BadMarker));
    bytes[7] = 0;
    assert_eq!(FrameHeader::decode(bytes), Err(FrameError::UnknownKind(7)));
    bytes[8] = 2;
    assert_eq!(
        FrameHeader::decode(bytes),
        Err(FrameError::NonzeroReserved(3))
    );
    bytes[9] = 0;
    assert_eq!(
        FrameHeader::decode(bytes),
        Err(FrameError::UnsupportedVersion(513))
    );
    bytes[10..12].copy_from_slice(&[0, 1]);
    assert_eq!(
        FrameHeader::decode(bytes),
        Err(FrameError::Oversized {
            kind: FrameKind::BinaryChunk,
            length: u32::MAX as usize,
            limit: 1_048_576,
        }),
    );
}

#[test]
fn each_kind_accepts_its_full_payload_limit_and_rejects_the_next_byte() {
    for (kind, code, limit) in [
        (FrameKind::Control, 1, 8_388_608_u32),
        (FrameKind::BinaryChunk, 2, 1_048_576_u32),
    ] {
        assert_eq!(kind.payload_limit(), limit as usize);
        let bytes = header(code, limit, 0x1234_5678);
        let decoded = FrameHeader::decode(bytes).expect("the maximum declared length");
        assert_eq!(decoded.kind(), kind);
        assert_eq!(decoded.payload_len(), limit as usize);
        assert_eq!(decoded.encode(), bytes);
        assert_eq!(
            FrameHeader::decode(header(code, limit + 1, 0)),
            Err(FrameError::Oversized {
                kind,
                length: (limit + 1) as usize,
                limit: limit as usize,
            }),
        );
    }
    assert_eq!(
        WireFrame::new(FrameKind::BinaryChunk, vec![0; 1_048_577]).unwrap_err(),
        FrameError::Oversized {
            kind: FrameKind::BinaryChunk,
            length: 1_048_577,
            limit: 1_048_576,
        },
    );
}

#[test]
fn finish_checks_exact_length_before_the_checksum() {
    let decoded = FrameHeader::decode(header(1, 9, 0)).expect("a valid header");
    for actual in [8, 10] {
        assert_eq!(
            decoded.finish(vec![0; actual]).unwrap_err(),
            FrameError::LengthMismatch {
                expected: 9,
                actual
            },
        );
    }
    assert_eq!(
        decoded.finish(CHECK_TEXT.to_vec()).unwrap_err(),
        FrameError::ChecksumMismatch {
            expected: 0,
            actual: CHECK_CRC
        },
    );

    let original = FrameHeader::decode(CHECK_HEADER).expect("a valid header");
    let mut corrupted = CHECK_TEXT.to_vec();
    corrupted[0] ^= 1;
    assert!(matches!(
        original.finish(corrupted),
        Err(FrameError::ChecksumMismatch { expected: CHECK_CRC, actual }) if actual != CHECK_CRC
    ));
}

#[test]
fn adjacent_frames_have_independently_checked_payloads_including_empty() {
    let empty_header: [u8; 20] = [
        b'D', b'A', b'G', b'E', b'I', b'S', b'T', 0, 2, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    let mut stream = CHECK_HEADER.to_vec();
    stream.extend_from_slice(CHECK_TEXT);
    stream.extend_from_slice(&empty_header);

    let first = FrameHeader::decode(stream[..20].try_into().unwrap()).unwrap();
    let second_at = 20 + first.payload_len();
    assert_eq!(
        first
            .finish(stream[20..second_at].to_vec())
            .unwrap()
            .payload(),
        CHECK_TEXT
    );
    let second = FrameHeader::decode(stream[second_at..].try_into().unwrap()).unwrap();
    assert_eq!(second.kind(), FrameKind::BinaryChunk);
    assert!(second.finish(Vec::new()).unwrap().into_payload().is_empty());
    assert_eq!(
        WireFrame::new(FrameKind::BinaryChunk, Vec::new())
            .unwrap()
            .header()
            .encode(),
        empty_header
    );
}
