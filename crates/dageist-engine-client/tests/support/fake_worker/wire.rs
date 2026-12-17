//! Reading and writing the protocol's frames and control messages for the controlled worker.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use dageist_engine_contract::wire::{
    ChunkAddress, ControlBody, ControlPacket, ControlStream, ControlTransfer, Epoch,
    FRAME_HEADER_LEN, FrameHeader, FrameKind, RequestId, StoppableCall, StreamId, TransferRole,
    WireChunk, WireControl, WireFrame, WireOperation, WireQueryAnswer, WireReply, WireResult,
};

use crate::scenarios::*;
pub(crate) fn read_request_opening(
    input: &mut impl Read,
    epoch: Epoch,
    number: u64,
) -> WireOperation {
    let control = read_control(input).expect("public request opening");
    assert_eq!(control.epoch(), epoch);
    assert_eq!(control.request_id().map(RequestId::get), Some(number));
    let ControlBody::Request(request) = control.into_body() else {
        panic!("expected the public request opening {number}");
    };
    assert!(request.parent_document.is_none());
    assert!(request.remaining_ms > 0);
    request.operation
}

pub(crate) fn read_transferred_request(
    input: &mut impl Read,
    epoch: Epoch,
    request: RequestId,
    metadata: ControlStream,
) -> WireControl {
    assert!(metadata.remaining_ms.is_some_and(|ms| ms > 0));
    let mut transfer = ControlTransfer::new(epoch, request, metadata, TransferRole::Request)
        .expect("client request announcement");
    read_transfer_tail(input, &mut transfer)
}

pub(crate) fn read_transfer_tail(
    input: &mut impl Read,
    transfer: &mut ControlTransfer,
) -> WireControl {
    loop {
        let chunk = read_frame(input).expect("complete client transfer");
        if let Some(control) = transfer.push(&chunk).expect("valid request chunk") {
            return control;
        }
    }
}

pub(crate) fn respond_before_draining_request(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    request: RequestId,
    metadata: ControlStream,
    response: ControlBody,
) {
    let _ = observe_started_request_chunk(input, metadata);
    fs::write(epoch_marker(root, "response-before-drain", epoch), []).unwrap();
    send_control(output, epoch, Some(request), response);
    wait_for_path(&epoch_marker(root, "release", epoch));
}

pub(crate) fn observe_started_request_chunk(
    input: &mut impl Read,
    metadata: ControlStream,
) -> (FrameHeader, u8) {
    assert!(metadata.remaining_ms.is_some_and(|ms| ms > 0));
    assert!(metadata.length > FrameKind::Control.payload_limit() as u64);
    // The writer has begun a large chunk. Leave its body and all subsequent chunks unread
    // until the harness observes the result, so the request cannot finish writing first.
    let mut header = [0; FRAME_HEADER_LEN];
    input
        .read_exact(&mut header)
        .expect("started request chunk");
    let header = FrameHeader::decode(header).expect("valid request chunk header");
    assert_eq!(header.kind(), FrameKind::BinaryChunk);
    assert_eq!(header.payload_len(), FrameKind::BinaryChunk.payload_limit());
    let mut first_byte = [0];
    input
        .read_exact(&mut first_byte)
        .expect("request chunk body has begun");
    (header, first_byte[0])
}

pub(crate) fn write_transferred_reply(
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    request: RequestId,
    reply: ControlBody,
) {
    let control = WireControl::new(epoch, Some(request), reply).expect("controlled large reply");
    let stream = StreamId::new(0xc2).unwrap();
    let mut packet = ControlPacket::encode(&control, stream).expect("encode large reply");
    assert_eq!(packet.stream_id(), Some(stream));
    fs::write(epoch_marker(root, "sent-transfer", epoch), []).unwrap();
    while let Some(frame) = packet.next_frame().expect("encode reply chunk") {
        write_frame(output, &frame);
    }
}

pub(crate) fn malformed_reply_transfer(
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    request: RequestId,
    scenario: &str,
) {
    let stream = StreamId::new(0xc2).unwrap();
    let announced_request = if scenario == "stream-scope" {
        RequestId::new(request.get() + 1).unwrap()
    } else {
        request
    };
    let metadata = ControlStream {
        stream,
        length: FrameKind::Control.payload_limit() as u64 + 1,
        remaining_ms: (scenario == "stream-role").then_some(1_000),
        role: TransferRole::Reply,
    };
    send_control(
        output,
        epoch,
        Some(announced_request),
        ControlBody::Transfer(metadata),
    );
    if scenario == "stream-chunk-kind" {
        let reply = ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ParseDate(
            WireResult::Value("body stays unread".to_owned()),
        )));
        let frame = WireControl::new(epoch, Some(request), reply)
            .unwrap()
            .encode()
            .unwrap();
        assert_eq!(frame.header().kind(), FrameKind::Control);
        assert!(frame.header().payload_len() > 0);
        output.write_all(&frame.header().encode()).unwrap();
        output.flush().unwrap();
    }
    if matches!(
        scenario,
        "stream-ordinal" | "stream-crc" | "stream-reply-stall"
    ) {
        let ordinal = u32::from(scenario == "stream-ordinal");
        let address = ChunkAddress::new(epoch, request, stream, ordinal);
        let reference = WireChunk::encode(address, b"x").unwrap();
        let prefix_len = reference.payload().len() - 1;
        let bytes = vec![b'x'; FrameKind::BinaryChunk.payload_limit() - prefix_len];
        let chunk = WireChunk::encode(address, &bytes).unwrap();
        if scenario == "stream-crc" {
            let mut damaged = chunk.payload().to_vec();
            *damaged.last_mut().unwrap() ^= 1;
            output.write_all(&chunk.header().encode()).unwrap();
            output.write_all(&damaged).unwrap();
            output.flush().unwrap();
        } else {
            write_frame(output, &chunk);
        }
        if scenario == "stream-reply-stall" {
            fs::write(epoch_marker(root, "first-reply-chunk", epoch), []).unwrap();
        }
    }
    // The peer must diagnose invalid metadata without waiting for chunks or EOF.
    wait_for_path(&epoch_marker(root, "release", epoch));
}

pub(crate) fn expect_schema_resolution_settle(
    input: &mut impl Read,
    epoch: Epoch,
    request: RequestId,
) {
    let settle =
        read_control(input).expect("the reusable schema resolution settles its exact worker scope");
    assert_eq!(
        (settle.epoch(), settle.request_id()),
        (epoch, Some(request))
    );
    assert!(matches!(
        settle.into_body(),
        ControlBody::Settle {
            call: StoppableCall::SchemaResolution
        }
    ));
}

pub(crate) fn read_control(input: &mut impl Read) -> Option<WireControl> {
    let frame = read_frame(input)?;
    Some(WireControl::decode(&frame).expect("valid client control frame"))
}

pub(crate) fn read_frame(input: &mut impl Read) -> Option<WireFrame> {
    let mut bytes = [0; FRAME_HEADER_LEN];
    if input.read(&mut bytes[..1]).expect("read frame prefix") == 0 {
        return None;
    }
    input
        .read_exact(&mut bytes[1..])
        .expect("read frame header");
    let header = FrameHeader::decode(bytes).expect("valid client frame header");
    let mut payload = vec![0; header.payload_len()];
    input.read_exact(&mut payload).expect("read frame payload");
    Some(header.finish(payload).expect("complete client frame"))
}

pub(crate) fn send_control(
    output: &mut impl Write,
    epoch: Epoch,
    request: Option<RequestId>,
    body: ControlBody,
) {
    let control = WireControl::new(epoch, request, body).expect("valid test control");
    write_frame(output, &control.encode().expect("serialize test control"));
}

pub(crate) fn write_frame(output: &mut impl Write, frame: &WireFrame) {
    output.write_all(&frame.header().encode()).unwrap();
    output.write_all(frame.payload()).unwrap();
    output.flush().unwrap();
}
