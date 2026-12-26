//! What the corpus holds, read back from the documents and the reports alone: each call of each
//! expression, with the context and the value the walk says it follows and what it says of it. The
//! tests hold these against the engine's own tables, not against what the corpus was made from.

use dageist_engine_contract::{Location, Root, Segment, Value};
use serde_json::Value as Json;

use super::Reported;
use super::documents::{Held, held_at};

/// What a call of an expression follows, as the walk reports it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Follows {
    /// No value: the call is the root of the expression.
    Root,
    /// A value of this class of dtype, with this result length, in the word the tables use.
    Value {
        dtype: String,
        result_length: String,
    },
    /// A condition that has come to this state.
    Condition(String),
    /// The walk could not say.
    Unknown,
}

/// What the walk says of a call.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Verdict {
    Allowed,
    /// Refused by a rule, the word of its name, or by Polars at a stage, `polars schema`.
    Refused(String),
    /// The walk did not ask.
    NotAsked,
}

/// One call of an expression of a document.
#[derive(Debug, Clone)]
pub(super) struct Fact {
    /// The document it is in.
    pub document: String,
    /// The entry the call is of.
    pub entry: &'static str,
    /// The context of the expression, as the tables write it.
    pub context: Option<String>,
    pub follows: Follows,
    pub verdict: Verdict,
}

fn word(value: &Json) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// The word the tables use for the stage a view word names.
fn stage_word(value: &Json) -> String {
    match value.as_str() {
        Some("schemaResolution") => "schema".to_owned(),
        Some("execution") => "rows".to_owned(),
        Some("emptyExecution") => "empty".to_owned(),
        _ => word(value),
    }
}

/// The word the tables use for the result length a view word names.
fn table_word(value: &Json) -> String {
    match value.as_str() {
        Some("scalar") => "one".to_owned(),
        Some("frameLength") => "many".to_owned(),
        _ => word(value),
    }
}

fn follows_of(json: &Json) -> Follows {
    match json["kind"].as_str() {
        Some("root") => Follows::Root,
        Some("value") => Follows::Value {
            dtype: word(&json["dtype"]),
            result_length: table_word(&json["resultLength"]),
        },
        Some("condition") => Follows::Condition(word(&json["state"])),
        _ => Follows::Unknown,
    }
}

fn verdict_of(json: &Json) -> Verdict {
    match json["kind"].as_str() {
        Some("allowed") => Verdict::Allowed,
        Some("refused") => {
            let source = &json["refusal"]["source"];
            Verdict::Refused(match source["by"].as_str() {
                Some("rule") => format!("rule {}", word(&source["rule"])),
                Some("polars") => format!("polars {}", stage_word(&source["stage"])),
                _ => "structure".to_owned(),
            })
        }
        _ => Verdict::NotAsked,
    }
}

/// The location a report names, in the engine's terms.
fn location_of(json: &Json) -> Location {
    let index = usize::try_from(json["stepIndex"].as_u64().expect("a step")).expect("an index");
    let mut location = Location::of_step(index, None);
    for segment in json["path"].as_array().expect("a way") {
        let at =
            || usize::try_from(segment["index"].as_u64().expect("an index")).expect("an index");
        location = location.then(match segment["kind"].as_str().expect("a kind") {
            "start" => Segment::Start,
            "writer" => Segment::Writer,
            "parameter" => Segment::Parameter(word(&segment["name"])),
            "item" => Segment::Item(at()),
            "key" => Segment::Key(at()),
            "value" => Segment::Value(at()),
            "root" => Segment::Root,
            "method" => Segment::Method(at()),
            other => panic!("a segment of kind {other}"),
        });
    }
    location
}

/// Every call of every expression the walk of any step of `documents` reports.
pub(super) fn facts(documents: &[&Reported]) -> Vec<Fact> {
    let mut found = Vec::new();
    for held in documents {
        for step in held.run["steps"].as_array().expect("steps") {
            for walked in step["walk"]["expressions"].as_array().expect("expressions") {
                let location = location_of(&walked["location"]);
                let Some(Held::Value(Value::Expression(expression))) =
                    held_at(&held.model, &location)
                else {
                    continue;
                };
                let context = walked["context"]["outer"].as_str().map(|outer| {
                    match walked["context"]["nested"].as_str() {
                        Some(nested) => format!("{outer} > {nested}"),
                        None => outer.to_owned(),
                    }
                });
                let calls = walked["calls"].as_array().expect("calls");
                // The walk has a call for the root of the expression, though a root that is no call
                // has no entry.
                let root = match expression.root() {
                    Root::Call(call) => Some(call),
                    Root::Input(_) | Root::Hole => None,
                };
                let entries = std::iter::once(root).chain(expression.methods().iter().map(Some));
                for (call, walked_call) in entries.zip(calls) {
                    let Some(call) = call else { continue };
                    found.push(Fact {
                        document: held.name.clone(),
                        entry: dageist_catalog::entry(call.entry_id())
                            .expect("a validated call names an entry")
                            .id()
                            .as_str(),
                        context: context.clone(),
                        follows: follows_of(&walked_call["follows"]),
                        verdict: verdict_of(&walked_call["verdict"]),
                    });
                }
            }
        }
    }
    found
}
