use std::time::Duration;

use dageist_engine_contract::wire::{
    ChunkAddress, ChunkError, Epoch, FrameKind, RequestId, StreamId, WireBlockStream, WireChunk,
    WireFrame,
};

#[test]
fn a_chunk_has_fixed_big_endian_address_fields_before_its_data() {
    let address = ChunkAddress::new(
        Epoch::new(0x0102_0304_0506_0708).unwrap(),
        RequestId::new(0x1112_1314_1516_1718).unwrap(),
        StreamId::new(0x2122_2324_2526_2728).unwrap(),
        0x3132_3334,
    );
    let expected = [
        1, 2, 3, 4, 5, 6, 7, 8, 17, 18, 19, 20, 21, 22, 23, 24, 33, 34, 35, 36, 37, 38, 39, 40, 49,
        50, 51, 52, 0xfe, 0, 0xff,
    ];
    let frame = WireChunk::encode(address, &[0xfe, 0, 0xff]).unwrap();
    assert_eq!(frame.header().kind(), FrameKind::BinaryChunk);
    assert_eq!(frame.payload(), expected);
    let chunk = WireChunk::decode(&frame).unwrap();
    assert_eq!(chunk.address(), address);
    assert_eq!(chunk.bytes(), &[0xfe, 0, 0xff]);
}

#[test]
fn a_chunk_rejects_absent_data_wrong_kind_and_zero_addresses() {
    let frame = WireFrame::new(FrameKind::Control, vec![0; 29]).unwrap();
    assert!(matches!(
        WireChunk::decode(&frame),
        Err(ChunkError::WrongKind)
    ));
    let frame = WireFrame::new(FrameKind::BinaryChunk, vec![0; 27]).unwrap();
    assert!(matches!(
        WireChunk::decode(&frame),
        Err(ChunkError::ShortPrefix { length: 27 })
    ));
    let mut payload = vec![1; 29];
    for (start, expected) in [
        (0, ChunkError::ZeroEpoch),
        (8, ChunkError::ZeroRequest),
        (16, ChunkError::ZeroStream),
    ] {
        payload[start..start + 8].fill(0);
        let frame = WireFrame::new(FrameKind::BinaryChunk, payload.clone()).unwrap();
        let error = WireChunk::decode(&frame).unwrap_err();
        assert_eq!(error.to_string(), expected.to_string());
        payload[start..start + 8].fill(1);
    }
    let frame = WireFrame::new(FrameKind::BinaryChunk, payload[..28].to_vec()).unwrap();
    assert!(matches!(
        WireChunk::decode(&frame),
        Err(ChunkError::EmptyData)
    ));
}

#[test]
fn the_chunk_data_cap_includes_the_address() {
    let address = ChunkAddress::new(
        Epoch::new(1).unwrap(),
        RequestId::new(2).unwrap(),
        StreamId::new(3).unwrap(),
        0,
    );
    let data = vec![7; (1 << 20) - 28];
    let frame = WireChunk::encode(address, &data).unwrap();
    assert_eq!(frame.payload().len(), 1 << 20);
    assert!(matches!(
        WireChunk::encode(address, &[]),
        Err(ChunkError::EmptyData)
    ));
    assert!(matches!(
        WireChunk::encode(address, &[data, vec![7]].concat()),
        Err(ChunkError::Frame(_))
    ));
}

#[test]
fn block_stream_metadata_has_checked_duration_and_preserves_all_facts() {
    let wire = WireBlockStream::new(StreamId::new(9).unwrap(), 19, 7, 2, Duration::new(3, 4));
    let text = r#"{"stream":9,"length":19,"rows":7,"columns":2,"build_time":{"seconds":3,"nanoseconds":4}}"#;
    assert_eq!(serde_json::to_string(&wire).unwrap(), text);
    assert_eq!(serde_json::from_str::<WireBlockStream>(text).unwrap(), wire);
    for changed in [
        text.replace("\"nanoseconds\":4", "\"nanoseconds\":1000000000"),
        text.replace("\"stream\":9", "\"stream\":0"),
        text.replace("\"columns\":2", "\"columns\":2,\"unknown\":0"),
    ] {
        assert!(serde_json::from_str::<WireBlockStream>(&changed).is_err());
    }
}
