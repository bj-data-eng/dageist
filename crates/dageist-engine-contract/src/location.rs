//! Step identities and locations in a document.

use std::fmt;

/// The identifier of a step: its name in the document, which no other step
/// has.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StepId(String);

/// A step identifier with no characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmptyStepId;

impl fmt::Display for EmptyStepId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a step needs an identifier")
    }
}

impl std::error::Error for EmptyStepId {}

impl StepId {
    /// The identifier `string`.
    ///
    /// # Errors
    ///
    /// When `string` is empty.
    pub fn new(string: impl Into<String>) -> Result<Self, EmptyStepId> {
        let string = string.into();
        if string.is_empty() {
            Err(EmptyStepId)
        } else {
            Ok(Self(string))
        }
    }

    /// The identifier as a string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for StepId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// One step of the way from a step to the thing inside it, or from the document to its start or
/// its writer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    /// The start of the query, which gives the table of the first step. A way that begins with
    /// it stands in no step.
    Start,
    /// The writer of the query, which writes the table of the last step. A way that begins with
    /// it stands in no step.
    Writer,
    /// The argument for a parameter, by Python's name for it.
    Parameter(String),
    /// An item of a list.
    Item(usize),
    /// The key of an entry of pairs.
    Key(usize),
    /// The value of an entry of pairs.
    Value(usize),
    /// The root of an expression.
    Root,
    /// A method of an expression, counted from the first after its root, or a method
    /// of a step that groups, counted from the first after the call that begins the step. A way
    /// that begins with it, in a location of a step, goes into that method, and one that begins
    /// with anything else goes into the step's own call.
    Method(usize),
}

/// A location in a document: a step, then the way down through its arguments, or the start or the
/// writer of the query.
///
/// The way is as long as it needs to be: `named_exprs`, the value of its
/// first pair, the third method of that expression, the argument `other` of that
/// method, and so on into the expressions arguments hold.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Location {
    index: Option<usize>,
    step: Option<StepId>,
    path: Vec<Segment>,
}

impl Location {
    /// The location of a step, given where it is in the document and, if it has
    /// been read, its identifier.
    #[must_use]
    pub const fn of_step(index: usize, step: Option<StepId>) -> Self {
        Self {
            index: Some(index),
            step,
            path: Vec::new(),
        }
    }

    /// The location of the start of the query.
    #[must_use]
    pub fn of_start() -> Self {
        Self::default().then(Segment::Start)
    }

    /// Whether the location is the start of the query or a thing inside it.
    #[must_use]
    pub fn is_of_start(&self) -> bool {
        self.index.is_none() && self.path.first() == Some(&Segment::Start)
    }

    /// The location of the writer of the query.
    #[must_use]
    pub fn of_writer() -> Self {
        Self::default().then(Segment::Writer)
    }

    /// Whether the location is the writer of the query or a thing inside it.
    #[must_use]
    pub fn is_of_writer(&self) -> bool {
        self.index.is_none() && self.path.first() == Some(&Segment::Writer)
    }

    /// Where the step is in the document, counted from zero. `None` for a
    /// location in the document outside its steps.
    #[must_use]
    pub const fn step_index(&self) -> Option<usize> {
        self.index
    }

    /// The identifier of the step, when it has one.
    #[must_use]
    pub const fn step_id(&self) -> Option<&StepId> {
        self.step.as_ref()
    }

    /// The way from the step to the thing, outermost first.
    #[must_use]
    pub fn path(&self) -> &[Segment] {
        &self.path
    }

    /// This location, one segment further in.
    #[must_use]
    pub fn then(mut self, segment: Segment) -> Self {
        self.path.push(segment);
        self
    }

    /// This location inside a step.
    #[must_use]
    pub fn in_step(mut self, index: usize, step: Option<StepId>) -> Self {
        self.index = Some(index);
        self.step = step;
        self
    }

    /// This location under `segment`: `segment` is where the way now begins.
    #[must_use]
    pub fn under(mut self, segment: Segment) -> Self {
        self.path.insert(0, segment);
        self
    }

    /// This location under the way `path`.
    #[must_use]
    pub fn under_all(mut self, mut path: Vec<Segment>) -> Self {
        path.append(&mut self.path);
        self.path = path;
        self
    }
}

impl fmt::Display for Location {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.step, self.index) {
            (Some(id), _) => write!(formatter, "step {:?}", id.as_str())?,
            (None, Some(index)) => write!(formatter, "step number {}", index.saturating_add(1))?,
            (None, None) if self.is_of_start() || self.is_of_writer() => {}
            (None, None) => formatter.write_str("the document")?,
        }
        for (at, segment) in self.path.iter().enumerate() {
            match segment {
                Segment::Start => {
                    if self.step.is_some() || self.index.is_some() || at > 0 {
                        formatter.write_str(", ")?;
                    }
                    formatter.write_str("the start")?;
                }
                Segment::Writer => {
                    if self.step.is_some() || self.index.is_some() || at > 0 {
                        formatter.write_str(", ")?;
                    }
                    formatter.write_str("the writer")?;
                }
                Segment::Parameter(name) => write!(formatter, ", {name}")?,
                Segment::Item(item) => write!(formatter, " item {}", item.saturating_add(1))?,
                Segment::Key(entry) => write!(formatter, " entry {} key", entry.saturating_add(1))?,
                Segment::Value(entry) => {
                    write!(formatter, " entry {} value", entry.saturating_add(1))?
                }
                Segment::Root => formatter.write_str(", the root")?,
                Segment::Method(method) => {
                    write!(formatter, ", method {}", method.saturating_add(1))?
                }
            }
        }
        Ok(())
    }
}
