//! Making documents by the engine's own edits, as the editor makes them: a step with a position
//! that holds an expression, the root of an expression and its methods, and the roots of the
//! arguments of a method.

use dageist_catalog::Shape as ParameterShape;
use dageist_catalog::allowed::{Context, ContextPosition, Nested, Outer, Representative};
use dageist_editor::allowed::InsertionPoint;
use dageist_editor::document::{Document, Step};
use dageist_editor::document::{checked_call, checked_expression, column_expression, column_root};
use dageist_engine_contract::RequestContext;
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{Call, Expression, Location, Root, Segment, StepId, Value};

use super::arguments::{settle, with_required};
use super::source::{ON_COLUMNS, OTHER, column_of, right_column_of};

/// A document with one location that holds an expression still to be picked.
#[derive(Debug, Clone)]
pub(super) struct Hosted {
    pub document: Document,
    /// Where the expression is.
    pub at: Location,
}

/// The entry `id` of the catalogue.
pub(super) fn entry(id: &str) -> &'static dageist_catalog::Entry {
    dageist_catalog::entry(id).unwrap_or_else(|| panic!("the catalogue has no entry {id}"))
}

/// The call of `id` given `given`.
pub(super) fn call(id: &str, given: Vec<(&str, Value)>) -> Call {
    checked_call(entry(id), given).unwrap_or_else(|refusal| {
        panic!("the corpus built a call of {id} the document refuses: {refusal}")
    })
}

/// The expression that reads the column `name`, as an argument.
pub(super) fn column(name: &str) -> Value {
    Value::Expression(column_expression(name).expect("a column"))
}

/// The body of a call that takes each element as it is, as an argument.
pub(super) fn element() -> Value {
    Value::Expression(
        checked_expression(Root::Call(call("polars.element", Vec::new())), Vec::new())
            .expect("the element"),
    )
}

/// The predicate that holds for each element that is not a null, as an argument.
pub(super) fn element_is_not_null() -> Value {
    Value::Expression(
        checked_expression(
            Root::Call(call("polars.element", Vec::new())),
            vec![call("Expr.is_not_null", Vec::new())],
        )
        .expect("a test of the element"),
    )
}

/// The last value of each prefix of the elements, a scalar, as an argument.
pub(super) fn element_last() -> Value {
    Value::Expression(
        checked_expression(
            Root::Call(call("polars.element", Vec::new())),
            vec![call("Expr.last", Vec::new())],
        )
        .expect("the last element"),
    )
}

/// An expression still to be picked, as an argument.
pub(super) fn hole() -> Value {
    Value::Expression(Expression::hole())
}

/// The name a step of `id` has in the document: the entry's own name.
fn step_id(id: &str) -> StepId {
    let name = id.rsplit('.').next().unwrap_or(id);
    StepId::new(name).expect("an identifier")
}

/// A document of one step that makes `id` with `given`.
pub(super) fn one_step(id: &str, given: Vec<(&str, Value)>) -> Document {
    let step = Step::new(step_id(id), call(id, given)).expect("a step of a lazy frame");
    Document::new(vec![step]).expect("one step")
}

/// The location of the only step of a document made by [`one_step`], of `id`.
pub(super) fn the_step(id: &str) -> Location {
    Location::of_step(0, Some(step_id(id)))
}

/// What the corpus reads a column of `class` by in `outer`: a join's right keys read the other
/// table.
pub(super) fn column_name(outer: Outer, class: Representative) -> String {
    if outer == Outer::JoinRight {
        right_column_of(class)
    } else {
        column_of(class)
    }
}

/// The document that holds an expression still to be picked in the position `outer` of a step.
/// `values` is the class of the column a pivot groups, which is what its aggregate is given.
pub(super) fn host(outer: Outer, values: Representative) -> Hosted {
    let string = column_of(Representative::String);
    let integer = column_of(Representative::Int64);
    let one = |name: &str| Value::List(vec![column(name)]);
    match outer {
        Outer::Select => hosted_in_list("LazyFrame.select", "exprs", vec![]),
        Outer::Filter => hosted_in_list("LazyFrame.filter", "predicates", vec![]),
        Outer::Sort => hosted_in_list("LazyFrame.sort", "by", vec![]),
        Outer::JoinLeft => hosted_in_list(
            "LazyFrame.join",
            "left_on",
            vec![
                ("other", Value::Table(OTHER.to_owned())),
                ("right_on", one(&right_column_of(Representative::String))),
            ],
        ),
        Outer::JoinRight => hosted_in_list(
            "LazyFrame.join",
            "right_on",
            vec![
                ("other", Value::Table(OTHER.to_owned())),
                ("left_on", one(&string)),
            ],
        ),
        Outer::GroupKey => {
            let document = added_group();
            let at = the_step("LazyFrame.group_by")
                .then(Segment::Parameter("by".to_owned()))
                .then(Segment::Item(0));
            Hosted { document, at }
        }
        Outer::Aggregate => {
            let document = added_group();
            let at = the_step("LazyFrame.group_by")
                .then(Segment::Method(0))
                .then(Segment::Parameter("named_aggs".to_owned()))
                .then(Segment::Value(0));
            Hosted { document, at }
        }
        Outer::Having => {
            let added = added_group();
            let step = the_step("LazyFrame.group_by");
            let document = added
                .insert_group_call(&step, 0, "LazyGroupBy.having")
                .unwrap_or_else(|error| panic!("having is not added: {error}"));
            let predicates = step
                .then(Segment::Method(0))
                .then(Segment::Parameter("predicates".to_owned()));
            let document = document
                .set_argument(&predicates, Value::List(vec![hole()]))
                .unwrap_or_else(|error| panic!("the predicate is not given: {error}"));
            Hosted {
                document,
                at: predicates.then(Segment::Item(0)),
            }
        }
        Outer::PivotAggregate => {
            let given = vec![
                ("on", Value::Columns(vec![string])),
                ("on_columns", Value::Table(ON_COLUMNS.to_owned())),
                ("index", Value::Columns(vec![integer])),
                ("values", Value::Columns(vec![column_of(values)])),
                ("aggregate_function", hole()),
            ];
            let document = one_step("LazyFrame.pivot", given);
            let at = the_step("LazyFrame.pivot")
                .then(Segment::Parameter("aggregate_function".to_owned()));
            Hosted { document, at }
        }
    }
}

/// The document with a step that groups as the editor adds it: a key and an aggregate, each still
/// to be picked.
fn added_group() -> Document {
    super::steps::added("LazyFrame.group_by")
}

/// A step `id` whose parameter `parameter` is a list of one expression still to be picked, given
/// `others` as well.
fn hosted_in_list(id: &str, parameter: &str, others: Vec<(&str, Value)>) -> Hosted {
    let mut given = others;
    given.push((parameter, Value::List(vec![hole()])));
    let document = one_step(id, given);
    let at = the_step(id)
        .then(Segment::Parameter(parameter.to_owned()))
        .then(Segment::Item(0));
    Hosted { document, at }
}

/// The document that holds an expression still to be picked in `context`: in the position of a
/// step it stands in, and inside the method or the condition of another expression where the
/// context has a nested position.
pub(super) fn host_in(context: Context, values: Representative) -> Hosted {
    let outer = host(context.outer(), values);
    let Some(nested) = context.nested() else {
        return outer;
    };
    // The root of the expression that holds the nested one is that of the outer position.
    let base = root_for(context.outer(), values);
    let Hosted { document, at } = outer;
    match nested {
        Nested::PartitionBy | Nested::OrderBy => {
            let request = RequestContext::within(std::time::Duration::from_secs(60));
            let questions =
                QuestionContext::new(crate::test_support::fixture_engine().as_ref(), &request);
            let (id, parameter) = nested.step_and_parameter();
            let document = with_root(&document, &at, &base);
            let document = document
                .insert_method(&at, 0, id, None, questions)
                .unwrap_or_else(|error| panic!("{context}: over is not added: {error}"));
            let method = at.clone().then(Segment::Method(0));
            let parameter_location = method.then(Segment::Parameter(parameter.to_owned()));
            let shape = entry(id)
                .parameters()
                .iter()
                .find(|held| held.name() == parameter)
                .map(dageist_catalog::Parameter::shape)
                .expect("over has the parameter");
            let (document, inside) = if shape == ParameterShape::Many {
                (
                    document
                        .set_argument(&parameter_location, Value::List(vec![hole()]))
                        .unwrap_or_else(|error| panic!("{context}: {error}")),
                    parameter_location.then(Segment::Item(0)),
                )
            } else {
                (
                    document
                        .set_argument(&parameter_location, hole())
                        .unwrap_or_else(|error| panic!("{context}: {error}")),
                    parameter_location,
                )
            };
            Hosted {
                document,
                at: inside,
            }
        }
        Nested::ConditionPredicate => {
            let document = document
                .set_root_function(&at, "polars.when")
                .unwrap_or_else(|error| panic!("{context}: when does not start: {error}"));
            let inside = at
                .then(Segment::Root)
                .then(Segment::Parameter("predicates".to_owned()))
                .then(Segment::Item(0));
            let document = document
                .set_argument(&inside, hole())
                .unwrap_or_else(|error| panic!("{context}: {error}"));
            Hosted {
                document,
                at: inside,
            }
        }
        Nested::ConditionValue => {
            let document = document
                .set_root_function(&at, "polars.when")
                .unwrap_or_else(|error| panic!("{context}: when does not start: {error}"));
            let inside = at
                .then(Segment::Method(0))
                .then(Segment::Parameter("statement".to_owned()));
            Hosted {
                document,
                at: inside,
            }
        }
    }
}

/// The root of an expression.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum CorpusRoot {
    /// A column of the table in `outer`.
    Column(Outer, Representative),
    /// A root function, by its entry.
    Function(&'static str),
}

/// The root of an expression that holds another in `outer`: `element` in a pivot's aggregate, and
/// the column of `class` elsewhere.
fn root_for(outer: Outer, class: Representative) -> CorpusRoot {
    if outer == Outer::PivotAggregate {
        CorpusRoot::Function("polars.element")
    } else {
        CorpusRoot::Column(outer, class)
    }
}

/// The root of an expression of the class `class` in `outer`.
pub(super) fn root_of(outer: Outer, class: Representative) -> CorpusRoot {
    root_for(outer, class)
}

/// The document with `root` as the root of the expression at `at`. A root function is given what it
/// must be given.
pub(super) fn with_root(document: &Document, at: &Location, root: &CorpusRoot) -> Document {
    match root {
        CorpusRoot::Column(outer, class) => document
            .set_root(
                at,
                column_root(column_name(*outer, *class)).expect("a column"),
            )
            .unwrap_or_else(|error| panic!("a column is not the root of the expression: {error}")),
        CorpusRoot::Function(id) => {
            let rooted = document
                .set_root_function(at, id)
                .unwrap_or_else(|error| panic!("{id} is not the root of the expression: {error}"));
            let call = at.clone().then(Segment::Root);
            // The outer position of the expression is where the arguments of its root call stand.
            let outer = context_of(&rooted, at.step_index().unwrap_or_default(), at.path())
                .map_or(Outer::Select, |context| context.outer());
            let given = with_required(&rooted, &call, outer);
            settle(&given, at, 0, &call, None, outer)
        }
    }
}

/// The call a way through `step` starts from, and the way inside it: the call of a step that groups
/// that the way's first segment names as a `Method`, or the step's own.
fn entry_of<'a, 'b>(
    step: &'a dageist_editor::document::Step,
    way: &'b [Segment],
) -> Option<(&'a Call, &'b [Segment])> {
    match way.split_first() {
        Some((Segment::Method(at), rest)) => Some((step.methods().get(*at)?, rest)),
        _ => Some((step.call(), way)),
    }
}

/// What a location in `document` holds.
pub(super) enum Held<'a> {
    Call(&'a Call),
    Value(&'a Value),
}

/// What `held` holds one segment further in, or `None` where it holds nothing there.
fn descend<'a>(held: Held<'a>, segment: &Segment) -> Option<Held<'a>> {
    Some(match (held, segment) {
        (Held::Call(call), Segment::Parameter(name)) => Held::Value(call.argument(name)?),
        (Held::Value(Value::List(items)), Segment::Item(at)) => Held::Value(items.get(*at)?),
        (Held::Value(Value::Pairs(entries)), Segment::Key(at)) => Held::Value(&entries.get(*at)?.0),
        (Held::Value(Value::Pairs(entries)), Segment::Value(at)) => {
            Held::Value(&entries.get(*at)?.1)
        }
        (Held::Value(Value::Expression(expression)), Segment::Root) => match expression.root() {
            Root::Call(call) => Held::Call(call),
            Root::Input(_) | Root::Hole => return None,
        },
        (Held::Value(Value::Expression(expression)), Segment::Method(at)) => {
            Held::Call(expression.methods().get(*at)?)
        }
        _ => return None,
    })
}

/// What `location` of `document` holds, or `None` where it holds nothing.
pub(super) fn held_at<'a>(document: &'a Document, location: &Location) -> Option<Held<'a>> {
    let step = document.steps().get(location.step_index()?)?;
    let (call, way) = entry_of(step, location.path())?;
    way.iter().try_fold(Held::Call(call), descend)
}

/// The call at `location` of `document`.
pub(super) fn call_at<'a>(document: &'a Document, location: &Location) -> &'a Call {
    match held_at(document, location) {
        Some(Held::Call(call)) => call,
        _ => panic!("{location:?} is no call"),
    }
}

/// The document with the method `id` added as the `at`th method of the expression at `expression`,
/// at its insertion point at `insertion_point`, given what it must be given, and each argument of
/// it that is still to be picked given what the walk allows it with.
pub(super) fn with_method(
    document: &Document,
    expression: &Location,
    at: usize,
    id: &str,
    insertion_point: &InsertionPoint,
    receiver: Representative,
) -> Document {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let questions = QuestionContext::new(crate::test_support::fixture_engine().as_ref(), &request);
    let added = document
        .insert_method(expression, at, id, Some(insertion_point), questions)
        .unwrap_or_else(|error| panic!("{id} is not added at {insertion_point:?}: {error}"));
    let method = expression.clone().then(Segment::Method(at));
    let outer = insertion_point.context().outer();
    let given = with_required(&added, &method, outer);
    settle(&given, expression, at + 1, &method, Some(receiver), outer)
}

/// The context of the expression that holds `hole`, which is a way through the step at `step`:
/// the named positions the way passes through, outermost first.
pub(super) fn context_of(document: &Document, step: usize, way: &[Segment]) -> Option<Context> {
    let mut positions: Vec<ContextPosition> = Vec::new();
    let (call, way) = entry_of(document.steps().get(step)?, way)?;
    let mut held = Held::Call(call);
    for segment in way {
        if let (Held::Call(call), Segment::Parameter(name)) = (&held, segment)
            && let Some(position) = ContextPosition::of_parameter(call.entry_id(), name)
        {
            positions.push(position);
        }
        held = descend(held, segment)?;
    }
    Context::from_context_positions(&positions)
}

/// The document with every hole left in it filled, so that the report is of a step with no
/// argument still to be picked: a column of the class the position of the hole takes. A position
/// that needs a `Boolean` is given one, the root of a pivot's aggregate is `element`.
pub(super) fn filled(document: &Document) -> Document {
    let mut document = document.clone();
    loop {
        let Some((index, path)) = document
            .steps()
            .iter()
            .enumerate()
            .find_map(|(index, step)| step.first_hole().map(|path| (index, path)))
        else {
            return document;
        };
        let step = &document.steps()[index];
        // The location of the expression is the way without its last segment, `Root`.
        let way = &path[..path.len() - 1];
        let expression = way.iter().fold(
            Location::of_step(index, Some(step.id().clone())),
            |location, segment| location.then(segment.clone()),
        );
        let context = context_of(&document, index, way);
        let root = match context {
            Some(context) if context.outer() == Outer::PivotAggregate => {
                CorpusRoot::Function("polars.element")
            }
            Some(context) => {
                let wants_boolean = context.nested() == Some(Nested::ConditionPredicate)
                    || (context.outer() == Outer::Filter && context.nested().is_none());
                let class = if wants_boolean {
                    Representative::Boolean
                } else {
                    Representative::Int64
                };
                CorpusRoot::Column(context.outer(), class)
            }
            None => CorpusRoot::Column(Outer::Select, Representative::Int64),
        };
        document = with_root(&document, &expression, &root);
    }
}
