use std::collections::VecDeque;

use dageist_engine_contract::wire::{BuildIdentity, WireOperation, WireQuery, WireQueryAnswer};

use crate::questions::Answer;
use crate::request::Response;

const ENTRY_LIMIT: usize = 16;
const BYTE_LIMIT: usize = 64 * 1024;

/// The exact question an answer was given to: the canonical encoding of the question, so that two
/// keys are equal when the questions are the same bytes, including the bits of a literal.
#[derive(PartialEq, Eq)]
pub(crate) struct QuestionKey(Box<[u8]>);

impl QuestionKey {
    /// The key of the question an operation asks, or `None` when it asks another operation or the
    /// question is too large to keep an answer to.
    pub(crate) fn of(operation: &WireOperation) -> Option<Self> {
        let WireOperation::Ask(question) = operation else {
            return None;
        };
        Self::of_question(question)
    }

    fn of_question(question: &WireQuery) -> Option<Self> {
        question
            .encode(BYTE_LIMIT)
            .ok()
            .map(|bytes| Self(bytes.into_boxed_slice()))
    }

    /// The answer encoded to be kept beside this key, when both fit the cache.
    pub(crate) fn capture(&self, answer: &WireQueryAnswer) -> Option<Box<[u8]>> {
        answer
            .encode(BYTE_LIMIT - self.0.len())
            .ok()
            .map(Vec::into_boxed_slice)
    }
}

pub(crate) struct QuestionReply {
    pub(crate) answer: Answer,
    captured: Option<Box<[u8]>>,
}

impl QuestionReply {
    pub(crate) fn new(answer: Answer, captured: Option<Box<[u8]>>) -> Self {
        let captured = captured.filter(|_| answer.engine_error().is_none());
        Self { answer, captured }
    }
}

struct Entry {
    key: QuestionKey,
    reply: Box<[u8]>,
}

impl Entry {
    fn bytes(&self) -> usize {
        self.key.0.len() + self.reply.len()
    }
}

#[derive(Default)]
pub(crate) struct PureAnswers {
    build: Option<BuildIdentity>,
    entries: VecDeque<Entry>,
    bytes: usize,
}

impl PureAnswers {
    pub(crate) fn select_build(&mut self, build: BuildIdentity) {
        if self.build != Some(build) {
            self.build = Some(build);
            self.entries.clear();
            self.bytes = 0;
        }
    }

    pub(crate) fn lookup(&self, key: &QuestionKey) -> Option<Response> {
        let entry = self.entries.iter().find(|entry| &entry.key == key)?;
        // The stored answer is evidence for the question, never a received reply for the
        // current request. Normal actor admission owns the hit's scope.
        let answer = WireQueryAnswer::decode(&entry.reply, BYTE_LIMIT).ok()?;
        let (answer, retires) = Answer::decode(answer).ok()?;
        if retires || answer.engine_error().is_some() {
            return None;
        }
        Some(Response::Question(Box::new(QuestionReply::new(
            answer, None,
        ))))
    }

    pub(crate) fn remember(&mut self, key: Option<QuestionKey>, response: &mut Response) {
        let Response::Question(reply) = response else {
            return;
        };
        let Some((key, reply)) = key.zip(reply.captured.take()) else {
            return;
        };
        if self.entries.iter().any(|entry| entry.key == key) {
            return;
        }
        let entry = Entry { key, reply };
        let bytes = entry.bytes();
        if bytes > BYTE_LIMIT {
            return;
        }
        while self.entries.len() >= ENTRY_LIMIT || self.bytes + bytes > BYTE_LIMIT {
            let oldest = self.entries.pop_front().expect("the entry fits by itself");
            self.bytes -= oldest.bytes();
        }
        self.entries.push_back(entry);
        self.bytes += bytes;
    }
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::wire::{WireLiteralValue, WireResult};
    use dageist_engine_contract::{FiniteFloat, LiteralValue};

    use super::*;

    fn key(string: String) -> Option<QuestionKey> {
        QuestionKey::of(&WireOperation::Ask(WireQuery::ParseDate { date: string }))
    }

    fn record(cache: &mut PureAnswers, index: usize, result: String) -> bool {
        let key = key(index.to_string()).unwrap();
        let answer = WireQueryAnswer::ParseDate(WireResult::Value(result.clone()));
        let captured = key.capture(&answer);
        let stored = captured.is_some();
        let mut response = Response::Question(Box::new(QuestionReply::new(
            Answer::ParseDate(Ok(result)),
            captured,
        )));
        cache.remember(Some(key), &mut response);
        stored
    }

    fn contains(cache: &PureAnswers, index: usize) -> bool {
        cache.lookup(&key(index.to_string()).unwrap()).is_some()
    }

    #[test]
    fn canonical_question_identity_includes_the_variant_and_literal_bits() {
        let string = "2024-03-29".to_owned();
        let date = key(string.clone()).unwrap();
        let pattern = QuestionKey::of(&WireOperation::Ask(WireQuery::CheckPattern {
            pattern: string.clone(),
        }))
        .unwrap();
        assert!(date == key(string).unwrap());
        assert!(date != pattern);

        let literal = |number| {
            let number = FiniteFloat::new(number).unwrap();
            let value = WireLiteralValue::from_model(&LiteralValue::Float(number));
            QuestionKey::of(&WireOperation::Ask(WireQuery::LiteralDtype { value })).unwrap()
        };
        assert!(literal(0.0) != literal(-0.0));
    }

    #[test]
    fn entry_eviction_is_fifo_and_build_selection_is_exact() {
        let mut cache = PureAnswers::default();
        let build = BuildIdentity::from_bytes([1; 32]);
        cache.select_build(build);
        for index in 0..ENTRY_LIMIT {
            assert!(record(&mut cache, index, index.to_string()));
        }
        assert!(contains(&cache, 0));
        cache.select_build(build);
        assert!(contains(&cache, 0));
        assert!(record(&mut cache, ENTRY_LIMIT, "new".into()));
        assert!(!contains(&cache, 0));
        assert!(contains(&cache, 1));
        assert!(contains(&cache, ENTRY_LIMIT));
        assert_eq!(cache.entries.len(), ENTRY_LIMIT);

        cache.select_build(BuildIdentity::from_bytes([2; 32]));
        assert!(!contains(&cache, 1));
        assert!(cache.entries.is_empty());
        assert_eq!(cache.bytes, 0);
    }

    #[test]
    fn byte_pressure_and_oversized_keys_or_replies_leave_the_store_bounded() {
        let mut cache = PureAnswers::default();
        cache.select_build(BuildIdentity::from_bytes([1; 32]));
        assert!(key("a".repeat(BYTE_LIMIT)).is_none());
        assert!(!record(&mut cache, 0, "b".repeat(BYTE_LIMIT)));
        assert!(cache.entries.is_empty());

        assert!(record(&mut cache, 1, "a".repeat(BYTE_LIMIT / 2)));
        assert!(record(&mut cache, 2, "b".repeat(BYTE_LIMIT / 2)));
        assert!(!contains(&cache, 1));
        assert!(contains(&cache, 2));
        assert!(cache.bytes <= BYTE_LIMIT);
    }
}
