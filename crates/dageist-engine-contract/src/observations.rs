//! Typed observations produced by an engine while running a document.

use std::fmt;
use std::sync::Arc;

use crate::{BuildError, Dtype, EngineError, FirstValues, Location, Refusal, StepId};

/// What an expression has, up to one of its methods.
#[derive(Debug, Clone)]
pub enum Resolution {
    /// A single column of this dtype.
    Dtype(Dtype),
    /// More than one column, as `col` of several names gives, with their
    /// dtypes.
    Several(Vec<Dtype>),
    /// A condition that still lacks its `then`, which has no dtype yet.
    Unfinished,
    /// An expression that begins with `element`, whose dtype is that of what
    /// the context that evaluates it supplies.
    NoContext,
    /// Polars refuses the expression up to here, with this reason.
    Refused(Arc<EngineError>),
}

/// The dtype of what an expression begins with, and of the expression after each of its methods.
#[derive(Debug, Clone)]
pub struct ExpressionDtypes {
    location: Location,
    root: Resolution,
    methods: Vec<Resolution>,
}

impl ExpressionDtypes {
    /// Records what the expression begins with, resolved, and the resolutions of its methods at one
    /// location.
    #[must_use]
    pub const fn new(location: Location, root: Resolution, methods: Vec<Resolution>) -> Self {
        Self {
            location,
            root,
            methods,
        }
    }

    /// Where the expression is: the step, then the way to the argument that
    /// holds it.
    #[must_use]
    pub const fn location(&self) -> &Location {
        &self.location
    }

    /// What the call the expression begins with has, alone.
    #[must_use]
    pub const fn root(&self) -> &Resolution {
        &self.root
    }

    /// What the expression has after each method, in order.
    #[must_use]
    pub fn methods(&self) -> &[Resolution] {
        &self.methods
    }
}

/// Why a step was refused.
#[derive(Debug)]
pub enum RunCause {
    /// The step names a table that is not connected.
    UnknownTable(String),
    /// An expression begins with an input that is not a connected value or
    /// list.
    UnknownInput(String),
    /// The catalogue could not build the call: an argument is missing, or
    /// Polars refused it.
    Build(BuildError),
    /// The tables of allowed combinations or a named rule do not let an entry stand where it does,
    /// as the walk found, such as `element` outside a pivot's aggregate or a call that the tables
    /// record Polars refusing. Polars was not asked: a step the walk refuses is not run. Polars
    /// decides what the tables cannot judge, as it builds.
    NotAllowed(Refusal),
    /// The engine rejected the step when it resolved the step's schema.
    SchemaResolution(Arc<EngineError>),
}

impl fmt::Display for RunCause {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTable(name) => write!(formatter, "there is no connected table {name:?}"),
            Self::UnknownInput(name) => {
                write!(formatter, "there is no connected value or list {name:?}")
            }
            Self::Build(error) => error.fmt(formatter),
            Self::NotAllowed(refusal) => refusal.fmt(formatter),
            Self::SchemaResolution(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for RunCause {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Build(error) => Some(error),
            Self::NotAllowed(refusal) => Some(refusal),
            Self::SchemaResolution(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}

/// A step that was refused, where in it, and why.
#[derive(Debug)]
pub struct StepRefusal {
    location: Location,
    cause: Box<RunCause>,
}

impl StepRefusal {
    /// Records a refusal at the location where it was observed.
    #[must_use]
    pub fn new(location: Location, cause: RunCause) -> Self {
        Self {
            location,
            cause: Box::new(cause),
        }
    }

    /// Where the refusal is: the step, then the way to the argument or the
    /// method of an expression.
    #[must_use]
    pub const fn location(&self) -> &Location {
        &self.location
    }

    /// Why. When Polars refused, its own error is the reason.
    #[must_use]
    pub fn cause(&self) -> &RunCause {
        &self.cause
    }
}

impl fmt::Display for StepRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.location, self.cause)
    }
}

impl std::error::Error for StepRefusal {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&*self.cause)
    }
}

/// How a step changed a column of the table it was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// The table the step gives has the column and the table it was given did
    /// not.
    Added,
    /// Both tables have the column, and the step wrote it or gave it another
    /// dtype.
    Replaced,
}

impl Change {
    /// Every kind of change.
    pub const ALL: [Self; 2] = [Self::Added, Self::Replaced];
}

/// A column a step added or replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnChange {
    name: String,
    change: Change,
}

impl ColumnChange {
    /// Holds the name and nature of a column change reported by the engine.
    #[must_use]
    pub const fn new(name: String, change: Change) -> Self {
        Self { name, change }
    }

    /// The column's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// How the step changed it.
    #[must_use]
    pub const fn change(&self) -> Change {
        self.change
    }
}

/// The first values of one column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnValues {
    name: String,
    values: FirstValues,
}

impl ColumnValues {
    /// Holds the first displayed values of a named column.
    #[must_use]
    pub const fn new(name: String, values: FirstValues) -> Self {
        Self { name, values }
    }

    /// The column's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its first values, as strings.
    #[must_use]
    pub const fn values(&self) -> &FirstValues {
        &self.values
    }
}

/// The rows a step received and kept when it was executed on the working window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counted {
    received: usize,
    kept: usize,
    first: Vec<ColumnValues>,
}

impl Counted {
    /// Records the row counts and first values observed for one step.
    #[must_use]
    pub const fn new(received: usize, kept: usize, first: Vec<ColumnValues>) -> Self {
        Self {
            received,
            kept,
            first,
        }
    }

    /// How many rows the step was given.
    #[must_use]
    pub const fn received(&self) -> usize {
        self.received
    }

    /// How many rows the step gave.
    #[must_use]
    pub const fn kept(&self) -> usize {
        self.kept
    }

    /// The first values of each column the step added or replaced, in the order
    /// of the table it gives.
    #[must_use]
    pub fn first(&self) -> &[ColumnValues] {
        &self.first
    }
}

/// What executing a step on the rows of the working window came to.
#[derive(Debug, Clone)]
pub enum StepRows {
    /// The step was not executed on rows: the execution read no data, or a step before it
    /// was refused or incomplete, or the step was itself refused or incomplete.
    NotCounted,
    /// Polars accepts the step, which was not executed on the rows because the step `failed` before
    /// it, which Polars accepted and could not collect on them, as [`StepRows::Failed`] says.
    NotReached {
        /// The first step that failed on the rows.
        failed: StepId,
    },
    /// The step was executed on the rows.
    Counted(Counted),
    /// Polars accepted the step, and could not collect its rows.
    Failed(Arc<EngineError>),
}
