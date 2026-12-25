//! Every edit gives a document that the reader reads back as the same
//! document. The first tests add each function of the catalogue; the last makes
//! many edits one after another, chosen by a generator with a fixed seed, over
//! every `Location` the documents it makes have, and checks each document that an
//! edit gives: that it reads back, and that the edit did what it is for.

use crate::support::fixture_engine;
use dageist_catalog::{Applies, Entry, Kind, Shape, ValueType, Variadic};
use dageist_editor::catalog::{self, StepFrame};
use dageist_editor::document::{Document, EditError, column_root};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{
    Call, DocumentDtype, Expression, Location, RequestContext, Root, Segment, TimeZonePolicy, Value,
};

use super::{json_of, parameter, step_at};

fn columns() -> Vec<String> {
    vec!["a".to_owned(), "b".to_owned()]
}

fn tables() -> Vec<String> {
    vec!["documents".to_owned()]
}

/// Asserts that writing `document` and reading it again gives `document`.
fn assert_reads_back(document: &Document, after: &str) {
    let text = document.write();
    let read = Document::read(&text, TimeZonePolicy::Validate)
        .unwrap_or_else(|error| panic!("{after}: {error}\n{text}"));
    assert_eq!(&read, document, "{after}");
}

#[test]
fn a_new_step_of_every_entry_that_can_be_added_reads_back_as_itself() {
    let (columns, tables) = (columns(), tables());
    let frame = StepFrame {
        schema: None,
        columns: &columns,
        tables: &tables,
    };
    let mut made = 0;
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Frame)
    {
        if catalog::step_entry(entry, &frame).is_none() {
            continue;
        }
        let id = entry.id().as_str();
        let document = Document::new(vec![])
            .expect("a document")
            .add_step(0, id, &frame)
            .unwrap_or_else(|error| panic!("{id}: {error}"));
        assert_reads_back(&document, id);
        // Swapping a step for each of them gives the same step as adding one, in the same position.
        let swapped = document
            .swap_step(&step_at(0, document.steps()[0].id().as_str()), id, &frame)
            .unwrap_or_else(|error| panic!("{id}: {error}"));
        assert_eq!(swapped, document, "{id}");
        made += 1;
    }
    assert!(made >= 15, "{made} steps start");
}

#[test]
fn a_call_of_every_method_of_the_catalogue_can_be_added_and_reads_back_as_itself() {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let base = Document::read(
        r#"{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["a"]}}},"methods":[]}}]}}}}]}"#, TimeZonePolicy::Validate,
)
    .expect("a document");
    let expression = Location::of_step(0, None)
        .then(parameter("exprs"))
        .then(Segment::Item(0));
    let methods: Vec<&Entry> = dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Expression)
        .collect();
    assert!(methods.len() > 100, "{} methods", methods.len());
    for entry in methods {
        let id = entry.id().as_str();
        let added = base
            .insert_method(&expression, 0, id, None, questions)
            .unwrap_or_else(|error| panic!("{id}: {error}"));
        assert_reads_back(&added, id);
        // And swapped for the next, which takes over what it can.
        let method = expression.clone().then(Segment::Method(0));
        let swapped = added
            .swap_method(&method, "Expr.abs", None, questions)
            .unwrap_or_else(|error| panic!("{id}: {error}"));
        assert_reads_back(&swapped, id);
    }
}

/// What a document holds, by `Location`.
#[derive(Default)]
struct Locations {
    /// Each call, with its entry.
    calls: Vec<(Location, &'static Entry)>,
    /// Each expression, with how many methods it has.
    expressions: Vec<(Location, usize)>,
    lists: Vec<Location>,
    /// Each pairs, with how many entries it has.
    pairs: Vec<(Location, usize)>,
    /// Each argument, and each item, key and value inside one.
    values: Vec<Location>,
    /// Each method, as the expression's `Location`, where it is and how many methods there are.
    methods: Vec<(Location, usize, usize)>,
}

fn locations_of(document: &Document) -> Locations {
    let mut locations = Locations::default();
    for (index, step) in document.steps().iter().enumerate() {
        call_locations(
            step.call(),
            &Location::of_step(index, Some(step.id().clone())),
            &mut locations,
        );
    }
    locations
}

fn call_entry(call: &Call) -> &'static Entry {
    dageist_catalog::entry(call.entry_id()).expect("an authored catalogue entry")
}

fn call_locations(call: &Call, location: &Location, locations: &mut Locations) {
    locations.calls.push((location.clone(), call_entry(call)));
    for given in call.arguments() {
        value_locations(
            given.value(),
            &location.clone().then(parameter(given.parameter())),
            locations,
        );
    }
}

fn value_locations(value: &Value, location: &Location, locations: &mut Locations) {
    locations.values.push(location.clone());
    match value {
        Value::Expression(expression) => {
            locations
                .expressions
                .push((location.clone(), expression.methods().len()));
            if let Root::Call(root) = expression.root() {
                call_locations(root, &location.clone().then(Segment::Root), locations);
            }
            for (at, method) in expression.methods().iter().enumerate() {
                locations
                    .methods
                    .push((location.clone(), at, expression.methods().len()));
                call_locations(
                    method,
                    &location.clone().then(Segment::Method(at)),
                    locations,
                );
            }
        }
        Value::List(items) => {
            locations.lists.push(location.clone());
            for (at, item) in items.iter().enumerate() {
                value_locations(item, &location.clone().then(Segment::Item(at)), locations);
            }
        }
        Value::Pairs(pairs) => {
            locations.pairs.push((location.clone(), pairs.len()));
            for (at, (key, entry)) in pairs.iter().enumerate() {
                value_locations(key, &location.clone().then(Segment::Key(at)), locations);
                value_locations(entry, &location.clone().then(Segment::Value(at)), locations);
            }
        }
        _ => {}
    }
}

/// What is at a `Location` of a document.
enum Node<'a> {
    Call(&'a Call),
    Value(&'a Value),
}

/// Follows `location` through `document` by the meaning of its segments, as no function of the
/// engine's edits does.
fn node_at<'a>(document: &'a Document, location: &Location) -> Option<Node<'a>> {
    let mut node = Node::Call(document.steps().get(location.step_index()?)?.call());
    for segment in location.path() {
        node = match (node, segment) {
            (Node::Call(call), Segment::Parameter(name)) => Node::Value(call.argument(name)?),
            (Node::Value(Value::List(items)), Segment::Item(at)) => Node::Value(items.get(*at)?),
            (Node::Value(Value::Pairs(pairs)), Segment::Key(at)) => Node::Value(&pairs.get(*at)?.0),
            (Node::Value(Value::Pairs(pairs)), Segment::Value(at)) => {
                Node::Value(&pairs.get(*at)?.1)
            }
            (Node::Value(Value::Expression(expression)), Segment::Root) => {
                let Root::Call(root) = expression.root() else {
                    return None;
                };
                Node::Call(root)
            }
            (Node::Value(Value::Expression(expression)), Segment::Method(at)) => {
                Node::Call(expression.methods().get(*at)?)
            }
            _ => return None,
        };
    }
    Some(node)
}

fn value_at<'a>(document: &'a Document, location: &Location) -> Option<&'a Value> {
    match node_at(document, location)? {
        Node::Value(value) => Some(value),
        Node::Call(_) => None,
    }
}

fn expression_at<'a>(document: &'a Document, location: &Location) -> Option<&'a Expression> {
    match value_at(document, location)? {
        Value::Expression(expression) => Some(expression),
        _ => None,
    }
}

/// The entries of the methods of the expression at `location`, in order.
fn methods_of<'a>(document: &'a Document, location: &Location) -> Vec<&'a str> {
    expression_at(document, location)
        .map(|expression| {
            expression
                .methods()
                .iter()
                .map(|method| method.entry_id())
                .collect()
        })
        .unwrap_or_default()
}

/// The items of the list at `location`.
fn items_of(document: &Document, location: &Location) -> Vec<Value> {
    match value_at(document, location) {
        Some(Value::List(items)) => items.clone(),
        _ => Vec::new(),
    }
}

type Json = serde_json::Value;

/// Follows `location` through the JSON of a document by what the document format says each segment
/// is, as no function of the engine's edits does.
fn json_node<'a>(json: &'a mut Json, location: &Location) -> Option<&'a mut Json> {
    let mut node = json
        .get_mut("steps")?
        .get_mut(location.step_index()?)?
        .get_mut("call")?;
    let mut in_call = true;
    for segment in location.path() {
        node = match (in_call, segment) {
            (true, Segment::Parameter(name)) => {
                in_call = false;
                node.get_mut("arguments")?.get_mut(name.as_str())?
            }
            (false, Segment::Item(at)) => node.get_mut("list")?.get_mut(*at)?,
            (false, Segment::Key(at)) => node.get_mut("pairs")?.get_mut(*at)?.get_mut(0)?,
            (false, Segment::Value(at)) => node.get_mut("pairs")?.get_mut(*at)?.get_mut(1)?,
            (false, Segment::Root) => {
                in_call = true;
                node.get_mut("expression")?.get_mut("root")?
            }
            (false, Segment::Method(at)) => {
                in_call = true;
                node.get_mut("expression")?
                    .get_mut("methods")?
                    .get_mut(*at)?
            }
            _ => return None,
        };
    }
    Some(node)
}

fn array_in<'a>(node: &'a mut Json, keys: &[&str]) -> Option<&'a mut Vec<Json>> {
    let mut node = node;
    for key in keys {
        node = node.get_mut(*key)?;
    }
    node.as_array_mut()
}

/// The `Location` of the call or value that holds the one at `location`.
fn parent_of(location: &Location) -> Location {
    let path = location.path();
    let kept = path.len().saturating_sub(1);
    path[..kept].iter().fold(
        Location::of_step(location.step_index().unwrap_or_default(), None),
        |parent, segment| parent.then(segment.clone()),
    )
}

/// How many keys `call` has for the parameters that hold a value for each of them: the items of
/// the parameter `of` and of the starred parameter after it, counted from the arguments given.
fn key_count(call: &Call, of: &str) -> usize {
    let items = |name: &str| match call.argument(name) {
        Some(Value::List(items)) => items.len(),
        Some(_) => 1,
        None => 0,
    };
    let parameters = call_entry(call).parameters();
    let starred = parameters
        .iter()
        .position(|parameter| parameter.name() == of)
        .and_then(|at| parameters.get(at + 1))
        .filter(|next| next.variadic() == Some(Variadic::Args));
    items(of) + starred.map_or(0, |next| items(next.name()))
}

/// Takes the values that a call keeps for each key out of both documents' JSON when the edit
/// changed how many keys the call nearest to `location` has, since the edit then changes those
/// values too, which have tests of their own. When it changed no key, everything is compared.
fn mask_per_key_values(
    before: &Document,
    after: &Document,
    location: &Location,
    expected: &mut Json,
    actual: &mut Json,
) {
    let path = location.path();
    let nearest = (0..=path.len()).rev().find_map(|kept| {
        let prefix = path[..kept].iter().fold(
            Location::of_step(location.step_index()?, None),
            |parent, segment| parent.then(segment.clone()),
        );
        match node_at(before, &prefix)? {
            Node::Call(call) => Some((prefix, call)),
            Node::Value(_) => None,
        }
    });
    let Some((call_location, was)) = nearest else {
        return;
    };
    let Some(Node::Call(now)) = node_at(after, &call_location) else {
        return;
    };
    for follower in call_entry(was).parameters() {
        let Shape::PerItem(of) = follower.shape() else {
            continue;
        };
        if key_count(was, of) == key_count(now, of) {
            continue;
        }
        for json in [&mut *expected, &mut *actual] {
            if let Some(arguments) = json_node(json, &call_location)
                .and_then(|call| call.get_mut("arguments"))
                .and_then(Json::as_object_mut)
            {
                arguments.remove(follower.name());
            }
        }
    }
}

/// Asserts that `after` is `before` but for what is at `location`: everything else is as it was.
fn assert_only_replaced(before: &Document, after: &Document, location: &Location) {
    let mut expected = json_of(before);
    let mut actual = json_of(after);
    let new = json_node(&mut actual, location)
        .expect("the part that was set")
        .clone();
    if let Some(old) = json_node(&mut expected, location) {
        *old = new;
    } else if let Some(Segment::Parameter(name)) = location.path().last() {
        // A parameter that was not given before: what it was given is all there is to take out.
        json_node(&mut actual, &parent_of(location))
            .and_then(|call| call.get_mut("arguments"))
            .and_then(Json::as_object_mut)
            .expect("the arguments")
            .remove(name);
    }
    mask_per_key_values(before, after, location, &mut expected, &mut actual);
    assert_eq!(expected, actual, "more than {location} changed");
}

/// Asserts that `after` is `before` but for a parameter that is no longer given.
fn assert_only_cleared(before: &Document, after: &Document, location: &Location) {
    let mut expected = json_of(before);
    let mut actual = json_of(after);
    if let (Some(Segment::Parameter(name)), Some(call)) = (
        location.path().last(),
        json_node(&mut expected, &parent_of(location)),
    ) {
        call.get_mut("arguments")
            .and_then(Json::as_object_mut)
            .expect("the arguments")
            .remove(name);
    }
    mask_per_key_values(before, after, location, &mut expected, &mut actual);
    assert_eq!(expected, actual, "more than {location} changed");
}

/// Asserts that `after` is `before` but for the array at `keys` inside what is at `container`,
/// which `change` makes of the array there was, given the array there is.
fn assert_only_array_changed(
    before: &Document,
    after: &Document,
    container: &Location,
    keys: &[&str],
    change: &dyn Fn(&mut Vec<Json>, &[Json]),
) {
    let mut expected = json_of(before);
    let mut actual = json_of(after);
    let theirs = array_in(
        json_node(&mut actual, container).expect("the container"),
        keys,
    )
    .expect("the array")
    .clone();
    let ours = array_in(
        json_node(&mut expected, container).expect("the container"),
        keys,
    )
    .expect("the array");
    change(ours, &theirs);
    mask_per_key_values(before, after, container, &mut expected, &mut actual);
    assert_eq!(
        expected, actual,
        "more than the array at {container} changed"
    );
}

/// A generator of integers that is the same on every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % u64::try_from(limit.max(1)).expect("a limit")).expect("an integer")
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() {
            None
        } else {
            items.get(self.below(items.len()))
        }
    }
}

/// What an edit gave, and a check of what it did, for the document it gave.
struct Attempt {
    result: Result<Document, EditError>,
    effect: Box<dyn Fn(&Document)>,
}

fn attempt(result: Result<Document, EditError>, effect: impl Fn(&Document) + 'static) -> Attempt {
    Attempt {
        result,
        effect: Box::new(effect),
    }
}

/// An argument for `parameter` that its `Kind` takes, or `None` where there is none to make.
fn value_for(parameter: &dageist_catalog::Parameter) -> Option<Value> {
    let one = match parameter.kind() {
        Kind::Expression(_) => Value::Expression(Expression::hole()),
        Kind::Column => Value::Columns(vec!["a".to_owned()]),
        Kind::Field => Value::Field("a".to_owned()),
        Kind::Boolean => Value::Boolean(Some(true)),
        Kind::Choice(words) => Value::Choice((*words.first()?).to_owned()),
        Kind::Value(ValueType::Integer) => Value::Integer(3),
        Kind::Value(ValueType::Float) => Value::Float(1.5),
        Kind::Value(_) => Value::String("x".to_owned()),
        Kind::Dtype => Value::Dtype(DocumentDtype::parse("Int64", TimeZonePolicy::Validate).ok()?),
        Kind::Duration => Value::Duration("1d".to_owned()),
        Kind::Pattern => Value::Pattern("[a-z]".to_owned()),
        Kind::TimeZone => Value::TimeZone(Some("UTC".to_owned())),
        Kind::Table => Value::Table("documents".to_owned()),
        Kind::Path => Value::Path("documents.parquet".to_owned()),
        Kind::Pairs(..) | Kind::ColumnDtypes => return Some(Value::Pairs(Vec::new())),
        Kind::Held(_) => return None,
    };
    Some(match parameter.shape() {
        Shape::Many => Value::List(vec![one]),
        _ => one,
    })
}

/// How many types of edit `edit_of_kind` makes.
const KINDS: usize = 23;

/// One edit of the type `kind`, with what it is made on chosen by `dice`, made on `document`, or
/// `None` where there was no part to choose it from.
fn edit_of_kind(dice: &mut Dice, document: &Document, kind: usize) -> Option<Attempt> {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(fixture_engine(), &request);
    let (columns, tables) = (columns(), tables());
    let frame = StepFrame {
        schema: None,
        columns: &columns,
        tables: &tables,
    };
    let locations = locations_of(document);
    let frames: Vec<&'static str> = dageist_catalog::entries()
        .iter()
        .filter(|entry| catalog::step_entry(entry, &frame).is_some())
        .map(|entry| entry.id().as_str())
        .collect();
    let methods: Vec<&'static str> = dageist_catalog::entries()
        .iter()
        .filter(|entry| {
            entry.applies().stands_in_an_expression() && entry.applies() != Applies::Function
        })
        .map(|entry| entry.id().as_str())
        .collect();
    let steps = document.steps().len();
    let before = document.clone();
    let step_location = |dice: &mut Dice| {
        let index = dice.below(steps);
        document
            .steps()
            .get(index)
            .map(|step| (index, Location::of_step(index, Some(step.id().clone()))))
    };
    match kind {
        0 | 1 => {
            let at = dice.below(steps + 1);
            let id = *dice.pick(&frames)?;
            Some(attempt(document.add_step(at, id, &frame), move |after| {
                assert_eq!(after.steps().len(), before.steps().len() + 1);
                assert_eq!(after.steps()[at].call().entry_id(), id);
                assert_eq!(after.steps()[..at], before.steps()[..at]);
                assert_eq!(after.steps()[at + 1..], before.steps()[at..]);
            }))
        }
        2 => {
            let (index, location) = step_location(dice)?;
            Some(attempt(document.remove_step(&location), move |after| {
                let mut expected = before.steps().to_vec();
                expected.remove(index);
                assert_eq!(after.steps(), expected);
            }))
        }
        3 => {
            let (index, location) = step_location(dice)?;
            let to = dice.below(steps);
            Some(attempt(document.move_step(&location, to), move |after| {
                let mut expected = before.steps().to_vec();
                let moved = expected.remove(index);
                expected.insert(to, moved);
                assert_eq!(after.steps(), expected);
            }))
        }
        4 => {
            let (index, location) = step_location(dice)?;
            let id = *dice.pick(&frames)?;
            Some(attempt(
                document.swap_step(&location, id, &frame),
                move |after| {
                    assert_eq!(after.steps().len(), before.steps().len());
                    assert_eq!(after.steps()[index].id(), before.steps()[index].id());
                    assert_eq!(after.steps()[index].call().entry_id(), id);
                },
            ))
        }
        5 | 6 => {
            let (expression, len) = dice.pick(&locations.expressions)?.clone();
            let at = dice.below(len + 1);
            let id = *dice.pick(&methods)?;
            Some(attempt(
                document.insert_method(&expression, at, id, None, questions),
                move |after| {
                    let mut expected = methods_of(&before, &expression);
                    expected.insert(at, id);
                    assert_eq!(methods_of(after, &expression), expected);
                    assert_only_array_changed(
                        &before,
                        after,
                        &expression,
                        &["expression", "methods"],
                        &|array, theirs| array.insert(at, theirs[at].clone()),
                    );
                },
            ))
        }
        7 => {
            let (expression, at, _) = dice.pick(&locations.methods)?.clone();
            let id = *dice.pick(&methods)?;
            Some(attempt(
                document.swap_method(
                    &expression.clone().then(Segment::Method(at)),
                    id,
                    None,
                    questions,
                ),
                move |after| {
                    let mut expected = methods_of(&before, &expression);
                    expected[at] = id;
                    assert_eq!(methods_of(after, &expression), expected);
                    assert_only_replaced(
                        &before,
                        after,
                        &expression.clone().then(Segment::Method(at)),
                    );
                },
            ))
        }
        8 => {
            let (expression, at, _) = dice.pick(&locations.methods)?.clone();
            Some(attempt(
                document.remove_method(&expression.clone().then(Segment::Method(at))),
                move |after| {
                    let mut expected = methods_of(&before, &expression);
                    expected.remove(at);
                    assert_eq!(methods_of(after, &expression), expected);
                    assert_only_array_changed(
                        &before,
                        after,
                        &expression,
                        &["expression", "methods"],
                        &|array, _| {
                            array.remove(at);
                        },
                    );
                },
            ))
        }
        9 => {
            let (expression, at, len) = dice.pick(&locations.methods)?.clone();
            let to = dice.below(len);
            Some(attempt(
                document.move_method(&expression.clone().then(Segment::Method(at)), to),
                move |after| {
                    let mut expected = methods_of(&before, &expression);
                    let moved = expected.remove(at);
                    expected.insert(to, moved);
                    assert_eq!(methods_of(after, &expression), expected);
                    assert_only_array_changed(
                        &before,
                        after,
                        &expression,
                        &["expression", "methods"],
                        &|array, _| {
                            let moved = array.remove(at);
                            array.insert(to, moved);
                        },
                    );
                },
            ))
        }
        10 => {
            let (expression, _) = dice.pick(&locations.expressions)?.clone();
            let root = match dice.below(3) {
                0 => Root::Hole,
                1 => Root::Input("holidays".to_owned()),
                _ => column_root("b").ok()?,
            };
            let given = root.clone();
            Some(attempt(
                document.set_root(&expression, root),
                move |after| {
                    let held = expression_at(after, &expression).expect("an expression");
                    assert_eq!(held.root(), &given);
                    let kept = expression_at(&before, &expression).expect("an expression");
                    assert_eq!(held.methods(), kept.methods());
                    assert_only_replaced(&before, after, &expression.clone().then(Segment::Root));
                },
            ))
        }
        11 => {
            let (expression, _) = dice.pick(&locations.expressions)?.clone();
            let id = ["polars.when", "polars.element"][dice.below(2)];
            Some(attempt(
                document.set_root_function(&expression, id),
                move |after| {
                    let held = expression_at(after, &expression).expect("an expression");
                    let Root::Call(root) = held.root() else {
                        panic!("a call starts it");
                    };
                    assert_eq!(root.entry_id(), id);
                },
            ))
        }
        12 => {
            let list = dice.pick(&locations.lists)?.clone();
            let at = dice.below(items_of(document, &list).len() + 1);
            let test = dice.below(2) == 0;
            let item = Value::Expression(Expression::hole());
            let result = if test {
                document.insert_predicate(&list, at)
            } else {
                document.insert_item(&list, at, item.clone())
            };
            Some(attempt(result, move |after| {
                let mut expected = items_of(&before, &list);
                let made = items_of(after, &list);
                assert_eq!(made.len(), expected.len() + 1);
                if test {
                    expected.insert(at, made[at].clone());
                } else {
                    expected.insert(at, item.clone());
                }
                assert_eq!(made, expected);
                assert_only_array_changed(&before, after, &list, &["list"], &|array, theirs| {
                    array.insert(at, theirs[at].clone());
                });
            }))
        }
        13 => {
            let list = dice.pick(&locations.lists)?.clone();
            let at = dice.below(items_of(document, &list).len().max(1));
            Some(attempt(
                document.remove_item(&list.clone().then(Segment::Item(at))),
                move |after| {
                    let mut expected = items_of(&before, &list);
                    expected.remove(at);
                    // A per-item parameter that moves with the keys is not among the items.
                    assert_eq!(items_of(after, &list), expected);
                    assert_only_array_changed(&before, after, &list, &["list"], &|array, _| {
                        array.remove(at);
                    });
                },
            ))
        }
        14 => {
            let (call, entry) = dice.pick(&locations.calls)?.clone();
            let parameter = dice.pick(entry.parameters())?.name();
            Some(attempt(
                document.add_option(&call, parameter),
                move |after| {
                    let Some(Node::Call(held)) = node_at(after, &call) else {
                        panic!("a call");
                    };
                    assert!(held.argument(parameter).is_some());
                    assert_only_replaced(
                        &before,
                        after,
                        &call.clone().then(parameter_segment(parameter)),
                    );
                },
            ))
        }
        15 => {
            let (call, entry) = dice.pick(&locations.calls)?.clone();
            let parameter = dice.pick(entry.parameters())?.name();
            let location = call.then(parameter_segment(parameter));
            Some(attempt(document.clear_argument(&location), move |after| {
                assert!(value_at(after, &location).is_none());
                assert_only_cleared(&before, after, &location);
            }))
        }
        16 | 17 => {
            let location = dice.pick(&locations.values)?.clone();
            let value = [
                Value::Expression(Expression::hole()),
                Value::Expression(Expression::input("holidays")),
                Value::Columns(vec!["b".to_owned()]),
                Value::Boolean(Some(false)),
                Value::Integer(7),
            ][dice.below(5)]
            .clone();
            let given = value.clone();
            Some(attempt(
                document.set_argument(&location, value),
                move |after| {
                    assert_eq!(value_at(after, &location), Some(&given));
                    assert_only_replaced(&before, after, &location);
                },
            ))
        }
        18 | 19 => {
            let (call, entry) = dice.pick(&locations.calls)?.clone();
            let parameter = dice.pick(entry.parameters())?;
            let value = value_for(parameter)?;
            let location = call.then(parameter_segment(parameter.name()));
            let given = value.clone();
            Some(attempt(
                document.set_argument(&location, value),
                move |after| {
                    assert_eq!(value_at(after, &location), Some(&given));
                    assert_only_replaced(&before, after, &location);
                },
            ))
        }
        20 => {
            let (pairs, len) = dice.pick(&locations.pairs)?.clone();
            let at = dice.below(len + 1);
            let key = Value::Columns(vec!["b".to_owned()]);
            let value = Value::Expression(Expression::hole());
            let entry = (key.clone(), value.clone());
            Some(attempt(
                document.insert_pair(&pairs, at, key, value),
                move |after| {
                    let Some(Value::Pairs(held)) = value_at(after, &pairs) else {
                        panic!("pairs");
                    };
                    assert_eq!(held.len(), len + 1);
                    assert_eq!(held[at], entry);
                    assert_only_array_changed(
                        &before,
                        after,
                        &pairs,
                        &["pairs"],
                        &|array, theirs| {
                            array.insert(at, theirs[at].clone());
                        },
                    );
                },
            ))
        }
        21 => {
            let (pairs, len) = dice.pick(&locations.pairs)?.clone();
            let at = dice.below(len.max(1));
            let part = if dice.below(2) == 0 {
                Segment::Key(at)
            } else {
                Segment::Value(at)
            };
            Some(attempt(
                document.remove_pair(&pairs.clone().then(part)),
                move |after| {
                    let (Some(Value::Pairs(old)), Some(Value::Pairs(held))) =
                        (value_at(&before, &pairs), value_at(after, &pairs))
                    else {
                        panic!("pairs");
                    };
                    let mut expected = old.clone();
                    expected.remove(at);
                    assert_eq!(held, &expected);
                    assert_only_array_changed(&before, after, &pairs, &["pairs"], &|array, _| {
                        array.remove(at);
                    });
                },
            ))
        }
        _ => {
            let keyed: Vec<&(Location, &'static Entry)> = locations
                .calls
                .iter()
                .filter(|(_, entry)| {
                    entry
                        .parameters()
                        .iter()
                        .any(|parameter| matches!(parameter.shape(), Shape::PerItem(_)))
                })
                .collect();
            let (call, entry) = (*dice.pick(&keyed)?).clone();
            let parameter = entry
                .parameters()
                .iter()
                .find(|parameter| matches!(parameter.shape(), Shape::PerItem(_)))?;
            let item = dice.below(2);
            let boolean = dice.below(2) == 0;
            let name = parameter.name();
            Some(attempt(
                document.set_for_item(&call, name, item, Value::Boolean(Some(boolean))),
                move |after| {
                    let Some(Value::List(values)) =
                        value_at(after, &call.clone().then(parameter_segment(name)))
                    else {
                        panic!("a value for each item");
                    };
                    assert_eq!(values[item], Value::Boolean(Some(boolean)));
                    assert_only_replaced(
                        &before,
                        after,
                        &call.clone().then(parameter_segment(name)),
                    );
                },
            ))
        }
    }
}

/// One edit of a type chosen by `dice`, and which type it is.
fn some_edit(dice: &mut Dice, document: &Document) -> (usize, Option<Attempt>) {
    let kind = dice.below(KINDS);
    (kind, edit_of_kind(dice, document, kind))
}

fn parameter_segment(name: &str) -> Segment {
    Segment::Parameter(name.to_owned())
}

#[test]
fn every_document_a_run_of_chosen_edits_gives_reads_back_as_itself_and_is_what_the_edit_made() {
    let mut accepted = 0;
    let mut refused = 0;
    let mut accepted_of = [0_usize; KINDS];
    for seed in 1..=12_u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut document = Document::new(vec![]).expect("a document");
        for round in 0..200 {
            let (kind, made) = some_edit(&mut dice, &document);
            let Some(attempt) = made else {
                // No part to edit yet: begin with a step.
                let (columns, tables) = (columns(), tables());
                let frame = StepFrame {
                    schema: None,
                    columns: &columns,
                    tables: &tables,
                };
                document = document
                    .add_step(0, "LazyFrame.select", &frame)
                    .expect("a select");
                continue;
            };
            match attempt.result {
                Ok(edited) => {
                    assert_reads_back(&edited, &format!("seed {seed}, edit {round}"));
                    (attempt.effect)(&edited);
                    document = edited;
                    accepted += 1;
                    accepted_of[kind] += 1;
                }
                Err(_) => refused += 1,
            }
        }
    }
    assert!(
        accepted > 1_000,
        "{accepted} edits were made, {refused} refused"
    );
    // Every type of edit was made, and checked, at least a few times.
    assert!(
        accepted_of.iter().all(|made| *made >= 5),
        "edits made of each kind: {accepted_of:?}"
    );
}
