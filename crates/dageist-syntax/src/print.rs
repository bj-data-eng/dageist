//! Writing a tree as source text that parses back to the same tree.
//!
//! What fits on a line is written on one. What does not is broken, four spaces deeper for each
//! bracket: the items of a call, a list or a dict one to a line, each followed by a comma, and a
//! [`Trailed`] at each of its calls, a dot starting each line. The outermost `Trailed` is broken at
//! each of its calls whenever it has more than one, so that a sequence of steps reads a step to a
//! line, and is then put in brackets, as Python needs to parse it across lines.

use crate::tree::{Argument, ArgumentKind, Expr, ExprKind, LiteralValue, Trailed, Trailer};

/// How many characters a line may hold, as the common Python formatters hold it.
pub const WIDTH: usize = 88;

const INDENT: usize = 4;

/// `expression` as source text, ending with a new line.
///
/// Parsing it gives the same tree, apart from spans, brackets that only grouped, and comments
/// that stood before no attribute, which a parsed tree holds apart and printing leaves out. A
/// comment of an attribute is written on a line of its own before the attribute's dot, and a
/// comment of a [`Trailed`], made in code, on a line of its own before its head. Parsing the
/// text then holds such a comment apart. Printing the tree parsed from printed source text gives
/// the same source text, but for the comments before a head.
#[must_use]
pub fn print(expression: &Expr) -> String {
    let mut text = match &expression.kind {
        ExprKind::Trailed(trailed) if top_broken(expression, trailed) => {
            let pad = " ".repeat(INDENT);
            format!("(\n{pad}{}\n)", broken_trailed(trailed, INDENT, true))
        }
        _ => render(expression, 0, WIDTH),
    };
    text.push('\n');
    text
}

/// `expression` on one line, as [`print`] writes it where it fits on one, with no new line at its
/// end; `None` where it holds a comment, which a line cannot hold.
#[must_use]
pub fn print_line(expression: &Expr) -> Option<String> {
    flat(expression)
}

/// Whether the outermost [`Trailed`] is written broken at its [`Trailer`]s, which Python parses
/// across lines only in brackets: where it has more than one call or a comment of an attribute, or
/// does not fit on a line and has more than one segment to break at. A comment before the head
/// takes a line of its own with no brackets.
fn top_broken(expression: &Expr, trailed: &Trailed) -> bool {
    if calls(trailed) > 1 || has_comments(trailed) {
        return true;
    }
    let fits = flat(expression).is_some_and(|text| width(&text) <= WIDTH);
    !fits && segments(trailed).len() > 1
}

fn calls(trailed: &Trailed) -> usize {
    trailed
        .trailers
        .iter()
        .filter(|trailer| matches!(trailer, Trailer::Call { .. }))
        .count()
}

fn has_comments(trailed: &Trailed) -> bool {
    trailed.trailers.iter().any(
        |trailer| matches!(trailer, Trailer::Attribute { comments, .. } if !comments.is_empty()),
    )
}

fn width(text: &str) -> usize {
    text.chars().count()
}

/// The expression on one line, or `None` where it holds a comment and cannot be.
fn flat(expression: &Expr) -> Option<String> {
    Some(match &expression.kind {
        ExprKind::Name(name) => name.clone(),
        ExprKind::Literal(literal) => literal.written.clone(),
        ExprKind::Ellipsis => "...".to_owned(),
        ExprKind::List(items) => format!(
            "[{}]",
            items
                .iter()
                .map(flat)
                .collect::<Option<Vec<_>>>()?
                .join(", ")
        ),
        ExprKind::Dict(entries) => format!(
            "{{{}}}",
            entries
                .iter()
                .map(|(key, value)| Some(format!("{}: {}", flat(key)?, flat(value)?)))
                .collect::<Option<Vec<_>>>()?
                .join(", ")
        ),
        ExprKind::Trailed(trailed) => {
            if !trailed.comments.is_empty() {
                return None;
            }
            let mut text = head(&trailed.head)?;
            for trailer in &trailed.trailers {
                text.push_str(&flat_trailer(trailer)?);
            }
            text
        }
    })
}

/// The head of a [`Trailed`] on one line. A numeric literal is put in brackets, as `1.abs` would
/// parse as a float literal.
fn head(expression: &Expr) -> Option<String> {
    let text = flat(expression)?;
    Some(match &expression.kind {
        ExprKind::Literal(literal)
            if matches!(
                literal.value,
                LiteralValue::Integer(_) | LiteralValue::Float(_)
            ) =>
        {
            format!("({text})")
        }
        _ => text,
    })
}

fn flat_trailer(trailer: &Trailer) -> Option<String> {
    match trailer {
        Trailer::Attribute { name, comments, .. } => {
            comments.is_empty().then(|| format!(".{name}"))
        }
        Trailer::Call { arguments, .. } => Some(format!(
            "({})",
            arguments
                .iter()
                .map(flat_argument)
                .collect::<Option<Vec<_>>>()?
                .join(", ")
        )),
    }
}

fn flat_argument(argument: &Argument) -> Option<String> {
    Some(match &argument.kind {
        ArgumentKind::Positional(value) => flat(value)?,
        ArgumentKind::Keyword { name, value, .. } => format!("{name}={}", flat(value)?),
        ArgumentKind::Spread(value) => format!("*{}", flat(value)?),
        ArgumentKind::SpreadPairs(value) => format!("**{}", flat(value)?),
    })
}

/// `expression` written from a column with `room` characters left on its line, its later lines
/// starting `indent` spaces in.
fn render(expression: &Expr, indent: usize, room: usize) -> String {
    if let Some(text) = flat(expression)
        && width(&text) <= room
    {
        return text;
    }
    match &expression.kind {
        ExprKind::List(items) => bracketed(
            '[',
            items.iter().map(|item| item_of(item)).collect(),
            ']',
            indent,
        ),
        ExprKind::Dict(entries) => bracketed(
            '{',
            entries
                .iter()
                .map(|(key, value)| -> Box<dyn Fn(usize, usize) -> String + '_> {
                    Box::new(move |indent, room| {
                        let key = render(key, indent, room);
                        let left = room.saturating_sub(width(last_line(&key)) + 2);
                        format!("{key}: {}", render(value, indent, left))
                    })
                })
                .collect(),
            '}',
            indent,
        ),
        ExprKind::Trailed(trailed) => render_trailed(trailed, indent, room),
        // A name, a literal or `...` is one token, and cannot be broken.
        _ => flat(expression).unwrap_or_default(),
    }
}

type Item<'a> = Box<dyn Fn(usize, usize) -> String + 'a>;

fn item_of(expression: &Expr) -> Item<'_> {
    Box::new(move |indent, room| render(expression, indent, room))
}

fn argument_item(argument: &Argument) -> Item<'_> {
    Box::new(move |indent, room| match &argument.kind {
        ArgumentKind::Positional(value) => render(value, indent, room),
        ArgumentKind::Keyword { name, value, .. } => format!(
            "{name}={}",
            render(value, indent, room.saturating_sub(width(name) + 1))
        ),
        ArgumentKind::Spread(value) => {
            format!("*{}", render(value, indent, room.saturating_sub(1)))
        }
        ArgumentKind::SpreadPairs(value) => {
            format!("**{}", render(value, indent, room.saturating_sub(2)))
        }
    })
}

/// The items between `open` and `close`, one to a line, each `INDENT` deeper than `indent` and
/// followed by a comma.
fn bracketed(open: char, items: Vec<Item<'_>>, close: char, indent: usize) -> String {
    if items.is_empty() {
        return format!("{open}{close}");
    }
    let inner = indent + INDENT;
    let pad = " ".repeat(inner);
    let mut text = format!("{open}\n");
    for item in items {
        // The comma after the item takes one character of the line.
        let room = WIDTH.saturating_sub(inner + 1);
        text.push_str(&pad);
        text.push_str(&item(inner, room));
        text.push_str(",\n");
    }
    text.push_str(&" ".repeat(indent));
    text.push(close);
    text
}

fn last_line(text: &str) -> &str {
    text.rsplit('\n').next().unwrap_or(text)
}

/// The [`Trailer`]s of a [`Trailed`] split where a line may start: at an attribute that is the
/// first `Trailer`, follows a call or has a comment, and at a call that follows a call or the head.
fn segments(trailed: &Trailed) -> Vec<&[Trailer]> {
    let mut cuts = Vec::new();
    for (at, trailer) in trailed.trailers.iter().enumerate() {
        let before = at.checked_sub(1).map(|before| &trailed.trailers[before]);
        let starts = match trailer {
            Trailer::Attribute { comments, .. } => {
                !comments.is_empty() || !matches!(before, Some(Trailer::Attribute { .. }))
            }
            Trailer::Call { .. } => !matches!(before, Some(Trailer::Attribute { .. })),
        };
        if starts {
            cuts.push(at);
        }
    }
    cuts.push(trailed.trailers.len());
    cuts.windows(2)
        .map(|pair| &trailed.trailers[pair[0]..pair[1]])
        .collect()
}

fn render_trailed(trailed: &Trailed, indent: usize, room: usize) -> String {
    let parts = segments(trailed);
    let first_commented = matches!(
        parts.first().and_then(|part| part.first()),
        Some(Trailer::Attribute { comments, .. }) if !comments.is_empty()
    );
    if parts.len() == 1 && !first_commented {
        let head_text = render_head(&trailed.head, indent, room);
        let left = room.saturating_sub(width(last_line(&head_text)));
        return format!(
            "{}{head_text}{}",
            head_comments(trailed, indent),
            segment(parts[0], indent, left)
        );
    }
    broken_trailed(trailed, indent, false)
}

/// The comments before the head of `trailed`, each on a line of its own, and the indent of the
/// line that follows them.
fn head_comments(trailed: &Trailed, indent: usize) -> String {
    let pad = " ".repeat(indent);
    trailed
        .comments
        .iter()
        .map(|comment| format!("#{}\n{pad}", comment.text))
        .collect()
}

/// Whether `head` is the name of a module, `pl` or `dg`, which its first attribute stays on the
/// line of.
fn is_module(head: &Expr) -> bool {
    matches!(&head.kind, ExprKind::Name(name) if name == "pl" || name == "dg")
}

fn render_head(expression: &Expr, indent: usize, room: usize) -> String {
    match head(expression) {
        Some(text) if width(&text) <= room => text,
        _ => render(expression, indent, room),
    }
}

/// The [`Trailed`] with each segment on a line of its own, starting `indent` spaces in. The first
/// segment stays on the head's line unless it has a comment, or `head_alone` and the head is no
/// module.
fn broken_trailed(trailed: &Trailed, indent: usize, head_alone: bool) -> String {
    let pad = " ".repeat(indent);
    let room = WIDTH.saturating_sub(indent);
    let head_alone = head_alone && !is_module(&trailed.head);
    let mut text = head_comments(trailed, indent) + &render_head(&trailed.head, indent, room);
    for (at, part) in segments(trailed).into_iter().enumerate() {
        let comments = match part.first() {
            Some(Trailer::Attribute { comments, .. }) => comments.as_slice(),
            _ => &[],
        };
        if at == 0 && !head_alone && comments.is_empty() {
            let left = room.saturating_sub(width(last_line(&text)));
            text.push_str(&segment(part, indent, left));
            continue;
        }
        for comment in comments {
            text.push('\n');
            text.push_str(&pad);
            text.push('#');
            text.push_str(&comment.text);
        }
        text.push('\n');
        text.push_str(&pad);
        text.push_str(&segment(part, indent, room));
    }
    text
}

/// A segment of a [`Trailed`]: its attributes, then its call, whose arguments are broken where they
/// do not fit in `room`.
fn segment(trailers: &[Trailer], indent: usize, room: usize) -> String {
    let mut text = String::new();
    for trailer in trailers {
        match trailer {
            Trailer::Attribute { name, .. } => {
                text.push('.');
                text.push_str(name);
            }
            Trailer::Call { arguments, .. } => {
                let flat_call = flat_trailer(trailer);
                let left = room.saturating_sub(width(&text));
                match flat_call {
                    Some(call) if width(&call) <= left => text.push_str(&call),
                    _ => {
                        text.push_str(&bracketed(
                            '(',
                            arguments.iter().map(argument_item).collect(),
                            ')',
                            indent,
                        ));
                    }
                }
            }
        }
    }
    text
}
