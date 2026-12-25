//! Where in a document something is, and why a document is refused.

use std::fmt;

use dageist_catalog::Applies;
use dageist_engine_contract::{BuildError, StepId};

use super::json::SyntaxError;
use dageist_engine_contract::DtypeError;

pub(crate) use dageist_engine_contract::{Location, Segment};

pub use dageist_catalog::call::CallPosition;

/// Why a document, or a part of one, is refused.
#[derive(Debug)]
pub enum Cause {
    /// A value of another JSON type than the document has there.
    Shape {
        /// What the value is for, such as `steps` or `an argument`.
        what: &'static str,
        /// What is wanted, such as `an object`.
        expected: &'static str,
        /// What is there, such as `a string`.
        found: &'static str,
    },
    /// A field that must be there is not.
    MissingField(&'static str),
    /// A field the document does not define.
    UnknownField(String),
    /// A version of the document this engine does not read, as written.
    UnsupportedVersion(String),
    /// A name that is no entry of the catalogue.
    UnknownEntry(String),
    /// An entry in a position it cannot stand.
    WrongPosition {
        /// The entry's identifier.
        entry: &'static str,
        /// What the entry applies to.
        applies: Applies,
        /// Where it was put.
        position: CallPosition,
    },
    /// An argument of a type the document does not have.
    UnknownArgument(String),
    /// An argument that is not an object of one key.
    ArgumentKeys(usize),
    /// A start that is not an object of one key.
    StartKeys(usize),
    /// A start the document does not have.
    UnknownStart(String),
    /// An entry of pairs that is not a key and a value.
    PairSize(usize),
    /// A dtype that cannot be read.
    Dtype(DtypeError),
    /// The catalogue refuses the arguments of the call.
    Arguments(BuildError),
    /// A float that is not finite.
    NotFinite,
    /// A method of a `pl.when` expression that cannot follow what comes before it.
    OutOfOrder {
        /// The method's entry.
        entry: &'static str,
        /// What the method needs before it, such as `then`.
        needs: &'static str,
        /// What is before it, such as `an expression`.
        found: &'static str,
    },
    /// A step that groups and stops before a call finishes the grouping.
    UnfinishedGrouping {
        /// What the step has reached, such as `` `having` ``.
        found: &'static str,
    },
    /// An expression that ends where a condition still lacks its `then`.
    UnfinishedCondition {
        /// What the condition is waiting for, such as `then`.
        needs: &'static str,
    },
    /// A step with an empty identifier.
    EmptyStepId,
    /// A step identifier used twice.
    DuplicateStep(StepId),
    /// A step whose JSON would nest arrays and objects deeper than
    /// [`MAX_NESTING`](super::MAX_NESTING) allows.
    TooDeep,
}

impl fmt::Display for Cause {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shape {
                what,
                expected,
                found,
            } => write!(formatter, "{what} must be {expected}, not {found}"),
            Self::MissingField(field) => write!(formatter, "required key {field:?} is missing"),
            Self::UnknownField(field) => write!(formatter, "unknown key {field:?}"),
            Self::UnsupportedVersion(version) => write!(
                formatter,
                "step document version {version} is not supported; write version {}",
                super::VERSION
            ),
            Self::UnknownEntry(entry) => write!(formatter, "the catalogue has no entry `{entry}`"),
            Self::WrongPosition {
                entry, position, ..
            } => write!(formatter, "`{entry}` cannot be {}", position.name()),
            Self::UnknownArgument(kind) => write!(formatter, "unknown argument kind {kind:?}"),
            Self::ArgumentKeys(count) => write!(
                formatter,
                "an argument is a JSON object of one key, not of {count} keys"
            ),
            Self::StartKeys(count) => write!(
                formatter,
                "`start` is a JSON object of one key, not of {count} keys"
            ),
            Self::UnknownStart(kind) => write!(
                formatter,
                "unknown start {kind:?}: write `\"empty\": {{}}` or `\"reader\"`, or leave \
                 `start` out to start from the connected table"
            ),
            Self::PairSize(size) => {
                write!(
                    formatter,
                    "an entry of a dict is a key and a value, not {size} items"
                )
            }
            Self::Dtype(error) => error.fmt(formatter),
            Self::Arguments(error) => error.fmt(formatter),
            Self::NotFinite => formatter.write_str("a float must be finite, not NaN or infinite"),
            Self::OutOfOrder {
                entry,
                needs,
                found,
            } => write!(formatter, "`{entry}` must follow {needs}, not {found}"),
            Self::UnfinishedCondition { needs } => {
                write!(formatter, "the condition is missing its `{needs}`")
            }
            Self::UnfinishedGrouping { found } => write!(
                formatter,
                "the step ends at {found}: finish the grouping with `agg`, an aggregation such as \
                 `len` or `sum`, `head` or `tail`"
            ),
            Self::EmptyStepId => formatter.write_str("the `id` of a step must not be empty"),
            Self::TooDeep => write!(
                formatter,
                "the step nests JSON arrays and objects deeper than {} levels",
                super::MAX_NESTING
            ),
            Self::DuplicateStep(id) => {
                write!(
                    formatter,
                    "the step `id` {:?} is used more than once",
                    id.as_str()
                )
            }
        }
    }
}

impl std::error::Error for Cause {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Dtype(error) => Some(error),
            Self::Arguments(error) => Some(error),
            _ => None,
        }
    }
}

/// A part of a document that was refused, and where it is.
#[derive(Debug)]
pub struct DocumentRefusal(Box<Refused>);

#[derive(Debug)]
struct Refused {
    location: Location,
    cause: Cause,
}

impl DocumentRefusal {
    pub(super) fn new(cause: Cause) -> Self {
        Self::at(Location::default(), cause)
    }

    pub(super) fn at(location: Location, cause: Cause) -> Self {
        Self(Box::new(Refused { location, cause }))
    }

    /// Where it is.
    #[must_use]
    pub fn location(&self) -> &Location {
        &self.0.location
    }

    /// Why it was refused.
    #[must_use]
    pub fn cause(&self) -> &Cause {
        &self.0.cause
    }

    pub(super) fn under(mut self, segment: Segment) -> Self {
        self.0.location = std::mem::take(&mut self.0.location).under(segment);
        self
    }

    /// The `Location` and the cause, by value.
    pub(super) fn into_parts(self) -> (Location, Cause) {
        let Refused { location, cause } = *self.0;
        (location, cause)
    }

    pub(super) fn under_all(mut self, path: Vec<Segment>) -> Self {
        self.0.location = std::mem::take(&mut self.0.location).under_all(path);
        self
    }

    pub(super) fn in_step(mut self, index: usize, step: Option<StepId>) -> Self {
        self.0.location = std::mem::take(&mut self.0.location).in_step(index, step);
        self
    }
}

impl fmt::Display for DocumentRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.0.location, self.0.cause)
    }
}

impl std::error::Error for DocumentRefusal {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0.cause)
    }
}

/// Why source text could not be read as a document.
#[derive(Debug)]
pub enum ReadError {
    /// The source text is not JSON by RFC 8259, repeats a key, or nests arrays and
    /// objects deeper than [`MAX_NESTING`](super::MAX_NESTING).
    Syntax(SyntaxError),
    /// The JSON is not a document the engine reads.
    Refused(DocumentRefusal),
}

impl fmt::Display for ReadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => {
                write!(formatter, "the step document is not valid JSON: {error}")
            }
            Self::Refused(refusal) => refusal.fmt(formatter),
        }
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Syntax(error) => Some(error),
            Self::Refused(refusal) => Some(refusal),
        }
    }
}

impl From<DocumentRefusal> for ReadError {
    fn from(refusal: DocumentRefusal) -> Self {
        Self::Refused(refusal)
    }
}
