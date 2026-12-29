//! Why source text was not read as a document, and why a document was not written in the text
//! form.

use std::fmt;

use dageist_catalog::Reason;
use dageist_editor::document::DocumentRefusal;
use dageist_engine_contract::{DtypeError, Location};
use dageist_syntax::{Span, SyntaxProblem};

/// Source text that was not read as a document: where, and why.
#[derive(Debug)]
pub struct ReadError {
    span: Span,
    problem: Problem,
}

impl ReadError {
    pub(crate) const fn new(span: Span, problem: Problem) -> Self {
        Self { span, problem }
    }

    /// The span of the source text that is refused, by line and column.
    #[must_use]
    pub const fn span(&self) -> Span {
        self.span
    }

    /// Why it is refused.
    #[must_use]
    pub const fn problem(&self) -> &Problem {
        &self.problem
    }
}

impl fmt::Display for ReadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.span, self.problem)
    }
}

impl std::error::Error for ReadError {}

/// Why source text was not read as a document.
#[derive(Debug)]
pub enum Problem {
    /// The source text is not in the notation: see [`dageist_syntax::parse`].
    Syntax(SyntaxProblem),
    /// The steps do not start from `lf`, the connected table, from `pl.LazyFrame()`, an empty
    /// table, or from a reader such as `pl.scan_parquet(...)`.
    NotOnTheFrame,
    /// A function of tables, such as `pl.concat`, not given a list whose first item is `lf`,
    /// `pl.LazyFrame()` or a reader, or steps on one of them.
    NotTheFirstTable,
    /// `pl.LazyFrame` given arguments: a step document holds no data.
    FrameWithArguments,
    /// `pl.select` not given `eager=False`, without which Python gives a `DataFrame`.
    EagerSelect,
    /// A reader that has `glob`, given one other than `False`: it reads one file.
    ExpandedPath,
    /// A reader that has `glob`, given a path that holds `*`, `?` or `[` and not `glob=False`,
    /// without which Python reads the path as a pattern.
    PathIsAPattern,
    /// A reader that has no `glob`, given a path that holds `*`, `?` or `[` outside brackets of
    /// its own, which Python reads as a pattern.
    PathHoldsAPattern {
        /// The id of the reader entry.
        entry: &'static str,
    },
    /// A call after a writer, or a writer on the first table of a function of tables: a writer
    /// ends the query.
    AfterTheWriter {
        /// The id of the writer entry.
        entry: &'static str,
    },
    /// A step or a method named and not called, such as `lf.sort` or `.str` at the end.
    NotCalled,
    /// A call with no name before it, such as `abs(x)` or `f()()`.
    CallWithoutName,
    /// A name the catalogue has no entry for, as written: `lf.sorted`, `pl.colum`, `.str.lenght`.
    /// A method of a table that no name stands for is after its class: `LazyFrame.sorted`.
    UnknownName(String),
    /// A Python Polars item the catalogue leaves out, by its qualified name, with why.
    LeftOut {
        /// The item's qualified name, such as `Expr.map_elements`.
        id: &'static str,
        /// Why the catalogue has no entry for it.
        reason: Reason,
    },
    /// More positional arguments than the call takes.
    TooManyArguments {
        /// The entry called.
        entry: &'static str,
        /// How many positional arguments it takes.
        takes: usize,
    },
    /// A `*` or `**` where the call has no starred parameter for it, or before something that is
    /// not a list or a dict written out.
    Spread,
    /// A string where an expression goes. Python Polars takes it as a column name in some methods
    /// and as a literal in others, so the text form says which with `pl.col` or `pl.lit`.
    StringForAnExpression,
    /// `None` where an expression goes. Python Polars takes it as the parameter left out where the
    /// parameter defaults to `None`, and refuses it elsewhere, so the text form leaves the argument
    /// out or writes `pl.lit(None)`.
    NoneForAnExpression,
    /// A literal written alone where the body of a call goes, as `list.eval(1)`, which Python
    /// Polars refuses: the body of a call is an expression, which `pl.lit(1)` is.
    LiteralForABody,
    /// A literal followed by methods, such as `(1).abs()`, which Python calls on the Python `int`.
    MethodOfALiteral,
    /// An integer literal that no 64-bit integer holds, as written.
    IntegerOutOfRange(String),
    /// A name that stands for something else where an input would: `lf`, `pl`, `dg` or a Python
    /// keyword.
    ReservedName(String),
    /// What is written is not of the form the parameter holds.
    Form {
        /// What the parameter holds.
        expects: &'static str,
        /// What is written instead.
        found: &'static str,
    },
    /// A `# step:` comment where it names no step: anywhere but on the line before a step's dot,
    /// or before the `pl` of a function of tables, of `pl.select` or of a reader.
    MisplacedStepName,
    /// Two `# step:` comments for one step.
    TwoStepNames,
    /// A `# step:` comment with no name after it.
    EmptyStepName,
    /// A dtype the document cannot hold, or one written in no form of Python Polars.
    Dtype(DtypeError),
    /// What the engine's constructors refuse, which an edit in the step editor is refused for too:
    /// an argument the catalogue does not take, a call that is not valid in its context, a method
    /// of a `pl.when` expression out of its order, a step name given twice. The refusal's
    /// location is within the call, expression or document the constructor was making; the span
    /// says where in the source text.
    Refused(DocumentRefusal),
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(problem) => write!(formatter, "{problem}"),
            Self::NotOnTheFrame => formatter.write_str(
                "the steps start from `lf`, the connected table, from `pl.LazyFrame()`, an empty \
                 table, or from a reader such as `pl.scan_parquet(...)`",
            ),
            Self::NotTheFirstTable => formatter.write_str(
                "a function of tables takes a list whose first item is `lf`, `pl.LazyFrame()` or \
                 a reader, or steps on one of them",
            ),
            Self::FrameWithArguments => formatter
                .write_str("a step document holds no data: write `pl.LazyFrame()`, an empty table"),
            Self::EagerSelect => formatter.write_str(
                "`pl.select` gives a `DataFrame` unless it is given `eager=False`, and a step \
                 works on a `LazyFrame`. Write `pl.LazyFrame().select(...)`",
            ),
            Self::ExpandedPath => formatter.write_str(
                "A reader reads one file, by its path. Write `glob=False` or leave it out",
            ),
            Self::PathIsAPattern => formatter.write_str(
                "Python reads a path that holds `*`, `?` or `[` as a pattern, and a reader reads \
                 one file. Add `glob=False`",
            ),
            Self::PathHoldsAPattern { entry } => write!(
                formatter,
                "Python reads `*`, `?` and `[` in the path of `{entry}`, which has no `glob`, as \
                 a pattern, and a reader reads one file. Write `[*]`, `[?]` or `[[]` for a \
                 character of the file's name",
            ),
            Self::AfterTheWriter { entry } => write!(
                formatter,
                "`{entry}` writes the table of the query and ends it, so no call follows it. \
                 Move it to the end, or remove the calls after it"
            ),
            Self::NotCalled => formatter.write_str("a step or a method is called, with brackets"),
            Self::CallWithoutName => formatter
                .write_str("a call names what it calls: `pl.name(...)` or a method `.name(...)`"),
            Self::UnknownName(name) => write!(formatter, "the catalogue has no `{name}`"),
            Self::LeftOut { id, reason } => {
                write!(
                    formatter,
                    "the catalogue leaves out `{id}`: {}",
                    reason_words(*reason)
                )
            }
            Self::TooManyArguments { entry, takes } => write!(
                formatter,
                "{entry} takes {takes} argument{} by position",
                if *takes == 1 { "" } else { "s" }
            ),
            Self::Spread => formatter.write_str(
                "`*` stands only before a list for a starred parameter, and `**` only before a \
                 dict for a double-starred one",
            ),
            Self::StringForAnExpression => formatter.write_str(
                "a string in place of an expression is a column in some Polars methods and a \
                 literal in others. Write `pl.col(...)` or `pl.lit(...)`",
            ),
            Self::LiteralForABody => formatter.write_str(
                "a body, such as that of `list.eval`, is an expression and no literal written \
                 alone. Write `pl.lit(...)`",
            ),
            Self::NoneForAnExpression => formatter.write_str(
                "`None` where an expression goes is the argument left out in some Polars methods; \
                 leave it out, or write `pl.lit(None)`",
            ),
            Self::MethodOfALiteral => formatter.write_str(
                "a literal has no methods here; write `pl.lit(...)` as the root of the \
                 expression",
            ),
            Self::IntegerOutOfRange(written) => {
                write!(formatter, "{written} is beyond what an `Int64` holds")
            }
            Self::ReservedName(name) => write!(
                formatter,
                "`{name}` cannot name an input: it means something else in the source text"
            ),
            Self::Form { expects, found } => {
                write!(formatter, "{expects} goes here, not {found}")
            }
            Self::MisplacedStepName => formatter.write_str(
                "a `# step:` comment stands on the line before a step's dot, or before the `pl` \
                 of a function of tables or of `pl.select`",
            ),
            Self::TwoStepNames => formatter.write_str("the step is named twice"),
            Self::EmptyStepName => formatter.write_str("a `# step:` comment names no step"),
            Self::Dtype(error) => write!(formatter, "{error}"),
            Self::Refused(refusal) => write!(formatter, "{}", refusal.cause()),
        }
    }
}

/// The catalogue's reason for leaving an item out, in words.
const fn reason_words(reason: Reason) -> &'static str {
    match reason {
        Reason::Deprecated => "Polars deprecates it",
        Reason::TakesPythonFunction => "it takes a Python function, which a step cannot hold",
        Reason::PythonObject => "it needs an object that exists in Python alone",
        Reason::NeverOffered => {
            "it is no operation a step uses, or Python's syntax for one that has its own entry"
        }
        Reason::NotYetCatalogued => "it is not catalogued yet",
    }
}

/// A document that was not written in the text form: where, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteError {
    location: Location,
    problem: WriteProblem,
}

/// Why a document was not written in the text form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteProblem {
    /// An input or a table named by what the text form cannot hold as a bare name.
    Name(String),
    /// A function of tables, such as `concat`, given no `items`: the step is incomplete, and the
    /// text form has no way to leave the list out.
    NoItems,
}

impl WriteError {
    pub(crate) const fn new(location: Location, problem: WriteProblem) -> Self {
        Self { location, problem }
    }

    /// Where in the document the problem stands.
    #[must_use]
    pub const fn location(&self) -> &Location {
        &self.location
    }

    /// Why the document is not written.
    #[must_use]
    pub const fn problem(&self) -> &WriteProblem {
        &self.problem
    }
}

impl fmt::Display for WriteError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: ", self.location)?;
        match &self.problem {
            WriteProblem::Name(name) => write!(
                formatter,
                "the input `{name}` cannot be written bare: it is no Python name, or it is `lf`, \
                 `pl`, `dg` or a word of Python's own"
            ),
            WriteProblem::NoItems => formatter.write_str(
                "the step is given no `items`, the tables that it puts after its own table",
            ),
        }
    }
}

impl std::error::Error for WriteError {}
