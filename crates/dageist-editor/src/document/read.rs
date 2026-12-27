//! Reading a document from JSON, strictly.
//!
//! The reader refuses what it does not know instead of guessing: a field the
//! document does not define, a version other than [`VERSION`], an entry the
//! catalogue lacks, a call standing where it cannot, arguments the catalogue
//! refuses and a `pl.when` expression whose methods are out of order. Each
//! refusal names its `Location` down to the method of an expression.

use dageist_catalog::{KindName, entry};

use super::VERSION;
use super::error::{CallPosition, Cause, DocumentRefusal, ReadError, Segment};
use super::json::{Json, Number};
use super::model::{
    Document, Reader, Start, Step, Writer, check_position, checked_call, checked_expression,
};
use dageist_engine_contract::{Call, Expression, Root, StepId, Value};
use dageist_engine_contract::{DocumentDtype, TimeZonePolicy};

impl Document {
    /// Reads a document from JSON text, with the time zones of its dtypes read under `policy`,
    /// which is the policy the engine that executes the document resolves them under.
    ///
    /// The JSON is an object of the fields `version`, which is 1, and `steps`, and may have
    /// `start` and `writer`. A document without `start` starts from the connected table, and one
    /// without `writer` ends in no writer. `writer` is `{ "id": …, "call": … }`, a writer of a
    /// file, whose identifier no step and no reader has. `start` is an object
    /// of one key, which says what the query starts from: `empty`, an empty table, given `{}`,
    /// or `reader`, given `{ "id": …, "call": … }`, a reader of a file, whose identifier no
    /// step has.
    /// A step is `{ "id": …, "call": … }`, and, for a step that groups, such as by `group_by`,
    /// `{ "id": …, "call": …, "methods": [<call>, …] }` with the calls on the group by
    /// that follow it, the last of which finishes the grouping. A call is
    /// `{ "entry": "<catalogue identifier>", "arguments": { "<parameter>": <argument> } }`.
    /// An argument is an object of one key, which says what it is: `expression`,
    /// `columns`, `integer`, `float`, `string`, `boolean`, `choice`, `dtype`,
    /// `duration`, `table`, `path`, `pairs` or `list`. An expression is
    /// `{ "root": <call or { "input": "<name>" }>, "methods": [<call>, …] }`.
    ///
    /// # Errors
    ///
    /// When the source text is not JSON by RFC 8259, repeats a field, nests arrays
    /// and objects deeper than [`MAX_NESTING`](super::MAX_NESTING), or is not
    /// a document in every respect above. A syntax error names its line and
    /// column; a refusal names its `Location`.
    pub fn read(text: &str, policy: TimeZonePolicy) -> Result<Self, ReadError> {
        let json = Json::parse(text).map_err(ReadError::Syntax)?;
        read_document(&json, policy).map_err(ReadError::Refused)
    }
}

fn shape(what: &'static str, expected: &'static str, found: &Json) -> DocumentRefusal {
    DocumentRefusal::new(Cause::Shape {
        what,
        expected,
        found: found.kind(),
    })
}

/// The entries of an object, whatever they are.
fn entries<'a>(
    what: &'static str,
    json: &'a Json,
) -> Result<&'a [(String, Json)], DocumentRefusal> {
    match json {
        Json::Object(entries) => Ok(entries),
        other => Err(shape(what, "an object", other)),
    }
}

/// The entries of an object that has only `fields`.
fn object<'a>(
    what: &'static str,
    json: &'a Json,
    fields: &[&str],
) -> Result<&'a [(String, Json)], DocumentRefusal> {
    let entries = entries(what, json)?;
    match entries
        .iter()
        .find(|(key, _)| !fields.contains(&key.as_str()))
    {
        Some((unknown, _)) => Err(DocumentRefusal::new(Cause::UnknownField(unknown.clone()))),
        None => Ok(entries),
    }
}

fn find<'a>(entries: &'a [(String, Json)], name: &str) -> Option<&'a Json> {
    entries
        .iter()
        .find_map(|(key, value)| (key == name).then_some(value))
}

fn field<'a>(
    entries: &'a [(String, Json)],
    name: &'static str,
) -> Result<&'a Json, DocumentRefusal> {
    find(entries, name).ok_or_else(|| DocumentRefusal::new(Cause::MissingField(name)))
}

fn string<'a>(what: &'static str, json: &'a Json) -> Result<&'a str, DocumentRefusal> {
    match json {
        Json::String(string) => Ok(string),
        other => Err(shape(what, KindName::String.name(), other)),
    }
}

fn array<'a>(what: &'static str, json: &'a Json) -> Result<&'a [Json], DocumentRefusal> {
    match json {
        Json::Array(items) => Ok(items),
        other => Err(shape(what, "an array", other)),
    }
}

fn read_document(json: &Json, policy: TimeZonePolicy) -> Result<Document, DocumentRefusal> {
    let entries = entries("the document", json)?;
    let version = field(entries, "version")?;
    match version {
        Json::Number(Number::Integer(number)) if *number == i64::from(VERSION) => {}
        other => {
            return Err(DocumentRefusal::new(Cause::UnsupportedVersion(
                other.to_text(),
            )));
        }
    }
    let entries = object(
        "the document",
        json,
        &["version", "start", "steps", "writer"],
    )?;
    let writer = find(entries, "writer")
        .map(|json| read_writer(json, policy).map_err(|refusal| refusal.under(Segment::Writer)))
        .transpose()?;
    let start = match find(entries, "start") {
        None => Start::ConnectedTable,
        Some(json) => read_start(json, policy).map_err(|refusal| refusal.under(Segment::Start))?,
    };
    let steps = array("steps", field(entries, "steps")?)?
        .iter()
        .enumerate()
        .map(|(at, step)| read_step(at, step, policy))
        .collect::<Result<Vec<_>, _>>()?;
    Document::new(steps)?.with_start(start)?.with_writer(writer)
}

/// The value of `writer`: an object of the identifier and the call. A refusal is at a location
/// relative to the writer.
fn read_writer(json: &Json, policy: TimeZonePolicy) -> Result<Writer, DocumentRefusal> {
    let fields = object("`writer`", json, &["id", "call"])?;
    let id = string("id", field(fields, "id")?)?;
    let id = StepId::new(id).map_err(|_| DocumentRefusal::new(Cause::EmptyStepId))?;
    let call = read_call(field(fields, "call")?, CallPosition::Writer, policy)?;
    Writer::new(id, call)
}

/// The value of `start`: an object of one key, which names what the query starts from. A refusal
/// is at a location relative to the start.
fn read_start(json: &Json, policy: TimeZonePolicy) -> Result<Start, DocumentRefusal> {
    let [(kind, inner)] = entries("`start`", json)? else {
        return Err(DocumentRefusal::new(Cause::StartKeys(
            entries("`start`", json)?.len(),
        )));
    };
    match kind.as_str() {
        "empty" => {
            object("`empty`", inner, &[])
                .map_err(|refusal| refusal.under(Segment::Parameter(kind.clone())))?;
            Ok(Start::Empty)
        }
        // A refusal inside the reader is located in the start, as a refusal of its path is.
        "reader" => {
            let fields = object("`reader`", inner, &["id", "call"])?;
            let id = string("id", field(fields, "id")?)?;
            let id = StepId::new(id).map_err(|_| DocumentRefusal::new(Cause::EmptyStepId))?;
            let call = read_call(field(fields, "call")?, CallPosition::Reader, policy)?;
            Reader::new(id, call).map(Start::Reader)
        }
        unknown => Err(DocumentRefusal::new(Cause::UnknownStart(
            unknown.to_owned(),
        ))),
    }
}

fn read_step(index: usize, json: &Json, policy: TimeZonePolicy) -> Result<Step, DocumentRefusal> {
    let early = |refusal: DocumentRefusal| refusal.in_step(index, None);
    let entries = entries("a step", json).map_err(early)?;
    let id = string("id", field(entries, "id").map_err(early)?).map_err(early)?;
    let id = StepId::new(id).map_err(|_| early(DocumentRefusal::new(Cause::EmptyStepId)))?;
    let at = |refusal: DocumentRefusal| refusal.in_step(index, Some(id.clone()));
    object("a step", json, &["id", "call", "methods"]).map_err(at)?;
    let call = read_call(
        field(entries, "call").map_err(at)?,
        CallPosition::Step,
        policy,
    )
    .map_err(at)?;
    // The calls on a group by that follow the call that groups, which no other step has.
    let methods = match find(entries, "methods") {
        None => Vec::new(),
        Some(methods) => array("methods", methods)
            .map_err(at)?
            .iter()
            .enumerate()
            .map(|(method, json)| {
                read_call(json, CallPosition::Grouped, policy)
                    .map_err(|refusal| refusal.under(Segment::Method(method)))
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(at)?,
    };
    Step::with_methods(id.clone(), call, methods).map_err(at)
}

fn read_call(
    json: &Json,
    position: CallPosition,
    policy: TimeZonePolicy,
) -> Result<Call, DocumentRefusal> {
    let fields = object("a call", json, &["entry", "arguments"])?;
    let name = string("entry", field(fields, "entry")?)?;
    let entry =
        entry(name).ok_or_else(|| DocumentRefusal::new(Cause::UnknownEntry(name.to_owned())))?;
    check_position(position, entry).map_err(DocumentRefusal::new)?;
    let given = entries("arguments", field(fields, "arguments")?)?;
    let arguments = given
        .iter()
        .map(|(parameter, argument)| {
            read_value(argument, policy)
                .map(|value| (parameter.as_str(), value))
                .map_err(|refusal| refusal.under(Segment::Parameter(parameter.clone())))
        })
        .collect::<Result<Vec<_>, _>>()?;
    checked_call(entry, arguments)
}

fn strings(what: &'static str, json: &Json) -> Result<Vec<String>, DocumentRefusal> {
    array(what, json)?
        .iter()
        .enumerate()
        .map(|(at, item)| {
            string("a column name", item)
                .map(str::to_owned)
                .map_err(|refusal| refusal.under(Segment::Item(at)))
        })
        .collect()
}

fn read_value(json: &Json, policy: TimeZonePolicy) -> Result<Value, DocumentRefusal> {
    let [(kind, inner)] = entries("an argument", json)? else {
        return Err(DocumentRefusal::new(Cause::ArgumentKeys(
            entries("an argument", json)?.len(),
        )));
    };
    Ok(match kind.as_str() {
        "expression" => Value::Expression(read_expression(inner, policy)?),
        "columns" => Value::Columns(strings("columns", inner)?),
        "field" => Value::Field(string("field", inner)?.to_owned()),
        "integer" => match inner {
            Json::Number(Number::Integer(number)) => Value::Integer(*number),
            other => return Err(shape("integer", KindName::Integer.name(), other)),
        },
        "float" => match inner {
            Json::Number(Number::Float(number)) => Value::Float(*number),
            other => return Err(shape("float", KindName::Float.name(), other)),
        },
        "string" => Value::String(string("string", inner)?.to_owned()),
        "boolean" => match inner {
            Json::Bool(boolean) => Value::Boolean(Some(*boolean)),
            Json::Null => Value::Boolean(None),
            other => return Err(shape("boolean", "true, false or null", other)),
        },
        "choice" => Value::Choice(string("choice", inner)?.to_owned()),
        "dtype" => Value::Dtype(
            DocumentDtype::parse(string("dtype", inner)?, policy)
                .map_err(|error| DocumentRefusal::new(Cause::Dtype(error)))?,
        ),
        "duration" => Value::Duration(string("duration", inner)?.to_owned()),
        "pattern" => Value::Pattern(string("pattern", inner)?.to_owned()),
        "none" => match inner {
            Json::Null => Value::None,
            other => return Err(shape("none", "null", other)),
        },
        "time_zone" => match inner {
            Json::Null => Value::TimeZone(None),
            _ => Value::TimeZone(Some(string("time_zone", inner)?.to_owned())),
        },
        "table" => Value::Table(string("table", inner)?.to_owned()),
        "path" => Value::Path(string("path", inner)?.to_owned()),
        "pairs" => Value::Pairs(
            array("pairs", inner)?
                .iter()
                .enumerate()
                .map(|(at, pair)| read_pair(at, pair, policy))
                .collect::<Result<_, _>>()?,
        ),
        "list" => Value::List(
            array("list", inner)?
                .iter()
                .enumerate()
                .map(|(at, item)| {
                    read_value(item, policy).map_err(|refusal| refusal.under(Segment::Item(at)))
                })
                .collect::<Result<_, _>>()?,
        ),
        unknown => {
            return Err(DocumentRefusal::new(Cause::UnknownArgument(
                unknown.to_owned(),
            )));
        }
    })
}

/// One entry of pairs: an array of a key and a value, each an argument.
fn read_pair(
    at: usize,
    json: &Json,
    policy: TimeZonePolicy,
) -> Result<(Value, Value), DocumentRefusal> {
    let [key, value] = array("a pair", json).map_err(|refusal| refusal.under(Segment::Item(at)))?
    else {
        let size = array("a pair", json)?.len();
        return Err(DocumentRefusal::new(Cause::PairSize(size)).under(Segment::Item(at)));
    };
    Ok((
        read_value(key, policy).map_err(|refusal| refusal.under(Segment::Key(at)))?,
        read_value(value, policy).map_err(|refusal| refusal.under(Segment::Value(at)))?,
    ))
}

fn read_expression(json: &Json, policy: TimeZonePolicy) -> Result<Expression, DocumentRefusal> {
    let fields = object("an expression", json, &["root", "methods"])?;
    let root = read_root(field(fields, "root")?, policy)
        .map_err(|refusal| refusal.under(Segment::Root))?;
    let methods = array("methods", field(fields, "methods")?)?
        .iter()
        .enumerate()
        .map(|(at, method)| {
            read_call(method, CallPosition::Method, policy)
                .map_err(|refusal| refusal.under(Segment::Method(at)))
        })
        .collect::<Result<Vec<_>, _>>()?;
    checked_expression(root, methods)
}

/// A `Root` is a call, `{ "input": "<name>" }`, or `{ "hole": null }`.
fn read_root(json: &Json, policy: TimeZonePolicy) -> Result<Root, DocumentRefusal> {
    if let Json::Object(fields) = json
        && find(fields, "hole").is_some()
        && find(fields, "entry").is_none()
    {
        let fields = object("a hole", json, &["hole"])?;
        return match field(fields, "hole")? {
            Json::Null => Ok(Root::Hole),
            other => Err(shape("hole", "null", other)),
        };
    }
    if let Json::Object(fields) = json
        && find(fields, "input").is_some()
        && find(fields, "entry").is_none()
    {
        let fields = object("an input", json, &["input"])?;
        let name = string("input", field(fields, "input")?)?;
        return Ok(Root::Input(name.to_owned()));
    }
    read_call(json, CallPosition::Root, policy).map(Root::Call)
}
