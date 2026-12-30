//! Reading source text as a step document, through the constructors the step editor's edits use.

use std::str::FromStr;

use dageist_catalog::{
    Applies, Body, Entry, EntryKind, Kind, LaterForm, ListItems, Parameter, Shape, ValueType,
    Variadic,
};
use dageist_editor::allowed::Literal as EditorLiteral;
use dageist_editor::document::{
    Document, DocumentRefusal, Reader, Start, Step, Writer, checked_call, checked_expression,
    value_from_literal,
};
use dageist_engine_contract::{
    Call, DocumentDtype, Dtype, EnumCategories, Expression, NamedArgument, Root, Segment, StepId,
    TimeZonePolicy, Value,
};
use dageist_syntax::{
    Argument, ArgumentKind, Comment, Expr, ExprKind, Literal, LiteralValue, Span, Trailed, Trailer,
};

use crate::error::{Problem, ReadError};
use crate::names::{self, DAGEIST, FRAME, LAZY_FRAME, Owner, POLARS, SELECT};
use crate::spans::{self, CallSpans, ExpressionSpans, Parts, ValueSpans};

/// Reads `text` as a step document, strictly.
///
/// The source text is a sequence of method calls on the table of the start: `lf`, the connected
/// table, `pl.LazyFrame()`, an empty table, or a reader such as `pl.scan_parquet("a.parquet")`.
/// `pl.select(..., eager=False)` is `pl.LazyFrame().select(...)`. A writer such as
/// `.sink_parquet("out.parquet")` is the last call of the text, and ends the query. A path of a
/// reader that holds `*`, `?` or `[`
/// is given `glob=False`, without which Python reads it as a pattern, and a reader that has no
/// `glob`, such as `pl.scan_ndjson`, writes each of these characters in brackets, as `[*]`. Each
/// call after the start is a step, a method of `LazyFrame`. A
/// step that puts `lf` together with other tables, `pl.concat([lf, other])`, stands around the
/// steps before it, which its first item holds. Every name resolves to an entry of the catalogue,
/// every argument to a parameter of it, as Python binds them, and every value is read as its
/// parameter's `Kind` takes it; the document is then made with the constructors an edit in the step
/// editor uses, so that what they refuse, the source text is refused for. See the crate's
/// documentation for the text form.
///
/// The time zones of dtypes are read under `policy`, which is the one the engine that runs the
/// document resolves them under.
///
/// # Errors
///
/// When the source text is not in the notation, names what the catalogue lacks or leaves out,
/// gives an argument the catalogue refuses, or puts a call in a context where it is not valid. The
/// error has the span of the part of the source text refused, and the reason.
pub fn read(text: &str, policy: TimeZonePolicy) -> Result<Document, ReadError> {
    let source = dageist_syntax::parse(text)
        .map_err(|error| ReadError::new(error.span(), Problem::Syntax(error.problem().clone())))?;
    let mut comments = StepComments::new(&source.comments);
    let chain = Chain::of(&source.expression, 0, &mut comments)?;
    comments.all_claimed()?;
    let mut made = Vec::new();
    let writer = chain.steps(&mut made, policy)?;
    // The reader is named with the steps, before them, since no step may have its name.
    let reader = chain.reader(policy)?;
    // The writer is named with them too, after them.
    let stems: Vec<&str> = reader
        .iter()
        .map(|reader| names::stem(names::entry_of(&reader.call)))
        .chain(
            made.iter()
                .map(|made: &Made| names::stem(names::entry_of(made.step.call()))),
        )
        .chain(
            writer
                .iter()
                .map(|writer| names::stem(names::entry_of(&writer.call))),
        )
        .collect();
    let given: Vec<Option<&str>> = reader
        .iter()
        .map(|reader| reader.given.as_ref())
        .chain(made.iter().map(|made| made.given.as_ref()))
        .chain(writer.iter().map(|writer| writer.given.as_ref()))
        .map(|given| given.map(|(name, _)| name.as_str()))
        .collect();
    let mut chosen = names::default_names(&stems, &given).into_iter();
    let start = match reader {
        Some(reader) => {
            let name = chosen.next().unwrap_or_default();
            let id = StepId::new(name)
                .map_err(|_| ReadError::new(reader.named_at, Problem::EmptyStepName))?;
            Start::Reader(
                Reader::new(id, reader.call)
                    .map_err(|refusal| refused(reader.named_at, refusal))?,
            )
        }
        None => chain.start(),
    };
    let mut steps = Vec::with_capacity(made.len());
    for (made, name) in made.iter().zip(&mut chosen) {
        let id = StepId::new(name)
            .map_err(|_| ReadError::new(Span::default(), Problem::EmptyStepName))?;
        let step = Step::with_methods(id, made.step.call().clone(), made.step.methods().to_vec())
            .map_err(|refusal| refused(Span::default(), refusal))?;
        steps.push(step);
    }
    let refused_step = |refusal: DocumentRefusal| {
        let span = refusal
            .location()
            .step_index()
            .and_then(|at| {
                made.get(at)
                    .map(|made| made.given.as_ref().map_or(made.named_at, |(_, span)| *span))
            })
            .unwrap_or_default();
        refused(span, refusal)
    };
    let document = Document::new(steps).map_err(refused_step)?;
    let document = document.with_start(start).map_err(refused_step)?;
    let Some(writer) = writer else {
        return Ok(document);
    };
    let span = writer
        .given
        .as_ref()
        .map_or(writer.named_at, |(_, span)| *span);
    let id = StepId::new(chosen.next().unwrap_or_default())
        .map_err(|_| ReadError::new(span, Problem::EmptyStepName))?;
    let writer = Writer::new(id, writer.call).map_err(|refusal| refused(span, refusal))?;
    document
        .with_writer(Some(writer))
        .map_err(|refusal| refused(span, refusal))
}

/// A step as it is read, with the name a `# step:` comment gives it and where its own name
/// stands.
struct Made {
    step: Step,
    given: Option<(String, Span)>,
    named_at: Span,
}

/// The reader of a start as it is read, with the name a `# step:` comment gives it and where its
/// own name stands.
struct MadeReader {
    call: Call,
    given: Option<(String, Span)>,
    named_at: Span,
}

/// The writer at the end of a query as it is read, with the name a `# step:` comment gives it and
/// where its own name stands.
struct MadeWriter {
    call: Call,
    given: Option<(String, Span)>,
    named_at: Span,
}

/// Steps on a table: what they start from, and the calls after it.
struct Chain<'a> {
    head: Head<'a>,
    groups: Vec<Group<'a>>,
}

/// What the calls of a chain stand on.
enum Head<'a> {
    /// `lf`, the connected table.
    Connected,
    /// `pl.LazyFrame()`, an empty table.
    Empty,
    /// `pl.select(..., eager=False)`, a select on an empty table.
    Select(Box<Selected<'a>>),
    /// A reader of a file, such as `pl.scan_parquet(...)`.
    Reader(Box<ReaderHead<'a>>),
    /// A function of tables around the steps on its first table.
    OfTables(Box<OfTables<'a>>),
}

/// A reader of a file, such as `pl.scan_parquet(...)`: the start of the query.
struct ReaderHead<'a> {
    entry: &'static Entry,
    function: Group<'a>,
    /// The arguments of the call without `glob`.
    arguments: Vec<Argument>,
    /// Whether the call is given `glob=False`, which a reader whose entry has no `glob` never
    /// is.
    literal_path: bool,
    /// The name a `# step:` comment before `pl`, or before the dot of the reader, gives it, with
    /// the comment's span.
    given: Option<(String, Span)>,
}

/// `pl.select(..., eager=False)`: the step `select` on an empty table.
struct Selected<'a> {
    function: Group<'a>,
    /// The arguments of the call without `eager`.
    arguments: Vec<Argument>,
    /// The name a `# step:` comment before `pl`, or before the dot of `select`, gives the step,
    /// with the comment's span.
    given: Option<(String, Span)>,
}

/// A function of tables, such as `pl.concat([lf.sort(...), other])`: the chain that is its first
/// table, and the call with its other arguments.
struct OfTables<'a> {
    first: Chain<'a>,
    function: Group<'a>,
    /// The arguments of the call, with the first table left out of its list.
    arguments: Vec<Argument>,
    /// The name a `# step:` comment before `pl` gives the step, with the comment's span.
    given: Option<(String, Span)>,
}

impl<'a> Chain<'a> {
    /// The chain that `written` is. A `# step:` comment before the `pl` of a function of tables
    /// or of `pl.select` stands after `start`, the offset of what holds `written`, and names that
    /// step.
    fn of(
        written: &'a Expr,
        start: usize,
        comments: &mut StepComments<'a>,
    ) -> Result<Self, ReadError> {
        let (head, trailers): (&Expr, &[Trailer]) = match &written.kind {
            ExprKind::Trailed(trailed) => (&trailed.head, &trailed.trailers),
            _ => (written, &[]),
        };
        let off_the_frame = || ReadError::new(head.span, Problem::NotOnTheFrame);
        match &head.kind {
            ExprKind::Name(name) if name == FRAME => Ok(Self {
                head: Head::Connected,
                groups: groups(trailers)?,
            }),
            ExprKind::Name(name) if name == POLARS => {
                let mut groups = groups(trailers)?;
                if groups.is_empty() {
                    return Err(off_the_frame());
                }
                let function = groups.remove(0);
                let path = function.path();
                if path == LAZY_FRAME {
                    empty_frame(&function)?;
                    return Ok(Self {
                        head: Head::Empty,
                        groups,
                    });
                }
                if path == SELECT {
                    let given = head_name(&function, start, head.span, comments)?;
                    let arguments = without_eager(&function)?;
                    return Ok(Self {
                        head: Head::Select(Box::new(Selected {
                            function,
                            arguments,
                            given,
                        })),
                        groups,
                    });
                }
                let resolved = names::resolve(Owner::Function("polars"), &path).ok();
                if let Some(entry) = resolved.filter(|entry| entry.applies() == Applies::Reader) {
                    let given = head_name(&function, start, head.span, comments)?;
                    let (arguments, literal_path) = if takes_glob(entry) {
                        without_glob(&function)?
                    } else {
                        (function.called()?.0.to_vec(), false)
                    };
                    return Ok(Self {
                        head: Head::Reader(Box::new(ReaderHead {
                            entry,
                            function,
                            arguments,
                            literal_path,
                            given,
                        })),
                        groups,
                    });
                }
                if !resolved.is_some_and(names::is_of_tables) {
                    return Err(off_the_frame());
                }
                let of_tables = OfTables::of(function, start, head.span, comments)?;
                Ok(Self {
                    head: Head::OfTables(Box::new(of_tables)),
                    groups,
                })
            }
            _ => Err(off_the_frame()),
        }
    }

    /// What the steps of the chain start from where it is no reader, which is what the first
    /// table of a function of tables starts from. [`reader`](Self::reader) gives the reader of a
    /// chain that starts from one.
    fn start(&self) -> Start {
        match &self.head {
            Head::Connected | Head::Reader(_) => Start::ConnectedTable,
            Head::Empty | Head::Select(_) => Start::Empty,
            Head::OfTables(of_tables) => of_tables.first.start(),
        }
    }

    /// The reader that the chain starts from, or `None` where it starts from no reader.
    fn reader(&self, policy: TimeZonePolicy) -> Result<Option<MadeReader>, ReadError> {
        match &self.head {
            Head::Connected | Head::Empty | Head::Select(_) => Ok(None),
            Head::OfTables(of_tables) => of_tables.first.reader(policy),
            Head::Reader(reader) => reader.made(policy).map(Some),
        }
    }

    /// What a refusal names a method of the chain's table after: `lf`, or the class of the
    /// table where no name stands for it.
    fn frame_name(&self) -> &'static str {
        match &self.head {
            Head::Connected => FRAME,
            Head::Empty | Head::Select(_) | Head::Reader(_) => LAZY_FRAME,
            Head::OfTables(of_tables) => of_tables.first.frame_name(),
        }
    }

    /// Adds the steps of the chain to `made`, in the order they run, and gives the writer that
    /// ends the chain, where one does.
    fn steps(
        &self,
        made: &mut Vec<Made>,
        policy: TimeZonePolicy,
    ) -> Result<Option<MadeWriter>, ReadError> {
        match &self.head {
            Head::Connected | Head::Empty | Head::Reader(_) => {}
            Head::Select(selected) => {
                let group = &selected.function;
                let entry = resolve(Owner::Frame(self.frame_name()), group)?;
                let (call, _) = bind(entry, &selected.arguments, group.name_span(), policy)?;
                made.push(step_of(
                    entry,
                    call,
                    Vec::new(),
                    selected.given.clone(),
                    group,
                    &[],
                )?);
            }
            Head::OfTables(of_tables) => {
                // A writer ends the query, so the first table of a function of tables has none.
                if let Some(writer) = of_tables.first.steps(made, policy)? {
                    return Err(ReadError::new(
                        writer.named_at,
                        Problem::AfterTheWriter {
                            entry: writer_id(&writer.call),
                        },
                    ));
                }
                let group = &of_tables.function;
                let entry = resolve(Owner::Function("polars"), group)?;
                let (call, _) = bind(entry, &of_tables.arguments, group.name_span(), policy)?;
                made.push(step_of(
                    entry,
                    call,
                    Vec::new(),
                    of_tables.given.clone(),
                    group,
                    &[],
                )?);
            }
        }
        let groups = &self.groups;
        let mut at = 0;
        while at < groups.len() {
            let group = &groups[at];
            let first = at;
            let (arguments, _) = group.called()?;
            let given = step_name(group)?;
            let entry = resolve(Owner::Frame(self.frame_name()), group)?;
            // `lf.concat(...)` is no Python: a function of tables is written after `pl`.
            if names::is_of_tables(entry) {
                return Err(ReadError::new(
                    group.name_span(),
                    Problem::UnknownName(format!("{}.{}", self.frame_name(), group.path())),
                ));
            }
            let (call, _) = bind(entry, arguments, group.name_span(), policy)?;
            if entry.applies() == Applies::Writer {
                if let Some(next) = groups.get(at + 1) {
                    return Err(ReadError::new(
                        next.name_span(),
                        Problem::AfterTheWriter {
                            entry: entry.id().as_str(),
                        },
                    ));
                }
                return Ok(Some(MadeWriter {
                    call,
                    given,
                    named_at: group.name_span(),
                }));
            }
            // The calls on a group by that follow a step that groups are the step's, as far as the
            // call that finishes the grouping: Python gives a table again there, and what follows
            // is a step. What follows and is no call on a group by leaves the grouping unfinished.
            let mut methods = Vec::new();
            if matches!(entry.kind(), EntryKind::Grouping) {
                while let Some(next) = groups.get(at + 1) {
                    let Some(called) = grouped_call(next) else {
                        break;
                    };
                    next.no_step_name()?;
                    let (arguments, _) = next.called()?;
                    let (method, _) = bind(called, arguments, next.name_span(), policy)?;
                    methods.push(method);
                    at += 1;
                    if matches!(called.kind(), EntryKind::GroupedEnd) {
                        break;
                    }
                }
            }
            made.push(step_of(
                entry,
                call,
                methods,
                given,
                group,
                &groups[first + 1..=at],
            )?);
            at += 1;
        }
        Ok(None)
    }
}

/// The identifier of the entry of the call of a writer.
fn writer_id(call: &Call) -> &'static str {
    names::entry_of(call).id().as_str()
}

impl ReaderHead<'_> {
    /// The reader's call, with its name. A path that Python reads as a pattern needs
    /// `glob=False`, and where the entry has no `glob`, its pattern characters written in
    /// brackets, each of which the call holds as the character.
    fn made(&self, policy: TimeZonePolicy) -> Result<MadeReader, ReadError> {
        let group = &self.function;
        let (mut call, spans) = bind(self.entry, &self.arguments, group.name_span(), policy)?;
        if !self.literal_path
            && let Some(Value::Path(path)) = call.argument("source")
        {
            let refused = |problem| {
                let span = spans.locate(&[Segment::Parameter("source".to_owned())]);
                ReadError::new(span, problem)
            };
            if takes_glob(self.entry) {
                if is_a_pattern(path) {
                    return Err(refused(Problem::PathIsAPattern));
                }
            } else {
                let name = unescaped(path).ok_or_else(|| {
                    refused(Problem::PathHoldsAPattern {
                        entry: self.entry.id().as_str(),
                    })
                })?;
                call = with_source(self.entry, &call, &name);
            }
        }
        Ok(MadeReader {
            call,
            given: self.given.clone(),
            named_at: group.name_span(),
        })
    }
}

/// The name that a `# step:` comment gives the head `function`, before its `pl` at `head` or
/// before its dot.
fn head_name<'a>(
    function: &Group<'a>,
    start: usize,
    head: Span,
    comments: &mut StepComments<'a>,
) -> Result<Option<(String, Span)>, ReadError> {
    let before = comments.claim(start, head.start().offset())?;
    match (before, step_name(function)?) {
        (Some(_), Some((_, second))) => Err(ReadError::new(second, Problem::TwoStepNames)),
        (before, dot) => Ok(before.or(dot)),
    }
}

/// The characters for which Python reads a path as a pattern.
const PATTERN_CHARACTERS: [char; 3] = ['*', '?', '['];

/// Whether Python reads `path` as a pattern unless it is given `glob=False`.
pub(crate) fn is_a_pattern(path: &str) -> bool {
    path.contains(PATTERN_CHARACTERS)
}

/// Whether `entry`, a reader entry, has Python's `glob`, which turns a pattern off.
pub(crate) fn takes_glob(entry: &Entry) -> bool {
    entry
        .parameters()
        .iter()
        .any(|parameter| parameter.name() == "glob")
}

/// `path` as a pattern that names the file at `path` alone: each pattern character in brackets,
/// such as `a[*].ndjson`, which Python reads as the name of the file where the reader has no
/// `glob`.
pub(crate) fn escaped(path: &str) -> String {
    let mut written = String::with_capacity(path.len());
    for character in path.chars() {
        if PATTERN_CHARACTERS.contains(&character) {
            written.push('[');
            written.push(character);
            written.push(']');
        } else {
            written.push(character);
        }
    }
    written
}

/// The name of the one file that `written`, a pattern, names as [`escaped`] writes it, or `None`
/// where a pattern character stands outside brackets of its own.
fn unescaped(written: &str) -> Option<String> {
    let mut name = String::with_capacity(written.len());
    let mut characters = written.chars();
    while let Some(character) = characters.next() {
        match character {
            '[' => {
                let held = characters.next()?;
                if !PATTERN_CHARACTERS.contains(&held) || characters.next()? != ']' {
                    return None;
                }
                name.push(held);
            }
            '*' | '?' => return None,
            other => name.push(other),
        }
    }
    Some(name)
}

/// `call`, the call of a reader, with `path` as its `source`.
pub(crate) fn with_source(entry: &'static Entry, call: &Call, path: &str) -> Call {
    Call::from_parts(
        entry.id().as_str(),
        call.arguments()
            .iter()
            .map(|given| match given.parameter() {
                "source" => NamedArgument::new("source", Value::Path(path.to_owned())),
                _ => given.clone(),
            })
            .collect(),
    )
}

/// The arguments of a reader that has `glob`, the call of `group`, without `glob=False`, and
/// whether it was given. A reader reads one file, so `glob=True` is refused, as is a `glob` in a
/// dict.
fn without_glob(group: &Group<'_>) -> Result<(Vec<Argument>, bool), ReadError> {
    let (written, _) = group.called()?;
    let mut arguments = Vec::with_capacity(written.len());
    let mut literal_path = false;
    for argument in written {
        match &argument.kind {
            ArgumentKind::Keyword { name, value, .. } if name == "glob" => {
                let is_false = matches!(
                    &value.kind,
                    ExprKind::Literal(literal) if literal.value == LiteralValue::False
                );
                if !is_false || literal_path {
                    return Err(ReadError::new(value.span, Problem::ExpandedPath));
                }
                literal_path = true;
            }
            _ => arguments.push(argument.clone()),
        }
    }
    Ok((arguments, literal_path))
}

impl<'a> OfTables<'a> {
    /// The function of tables `function`, whose `pl` stands at `head`, and the chain that is its
    /// first table.
    fn of(
        function: Group<'a>,
        start: usize,
        head: Span,
        comments: &mut StepComments<'a>,
    ) -> Result<Self, ReadError> {
        let given = comments.claim(start, head.start().offset())?;
        function.no_step_name()?;
        let (written_arguments, call) = function.called()?;
        let (at, items) = written_arguments
            .iter()
            .enumerate()
            .find_map(|(at, argument)| match &argument.kind {
                ArgumentKind::Positional(value) if at == 0 => Some((at, value)),
                ArgumentKind::Keyword { name, value, .. } if name == "items" => Some((at, value)),
                _ => None,
            })
            .ok_or_else(|| ReadError::new(call, Problem::NotTheFirstTable))?;
        let no_first = || ReadError::new(items.span, Problem::NotTheFirstTable);
        let ExprKind::List(list) = &items.kind else {
            return Err(no_first());
        };
        let (first, others) = list.split_first().ok_or_else(no_first)?;
        // The call is bound with the tables after the first, which its list holds alone.
        let mut arguments = written_arguments.to_vec();
        if let ArgumentKind::Positional(value) | ArgumentKind::Keyword { value, .. } =
            &mut arguments[at].kind
        {
            value.kind = ExprKind::List(others.to_vec());
        }
        let opened = items.span.start().offset();
        let first = Chain::of(first, opened, comments).map_err(|error| {
            if matches!(error.problem(), Problem::NotOnTheFrame) {
                ReadError::new(first.span, Problem::NotTheFirstTable)
            } else {
                error
            }
        })?;
        Ok(Self {
            first,
            function,
            arguments,
            given,
        })
    }
}

/// Checks that `group` is `LazyFrame()`, which makes an empty table: a step document holds no
/// data, so the call is given no argument, and it names no step.
fn empty_frame(group: &Group<'_>) -> Result<(), ReadError> {
    group.no_step_name()?;
    let (arguments, call) = group.called()?;
    if arguments.is_empty() {
        Ok(())
    } else {
        Err(ReadError::new(call, Problem::FrameWithArguments))
    }
}

/// The arguments of `pl.select`, the call of `group`, without `eager=False`. Python's `pl.select`
/// gives a `DataFrame` unless it is given `eager=False`, and `LazyFrame.select` would read `eager`
/// as the name of a column, so the reader takes it out before the arguments are bound.
fn without_eager(group: &Group<'_>) -> Result<Vec<Argument>, ReadError> {
    let (written, _) = group.called()?;
    let mut arguments = Vec::with_capacity(written.len());
    let mut lazy = false;
    for argument in written {
        match &argument.kind {
            ArgumentKind::Keyword { name, value, .. } if name == "eager" => {
                lazy = matches!(
                    &value.kind,
                    ExprKind::Literal(literal) if literal.value == LiteralValue::False
                );
                if !lazy {
                    return Err(ReadError::new(value.span, Problem::EagerSelect));
                }
            }
            // Python takes `eager` from a dict too, where it is no column.
            ArgumentKind::SpreadPairs(value) if names_eager(value) => {
                return Err(ReadError::new(argument.span, Problem::EagerSelect));
            }
            _ => arguments.push(argument.clone()),
        }
    }
    if lazy {
        Ok(arguments)
    } else {
        Err(ReadError::new(group.name_span(), Problem::EagerSelect))
    }
}

/// Whether `written` is a dict with the key `"eager"`.
fn names_eager(written: &Expr) -> bool {
    matches!(&written.kind, ExprKind::Dict(entries) if entries.iter().any(|(key, _)| {
        matches!(
            &key.kind,
            ExprKind::Literal(literal)
                if matches!(&literal.value, LiteralValue::String(name) if name == "eager")
        )
    }))
}

/// The step of `call` and `methods`, the calls of `followed` after it, checked in its context as
/// it is read. Its name is known once every step's entry and given name are.
fn step_of(
    entry: &'static Entry,
    call: Call,
    methods: Vec<Call>,
    given: Option<(String, Span)>,
    group: &Group<'_>,
    followed: &[Group<'_>],
) -> Result<Made, ReadError> {
    let placeholder = StepId::new(names::stem(entry))
        .map_err(|_| ReadError::new(group.name_span(), Problem::EmptyStepName))?;
    let step = Step::with_methods(placeholder, call, methods).map_err(|refusal| {
        let span = match refusal.location().path().first() {
            Some(Segment::Method(method)) => followed
                .get(*method)
                .map_or_else(|| group.name_span(), Group::name_span),
            _ => group.name_span(),
        };
        refused(span, refusal)
    })?;
    Ok(Made {
        step,
        given,
        named_at: group.name_span(),
    })
}

/// The `# step:` comments that stand before no attribute's dot: each names the function of tables
/// or the `pl.select` whose `pl` it stands before, or it is misplaced.
struct StepComments<'a> {
    unclaimed: Vec<&'a Comment>,
}

impl<'a> StepComments<'a> {
    fn new(comments: &'a [Comment]) -> Self {
        Self {
            unclaimed: comments
                .iter()
                .filter(|comment| names::step_comment(&comment.text).is_some())
                .collect(),
        }
    }

    /// The name that the comment between the offsets `start` and `head` gives, with its span.
    fn claim(&mut self, start: usize, head: usize) -> Result<Option<(String, Span)>, ReadError> {
        let (claimed, unclaimed): (Vec<&Comment>, Vec<&Comment>) =
            self.unclaimed.iter().partition(|comment| {
                let at = comment.span.start().offset();
                at >= start && at < head
            });
        self.unclaimed = unclaimed;
        match claimed.as_slice() {
            [] => Ok(None),
            [comment] => given_name(comment).map(Some),
            [_, second, ..] => Err(ReadError::new(second.span, Problem::TwoStepNames)),
        }
    }

    fn all_claimed(&self) -> Result<(), ReadError> {
        match self.unclaimed.first() {
            Some(comment) => Err(ReadError::new(comment.span, Problem::MisplacedStepName)),
            None => Ok(()),
        }
    }
}

const fn refused(span: Span, refusal: DocumentRefusal) -> ReadError {
    ReadError::new(span, Problem::Refused(refusal))
}

/// Attributes of a `Trailed` up to a call: a step, a function or a method, such as
/// `.str.contains(…)`.
#[derive(Default)]
struct Group<'a> {
    names: Vec<(&'a str, Span)>,
    /// Each comment before an attribute's dot, with the attribute's index in the group.
    comments: Vec<(usize, &'a Comment)>,
    call: Option<(&'a [Argument], Span)>,
}

impl<'a> Group<'a> {
    fn path(&self) -> String {
        self.names
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>()
            .join(".")
    }

    fn name_span(&self) -> Span {
        match (self.names.first(), self.names.last()) {
            (Some((_, first)), Some((_, last))) => first.to(*last),
            _ => Span::default(),
        }
    }

    fn called(&self) -> Result<(&'a [Argument], Span), ReadError> {
        self.call
            .ok_or_else(|| ReadError::new(self.name_span(), Problem::NotCalled))
    }

    /// Refuses a `# step:` comment in the group, which is no step.
    fn no_step_name(&self) -> Result<(), ReadError> {
        match self
            .comments
            .iter()
            .find(|(_, comment)| names::step_comment(&comment.text).is_some())
        {
            Some((_, comment)) => Err(ReadError::new(comment.span, Problem::MisplacedStepName)),
            None => Ok(()),
        }
    }
}

/// The `Trailer`s of a `Trailed` as groups, each of attributes and the call after them. Attributes
/// at the end with no call are a group with no call.
fn groups(trailers: &[Trailer]) -> Result<Vec<Group<'_>>, ReadError> {
    let mut groups = Vec::new();
    let mut current: Option<Group<'_>> = None;
    for method in trailers {
        match method {
            Trailer::Attribute {
                name,
                name_span,
                comments,
                ..
            } => {
                let group = current.get_or_insert_with(Group::default);
                let at = group.names.len();
                group
                    .comments
                    .extend(comments.iter().map(|comment| (at, comment)));
                group.names.push((name.as_str(), *name_span));
            }
            Trailer::Call { span, arguments } => match current.take() {
                Some(mut group) => {
                    group.call = Some((arguments.as_slice(), *span));
                    groups.push(group);
                }
                None => return Err(ReadError::new(*span, Problem::CallWithoutName)),
            },
        }
    }
    groups.extend(current);
    Ok(groups)
}

/// The entry the group names as a call on a group by, if it names one.
fn grouped_call(group: &Group<'_>) -> Option<&'static Entry> {
    names::resolve(Owner::Grouped, &group.path())
        .ok()
        .filter(|entry| entry.applies() == Applies::Grouped)
}

/// The name a `# step:` comment before a step's dot gives it, with the comment's span.
fn step_name(group: &Group<'_>) -> Result<Option<(String, Span)>, ReadError> {
    let mut found = None;
    for (at, comment) in &group.comments {
        if names::step_comment(&comment.text).is_none() {
            continue;
        }
        if *at != 0 {
            return Err(ReadError::new(comment.span, Problem::MisplacedStepName));
        }
        if found.is_some() {
            return Err(ReadError::new(comment.span, Problem::TwoStepNames));
        }
        found = Some(given_name(comment)?);
    }
    Ok(found)
}

/// The name that `comment`, a `# step:` comment, gives, with the comment's span.
fn given_name(comment: &Comment) -> Result<(String, Span), ReadError> {
    let written = names::step_comment(&comment.text).unwrap_or_default();
    let name = if written.starts_with(['"', '\'']) {
        let quoted =
            dageist_syntax::parse(written)
                .ok()
                .and_then(|source| match source.expression.kind {
                    ExprKind::Literal(literal) => match literal.value {
                        LiteralValue::String(string) => Some(string),
                        _ => None,
                    },
                    _ => None,
                });
        quoted.ok_or_else(|| {
            ReadError::new(
                comment.span,
                Problem::Form {
                    expects: "a step's name, bare or as one string",
                    found: "other text",
                },
            )
        })?
    } else {
        written.to_owned()
    };
    if name.is_empty() {
        return Err(ReadError::new(comment.span, Problem::EmptyStepName));
    }
    Ok((name, comment.span))
}

/// The entry the group names after `owner`.
fn resolve(owner: Owner<'_>, group: &Group<'_>) -> Result<&'static Entry, ReadError> {
    let path = group.path();
    names::resolve(owner, &path).map_err(|left_out| {
        let problem = match left_out {
            Some(item) => Problem::LeftOut {
                id: item.id(),
                reason: item.reason(),
            },
            None => Problem::UnknownName(match owner {
                Owner::Frame(frame) => format!("{frame}.{path}"),
                Owner::Function("dageist") => format!("{DAGEIST}.{path}"),
                Owner::Function(_) => format!("{POLARS}.{path}"),
                Owner::Method(_) | Owner::Grouped => format!(".{path}"),
            }),
        };
        ReadError::new(group.name_span(), problem)
    })
}

/// One argument bound to its parameter.
struct Bound {
    name: &'static str,
    value: Value,
    spans: ValueSpans,
}

/// The items given to a starred parameter, or the entries to a double-starred one.
struct Gathered<T> {
    values: Vec<T>,
    spans: Vec<ValueSpans>,
    pairs: Vec<(ValueSpans, ValueSpans)>,
    span: Span,
}

impl<T> Gathered<T> {
    fn new(span: Span) -> Self {
        Self {
            values: Vec::new(),
            spans: Vec::new(),
            pairs: Vec::new(),
            span,
        }
    }
}

/// The call of `entry` with `arguments`, bound to its parameters as Python binds them, and the
/// spans of its parts. The arguments are given to the call in the order they are written, the
/// items of a starred parameter where the first of them is and the entries of a double-starred
/// one where the first of them is, so that a document reads back with its arguments in the order
/// it holds them.
fn bind(
    entry: &'static Entry,
    arguments: &[Argument],
    name: Span,
    policy: TimeZonePolicy,
) -> Result<(Call, CallSpans), ReadError> {
    let parameters = entry.parameters();
    let star = parameters
        .iter()
        .find(|parameter| parameter.variadic() == Some(Variadic::Args));
    let double = parameters
        .iter()
        .find(|parameter| parameter.variadic() == Some(Variadic::Kwargs));
    let mut slots = Vec::new();
    for parameter in parameters {
        if parameter.variadic() == Some(Variadic::Kwargs) || parameter.is_keyword_only() {
            continue;
        }
        slots.push(parameter);
        if parameter.variadic() == Some(Variadic::Args) {
            break;
        }
    }
    // A starred or double-starred parameter's position is kept free until all of it is read.
    let mut bound: Vec<Option<Bound>> = Vec::new();
    let mut star_at = None;
    let mut pairs_at = None;
    let mut next = 0;
    let mut items: Option<Gathered<Value>> = None;
    let mut pairs: Option<Gathered<(Value, Value)>> = None;
    for argument in arguments {
        match &argument.kind {
            ArgumentKind::Positional(value) => match slots.get(next) {
                Some(parameter) if parameter.variadic() == Some(Variadic::Args) => {
                    let gathered = items.get_or_insert_with(|| {
                        star_at = Some(bound.len());
                        bound.push(None);
                        Gathered::new(value.span)
                    });
                    let (read, spans) = read_kind(parameter.kind(), value, policy)?;
                    gathered.values.push(read);
                    gathered.spans.push(spans);
                    gathered.span = gathered.span.to(value.span);
                }
                Some(parameter) => {
                    bound.push(Some(read_bound(entry, parameter, value, policy)?));
                    next += 1;
                }
                None => {
                    return Err(ReadError::new(
                        value.span,
                        Problem::TooManyArguments {
                            entry: entry.id().as_str(),
                            takes: slots.len(),
                        },
                    ));
                }
            },
            ArgumentKind::Spread(value) => match (slots.get(next), &value.kind) {
                (Some(parameter), ExprKind::List(list))
                    if parameter.variadic() == Some(Variadic::Args) =>
                {
                    let gathered = items.get_or_insert_with(|| {
                        star_at = Some(bound.len());
                        bound.push(None);
                        Gathered::new(argument.span)
                    });
                    for item in list {
                        let (read, spans) = read_kind(parameter.kind(), item, policy)?;
                        gathered.values.push(read);
                        gathered.spans.push(spans);
                    }
                    gathered.span = gathered.span.to(argument.span);
                }
                _ => return Err(ReadError::new(argument.span, Problem::Spread)),
            },
            ArgumentKind::Keyword {
                name: keyword,
                name_span,
                value,
            } => {
                let named = parameters.iter().find(|parameter| {
                    parameter.name() == keyword && parameter.variadic().is_none()
                });
                let starred =
                    star.filter(|parameter| parameter.name() == keyword && double.is_none());
                if let Some(parameter) = named.or(starred) {
                    bound.push(Some(read_bound(entry, parameter, value, policy)?));
                } else if let Some(Kind::Pairs(_, kind)) = double.map(Parameter::kind) {
                    let gathered = pairs.get_or_insert_with(|| {
                        pairs_at = Some(bound.len());
                        bound.push(None);
                        Gathered::new(argument.span)
                    });
                    let (read, spans) = read_kind(*kind, value, policy)?;
                    gathered
                        .values
                        .push((Value::Columns(vec![keyword.clone()]), read));
                    gathered.pairs.push((ValueSpans::leaf(*name_span), spans));
                    gathered.span = gathered.span.to(argument.span);
                } else {
                    // The catalogue's refusal of a parameter the entry does not have.
                    let refusal = checked_call(entry, [(keyword.as_str(), Value::Boolean(None))])
                        .err()
                        .map_or(
                            Problem::UnknownName(format!("{keyword}=")),
                            Problem::Refused,
                        );
                    return Err(ReadError::new(*name_span, refusal));
                }
            }
            ArgumentKind::SpreadPairs(value) => match (double.map(Parameter::kind), &value.kind) {
                (Some(Kind::Pairs(key_kind, value_kind)), ExprKind::Dict(entries)) => {
                    let gathered = pairs.get_or_insert_with(|| {
                        pairs_at = Some(bound.len());
                        bound.push(None);
                        Gathered::new(argument.span)
                    });
                    for (key, entry_value) in entries {
                        let (key_read, key_spans) = read_kind(*key_kind, key, policy)?;
                        let (value_read, value_spans) =
                            read_kind(*value_kind, entry_value, policy)?;
                        gathered.values.push((key_read, value_read));
                        gathered.pairs.push((key_spans, value_spans));
                    }
                    gathered.span = gathered.span.to(argument.span);
                }
                _ => return Err(ReadError::new(argument.span, Problem::Spread)),
            },
        }
    }
    if let (Some(parameter), Some(gathered), Some(at)) = (star, items, star_at) {
        bound[at] = Some(Bound {
            name: parameter.name(),
            value: Value::List(gathered.values),
            spans: ValueSpans {
                span: gathered.span,
                parts: Parts::Items(gathered.spans),
            },
        });
    }
    if let (Some(parameter), Some(gathered), Some(at)) = (double, pairs, pairs_at) {
        bound[at] = Some(Bound {
            name: parameter.name(),
            value: Value::Pairs(gathered.values),
            spans: ValueSpans {
                span: gathered.span,
                parts: Parts::Pairs(gathered.pairs),
            },
        });
    }
    let bound: Vec<Bound> = bound.into_iter().flatten().collect();
    let mut given = Vec::with_capacity(bound.len());
    let mut parameter_spans = Vec::with_capacity(bound.len());
    for Bound {
        name: parameter,
        value,
        spans,
    } in bound
    {
        given.push((parameter, value));
        parameter_spans.push((parameter, spans));
    }
    let spans = CallSpans {
        name,
        parameters: parameter_spans,
    };
    match checked_call(entry, given) {
        Ok(call) => Ok((call, spans)),
        Err(refusal) => Err(refused(spans.locate(refusal.location().path()), refusal)),
    }
}

/// The argument for `parameter`, in its shape: a parameter of many takes a list, or one item that
/// is a list of one; one of an item each takes one or a list.
fn read_bound(
    entry: &Entry,
    parameter: &Parameter,
    written: &Expr,
    policy: TimeZonePolicy,
) -> Result<Bound, ReadError> {
    // Python takes a list of plain values given where another list or a list of indices is taken
    // as one list literal, `pl.lit` of it, and not as one expression for each value of the list.
    // Python refuses a literal written alone as a body.
    if parameter.body().is_some_and(Body::is_over_elements)
        && matches!(
            &written.kind,
            ExprKind::Literal(Literal {
                value: LiteralValue::Integer(_)
                    | LiteralValue::Float(_)
                    | LiteralValue::True
                    | LiteralValue::False,
                ..
            })
        )
    {
        return Err(ReadError::new(written.span, Problem::LiteralForABody));
    }
    let list_literal_expression = takes_a_list_literal(entry, parameter)
        .then(|| list_literal(entry, written))
        .flatten();
    let written = list_literal_expression.as_ref().unwrap_or(written);
    let (value, spans) = match (parameter.shape(), &written.kind) {
        // Python's `None`, where the parameter takes it as a value of its own.
        (
            Shape::One,
            ExprKind::Literal(Literal {
                value: LiteralValue::None,
                ..
            }),
        ) if parameter.takes_none() => (Value::None, ValueSpans::leaf(written.span)),
        // A form that the catalogue does not offer yet is read as that form, for the catalogue
        // to refuse with its reason.
        (_, ExprKind::List(list)) if parameter.later_form() == Some(LaterForm::ListOfDtypes) => {
            read_list(Kind::Dtype, list, written.span, policy)?
        }
        (_, ExprKind::Dict(_)) if parameter.later_form() == Some(LaterForm::DictOfStrings) => {
            read_kind(
                Kind::Pairs(&Kind::Column, &Kind::Value(ValueType::String)),
                written,
                policy,
            )?
        }
        (_, ExprKind::Dict(_)) if parameter.later_form() == Some(LaterForm::StatisticsByName) => {
            read_kind(
                Kind::Pairs(&Kind::Value(ValueType::String), &Kind::Boolean),
                written,
                policy,
            )?
        }
        // The indices `gather` takes as a list of integers, and the edges `hist` takes as a list of
        // integers or floats, which Python makes a `Series` of.
        (Shape::One, ExprKind::List(list)) if let Some(held) = parameter.list_items() => {
            if held == ListItems::Numeric
                && let Some(item) = list
                    .iter()
                    .find(|item| !matches!(item.kind, ExprKind::Literal(_)))
            {
                return Err(ReadError::new(
                    item.span,
                    Problem::Form {
                        expects: "an integer, a float or None",
                        found: found(item),
                    },
                ));
            }
            let item = match held {
                ListItems::Integers => ValueType::Integer,
                ListItems::Numeric => ValueType::Any,
            };
            read_list(Kind::Value(item), list, written.span, policy)?
        }
        (Shape::Many | Shape::PerItem(_), ExprKind::List(list)) => {
            read_list(parameter.kind(), list, written.span, policy)?
        }
        // Python takes `reshape`'s dimensions as a sequence, and refuses a single integer.
        (Shape::Many, _) if parameter.kind() == Kind::Value(ValueType::Integer) => {
            return Err(ReadError::new(
                written.span,
                Problem::Form {
                    expects: "a list of integers",
                    found: found(written),
                },
            ));
        }
        // Python takes `new_columns` as a list of strings, and refuses a single string.
        (Shape::Many, _) if parameter.takes_a_list_alone() => {
            return Err(ReadError::new(
                written.span,
                Problem::Form {
                    expects: "a list of strings",
                    found: found(written),
                },
            ));
        }
        (Shape::Many, _) => {
            let (value, spans) = read_kind(parameter.kind(), written, policy)?;
            (
                Value::List(vec![value]),
                ValueSpans {
                    span: written.span,
                    parts: Parts::Items(vec![spans]),
                },
            )
        }
        _ => read_kind(parameter.kind(), written, policy)?,
    };
    Ok(Bound {
        name: parameter.name(),
        value,
        spans,
    })
}

/// Whether `parameter` of `entry` is one that Python takes a list of plain values for as the list
/// literal that `pl.lit` of it is: the other list of `list.concat` and the `list.set_*` methods,
/// the indices `list.gather` takes, the other array of `arr.dot`, and the patterns, and their
/// replacements, that a `str` method or `bin.find_many` matches many of at once.
fn takes_a_list_literal(entry: &Entry, parameter: &Parameter) -> bool {
    matches!(
        (entry.id().as_str(), parameter.name()),
        (
            "Expr.list.concat"
                | "Expr.list.set_union"
                | "Expr.list.set_difference"
                | "Expr.list.set_intersection"
                | "Expr.list.set_symmetric_difference"
                | "Expr.arr.dot",
            "other"
        ) | ("Expr.list.gather", "indices")
            | (
                "Expr.str.contains_any"
                    | "Expr.str.extract_many"
                    | "Expr.str.find_many"
                    | "Expr.str.replace_many"
                    | "Expr.bin.find_many",
                "patterns"
            )
            | ("Expr.str.replace_many", "replace_with")
    )
}

/// What Python makes of a list of plain values given to `parameter` of `entry`, where it takes it
/// as a list literal: `pl.lit(list)`, which `arr.dot` makes an `Array` of the list's length,
/// `pl.lit(list).list.to_array(len(list))`. A list that `concat` is given whose first item is a
/// string is a list of column names, which Python reads as columns, so it is none of these; the
/// list of an `Expr` or a `Series` is no list of plain values.
fn list_literal(entry: &Entry, written: &Expr) -> Option<Expr> {
    let ExprKind::List(items) = &written.kind else {
        return None;
    };
    if items.is_empty()
        || !items
            .iter()
            .all(|item| matches!(item.kind, ExprKind::Literal(_)))
    {
        return None;
    }
    let concatenating = entry.id().as_str() == "Expr.list.concat";
    if concatenating
        && matches!(
            &items[0].kind,
            ExprKind::Literal(Literal {
                value: LiteralValue::String(_),
                ..
            })
        )
    {
        return None;
    }
    let span = written.span;
    let attribute = |name: &str| Trailer::Attribute {
        dot: span,
        name: name.to_owned(),
        name_span: span,
        comments: Vec::new(),
    };
    let called = |argument: Expr| Trailer::Call {
        span,
        arguments: vec![Argument {
            span,
            kind: ArgumentKind::Positional(argument),
        }],
    };
    let mut trailers = vec![attribute("lit"), called(written.clone())];
    if entry.id().as_str() == "Expr.arr.dot" {
        let width = items.len().to_string();
        trailers.push(attribute("list"));
        trailers.push(attribute("to_array"));
        trailers.push(called(Expr {
            span,
            kind: ExprKind::Literal(Literal {
                written: width.clone(),
                value: LiteralValue::Integer(width),
            }),
        }));
    }
    Some(Expr {
        span,
        kind: ExprKind::Trailed(Trailed {
            head: Box::new(Expr {
                span,
                kind: ExprKind::Name(POLARS.to_owned()),
            }),
            trailers,
            comments: Vec::new(),
        }),
    })
}

fn read_list(
    kind: Kind,
    list: &[Expr],
    span: Span,
    policy: TimeZonePolicy,
) -> Result<(Value, ValueSpans), ReadError> {
    let mut values = Vec::with_capacity(list.len());
    let mut spans = Vec::with_capacity(list.len());
    for item in list {
        let (value, item_spans) = read_kind(kind, item, policy)?;
        values.push(value);
        spans.push(item_spans);
    }
    Ok((
        Value::List(values),
        ValueSpans {
            span,
            parts: Parts::Items(spans),
        },
    ))
}

/// What a parameter of `kind` holds, in words.
const fn expects(kind: Kind) -> &'static str {
    match kind {
        Kind::Expression(_) => "an expression",
        Kind::Column => "column names",
        Kind::Field => "a field's name",
        Kind::Value(ValueType::Integer) => "an integer",
        Kind::Value(ValueType::Float) => "a float",
        Kind::Value(ValueType::String) => "a string",
        Kind::Value(ValueType::Date) => "a date",
        Kind::Value(ValueType::Any) => "an integer, a float, a string or a Boolean",
        Kind::Value(ValueType::AnyOrList) => {
            "an integer, a float, a string, a Boolean or a list literal"
        }
        Kind::Boolean => "a Boolean",
        Kind::Choice(_) => "a choice",
        Kind::Dtype => "a dtype",
        Kind::Duration => "a duration",
        Kind::Pattern => "a pattern",
        Kind::TimeZone => "a time zone",
        Kind::Table => "a table, by its name",
        Kind::Path => "a path",
        Kind::Pairs(..) => "a dict",
        Kind::ColumnDtypes => "a dict of columns and dtypes, or a dtype",
        Kind::Held(_) => "no argument",
    }
}

/// What is written, in words.
const fn found(written: &Expr) -> &'static str {
    match &written.kind {
        ExprKind::Name(_) => "a name",
        ExprKind::Literal(literal) => match literal.value {
            LiteralValue::Integer(_) => "an integer",
            LiteralValue::Float(_) => "a float",
            LiteralValue::String(_) => "a string",
            LiteralValue::True | LiteralValue::False => "a Boolean",
            LiteralValue::None => "None",
        },
        ExprKind::Ellipsis => "`...`",
        ExprKind::List(_) => "a list",
        ExprKind::Dict(_) => "a dict",
        ExprKind::Trailed(_) => "a call",
    }
}

fn form(kind: Kind, written: &Expr) -> ReadError {
    ReadError::new(
        written.span,
        Problem::Form {
            expects: expects(kind),
            found: found(written),
        },
    )
}

/// One value of `kind`, as it is written. A form the `Kind` does not hold, where there is a value
/// of its own, is read as that value, for the catalogue to refuse with its reason.
fn read_kind(
    kind: Kind,
    written: &Expr,
    policy: TimeZonePolicy,
) -> Result<(Value, ValueSpans), ReadError> {
    let leaf = |value: Value| Ok((value, ValueSpans::leaf(written.span)));
    match (kind, &written.kind) {
        (Kind::Expression(_), _) => {
            let (expression, spans) = read_expression(written, policy)?;
            Ok((
                Value::Expression(expression),
                ValueSpans {
                    span: written.span,
                    parts: Parts::Expression(spans),
                },
            ))
        }
        (Kind::Column, ExprKind::List(list)) => {
            let mut names = Vec::with_capacity(list.len());
            for item in list {
                match &item.kind {
                    ExprKind::Literal(literal) => match &literal.value {
                        LiteralValue::String(string) => names.push(string.clone()),
                        _ => return Err(form(Kind::Value(ValueType::String), item)),
                    },
                    _ => return Err(form(Kind::Value(ValueType::String), item)),
                }
            }
            leaf(Value::Columns(names))
        }
        (Kind::Pairs(key_kind, value_kind), ExprKind::Dict(entries)) => {
            let mut values = Vec::with_capacity(entries.len());
            let mut spans = Vec::with_capacity(entries.len());
            for (key, value) in entries {
                let (key_read, key_spans) = read_kind(*key_kind, key, policy)?;
                let (value_read, value_spans) = read_kind(*value_kind, value, policy)?;
                values.push((key_read, value_read));
                spans.push((key_spans, value_spans));
            }
            Ok((
                Value::Pairs(values),
                ValueSpans {
                    span: written.span,
                    parts: Parts::Pairs(spans),
                },
            ))
        }
        // One parameter that is the pairs of a dict, or the dtype of every column.
        (Kind::ColumnDtypes, ExprKind::Dict(_)) => {
            read_kind(Kind::Pairs(&Kind::Column, &Kind::Dtype), written, policy)
        }
        (Kind::ColumnDtypes, _) => read_kind(Kind::Dtype, written, policy),
        (Kind::Dtype, ExprKind::Trailed(_)) => leaf(read_dtype(written, policy)?),
        (Kind::Table, ExprKind::Name(name)) => leaf(Value::Table(free(name, written.span)?)),
        // The catalogue refuses each argument of a held parameter, whatever it is, with its
        // reason.
        (Kind::Held(_), _) => leaf(Value::Boolean(None)),
        (_, ExprKind::Literal(literal)) => leaf(literal_value(kind, &literal.value, written)?),
        (_, ExprKind::List(list)) => read_list(kind, list, written.span, policy),
        _ => Err(form(kind, written)),
    }
}

/// `name` as an input's or a table's name, which it can only be where it stands for nothing else.
fn free(name: &str, span: Span) -> Result<String, ReadError> {
    if names::is_free(name) {
        Ok(name.to_owned())
    } else {
        Err(ReadError::new(span, Problem::ReservedName(name.to_owned())))
    }
}

/// The value a literal is, as a parameter of `kind` takes it: through [`value_from_literal`],
/// as the editor makes a typed value.
fn literal_value(kind: Kind, value: &LiteralValue, written: &Expr) -> Result<Value, ReadError> {
    Ok(match value {
        LiteralValue::Integer(digits) => {
            let integer = i64::from_str(digits).map_err(|_| {
                ReadError::new(written.span, Problem::IntegerOutOfRange(digits.clone()))
            })?;
            value_from_literal(&EditorLiteral::Integer(integer), kind)
        }
        LiteralValue::Float(digits) => {
            // The syntax gives a float's digits as Rust reads them; one too large is infinite,
            // which the catalogue refuses.
            let float = f64::from_str(digits).unwrap_or(f64::NAN);
            value_from_literal(&EditorLiteral::Float(float), kind)
        }
        LiteralValue::String(string) => match kind {
            Kind::Column => Value::Columns(vec![string.clone()]),
            Kind::Choice(_) => Value::Choice(string.clone()),
            _ => value_from_literal(&EditorLiteral::String(string.clone()), kind),
        },
        LiteralValue::True => Value::Boolean(Some(true)),
        LiteralValue::False => Value::Boolean(Some(false)),
        LiteralValue::None => match kind {
            Kind::TimeZone => Value::TimeZone(None),
            _ => Value::Boolean(None),
        },
    })
}

/// An expression: one whose root is `pl.<function>(…)`, an input or `...`, or a numeric
/// literal, `True` or `False` alone, which is `pl.lit` of it.
fn read_expression(
    written: &Expr,
    policy: TimeZonePolicy,
) -> Result<(Expression, ExpressionSpans), ReadError> {
    let word = |expression: Expression| {
        Ok((
            expression,
            ExpressionSpans {
                root: spans::Root::Word(written.span),
                methods: Vec::new(),
            },
        ))
    };
    match &written.kind {
        ExprKind::Literal(literal) => match literal.value {
            LiteralValue::String(_) => {
                Err(ReadError::new(written.span, Problem::StringForAnExpression))
            }
            LiteralValue::None => Err(ReadError::new(written.span, Problem::NoneForAnExpression)),
            _ => literal_expression(&literal.value, written),
        },
        ExprKind::Ellipsis => word(Expression::hole()),
        ExprKind::Name(name) => word(Expression::input(free(name, written.span)?)),
        ExprKind::List(_) | ExprKind::Dict(_) => Err(form(Kind::Expression(&[]), written)),
        ExprKind::Trailed(trailed) => primary_expression(trailed, policy),
    }
}

/// `pl.lit` of a numeric literal, `True` or `False` written alone.
fn literal_expression(
    value: &LiteralValue,
    written: &Expr,
) -> Result<(Expression, ExpressionSpans), ReadError> {
    let entry = dageist_catalog::entry("polars.lit").ok_or_else(|| {
        ReadError::new(written.span, Problem::UnknownName(format!("{POLARS}.lit")))
    })?;
    let value = literal_value(Kind::Value(ValueType::Any), value, written)?;
    let call = checked_call(entry, [("value", value)])
        .map_err(|refusal| refused(written.span, refusal))?;
    let expression = checked_expression(Root::Call(call), Vec::new())
        .map_err(|refusal| refused(written.span, refusal))?;
    Ok((
        expression,
        ExpressionSpans {
            root: spans::Root::Call(CallSpans {
                name: written.span,
                parameters: vec![("value", ValueSpans::leaf(written.span))],
            }),
            methods: Vec::new(),
        },
    ))
}

fn primary_expression(
    expression: &Trailed,
    policy: TimeZonePolicy,
) -> Result<(Expression, ExpressionSpans), ReadError> {
    let groups = groups(&expression.trailers)?;
    let head = &expression.head;
    let (root, start_spans, rest, mut class) = match &head.kind {
        ExprKind::Name(name) if name == POLARS || name == DAGEIST => {
            let first = groups
                .first()
                .ok_or_else(|| ReadError::new(head.span, Problem::NotCalled))?;
            first.no_step_name()?;
            let (arguments, _) = first.called()?;
            let module = if name == POLARS { "polars" } else { "dageist" };
            let entry = resolve(Owner::Function(module), first)?;
            let (call, spans) = bind(entry, arguments, first.name_span(), policy)?;
            (
                Root::Call(call),
                spans::Root::Call(spans),
                &groups[1..],
                names::class_given(entry),
            )
        }
        ExprKind::Name(name) => (
            Root::Input(free(name, head.span)?),
            spans::Root::Word(head.span),
            &groups[..],
            "Expr",
        ),
        ExprKind::Ellipsis => (
            Root::Hole,
            spans::Root::Word(head.span),
            &groups[..],
            "Expr",
        ),
        ExprKind::Literal(_) => {
            return Err(ReadError::new(head.span, Problem::MethodOfALiteral));
        }
        _ => return Err(form(Kind::Expression(&[]), head)),
    };
    let mut methods = Vec::with_capacity(rest.len());
    let mut link_spans = Vec::with_capacity(rest.len());
    for group in rest {
        group.no_step_name()?;
        let (arguments, _) = group.called()?;
        let entry = resolve(Owner::Method(class), group)?;
        let (call, spans) = bind(entry, arguments, group.name_span(), policy)?;
        class = names::class_given(entry);
        methods.push(call);
        link_spans.push(spans);
    }
    let spans = ExpressionSpans {
        root: start_spans,
        methods: link_spans,
    };
    match checked_expression(root, methods) {
        Ok(expression) => Ok((expression, spans)),
        Err(refusal) => Err(refused(spans.locate(refusal.location().path()), refusal)),
    }
}

/// A dtype, written as Python Polars writes one: `pl.Int64`, `pl.List(pl.String)`,
/// `pl.Datetime("ms", "UTC")`, `pl.Duration(time_unit="us")`, `pl.Categorical`,
/// `pl.Enum(["a", "b"])`. The engine reads it from its own spelling, which Python Polars prints.
fn read_dtype(written: &Expr, policy: TimeZonePolicy) -> Result<Value, ReadError> {
    let spelling = dtype_spelling(written, policy)?;
    DocumentDtype::parse(&spelling, policy)
        .map(Value::Dtype)
        .map_err(|error| ReadError::new(written.span, Problem::Dtype(error)))
}

/// The spelling of the `Enum` that `written` is, of the categories its one argument lists, given
/// by position or as `categories`.
fn enum_spelling(
    written: &Expr,
    arguments: &[Argument],
    policy: TimeZonePolicy,
) -> Result<String, ReadError> {
    let not_one = || form(Kind::Dtype, written);
    let [argument] = arguments else {
        return Err(not_one());
    };
    let value = match &argument.kind {
        ArgumentKind::Positional(value) => value,
        ArgumentKind::Keyword { name, value, .. } if name == "categories" => value,
        _ => return Err(not_one()),
    };
    let ExprKind::List(items) = &value.kind else {
        return Err(not_one());
    };
    let categories = items
        .iter()
        .map(|item| match &item.kind {
            ExprKind::Literal(literal) => match &literal.value {
                LiteralValue::String(string) => Ok(string.clone()),
                _ => Err(not_one()),
            },
            _ => Err(not_one()),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let dtype = Dtype::Enum(EnumCategories::listed_of(categories));
    DocumentDtype::new(dtype, policy)
        .map(|dtype| dtype.to_string())
        .map_err(|error| ReadError::new(written.span, Problem::Dtype(error)))
}

fn dtype_spelling(written: &Expr, policy: TimeZonePolicy) -> Result<String, ReadError> {
    let not_one = || form(Kind::Dtype, written);
    let ExprKind::Trailed(trailed) = &written.kind else {
        return Err(not_one());
    };
    if !matches!(&trailed.head.kind, ExprKind::Name(name) if name == POLARS) {
        return Err(not_one());
    }
    match trailed.trailers.as_slice() {
        [Trailer::Attribute { name, .. }] => Ok(match name.as_str() {
            "Datetime" => "Datetime(time_unit='us', time_zone=None)".to_owned(),
            "Duration" => "Duration(time_unit='us')".to_owned(),
            other => other.to_owned(),
        }),
        [
            Trailer::Attribute { name, .. },
            Trailer::Call { arguments, .. },
        ] => {
            let parameters: &[(&str, Option<&str>)] = match name.as_str() {
                "List" => &[("inner", None)],
                "Datetime" => &[("time_unit", Some("'us'")), ("time_zone", Some("None"))],
                "Duration" => &[("time_unit", Some("'us'"))],
                "Enum" => return enum_spelling(written, arguments, policy),
                _ => return Err(not_one()),
            };
            let mut given: Vec<Option<&Expr>> = vec![None; parameters.len()];
            for (at, argument) in arguments.iter().enumerate() {
                let slot = match &argument.kind {
                    ArgumentKind::Positional(value) => Some((at, value)),
                    ArgumentKind::Keyword { name, value, .. } => parameters
                        .iter()
                        .position(|(known, _)| known == name)
                        .map(|slot| (slot, value)),
                    _ => None,
                };
                match slot {
                    Some((slot, value)) if slot < given.len() && given[slot].is_none() => {
                        given[slot] = Some(value);
                    }
                    _ => return Err(not_one()),
                }
            }
            let mut parts = Vec::with_capacity(parameters.len());
            for ((parameter, default), value) in parameters.iter().zip(given) {
                let part = match (value, *parameter) {
                    (Some(inner), "inner") => dtype_spelling(inner, policy)?,
                    (Some(value), _) => match &value.kind {
                        ExprKind::Literal(literal) => match &literal.value {
                            LiteralValue::String(string) => format!("'{string}'"),
                            LiteralValue::None if *parameter == "time_zone" => "None".to_owned(),
                            _ => return Err(not_one()),
                        },
                        _ => return Err(not_one()),
                    },
                    (None, _) => match default {
                        Some(default) => (*default).to_owned(),
                        None => return Err(not_one()),
                    },
                };
                parts.push(if *parameter == "inner" {
                    part
                } else {
                    format!("{parameter}={part}")
                });
            }
            Ok(format!("{name}({})", parts.join(", ")))
        }
        _ => Err(not_one()),
    }
}
