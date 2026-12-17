//! A worker that answers a panic of Polars and ends, as the engine's worker does, while it holds
//! the question that was asked beside it; and one that aborts.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::process;

use dageist_engine_contract::wire::{
    ControlBody, Epoch, WireEngineError, WireOperation, WireQuery, WireQueryAnswer, WireReply,
    WireResult,
};
use dageist_engine_contract::{EngineError, PolarsPanic};

use crate::scenarios::*;

/// Answers the questions that come, as a healthy worker does, and says what it was asked.
///
/// In the first generation the question named `PANIC_QUESTION` is answered as a panic of Polars,
/// after which the worker ends; the questions asked before it are held without an answer, and the
/// worker writes `request` when it holds the first of them. A worker that replaces it answers every
/// question. Each string asked of a generation is written on a line of its `questions` file, in the
/// order it arrived.
pub(crate) fn serve_panic_fixture(
    input: &mut impl Read,
    output: &mut impl Write,
    root: &Path,
    epoch: Epoch,
    first: bool,
) {
    let record = epoch_marker(root, "questions", epoch);
    while let Some(control) = super::read_control(input) {
        assert_eq!(control.epoch(), epoch);
        let id = control.request_id().expect("a correlated request");
        let ControlBody::Request(request) = control.into_body() else {
            panic!("expected a question");
        };
        let WireOperation::Ask(WireQuery::ParseDate { date: string }) = request.operation else {
            panic!("expected a question");
        };
        let mut lines = OpenOptions::new()
            .append(true)
            .create(true)
            .open(&record)
            .unwrap();
        writeln!(lines, "{string}").unwrap();
        drop(lines);
        if first && string != PANIC_QUESTION {
            fs::write(epoch_marker(root, "request", epoch), []).unwrap();
            continue;
        }
        let answer = if first {
            let panic = PolarsPanic::new(PANIC_MESSAGE, Some(PANIC_LOCATION));
            WireResult::Engine(WireEngineError::from_model(&EngineError::panicked(panic)))
        } else {
            WireResult::Value(format!("{}:{string}", id.get()))
        };
        super::send_control(
            output,
            epoch,
            Some(id),
            ControlBody::Reply(WireReply::Ask(WireQueryAnswer::ParseDate(answer))),
        );
        if first {
            // The panic ends the engine's worker once it has answered.
            process::exit(0);
        }
    }
}
