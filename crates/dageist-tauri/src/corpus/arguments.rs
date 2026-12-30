//! What a call is given besides the method or function itself: the values of the parameters it
//! must be given, and the expressions that stand where an argument is still to be picked, chosen
//! so that the tables allow the call at its insertion point.

use dageist_catalog::allowed::{Inner, Outer, Representative};
use dageist_catalog::{Body, BodyGives, Kind, Parameter, ParameterDefault, Shape, ValueType};
use dageist_editor::allowed::{self, Literal};
use dageist_editor::document::Document;
use dageist_editor::document::{checked_call, checked_expression, column_root, literal_expression};
use dageist_engine_contract::DocumentDtype;
use dageist_engine_contract::polars::DurationUse;
use dageist_engine_contract::{Call, Location, Root, Segment, TimeZonePolicy, Value};

use super::documents::{
    call_at, column, column_name, element, element_is_not_null, element_last, entry, hole,
};
use super::source::{OTHER, column_of, report};

/// The value that stands for one argument of `kind`, as a document holds it.
pub(super) fn sample(kind: Kind, outer: Outer) -> Value {
    match kind {
        Kind::Expression(_) => column(&column_name(outer, Representative::Int64)),
        Kind::Column => Value::Columns(vec![column_of(Representative::Int64)]),
        Kind::Field => Value::Field("x".to_owned()),
        Kind::Value(ValueType::Integer | ValueType::Any | ValueType::AnyOrList) => {
            Value::Integer(1)
        }
        Kind::Value(ValueType::Float) => Value::Float(1.5),
        Kind::Value(ValueType::String) => Value::String("a".to_owned()),
        Kind::Value(ValueType::Date) => Value::String("2026-03-02".to_owned()),
        Kind::Boolean => Value::Boolean(Some(true)),
        Kind::Choice(words) => {
            Value::Choice((*words.first().expect("a choice has a word")).to_owned())
        }
        Kind::Dtype => {
            Value::Dtype(DocumentDtype::parse("Int64", TimeZonePolicy::Validate).expect("a dtype"))
        }
        Kind::Duration => Value::Duration("1d".to_owned()),
        Kind::Pattern => Value::Pattern("a+".to_owned()),
        Kind::TimeZone => Value::TimeZone(Some("UTC".to_owned())),
        Kind::Table => Value::Table(OTHER.to_owned()),
        Kind::Path => Value::Path("a.csv".to_owned()),
        Kind::Held(_) => panic!("a held parameter takes no argument"),
        Kind::Pairs(key, value) => Value::Pairs(vec![(sample(*key, outer), sample(*value, outer))]),
        Kind::ColumnDtypes => Value::Pairs(vec![(
            sample(Kind::Column, outer),
            sample(Kind::Dtype, outer),
        )]),
    }
}

/// The argument for `parameter`, one of its kind, in the shape it holds them.
pub(super) fn sample_for(parameter: &Parameter, outer: Outer) -> Value {
    // A body reads the elements of what the call follows, which no column of the table is, the
    // predicate of `list.filter` is a `Boolean` of them and the body of `cumulative_eval` is a
    // scalar.
    if parameter.body().is_some_and(Body::is_over_elements) {
        return match parameter.body_gives() {
            BodyGives::Filtered => element_is_not_null(),
            BodyGives::ValuePerPrefix => element_last(),
            _ => element(),
        };
    }
    // A head, slice or tail of an `Array` with `as_array` set panics in Polars where a row holds
    // no array, as every row of the tables does: the forms that give an `Array` are held to
    // Polars by the grids of the lists, and the corpus sets `as_array=False`, which gives a `List`.
    if parameter.name() == "as_array" {
        return Value::Boolean(Some(false));
    }
    // A window over the sample's index column, an `Int64`, takes a length in integers of it.
    if matches!(
        parameter.duration_string(),
        Some(
            DurationUse::RollingPeriod
                | DurationUse::RollingOffset
                | DurationUse::DynamicEvery { .. }
                | DurationUse::DynamicPeriod
                | DurationUse::DynamicOffset
        )
    ) {
        return Value::Duration("2i".to_owned());
    }
    // A path of JSON that Polars can compile, which it refuses to build the method of without.
    if parameter.name() == "json_path" {
        return Value::String("$.a".to_owned());
    }
    // The new names of the two fields of the struct the tables measure, or of a list's first two
    // elements.
    if parameter.kind() == Kind::Value(ValueType::String)
        && parameter.shape() == Shape::Many
        && matches!(parameter.name(), "names" | "fields")
    {
        return Value::List(vec![
            Value::String("a".to_owned()),
            Value::String("b".to_owned()),
        ]);
    }
    // The labels of the bins of a binning method, `False` for the index of each.
    if parameter.name() == "labels" && parameter.kind() == Kind::Value(ValueType::AnyOrList) {
        return Value::Boolean(Some(false));
    }
    let one = sample(parameter.kind(), outer);
    match parameter.shape() {
        Shape::One => one,
        Shape::Many | Shape::PerItem(_) => Value::List(vec![one]),
    }
}

/// Whether `value` is an expression still to be picked, or a list of them.
fn is_unpicked(value: &Value) -> bool {
    match value {
        Value::Expression(expression) => {
            matches!(expression.root(), Root::Hole) && expression.methods().is_empty()
        }
        Value::List(items) => !items.is_empty() && items.iter().all(is_unpicked),
        _ => false,
    }
}

/// Whether `parameter` must be given to the call.
fn must_be_given(parameter: &Parameter) -> bool {
    parameter.default() == ParameterDefault::Required || parameter.is_needed()
}

/// The document with each parameter of the call at `location` that it must be given and that is no
/// expression given a value of its kind, and a window given the key it needs. A parameter that is
/// an expression is a hole, which [`settle`] fills.
pub(super) fn with_required(document: &Document, location: &Location, outer: Outer) -> Document {
    let call = call_at(document, location);
    let mut document = document.clone();
    for parameter in entry(call.entry_id()).parameters() {
        // A body left to be picked is given the elements here, for a column or a literal, which
        // fill the other expressions, would make it read the table or be a constant.
        let picked = call.argument(parameter.name()).is_some_and(|value| {
            !parameter.body().is_some_and(Body::is_over_elements) || !is_unpicked(value)
        });
        if !must_be_given(parameter) || picked {
            continue;
        }
        let value = if parameter.body().is_none() && matches!(parameter.kind(), Kind::Expression(_))
        {
            let one = hole();
            if parameter.shape() == Shape::One {
                one
            } else {
                Value::List(vec![one])
            }
        } else if call.entry_id() == "Expr.cat.to" && parameter.name() == "dtype" {
            // `cat.to` gives a `Categorical` or an `Enum`, and refuses any other dtype.
            Value::Dtype(
                DocumentDtype::parse("Categorical", TimeZonePolicy::Validate).expect("a dtype"),
            )
        } else if call.entry_id() == "Expr.str.strptime" && parameter.name() == "dtype" {
            // `strptime` makes a `Date`, a `Datetime` or a `Time`, and refuses any other dtype.
            Value::Dtype(DocumentDtype::parse("Date", TimeZonePolicy::Validate).expect("a dtype"))
        } else {
            sample_for(parameter, outer)
        };
        document = give(&document, location, parameter.name(), value);
    }
    // A window needs at least one key: what to group by, or what to order by.
    if call.entry_id() == "Expr.over"
        && call.argument("partition_by").is_none()
        && call.argument("order_by").is_none()
    {
        document = give(
            &document,
            location,
            "partition_by",
            Value::List(vec![hole()]),
        );
    }
    document
}

/// The document with `value` given for `parameter` of the call at `location`.
pub(super) fn give(
    document: &Document,
    location: &Location,
    parameter: &str,
    value: Value,
) -> Document {
    document
        .set_argument(
            &location
                .clone()
                .then(Segment::Parameter(parameter.to_owned())),
            value,
        )
        .unwrap_or_else(|error| panic!("{parameter} is not given at {location:?}: {error}"))
}

/// What an argument still to be picked is given, in the order the choices are tried.
#[derive(Debug, Clone, Copy)]
enum Fill {
    /// A column of a class the tables allow for the parameter after the value the call follows.
    Argument,
    /// A literal: the same integer, float or string on every row.
    Literal(&'static Literal),
    /// A column of a class.
    Column(Representative),
    /// The first value of a column of a class, which is a scalar.
    First(Representative),
}

const INTEGER: Literal = Literal::Integer(1);
const FLOAT: Literal = Literal::Float(0.5);

fn fills() -> Vec<Fill> {
    // `Literal::String` owns its string, so it is written where it is used.
    vec![
        Fill::Argument,
        Fill::Literal(&INTEGER),
        Fill::Literal(&FLOAT),
        Fill::Column(Representative::Int64),
        Fill::Column(Representative::Float64),
        Fill::Column(Representative::String),
        Fill::Column(Representative::Boolean),
        Fill::Column(Representative::Date),
        Fill::Column(Representative::Datetime),
        Fill::Column(Representative::Duration),
        Fill::Column(Representative::Time),
        Fill::First(Representative::Int64),
        Fill::First(Representative::Float64),
        Fill::First(Representative::String),
        Fill::First(Representative::Boolean),
        Fill::First(Representative::Date),
        Fill::First(Representative::Datetime),
        Fill::First(Representative::Duration),
        Fill::First(Representative::Time),
    ]
}

/// The first class the tables allow for `parameter` of `call` after a value of `receiver`. For
/// `is_in` it is a list, none where the tables allow none, for a collection of the receiver's own
/// dtype is a form that Polars has deprecated.
fn allowed_class(
    call: &Call,
    parameter: &Parameter,
    receiver: Representative,
) -> Option<Representative> {
    let classes: Vec<Representative> = dageist_catalog::allowed::argument_dtypes(
        entry(call.entry_id()),
        parameter.name(),
        receiver,
    )
    .into_iter()
    .filter(|(_, outcome)| matches!(outcome, dageist_catalog::allowed::Outcome::Allowed(_)))
    .map(|(class, _)| class)
    .collect();
    if call.entry_id() == "Expr.is_in" {
        let own = Inner::of_class(receiver).map(Representative::List);
        return classes
            .iter()
            .copied()
            .find(|class| Some(*class) == own)
            .or_else(|| {
                classes
                    .iter()
                    .copied()
                    .find(|class| matches!(class, Representative::List(_)))
            });
    }
    classes.first().copied()
}

/// The value `fill` makes for the argument `parameter` of `call`, which follows `receiver`.
fn value_of(
    fill: Fill,
    call: &Call,
    parameter: &Parameter,
    receiver: Option<Representative>,
    outer: Outer,
) -> Value {
    let one = match fill {
        Fill::Argument => {
            let class = receiver
                .and_then(|receiver| allowed_class(call, parameter, receiver))
                .unwrap_or(Representative::Int64);
            column(&column_name(outer, class))
        }
        Fill::Literal(literal) => {
            Value::Expression(literal_expression(literal).expect("a literal"))
        }
        Fill::Column(class) => column(&column_name(outer, class)),
        Fill::First(class) => {
            let root = column_root(column_name(outer, class)).expect("a column");
            let first = checked_call(entry("Expr.first"), []).expect("a call of first");
            Value::Expression(checked_expression(root, vec![first]).expect("an expression"))
        }
    };
    if parameter.shape() == Shape::One {
        one
    } else {
        Value::List(vec![one])
    }
}

/// The expression parameters of the call at `location` that are still to be picked.
fn unpicked(document: &Document, location: &Location) -> Vec<&'static Parameter> {
    let call = call_at(document, location);
    entry(call.entry_id())
        .parameters()
        .iter()
        .filter(|parameter| matches!(parameter.kind(), Kind::Expression(_)))
        .filter(|parameter| call.argument(parameter.name()).is_some_and(is_unpicked))
        .collect()
}

/// Whether the engine's walk says the call numbered `index` of the expression at `expression`
/// may stand where it does, counting the expression's root call as the first.
fn is_allowed(document: &Document, expression: &Location, index: usize) -> bool {
    let reported = report(document);
    reported
        .steps()
        .first()
        .into_iter()
        .flat_map(|step| step.walk().expressions())
        .filter(|walked| {
            walked.location().step_index() == expression.step_index()
                && walked.location().path() == expression.path()
        })
        .find_map(|walked| {
            walked
                .calls()
                .get(index)
                .and_then(dageist_editor::document::WalkedCall::verdict)
                .map(allowed::Verdict::is_allowed)
        })
        .unwrap_or(false)
}

/// The document with the arguments of the call at `location` that are still to be picked given
/// expressions that the walk allows the call with, where some are. The call is the `index`th of
/// the expression at `expression`, counting its root call as the first. `receiver` is the class of
/// the value it follows.
pub(super) fn settle(
    document: &Document,
    expression: &Location,
    index: usize,
    location: &Location,
    receiver: Option<Representative>,
    outer: Outer,
) -> Document {
    let parameters = unpicked(document, location);
    if parameters.is_empty() {
        return document.clone();
    }
    let mut first: Option<Document> = None;
    // A collection of the receiver's own dtype is the form of `is_in` that Polars has deprecated,
    // so the only argument tried is a list.
    let is_in = call_at(document, location).entry_id() == "Expr.is_in";
    let tried = if is_in { vec![Fill::Argument] } else { fills() };
    if is_in
        && receiver
            .and_then(|receiver| {
                let call = call_at(document, location);
                allowed_class(call, parameters.first()?, receiver)
            })
            .is_none()
    {
        return document.clone();
    }
    for fill in tried {
        let mut filled = document.clone();
        for parameter in &parameters {
            let call = call_at(&filled, location);
            let value = value_of(fill, call, parameter, receiver, outer);
            filled = give(&filled, location, parameter.name(), value);
        }
        if is_allowed(&filled, expression, index) {
            return filled;
        }
        first.get_or_insert(filled);
    }
    first.expect("a fill was tried")
}
