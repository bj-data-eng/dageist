//! A worker that holds questions unanswered and still answers a question of its memory, as the
//! engine's worker does: the memory of a worker is not the work of a query.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use dageist_engine_contract::wire::{
    ControlBody, Epoch, RequestId, WireMemory, WireOperation, WireQuery, WireQueryAnswer,
    WireReply, WireResult,
};

use crate::scenarios::*;

/// What the worker says of its memory, which the tests expect to read back.
pub(crate) const MEMORY: WireMemory = WireMemory {
    allocated: 12_582_912,
    stop_at: Some(6_000_000_000),
};

/// The question the worker holds, with the request it was asked in.
struct Held {
    id: RequestId,
    text: String,
}

fn read_held_question(input: &mut impl Read, epoch: Epoch) -> Held {
    let control = super::read_control(input).expect("a held question");
    assert_eq!(control.epoch(), epoch);
    let id = control.request_id().expect("a correlated request");
    let ControlBody::Request(request) = control.into_body() else {
        panic!("expected a question");
    };
    let WireOperation::AskBatch(questions) = request.operation else {
        panic!("expected a question to hold");
    };
    let [WireQuery::ReadDate { text }] = questions.as_slice() else {
        panic!("expected one read-date question");
    };
    Held {
        id,
        text: text.clone(),
    }
}

fn answer(output: &mut impl Write, epoch: Epoch, held: &Held) {
    super::send_control(
        output,
        epoch,
        Some(held.id),
        ControlBody::Reply(WireReply::AskBatch(vec![WireQueryAnswer::ReadDate(
            WireResult::Value(format!("{}:{}", held.id.get(), held.text)),
        )])),
    );
}

/// Holds `held` questions, then lets the test say when to answer them.
///
/// Once it has read the held questions it writes `held`, and the worker is asked its memory next,
/// whether it holds one question or as many as a client may have open at a time: the question of
/// the memory has a slot of its own. It answers at once, and waits for `release` before it answers
/// the held questions, and then answers the questions that follow as they come.
pub(crate) fn serve_memory_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    held: usize,
) {
    let mut questions: Vec<Held> = (0..held)
        .map(|_| read_held_question(input, epoch))
        .collect();
    fs::write(epoch_marker(root, "held", epoch), []).unwrap();
    let control = super::read_control(input).expect("the question of the worker's memory");
    let id = control.request_id().expect("a correlated request");
    let ControlBody::Request(request) = control.into_body() else {
        panic!("expected the question of the memory");
    };
    assert!(matches!(request.operation, WireOperation::Memory));
    super::send_control(
        output,
        epoch,
        Some(id),
        ControlBody::Reply(WireReply::Memory(MEMORY)),
    );
    fs::write(epoch_marker(root, "memory-answered", epoch), []).unwrap();
    wait_for_path(&epoch_marker(root, "release", epoch));
    for held in questions.drain(..) {
        answer(output, epoch, &held);
    }
    while let Some(control) = super::read_control(input) {
        let id = control.request_id().expect("a correlated request");
        let ControlBody::Request(request) = control.into_body() else {
            panic!("expected a question");
        };
        let WireOperation::AskBatch(questions) = request.operation else {
            panic!("expected a question");
        };
        let [WireQuery::ReadDate { text }] = questions.as_slice() else {
            panic!("expected one read-date question");
        };
        answer(
            output,
            epoch,
            &Held {
                id,
                text: text.clone(),
            },
        );
    }
}

/// A worker that answers questions and is asked its memory, which it does not answer until the
/// test writes `release` and the next question arrives, and then answers late, before the reply to
/// that question. It writes `memory-asked` when it is first asked, and `memory-asked-again` if it
/// is asked a second time while it holds the first.
pub(crate) fn serve_silent_memory_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
) {
    let mut unanswered: Option<RequestId> = None;
    while let Some(control) = super::read_control(input) {
        assert_eq!(control.epoch(), epoch);
        let id = control.request_id().expect("a correlated request");
        let ControlBody::Request(request) = control.into_body() else {
            panic!("expected a request");
        };
        match request.operation {
            WireOperation::Memory => {
                if unanswered.replace(id).is_some() {
                    fs::write(epoch_marker(root, "memory-asked-again", epoch), []).unwrap();
                } else {
                    fs::write(epoch_marker(root, "memory-asked", epoch), []).unwrap();
                }
            }
            WireOperation::AskBatch(questions) => {
                let [WireQuery::ReadDate { text }] = questions.as_slice() else {
                    panic!("expected one read-date question");
                };
                if epoch_marker(root, "release", epoch).exists()
                    && let Some(late) = unanswered.take()
                {
                    super::send_control(
                        output,
                        epoch,
                        Some(late),
                        ControlBody::Reply(WireReply::Memory(MEMORY)),
                    );
                }
                answer(
                    output,
                    epoch,
                    &Held {
                        id,
                        text: text.clone(),
                    },
                );
            }
            _ => panic!("expected a question or the question of the memory"),
        }
    }
}
