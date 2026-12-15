//! A step document as Polars-style text: [`write()`] gives the text of a document, and [`read`]
//! reads source text back, strictly, as the same document. [`write_expression`] gives the text of
//! one expression of a document, on one line, as [`write()`] writes it there.
//!
//! The text form is a sequence of Polars method calls on `lf`, the table the steps run on, one
//! step to a line:
//!
//! ```text
//! (
//!     lf
//!     .with_columns(
//!         pl.col("ordered_at").shift(1).over(pl.col("customer_id")).alias("previous_order"),
//!     )
//!     # step: latest
//!     .sort(pl.col("ordered_at"), descending=True)
//! )
//! ```
//!
//! It is the notation of [`dageist_syntax`], read against the catalogue:
//!
//! - **Names.** A step is a method of `LazyFrame` after `lf`; `pl.<name>(…)` is a function of
//!   `polars`, and `dg.<name>(…)` one of dageist's own, `dageist.<name>`; a method is one of the
//!   class the expression so far gives, `Expr` or a class of `pl.when` such as `Then`, its
//!   namespace included: `.str.contains(…)` is `Expr.str.contains`, and `.then(…)` after
//!   `pl.when(…)` is `When.then`. A name the catalogue leaves out is refused with the reason it
//!   records.
//! - **Groups.** A step that groups is `.group_by(…)` and the calls on the group by that follow it,
//!   as Polars writes them: `.group_by(pl.col("k")).having(…).agg(total=pl.col("x").sum())`. The
//!   calls that follow a group by and are calls on one, `LazyGroupBy.<name>`, are the step's, as far
//!   as the one that finishes the grouping, an `agg`, a shortcut such as `len` or `sum`, `head` or
//!   `tail`: Python gives a table again there, and what follows is a step. What follows a group by
//!   and is no call on one leaves it unfinished, which is refused as the document refuses it.
//! - **Arguments** bind to the entry's parameters as Python binds them: by position in order, by
//!   name, the rest by position to a starred parameter, and names no parameter has to a
//!   double-starred one. `*[…]` and `**{…}` give a starred parameter its items and a
//!   double-starred one its entries written out. Where an entry has no double-starred parameter,
//!   a starred one may also be given by name, as `more_by=[…]`, which Python does not read: the
//!   text form needs it for a document that gives a starred parameter but not a parameter before
//!   it, whose items Python would bind to that parameter. Arguments keep the order written, which
//!   is the order the document holds them in.
//! - **Values** are read as the parameter's `Kind` takes them: a string is a column's name, a
//!   choice, a pattern, a duration, a time zone, a path or a string value, as the `Kind` says; a
//!   dtype is written as Python Polars writes it, `pl.Int64` or `pl.List(pl.String)`; a parameter
//!   of many takes a list, or one item for a list of one.
//! - **Expressions** begin with `pl.<function>(…)`, with a connected input by its bare name, or
//!   with `...`, a hole the editor has not filled. A numeric literal, `True` or `False` alone is
//!   `pl.lit` of it. A string alone is refused, as Python Polars takes it as a column name in some
//!   methods and a literal in others; the text form writes `pl.col(…)` or `pl.lit(…)`. `None`
//!   alone is refused too, as Python Polars takes it as the argument left out where its parameter
//!   defaults to `None`.
//! - **Step names.** A step read without a name is named as the step editor names a step it
//!   adds: the entry's name, then `_2`, `_3` and on. A comment `# step: <name>` on the line before
//!   a step's dot names it otherwise, so that a step keeps its name, and its history, when the
//!   text is read back.
//!
//! Every call, expression, step and the document are made with the constructors the step editor's
//! edits use, so that source text is refused for what an edit is refused for, at the span of the
//! part of the source text refused. Nothing outside the notation is read: no assignment, loop,
//! import, lambda or comprehension, and no operator: an operator's method is written instead.

#![forbid(unsafe_code)]

mod error;
mod names;
mod read;
mod spans;
mod write;

pub use error::{Problem, ReadError, WriteError};
pub use read::read;
pub use write::{write, write_expression};
