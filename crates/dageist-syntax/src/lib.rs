//! The notation of dageist's steps in their text form, without Polars: a subset of Python's
//! expressions, parsed into a tree whose every node knows its line and column, and printed back.
//!
//! The subset is what a sequence of Polars method calls needs, such as
//!
//! ```text
//! lf.with_columns(
//!     pl.col("ordered_at").shift(1).over(pl.col("customer_id")).alias("previous_order"),
//! )
//! ```
//!
//! bare names, decimal numeric literals, strings in single or double quotes, raw strings, `True`,
//! `False`, `None`, `...`, lists, dicts, attributes and calls with positional and keyword
//! arguments, `*` and `**`, and comments. What Python has beyond it is refused by name: an
//! assignment, a lambda, an import, a loop, a comprehension, an operator, a subscript, a
//! conditional expression. This crate does not know what the names mean; `dageist-text` reads a
//! tree as a step document, against the catalogue.
//!
//! [`parse`] parses source text as a [`SyntaxTree`], or refuses it with a [`SyntaxError`] that says
//! where and why. [`print()`] writes an [`Expr`] as source text that parses back to the same
//! tree, laid out within [`WIDTH`] characters a line where it can be.

#![forbid(unsafe_code)]

mod error;
mod lex;
mod parse;
mod print;
mod span;
mod tree;

pub use error::{MAX_DEPTH, SyntaxError, SyntaxProblem};
pub use parse::{KEYWORDS, parse};
pub use print::{WIDTH, print, print_line};
pub use span::{Position, Span};
pub use tree::{
    Argument, ArgumentKind, Comment, Expr, ExprKind, Literal, LiteralValue, SyntaxTree, Trailed,
    Trailer,
};

#[cfg(test)]
mod tests;
