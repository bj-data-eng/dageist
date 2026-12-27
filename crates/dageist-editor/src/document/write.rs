//! Writing a document as JSON: the JSON [`Document::read`] reads back as the
//! same document.

use super::VERSION;
use super::json::Json;
use super::model::{Document, Start, Step, Writer};
use dageist_engine_contract::{Call, Expression, Root, Value};

impl Document {
    /// The document as compact JSON text, with each object's fields in the
    /// order [`Document::read`] describes them and each call's arguments in
    /// the order they were given.
    ///
    /// Reading the JSON gives a document equal to this one, and writing that
    /// gives the same JSON.
    #[must_use]
    pub fn write(&self) -> String {
        self.json().to_text()
    }

    /// The document as JSON text laid out two spaces deep, as a file holds it: the fields of
    /// [`Document::write`] in the same order, each on a line of its own, and a new line at the
    /// end. A change to one argument changes the lines that hold it, so the file diffs cleanly.
    ///
    /// Reading the JSON gives a document equal to this one, and writing that gives the same JSON.
    #[must_use]
    pub fn write_indented(&self) -> String {
        let mut text = self.json().to_indented_text();
        text.push('\n');
        text
    }

    fn json(&self) -> Json {
        let mut fields = vec![("version".to_owned(), Json::integer(VERSION.into()))];
        fields.extend(start(self.start()).map(|start| ("start".to_owned(), start)));
        fields.push((
            "steps".to_owned(),
            Json::Array(self.steps().iter().map(step).collect()),
        ));
        fields.extend(
            self.writer()
                .map(|writer| ("writer".to_owned(), written_writer(writer))),
        );
        Json::Object(fields)
    }
}

/// The value of `start`, and `None` for the connected table, which a document writes no start
/// for.
fn start(start: &Start) -> Option<Json> {
    match start {
        Start::ConnectedTable => None,
        Start::Empty => Some(Json::Object(vec![(
            "empty".to_owned(),
            Json::Object(Vec::new()),
        )])),
        Start::Reader(reader) => Some(Json::Object(vec![entry(
            "reader",
            Json::Object(vec![
                entry("id", Json::String(reader.id().as_str().to_owned())),
                entry("call", call(reader.call())),
            ]),
        )])),
    }
}

/// The value of `writer`.
fn written_writer(writer: &Writer) -> Json {
    Json::Object(vec![
        entry("id", Json::String(writer.id().as_str().to_owned())),
        entry("call", call(writer.call())),
    ])
}

/// How many arrays and objects `step` opens inside each other when written,
/// or `None` when that is more than `limit`. It follows the shape [`step`]
/// writes without building it, and stops as soon as the limit is passed, so
/// it never recurses more than `limit` levels however deep the step is.
pub(super) fn depth_within(step: &Step, limit: usize) -> Option<usize> {
    nested(limit, |left| {
        let call = call_depth(step.call(), left)?;
        if step.methods().is_empty() {
            return Some(call);
        }
        let methods = nested(left, |left| deepest(step.methods(), left, call_depth))?;
        Some(call.max(methods))
    })
}

/// The depth of one array or object whose contents are measured by `inner`
/// with the levels left inside it.
fn nested(limit: usize, inner: impl FnOnce(usize) -> Option<usize>) -> Option<usize> {
    let left = limit.checked_sub(1)?;
    inner(left).map(|depth| depth + 1)
}

/// The deepest of `items`, each measured by `each` within `limit`.
fn deepest<T>(
    items: impl IntoIterator<Item = T>,
    limit: usize,
    each: impl Fn(T, usize) -> Option<usize>,
) -> Option<usize> {
    let mut most = 0;
    for item in items {
        most = most.max(each(item, limit)?);
    }
    Some(most)
}

/// A call's object, holding its entry and the object of its arguments.
fn call_depth(call: &Call, limit: usize) -> Option<usize> {
    nested(limit, |left| {
        nested(left, |left| {
            deepest(call.arguments(), left, |given, left| {
                value_depth(given.value(), left)
            })
        })
    })
}

/// An expression's object, holding its `root` and the array of its methods.
fn expression_depth(expression: &Expression, limit: usize) -> Option<usize> {
    nested(limit, |left| {
        let root = match expression.root() {
            Root::Call(root) => call_depth(root, left)?,
            Root::Input(_) | Root::Hole => nested(left, |_| Some(0))?,
        };
        let methods = nested(left, |left| deepest(expression.methods(), left, call_depth))?;
        Some(root.max(methods))
    })
}

/// A value's object, holding its type and what it holds.
fn value_depth(value: &Value, limit: usize) -> Option<usize> {
    nested(limit, |left| match value {
        Value::Expression(inner) => expression_depth(inner, left),
        Value::Columns(_) => nested(left, |_| Some(0)),
        Value::Pairs(pairs) => nested(left, |left| {
            deepest(pairs, left, |(key, entry), left| {
                nested(left, |left| {
                    Some(value_depth(key, left)?.max(value_depth(entry, left)?))
                })
            })
        }),
        Value::List(items) => nested(left, |left| deepest(items, left, value_depth)),
        _ => Some(0),
    })
}

fn entry(name: &str, value: Json) -> (String, Json) {
    (name.to_owned(), value)
}

fn step(step: &Step) -> Json {
    let mut fields = vec![
        entry("id", Json::String(step.id().as_str().to_owned())),
        entry("call", call(step.call())),
    ];
    // Only a step that groups has calls after its first call.
    if !step.methods().is_empty() {
        fields.push(entry(
            "methods",
            Json::Array(step.methods().iter().map(call).collect()),
        ));
    }
    Json::Object(fields)
}

fn call(call: &Call) -> Json {
    Json::Object(vec![
        entry("entry", Json::String(call.entry_id().to_owned())),
        entry(
            "arguments",
            Json::Object(
                call.arguments()
                    .iter()
                    .map(|given| entry(given.parameter(), value(given.value())))
                    .collect(),
            ),
        ),
    ])
}

fn expression(expression: &Expression) -> Json {
    Json::Object(vec![
        entry(
            "root",
            match expression.root() {
                Root::Call(root) => call(root),
                Root::Input(name) => Json::Object(vec![entry("input", Json::String(name.clone()))]),
                Root::Hole => Json::Object(vec![entry("hole", Json::Null)]),
            },
        ),
        entry(
            "methods",
            Json::Array(expression.methods().iter().map(call).collect()),
        ),
    ])
}

fn strings(strings: &[String]) -> Json {
    Json::Array(strings.iter().cloned().map(Json::String).collect())
}

fn value(value: &Value) -> Json {
    let (kind, inner) = match value {
        Value::Expression(inner) => ("expression", expression(inner)),
        Value::Columns(names) => ("columns", strings(names)),
        Value::Field(name) => ("field", Json::String(name.clone())),
        Value::Integer(integer) => ("integer", Json::integer(*integer)),
        // A float is finite wherever a `Call` holds it; `null` is not reachable.
        Value::Float(float) => ("float", Json::float(*float).unwrap_or(Json::Null)),
        Value::String(string) => ("string", Json::String(string.clone())),
        Value::Boolean(boolean) => ("boolean", boolean.map_or(Json::Null, Json::Bool)),
        Value::Choice(word) => ("choice", Json::String(word.clone())),
        Value::Dtype(dtype) => ("dtype", Json::String(dtype.to_string())),
        Value::Duration(duration) => ("duration", Json::String(duration.clone())),
        Value::Pattern(pattern) => ("pattern", Json::String(pattern.clone())),
        Value::TimeZone(zone) => (
            "time_zone",
            zone.as_ref()
                .map_or(Json::Null, |zone| Json::String(zone.clone())),
        ),
        Value::Table(name) => ("table", Json::String(name.clone())),
        Value::Path(text) => ("path", Json::String(text.clone())),
        Value::Pairs(pairs) => (
            "pairs",
            Json::Array(
                pairs
                    .iter()
                    .map(|(key, entry)| Json::Array(vec![self::value(key), self::value(entry)]))
                    .collect(),
            ),
        ),
        Value::List(items) => ("list", Json::Array(items.iter().map(self::value).collect())),
        Value::None => ("none", Json::Null),
    };
    Json::Object(vec![entry(kind, inner)])
}
