//! Why an edit of a document is refused, and where.

use std::fmt;

use dageist_catalog::KindName;
use dageist_engine_contract::{EngineError, Refusal};

use super::super::error::{Cause, DocumentRefusal, Location, Segment};
use dageist_engine_contract::{StepId, Value};

/// An edit that was refused, the `Location` it was made at and why. The document the
/// edit was made on is unchanged.
#[derive(Debug)]
pub struct EditError(Box<Failed>);

#[derive(Debug)]
struct Failed {
    location: Location,
    problem: EditProblem,
}

impl EditError {
    pub(super) fn new(location: Location, problem: EditProblem) -> Self {
        Self(Box::new(Failed { location, problem }))
    }

    /// The error for a part of a document the model refused, at the `Location` the
    /// refusal gives.
    pub(super) fn of_refusal(refusal: DocumentRefusal) -> Self {
        let (location, cause) = refusal.into_parts();
        Self::new(location, EditProblem::Refused(cause))
    }

    /// Where the edit was refused: the `Location` it names, or the part of it where
    /// the way down into the document failed, or the argument the model
    /// refused.
    #[must_use]
    pub fn location(&self) -> &Location {
        &self.0.location
    }

    /// Why it was refused.
    #[must_use]
    pub fn problem(&self) -> &EditProblem {
        &self.0.problem
    }
}

impl fmt::Display for EditError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.0.location, self.0.problem)
    }
}

impl std::error::Error for EditError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0.problem)
    }
}

/// Why an edit was refused.
#[derive(Debug)]
pub enum EditProblem {
    /// The `Location` names a step the document does not have: its number is beyond
    /// the last step, or the `Location` is in no step.
    NoStep {
        /// How many steps the document has.
        steps: usize,
    },
    /// The `Location` names a step by an identifier the step at its number does not
    /// have, so the `Location` is out of date: the document changed since it was
    /// made. A `Location` is not out of date to the check where the step now at its
    /// number has the same identifier, or where it names no identifier; see
    /// [`Document`](super::super::Document) for what it does not guard against.
    StepChanged {
        /// The identifier of the step that is there now.
        found: StepId,
    },
    /// No part is at the `Location`: a parameter that is not given, or an item,
    /// entry or method out of bounds.
    Absent,
    /// The last segment of the `Location` names a part that what is there does not
    /// have, such as an item of an argument that is not a list.
    DoesNotFit {
        /// What is there.
        found: Thing,
    },
    /// The `Location` names another type of part than the edit works on, such as a
    /// parameter where the edit needs a method.
    WrongLocation {
        /// What the edit needs.
        needs: Wanted,
        /// What the `Location` names.
        found: Thing,
    },
    /// A parameter that does not hold a value for each item of another, where
    /// the edit sets the value for an item.
    NotPerItem,
    /// A parameter that holds a value for each item of another, and has no
    /// default to give the items that have no value of their own.
    NoDefault,
    /// An index out of bounds of what the edit puts something into, or moves
    /// something within.
    OutOfBounds {
        /// The position that was asked for.
        index: usize,
        /// How many there are.
        length: usize,
    },
    /// An identifier that is no entry of the catalogue.
    UnknownEntry(String),
    /// An entry that can begin a step but cannot be added as one:
    /// the engine holds no initial settings for a new step of it.
    NotAStep {
        /// The entry's identifier.
        entry: &'static str,
    },
    /// A function that takes no expression that another expression could be the first value of:
    /// it cannot wrap an expression.
    TakesNoExpression {
        /// The entry's identifier.
        entry: &'static str,
    },
    /// An expression that is no group of conditions where an edit needs one: a group is a call of
    /// `polars.any_horizontal` or `polars.all_horizontal` and no method after it, or an entry that
    /// cannot make one.
    NotAGroup {
        /// The entry's identifier, or `None` for an expression whose root is no call.
        entry: Option<&'static str>,
    },
    /// An expression that is no condition where an edit needs one: the root of a condition is
    /// `polars.when`.
    NotACondition {
        /// The entry's identifier of its root call, or `None` where its root is no
        /// call.
        entry: Option<&'static str>,
    },
    /// A parameter that cannot be added as an option, because Polars refuses
    /// every value it could be set to beside the options already set.
    CannotAdd(Refusal),
    /// A parameter whose initial value is no value the document can hold, such as
    /// a string still to be entered: give it its value with `set_argument`.
    NeedsValue {
        /// The parameter, by Python's name.
        parameter: &'static str,
    },
    /// The model refuses what the edit would make, as it refuses it when it
    /// reads it: arguments of the wrong type, an unknown parameter, methods out
    /// of order, a repeated step identifier, a step nested too deep. The
    /// error's `Location` is where.
    Refused(Cause),
    /// The engine could not answer a question needed to make the edit.
    Engine(EngineError),
}

impl fmt::Display for EditProblem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoStep { steps } => {
                write!(
                    formatter,
                    "no step at the index given: the step document has {steps} steps"
                )
            }
            Self::StepChanged { found } => write!(
                formatter,
                "the step at the index given is now {:?}: the location is out of date",
                found.as_str()
            ),
            Self::Absent => {
                formatter.write_str("no argument, item or method is at the location given")
            }
            Self::DoesNotFit { found } => {
                write!(formatter, "{found} has no part at the location given")
            }
            Self::WrongLocation { needs, found } => {
                write!(
                    formatter,
                    "the edit needs {needs} at the location, not {found}"
                )
            }
            Self::NotPerItem => {
                formatter.write_str("the parameter does not take one value per item of another")
            }
            Self::NoDefault => {
                formatter.write_str("the parameter has no default for the items it is not set for")
            }
            Self::OutOfBounds { index, length } => {
                write!(
                    formatter,
                    "index {index} is out of bounds for length {length}"
                )
            }
            Self::UnknownEntry(entry) => write!(formatter, "the catalogue has no entry `{entry}`"),
            Self::NotAStep { entry } => write!(formatter, "`{entry}` is not a step entry"),
            Self::TakesNoExpression { entry } => {
                write!(
                    formatter,
                    "`{entry}` takes no expression to pass the expression to"
                )
            }
            // Raised for an entry given to make a group, and for an item that is to be ungrouped
            // or swapped: the words are true of both.
            Self::NotAGroup { entry: Some(entry) } => {
                write!(
                    formatter,
                    "a group of predicates is a `polars.any_horizontal` or \
                     `polars.all_horizontal` call with no methods after it; the group given is \
                     of `{entry}`"
                )
            }
            Self::NotAGroup { entry: None } => formatter.write_str(
                "a group of predicates is a `polars.any_horizontal` or `polars.all_horizontal` \
                 call with no methods after it; the item given is not a call",
            ),
            Self::NotACondition { entry: Some(entry) } => {
                write!(
                    formatter,
                    "an expression whose root is `{entry}` is not a `polars.when` condition"
                )
            }
            Self::NotACondition { entry: None } => {
                formatter.write_str("an expression with no root is not a `polars.when` condition")
            }
            Self::CannotAdd(refusal) => write!(formatter, "{}", refusal.reason()),
            Self::NeedsValue { parameter } => {
                write!(
                    formatter,
                    "`{parameter}` has no starting value: set its argument"
                )
            }
            Self::Refused(cause) => cause.fmt(formatter),
            Self::Engine(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for EditProblem {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Refused(cause) => Some(cause),
            Self::Engine(error) => Some(error),
            _ => None,
        }
    }
}

/// What a value is the argument of a parameter holds, for an error that names
/// what was there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    /// An expression: [`Value::Expression`].
    Expression,
    /// Names of input columns.
    Columns,
    /// The name of a field of a `Struct`.
    Field,
    /// An integer.
    Integer,
    /// A float.
    Float,
    /// A string.
    String,
    /// A Boolean.
    Boolean,
    /// One word of a closed set.
    Choice,
    /// A dtype.
    Dtype,
    /// A duration.
    Duration,
    /// A pattern.
    Pattern,
    /// A time zone.
    TimeZone,
    /// A table.
    Table,
    /// A path.
    Path,
    /// Key and value entries.
    Pairs,
    /// An ordered list.
    List,
    /// Python's `None`.
    PythonNone,
}

impl ValueKind {
    /// The type of `value`.
    #[must_use]
    pub const fn of(value: &Value) -> Self {
        match value {
            Value::Expression(_) => Self::Expression,
            Value::Columns(_) => Self::Columns,
            Value::Field(_) => Self::Field,
            Value::Integer(_) => Self::Integer,
            Value::Float(_) => Self::Float,
            Value::String(_) => Self::String,
            Value::Boolean(_) => Self::Boolean,
            Value::Choice(_) => Self::Choice,
            Value::Dtype(_) => Self::Dtype,
            Value::Duration(_) => Self::Duration,
            Value::Pattern(_) => Self::Pattern,
            Value::TimeZone(_) => Self::TimeZone,
            Value::Table(_) => Self::Table,
            Value::Path(_) => Self::Path,
            Value::Pairs(_) => Self::Pairs,
            Value::List(_) => Self::List,
            Value::None => Self::PythonNone,
        }
    }

    const fn words(self) -> &'static str {
        match self {
            Self::Expression => KindName::Expression,
            Self::Columns => KindName::ColumnNames,
            Self::Field => KindName::FieldName,
            Self::Integer => KindName::Integer,
            Self::Float => KindName::Float,
            Self::String => KindName::String,
            Self::Boolean => KindName::Boolean,
            Self::Choice => KindName::Choice,
            Self::Dtype => KindName::Dtype,
            Self::Duration => KindName::DurationString,
            Self::Pattern => KindName::RegularExpression,
            Self::TimeZone => KindName::TimeZone,
            Self::Table => KindName::Table,
            Self::Path => KindName::Path,
            Self::Pairs => KindName::Dict,
            Self::List => KindName::List,
            Self::PythonNone => KindName::PythonNone,
        }
        .name()
    }
}

/// What a `Location` names, for an error that says what was there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Thing {
    /// A step: the `Location` has no way into it.
    Step,
    /// The start of the query, which no edit of the steps reaches.
    Start,
    /// The writer of the query, which no edit of the steps reaches.
    Writer,
    /// A call: the step's own, or the root or a method of an expression.
    Call,
    /// The argument of a parameter.
    Parameter,
    /// An item of a list.
    Item,
    /// The key of an entry of pairs.
    Key,
    /// The value of an entry of pairs.
    PairValue,
    /// The root of an expression.
    Root,
    /// A method of an expression, or a call after the call that groups.
    Method,
    /// An expression whose root is no call: a hole, or a connected input.
    ExpressionWithoutCall,
    /// An argument, or a part of one, of this type.
    Value(ValueKind),
}

impl Thing {
    /// What the last segment of a way names.
    #[must_use]
    pub const fn of_segment(segment: &Segment) -> Self {
        match segment {
            Segment::Start => Self::Start,
            Segment::Writer => Self::Writer,
            Segment::Parameter(_) => Self::Parameter,
            Segment::Item(_) => Self::Item,
            Segment::Key(_) => Self::Key,
            Segment::Value(_) => Self::PairValue,
            Segment::Root => Self::Root,
            Segment::Method(_) => Self::Method,
        }
    }

    /// What `value` is, as a part a `Location` names.
    pub(super) const fn of_value(value: &Value) -> Self {
        Self::Value(ValueKind::of(value))
    }
}

impl fmt::Display for Thing {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Step => "a step",
            Self::Start => "the start of the query",
            Self::Writer => "the writer of the query",
            Self::Call => "a function or method",
            Self::Parameter => "a parameter",
            Self::Item => "an item of a list",
            Self::Key => "a key of a dict",
            Self::PairValue => "a value of a dict",
            Self::Root => "the root of an expression",
            Self::Method => "a method of an expression",
            Self::ExpressionWithoutCall => "an expression with no root function",
            Self::Value(kind) => kind.words(),
        })
    }
}

/// What an edit needs the `Location` it is made at to name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    /// A call: the step's own, or the root or a method of an expression.
    Call,
    /// The argument of a parameter, or a part of one: an item, or the key or
    /// value of an entry.
    Argument,
    /// A parameter, whose argument is given or taken away.
    Parameter,
    /// An item of a list.
    Item,
    /// The key or the value of an entry of pairs.
    PairPart,
    /// A method of an expression.
    Method,
    /// A call after the call that groups.
    GroupCall,
    /// An expression.
    Expression,
    /// A list.
    List,
    /// Pairs.
    Pairs,
    /// A part inside a step, which a step has no way to.
    PartOfStep,
}

impl fmt::Display for Wanted {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Call => "a function or method",
            Self::Argument => "an argument, or an item, key or value of one",
            Self::Parameter => "a parameter",
            Self::Item => "an item of a list",
            Self::PairPart => "a key or value of a dict",
            Self::Method => "a method of an expression",
            Self::GroupCall => "a method after the call that groups",
            Self::Expression => KindName::Expression.name(),
            Self::List => KindName::List.name(),
            Self::Pairs => KindName::Dict.name(),
            Self::PartOfStep => "an argument or method of a step",
        })
    }
}
