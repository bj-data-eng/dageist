use dageist_engine_contract::wire::{
    FRAME_HEADER_LEN, FrameError, FrameHeader, FrameKind, FrameProgress, FrameReader, WireFrame,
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

fn encoded(kind: FrameKind, payload: &[u8]) -> Vec<u8> {
    let frame = WireFrame::new(kind, payload.to_vec()).expect("a frame");
    let mut bytes = frame.header().encode().to_vec();
    bytes.extend_from_slice(frame.payload());
    bytes
}

/// Feeds `bytes` in pieces of `step`, and gives each frame the reader completes with the kinds
/// its headers announced.
fn read_in_pieces(
    reader: &mut FrameReader,
    bytes: &[u8],
    step: usize,
) -> Result<(Vec<WireFrame>, Vec<FrameKind>), FrameError> {
    let (mut frames, mut kinds) = (Vec::new(), Vec::new());
    for piece in bytes.chunks(step) {
        let mut rest = piece;
        loop {
            let (taken, progress) = reader.push(rest)?;
            rest = &rest[taken..];
            match progress {
                FrameProgress::Pending => {}
                FrameProgress::Header(header) => kinds.push(header.kind()),
                FrameProgress::Frame(frame) => frames.push(frame),
            }
            // A frame with no payload completes on a count of zero, after its header.
            let completes_empty = reader.payload_kind().is_some() && reader.buffer().is_empty();
            if rest.is_empty() && !completes_empty {
                break;
            }
        }
    }
    Ok((frames, kinds))
}

#[test]
fn a_reader_completes_the_same_frames_however_its_bytes_are_split() {
    let mut bytes = encoded(FrameKind::Control, CHECK_TEXT);
    bytes.extend(encoded(FrameKind::BinaryChunk, b"chunk of a transfer"));
    bytes.extend(encoded(FrameKind::Control, b"{}"));
    for step in [1, 2, 7, FRAME_HEADER_LEN, FRAME_HEADER_LEN + 1, bytes.len()] {
        let mut reader = FrameReader::new();
        let (frames, kinds) = read_in_pieces(&mut reader, &bytes, step).expect("valid frames");
        let payloads: Vec<&[u8]> = frames.iter().map(WireFrame::payload).collect();
        assert_eq!(
            payloads,
            [
                CHECK_TEXT,
                b"chunk of a transfer".as_slice(),
                b"{}".as_slice()
            ],
            "step {step}"
        );
        assert_eq!(
            kinds,
            [
                FrameKind::Control,
                FrameKind::BinaryChunk,
                FrameKind::Control
            ],
            "step {step}"
        );
        assert!(reader.is_idle(), "step {step}: input ended between frames");
    }
}

#[test]
fn a_reader_takes_no_byte_of_the_next_frame() {
    let mut bytes = encoded(FrameKind::Control, b"first");
    let first_len = bytes.len();
    bytes.extend(encoded(FrameKind::Control, b"second"));
    let mut reader = FrameReader::new();
    let mut taken_total = 0;
    let completed = loop {
        let (taken, progress) = reader.push(&bytes[taken_total..]).expect("valid frame");
        taken_total += taken;
        if let FrameProgress::Frame(frame) = progress {
            break frame;
        }
    };
    assert_eq!(completed.payload(), b"first");
    assert_eq!(taken_total, first_len);
    assert!(reader.is_idle());
}

#[test]
fn a_reader_knows_where_a_frame_ends_inside_it() {
    let bytes = encoded(FrameKind::BinaryChunk, b"abcdef");
    let mut reader = FrameReader::new();
    assert!(reader.is_idle() && reader.payload_kind().is_none());
    let (taken, progress) = reader.push(&bytes[..1]).unwrap();
    assert_eq!((taken, progress), (1, FrameProgress::Pending));
    assert!(!reader.is_idle(), "one byte is inside a frame");
    let (_, progress) = reader.push(&bytes[1..FRAME_HEADER_LEN]).unwrap();
    assert!(matches!(progress, FrameProgress::Header(header) if header.payload_len() == 6));
    assert_eq!(reader.payload_kind(), Some(FrameKind::BinaryChunk));
    assert_eq!(reader.buffer().len(), 6);
    let (_, progress) = reader
        .push(&bytes[FRAME_HEADER_LEN..FRAME_HEADER_LEN + 3])
        .unwrap();
    assert_eq!(progress, FrameProgress::Pending);
    assert!(!reader.is_idle(), "half a payload is inside a frame");
    assert_eq!(reader.buffer().len(), 3);
}

#[test]
fn a_frame_with_no_payload_completes_on_a_count_of_zero() {
    let bytes = encoded(FrameKind::Control, b"");
    let mut reader = FrameReader::new();
    let (taken, progress) = reader.push(&bytes).unwrap();
    assert_eq!(taken, FRAME_HEADER_LEN);
    assert!(matches!(progress, FrameProgress::Header(header) if header.payload_len() == 0));
    assert!(reader.buffer().is_empty());
    let FrameProgress::Frame(frame) = reader.advance(0).unwrap() else {
        panic!("the empty payload completes the frame");
    };
    assert!(frame.payload().is_empty());
    assert!(reader.is_idle());
}

#[test]
fn a_reader_refuses_an_oversized_declaration_before_allocating_its_payload() {
    for (kind, code) in [(FrameKind::Control, 1), (FrameKind::BinaryChunk, 2)] {
        let limit = kind.payload_limit();
        let declared = u32::try_from(limit).unwrap() + 1;
        let bytes = header(code, declared, 0);
        let mut reader = FrameReader::new();
        let (taken, error) = match reader.push(&bytes) {
            Err(error) => (bytes.len(), error),
            Ok((taken, progress)) => panic!("accepted {progress:?} after {taken} bytes"),
        };
        assert_eq!(taken, FRAME_HEADER_LEN);
        assert_eq!(
            error,
            FrameError::Oversized {
                kind,
                length: limit + 1,
                limit
            }
        );
    }
}

#[test]
fn a_reader_refuses_a_malformed_header_and_a_payload_that_disagrees_with_it() {
    let mut marker = encoded(FrameKind::Control, CHECK_TEXT);
    marker[0] = b'X';
    assert_eq!(
        FrameReader::new().push(&marker).unwrap_err(),
        FrameError::BadMarker
    );

    let mut unknown = encoded(FrameKind::Control, CHECK_TEXT);
    unknown[8] = 9;
    assert_eq!(
        FrameReader::new().push(&unknown).unwrap_err(),
        FrameError::UnknownKind(9)
    );

    let mut corrupt = encoded(FrameKind::Control, CHECK_TEXT);
    let last = corrupt.len() - 1;
    corrupt[last] ^= 1;
    let mut reader = FrameReader::new();
    let error = read_in_pieces(&mut reader, &corrupt, 5).unwrap_err();
    assert!(
        matches!(error, FrameError::ChecksumMismatch { .. }),
        "{error:?}"
    );
}

#[test]
fn a_reader_stopped_inside_a_frame_is_not_idle() {
    let bytes = encoded(FrameKind::Control, CHECK_TEXT);
    for cut in [1, FRAME_HEADER_LEN - 1, FRAME_HEADER_LEN, bytes.len() - 1] {
        let mut reader = FrameReader::new();
        let (frames, _) = read_in_pieces(&mut reader, &bytes[..cut], 3).unwrap();
        assert!(frames.is_empty(), "cut at {cut}");
        assert!(!reader.is_idle(), "input that ends at {cut} lost a frame");
    }
}
