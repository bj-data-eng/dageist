//! Writing a step document in the text form, which reads back as the same document.

use dageist_catalog::{Body, Entry, Kind, Parameter, Shape, ValueType, Variadic};
use dageist_editor::document::{Document, Reader, Start, Writer};
use dageist_engine_contract::{Call, Expression, Location, Root, Segment, Value};
use dageist_syntax::{Argument, ArgumentKind, Comment, Expr, ExprKind, KEYWORDS, Trailer, print};

use crate::error::{WriteError, WriteProblem};
use crate::names::{self, FRAME};
use crate::read::{escaped, is_a_pattern, takes_glob, with_source};

/// The document in the text form: method calls on the table of the start, `lf`,
/// `pl.LazyFrame()` or a reader such as `pl.scan_parquet("a.parquet")`, with a step to a line, and
/// the writer, such as `.sink_parquet("out.parquet")`, as the last call,
/// laid out by [`dageist_syntax::print`]. A step that is a function of tables, such as `concat`,
/// stands around the steps before it: `pl.concat([lf, other])`, whose first item holds them.
///
/// A step is written without its name where reading gives it that name, as the step editor names
/// a new step, and with a `# step:` comment on the line before its dot, or before the `pl` of a
/// function of tables, where it is named otherwise. Each call's arguments are written in the order
/// the document holds them: the first, and those Python needs, by position as long as every one
/// before them is, a starred parameter's items by position or after `*`, and the rest by name. A
/// list of one for a parameter of many is written as its item, and an expression that is `pl.lit`
/// of a numeric literal, `True` or `False` alone is written bare.
///
/// Reading the text gives a document equal to this one, with one exception: Python reads no `*`
/// after a `**`, so where a call holds a starred parameter's items after pairs that are written as
/// a dict after `**`, because a key is no Python name, the items are written before the pairs, and
/// read back in that order.
///
/// # Errors
///
/// When an input or a table is named by what is no Python identifier, or by `lf`, `pl`, `dg` or a
/// Python keyword, which the text form cannot hold as a bare name. When a function of tables is
/// given no `items`.
pub fn write(document: &Document) -> Result<String, WriteError> {
    let steps = document.steps();
    let reader = match document.start() {
        Start::ConnectedTable | Start::Empty => None,
        Start::Reader(reader) => Some(reader),
    };
    // The reader is named with the steps, before them, and the writer after them.
    let ids: Vec<(&Call, &str)> = reader
        .iter()
        .map(|reader| (reader.call(), reader.id().as_str()))
        .chain(steps.iter().map(|step| (step.call(), step.id().as_str())))
        .chain(
            document
                .writer()
                .map(|writer| (writer.call(), writer.id().as_str())),
        )
        .collect();
    let mut named = named_steps(&ids).into_iter();
    let mut written = match document.start() {
        Start::ConnectedTable => Expr::name(FRAME),
        Start::Empty => empty_frame(),
        Start::Reader(reader) => read_by(reader, named.next().unwrap_or_default())?,
    };
    for (at, (step, named)) in steps.iter().zip(&mut named).enumerate() {
        let location = Location::of_step(at, Some(step.id().clone()));
        let entry = names::entry_of(step.call());
        let (_, attributes) = names::written(entry);
        let comments = if named {
            vec![step_comment_of(step.id().as_str())]
        } else {
            Vec::new()
        };
        if names::is_of_tables(entry) {
            written = of_tables(written, step.call(), attributes, comments, &location)?;
            continue;
        }
        let mut methods = Vec::new();
        for (index, name) in attributes.into_iter().enumerate() {
            methods.push(attribute(
                name,
                if index == 0 {
                    comments.clone()
                } else {
                    Vec::new()
                },
            ));
        }
        methods.push(Trailer::call(arguments(step.call(), &location)?));
        // The calls on a group by that a step that groups holds follow it, each a call of its own.
        for (at, call) in step.methods().iter().enumerate() {
            let (_, attributes) = names::written(names::entry_of(call));
            for name in attributes {
                methods.push(attribute(name, Vec::new()));
            }
            methods.push(Trailer::call(arguments(
                call,
                &location.clone().then(Segment::Method(at)),
            )?));
        }
        written = Expr::trailed(written, methods);
    }
    if let Some(writer) = document.writer() {
        written = written_by(written, writer, named.next().unwrap_or_default())?;
    }
    Ok(print(&written))
}

/// The call of the reader `reader`, such as `pl.scan_parquet("a.parquet")`, with a `# step:`
/// comment before its `pl` where it is `named`. A path that Python reads as a pattern is given
/// `glob=False`, and where the reader has no `glob`, it is written with each pattern character in
/// brackets.
fn read_by(reader: &Reader, named: bool) -> Result<Expr, WriteError> {
    let call = reader.call();
    let entry = names::entry_of(call);
    let (_, attributes) = names::written(entry);
    let pattern = match call.argument("source") {
        Some(Value::Path(path)) if is_a_pattern(path) => Some(path),
        _ => None,
    };
    let arguments = match pattern {
        Some(path) if !takes_glob(entry) => arguments(
            &with_source(entry, call, &escaped(path)),
            &Location::of_start(),
        )?,
        _ => {
            let mut arguments = arguments(call, &Location::of_start())?;
            if pattern.is_some() {
                arguments.push(Argument::new(ArgumentKind::Keyword {
                    name: "glob".to_owned(),
                    name_span: dageist_syntax::Span::default(),
                    value: python(&Value::Boolean(Some(false))),
                }));
            }
            arguments
        }
    };
    let mut trailers: Vec<Trailer> = attributes
        .into_iter()
        .map(|name| attribute(name, Vec::new()))
        .collect();
    trailers.push(Trailer::call(arguments));
    let mut written = Expr::trailed(Expr::name(names::POLARS), trailers);
    if named && let ExprKind::Trailed(trailed) = &mut written.kind {
        trailed.comments = vec![step_comment_of(reader.id().as_str())];
    }
    Ok(written)
}

/// The call of the writer `writer` after `table`, such as `.sink_parquet("out.parquet")`, with a
/// `# step:` comment before its dot where it is `named`.
fn written_by(table: Expr, writer: &Writer, named: bool) -> Result<Expr, WriteError> {
    let (_, attributes) = names::written(names::entry_of(writer.call()));
    let comments = if named {
        vec![step_comment_of(writer.id().as_str())]
    } else {
        Vec::new()
    };
    let mut trailers: Vec<Trailer> = attributes
        .into_iter()
        .map(|name| attribute(name, comments.clone()))
        .collect();
    trailers.push(Trailer::call(arguments(
        writer.call(),
        &Location::of_writer(),
    )?));
    Ok(Expr::trailed(table, trailers))
}

/// The `# step:` comment that names a step, a reader or a writer `name`.
fn step_comment_of(name: &str) -> Comment {
    Comment::new(format!(" step: {}", step_name(name)))
}

/// `pl.LazyFrame()`, the table of an empty start.
fn empty_frame() -> Expr {
    Expr::trailed(
        Expr::name(names::POLARS),
        vec![
            attribute(names::LAZY_FRAME, Vec::new()),
            Trailer::call(Vec::new()),
        ],
    )
}

fn attribute(name: &str, comments: Vec<Comment>) -> Trailer {
    Trailer::Attribute {
        dot: dageist_syntax::Span::default(),
        name: name.to_owned(),
        name_span: dageist_syntax::Span::default(),
        comments,
    }
}

/// A step that is a function of tables, such as `pl.concat([lf, other])`: the steps before it,
/// written in `first`, are the first item of its list `items`, and `comments` stand before `pl`.
/// The list is written by position where the document holds `items` first, and every other
/// argument by name.
fn of_tables(
    first: Expr,
    call: &Call,
    attributes: Vec<&str>,
    comments: Vec<Comment>,
    location: &Location,
) -> Result<Expr, WriteError> {
    let at = under(location, Segment::Parameter("items".to_owned()));
    let Some(given) = call.argument("items") else {
        return Err(WriteError::new(at, WriteProblem::NoItems));
    };
    let mut list = vec![first];
    if let Value::List(items) = given {
        for (index, item) in items.iter().enumerate() {
            list.push(value(item, &under(&at, Segment::Item(index)))?);
        }
    }
    let list = Expr::new(ExprKind::List(list));
    let entry = names::entry_of(call);
    let mut list = Some(list);
    let mut written = Vec::with_capacity(call.arguments().len() + 1);
    for given in call.arguments() {
        let Some(parameter) = entry
            .parameters()
            .iter()
            .find(|parameter| parameter.name() == given.parameter())
        else {
            continue;
        };
        if parameter.name() == "items" {
            let Some(list) = list.take() else {
                continue;
            };
            written.push(if written.is_empty() {
                Argument::new(ArgumentKind::Positional(list))
            } else {
                keyword(parameter, list)
            });
        } else {
            let at = under(location, Segment::Parameter(parameter.name().to_owned()));
            written.push(keyword(parameter, value_of(parameter, given.value(), &at)?));
        }
    }
    let mut trailers: Vec<Trailer> = attributes
        .into_iter()
        .map(|name| attribute(name, Vec::new()))
        .collect();
    trailers.push(Trailer::call(written));
    let mut called = Expr::trailed(Expr::name(names::POLARS), trailers);
    if let ExprKind::Trailed(trailed) = &mut called.kind {
        trailed.comments = comments;
    }
    Ok(called)
}

/// One expression as text on one line, as [`write()`] writes it inside a document. An integer or
/// float literal, `True` or `False` that is `pl.lit` of it alone is written bare. Every other
/// expression is written as its root and its methods. `location` is where the document holds it,
/// which an error names. [`write()`] breaks an expression too long for its line across lines; this
/// writes it on one, whatever its length.
///
/// # Errors
///
/// When the root of the expression is an input named by what is no Python identifier, or by `lf`,
/// `pl`, `dg` or a Python keyword. The text form cannot hold such a name as a bare name.
pub fn write_expression(
    expression: &Expression,
    location: &Location,
) -> Result<String, WriteError> {
    let written = self::expression(expression, location)?;
    Ok(dageist_syntax::print_line(&written)
        .expect("an expression is written with no comment, which only a step's name has"))
}

/// Which of the calls and names `steps` are written with their names, the reader of the start
/// first: those reading would name otherwise. Writing a name takes it before names are made,
/// which can change what another step is made, so the steps to name are found again until no
/// more are.
fn named_steps(steps: &[(&Call, &str)]) -> Vec<bool> {
    let stems: Vec<&str> = steps
        .iter()
        .map(|(call, _)| names::stem(names::entry_of(call)))
        .collect();
    let mut named = vec![false; steps.len()];
    loop {
        let given: Vec<Option<&str>> = steps
            .iter()
            .zip(&named)
            .map(|((_, id), named)| named.then_some(*id))
            .collect();
        let made = names::default_names(&stems, &given);
        let mut more = false;
        for (((_, id), made), named) in steps.iter().zip(made).zip(named.iter_mut()) {
            if !*named && made != *id {
                *named = true;
                more = true;
            }
        }
        if !more {
            return named;
        }
    }
}

fn step_name(name: &str) -> String {
    if names::is_bare_step_name(name) {
        name.to_owned()
    } else {
        dageist_editor::document::value_python(&Value::String(name.to_owned())).unwrap_or_default()
    }
}

/// A scalar as source text, as the engine writes it, parsed as a tree.
fn python(value: &Value) -> Expr {
    let text = dageist_editor::document::value_python(value)
        .expect("a value that is no list, pairs or expression has Python's words");
    dageist_syntax::parse(&text)
        .expect("the engine writes a value as Python reads it")
        .expression
}

fn under(location: &Location, segment: Segment) -> Location {
    location.clone().then(segment)
}

/// The arguments of `call`, in the order the document holds them.
///
/// An argument is written by position while every one before it is, it is for the next parameter
/// Python binds by position, and it is the first such parameter or one Python needs. A starred
/// parameter's items are written by position where every parameter before it is, after `*` where
/// an argument by name comes first, and by name where a parameter before it is not given, which
/// Python could not bind. Any other argument is written by name.
fn arguments(call: &Call, location: &Location) -> Result<Vec<Argument>, WriteError> {
    let entry = names::entry_of(call);
    let parameters = entry.parameters();
    let mut slots = Vec::new();
    for parameter in parameters {
        if parameter.variadic() == Some(Variadic::Kwargs) || parameter.is_keyword_only() {
            continue;
        }
        slots.push(parameter.name());
        if parameter.variadic() == Some(Variadic::Args) {
            break;
        }
    }
    let mut written = Vec::with_capacity(call.arguments().len());
    let mut next = 0;
    let mut by_position = true;
    for given in call.arguments() {
        let Some(parameter) = parameters
            .iter()
            .find(|parameter| parameter.name() == given.parameter())
        else {
            continue;
        };
        let at = under(location, Segment::Parameter(parameter.name().to_owned()));
        let is_next = slots.get(next) == Some(&parameter.name());
        match (parameter.variadic(), given.value()) {
            (Some(Variadic::Kwargs), Value::Pairs(pairs)) => {
                written.extend(keyword_pairs(entry, pairs, &at)?);
                by_position = false;
            }
            (Some(Variadic::Args), Value::List(items)) if is_next => {
                let values = items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| value(item, &under(&at, Segment::Item(index))))
                    .collect::<Result<Vec<_>, _>>()?;
                if by_position && !values.is_empty() {
                    written.extend(
                        values
                            .into_iter()
                            .map(|value| Argument::new(ArgumentKind::Positional(value))),
                    );
                } else {
                    written.push(Argument::new(ArgumentKind::Spread(Expr::new(
                        ExprKind::List(values),
                    ))));
                }
                next += 1;
                by_position = false;
            }
            (None, held) if by_position && is_next && (next == 0 || parameter.is_needed()) => {
                written.push(Argument::new(ArgumentKind::Positional(value_of(
                    parameter, held, &at,
                )?)));
                next += 1;
            }
            (_, held) => {
                written.push(keyword(parameter, value_of(parameter, held, &at)?));
                by_position = false;
            }
        }
    }
    // Python reads no `*` after a `**`: where a document holds a starred parameter after pairs
    // that are written as a dict, its items are written before them.
    if let Some(pairs) = written
        .iter()
        .position(|argument| matches!(argument.kind, ArgumentKind::SpreadPairs(_)))
        && let Some(spread) = written
            .iter()
            .rposition(|argument| matches!(argument.kind, ArgumentKind::Spread(_)))
        && spread > pairs
    {
        let moved = written.remove(spread);
        written.insert(pairs, moved);
    }
    Ok(written)
}

fn keyword(parameter: &Parameter, value: Expr) -> Argument {
    Argument::new(ArgumentKind::Keyword {
        name: parameter.name().to_owned(),
        name_span: dageist_syntax::Span::default(),
        value,
    })
}

/// The pairs of a double-starred parameter: each by name where every key is a Python name that
/// no parameter of the entry has and no other pair repeats, and a dict after `**` where one is
/// not, since Python reads no name twice.
fn keyword_pairs(
    entry: &Entry,
    pairs: &[(Value, Value)],
    location: &Location,
) -> Result<Vec<Argument>, WriteError> {
    let names: Option<Vec<&str>> = pairs
        .iter()
        .map(|(key, _)| match key {
            Value::Columns(names) => match names.as_slice() {
                [name]
                    if is_name(name)
                        && !entry
                            .parameters()
                            .iter()
                            .any(|parameter| parameter.name() == name) =>
                {
                    Some(name.as_str())
                }
                _ => None,
            },
            _ => None,
        })
        .collect();
    match names {
        Some(names)
            if !names.is_empty()
                && names
                    .iter()
                    .enumerate()
                    .all(|(at, name)| !names[..at].contains(name)) =>
        {
            names
                .into_iter()
                .zip(pairs)
                .enumerate()
                .map(|(index, (name, (_, entry_value)))| {
                    Ok(Argument::new(ArgumentKind::Keyword {
                        name: name.to_owned(),
                        name_span: dageist_syntax::Span::default(),
                        value: value(entry_value, &under(location, Segment::Value(index)))?,
                    }))
                })
                .collect()
        }
        _ => Ok(vec![Argument::new(ArgumentKind::SpreadPairs(dict(
            pairs, location,
        )?))]),
    }
}

/// Whether `name` is a Python name a keyword argument can have.
fn is_name(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
        && !KEYWORDS.contains(&name)
}

/// The argument for `parameter`: a body is written as an expression, never as a literal alone,
/// which Python refuses of it. A list of one for a parameter of many is its item, where the
/// item is not written as a list itself and Python takes the item alone, which it does not take of
/// integers, as `reshape`'s `dimensions`, or of `new_columns`.
fn value_of(parameter: &Parameter, given: &Value, location: &Location) -> Result<Expr, WriteError> {
    if parameter.body().is_some_and(Body::is_over_elements)
        && let Value::Expression(body) = given
    {
        return written(body, location);
    }
    if parameter.shape() == Shape::Many
        && parameter.variadic().is_none()
        && parameter.kind() != Kind::Value(ValueType::Integer)
        && !parameter.takes_a_list_alone()
        && let Value::List(items) = given
        && let [item] = items.as_slice()
        && !is_list(item)
    {
        return value(item, &under(location, Segment::Item(0)));
    }
    value(given, location)
}

/// Whether `value` is written as a list.
fn is_list(value: &Value) -> bool {
    match value {
        Value::List(_) => true,
        Value::Columns(names) => names.len() != 1,
        _ => false,
    }
}

fn value(value: &Value, location: &Location) -> Result<Expr, WriteError> {
    Ok(match value {
        Value::Expression(inner) => expression(inner, location)?,
        Value::List(items) => Expr::new(ExprKind::List(
            items
                .iter()
                .enumerate()
                .map(|(index, item)| self::value(item, &under(location, Segment::Item(index))))
                .collect::<Result<_, _>>()?,
        )),
        Value::Pairs(pairs) => dict(pairs, location)?,
        Value::Table(name) => free(name, location)?,
        scalar => python(scalar),
    })
}

fn dict(pairs: &[(Value, Value)], location: &Location) -> Result<Expr, WriteError> {
    Ok(Expr::new(ExprKind::Dict(
        pairs
            .iter()
            .enumerate()
            .map(|(index, (key, entry_value))| {
                Ok((
                    value(key, &under(location, Segment::Key(index)))?,
                    value(entry_value, &under(location, Segment::Value(index)))?,
                ))
            })
            .collect::<Result<_, WriteError>>()?,
    )))
}

fn free(name: &str, location: &Location) -> Result<Expr, WriteError> {
    if names::is_free(name) {
        Ok(Expr::name(name))
    } else {
        Err(WriteError::new(
            location.clone(),
            WriteProblem::Name(name.to_owned()),
        ))
    }
}

/// An expression. Where it is `pl.lit` of a numeric literal, `True` or `False` with no method after
/// it, it is that value alone. Otherwise it is its root and its methods.
fn expression(expression: &Expression, location: &Location) -> Result<Expr, WriteError> {
    if let Some(value) = literal_without_dtype(expression) {
        return Ok(python(value));
    }
    written(expression, location)
}

/// The root of an expression and its methods.
fn written(expression: &Expression, location: &Location) -> Result<Expr, WriteError> {
    let head = match expression.root() {
        Root::Hole => Expr::new(ExprKind::Ellipsis),
        Root::Input(name) => free(name, &under(location, Segment::Root))?,
        Root::Call(call) => {
            let (before, attributes) = names::written(names::entry_of(call));
            let mut trailers: Vec<Trailer> =
                attributes.into_iter().map(Trailer::attribute).collect();
            trailers.push(Trailer::call(arguments(
                call,
                &under(location, Segment::Root),
            )?));
            Expr::trailed(Expr::name(before.unwrap_or(names::POLARS)), trailers)
        }
    };
    let mut methods = Vec::new();
    for (index, method) in expression.methods().iter().enumerate() {
        let (_, attributes) = names::written(names::entry_of(method));
        methods.extend(attributes.into_iter().map(Trailer::attribute));
        methods.push(Trailer::call(arguments(
            method,
            &under(location, Segment::Method(index)),
        )?));
    }
    Ok(Expr::trailed(head, methods))
}

/// The numeric literal, `True` or `False` an expression is, where it is `pl.lit` of it alone,
/// which Python Polars takes the same when it is written bare in a `select` and in most contexts,
/// and not where the method reads the Python type of its argument: `fill_null` picks the columns
/// it fills by it and `unique` refuses a bare integer as a key, so `lf.fill_null(pl.lit(0))` and
/// `lf.unique(pl.lit(5))` are not written as Python reads them (issue #408).
fn literal_without_dtype(expression: &Expression) -> Option<&Value> {
    let Root::Call(call) = expression.root() else {
        return None;
    };
    if !expression.methods().is_empty() || call.entry_id() != "polars.lit" {
        return None;
    }
    match call.arguments() {
        [given] if given.parameter() == "value" => match given.value() {
            // `None` alone is no value to Python Polars where a parameter defaults to it, but the
            // parameter left out, so `pl.lit(None)` is written out.
            value @ (Value::Integer(_) | Value::Float(_) | Value::Boolean(Some(_))) => Some(value),
            _ => None,
        },
        _ => None,
    }
}
