//! A step document as Polars-style text. [`write()`] gives the text of a document, and [`read`]
//! reads source text back, strictly, as the same document. [`write_expression`] gives the text of
//! one expression of a document, on one line, as [`write()`] writes it there.
//!
//! People and agents can read and write steps in a notation that they know. A Polars pipeline can
//! be pasted in to become a document. No Python runs. The `dageist-syntax` crate reads the notation
//! into a tree and prints a tree back. This crate reads that tree as a document against the
//! catalogue, and writes a document as a tree. It depends on the engine, and the engine does not
//! depend on it.
//!
//! The text form is a sequence of Polars method calls on the table of the start, with one step to
//! a line. `lf` is the connected table, `pl.LazyFrame()` an empty table, and a reader such as
//! `pl.scan_parquet("data/orders.parquet")` the table of the file that it reads. Reading takes
//! `pl.select(..., eager=False)` as `pl.LazyFrame().select(...)`, and refuses `pl.select` without
//! `eager=False`, which gives a `DataFrame` in Python. A query on the connected table reads:
//!
//! ```text
//! (
//!     lf
//!     .with_columns(
//!         previous_order=pl.col("ordered_at").shift(1).over(pl.col("customer_id")),
//!     )
//!     # step: latest
//!     .sort(pl.col("ordered_at"), descending=True)
//! )
//! ```
//!
//! It is the notation of [`dageist_syntax`], read against the catalogue.
//!
//! A query that starts empty reads:
//!
//! ```text
//! (
//!     pl.LazyFrame()
//!     .select(pl.date_range(pl.date(2026, 1, 1), pl.date(2026, 12, 31)))
//! )
//! ```
//!
//! A query that starts from a reader reads:
//!
//! ```text
//! (
//!     pl.scan_parquet("data/orders.parquet")
//!     .head(5)
//! )
//! ```
//!
//! A query that ends in a writer writes the table of its last step to a file, by its last call:
//!
//! ```text
//! (
//!     lf
//!     .head(5)
//!     .sink_parquet("data/first.parquet", compression="gzip")
//! )
//! ```
//!
//! A call after a writer is refused, as is a writer on the first table of a function of tables.
//!
//! Python reads a path that holds `*`, `?` or `[` as a pattern. A reader that has `glob`, such as
//! `pl.scan_parquet`, writes such a path with `glob=False`; reading drops `glob=False` and refuses
//! another `glob`. A reader that has no `glob`, `pl.scan_ndjson`, writes each of these characters
//! in brackets, as `[*]`, `[?]` and `[[]`, and reads the path back as the name of the file. It
//! refuses such a character outside those brackets, and any `glob`.
//!
//! A step that puts the table of the steps together with other tables is a function of them,
//! written around the steps before it, which are the first item of its list:
//!
//! ```text
//! pl.concat([lf.head(5), other], how="diagonal").sort(pl.col("ordered_at"))
//! ```
//!
//! That is Python too. The table of the step is always the first item, and Python has no
//! `lf.concat`, which reading refuses. A `# step:` comment names such a step where it stands
//! before its `pl`. A reader is the first item of the list as `lf` is, and a `# step:` comment
//! before its `pl` names it.
//!
//! # Names
//!
//! A step is a method of `LazyFrame` after the start, or a function of tables around it.
//! `pl.<name>(…)` is a function of `polars`, and `dg.<name>(…)` is one of dageist's own functions,
//! `dageist.<name>`. A method is one of the class that the expression so far gives, with its
//! namespace. This class is `Expr` or a class of `pl.when` such as `Then`. `.str.contains(…)` is
//! `Expr.str.contains`, and `.then(…)` after `pl.when(…)` is `When.then`.
//!
//! The identifier of an entry is the qualified name that Python Polars gives it. The class of the
//! expression decides which entry a method is. The catalogue can leave a name out. The refusal then
//! gives the reason that the catalogue records, as for `Expr.map_elements`, which takes a Python
//! function.
//!
//! # Groups
//!
//! A step that groups is `.group_by(…)`, `.rolling(…)` or `.group_by_dynamic(…)` and the calls on
//! the group by that follow it, as Polars writes them:
//! `.group_by(pl.col("k")).having(…).agg(total=pl.col("x").sum())`. The calls that
//! follow a group by and are calls on one, `LazyGroupBy.<name>`, belong to the step. They continue
//! as far as the call that finishes the grouping. That call is an `agg`, a shortcut such as `len`
//! or `sum`, `head` or `tail`. Python gives a table again there, so a call after it is a step of
//! its own, as `.sort(…)` is in `lf.group_by(…).agg(…).sort(…)`.
//!
//! An unfinished group by is refused as the document refuses it. The refusal is at the last call on
//! the group by. Where a `having` is the last call, the refusal is at that `having`. Where the
//! group by has no call of its own, the refusal is at the call that groups. A call on a group by
//! that is out of order, such as a second `having`, is refused at that call. A call on a group by
//! that stands on the table, as `lf.agg(…)` does, is refused with the reason that the catalogue
//! records.
//!
//! # Arguments
//!
//! Arguments bind to the parameters of the entry as Python binds them. They bind by position in
//! order, or by name. The rest bind by position to a starred parameter, and the names that no
//! parameter has bind to a double-starred one. `*[…]` and `**{…}` give a starred parameter its
//! items and a double-starred one its entries written out. Arguments keep the order written, which
//! is the order that the document holds them in.
//!
//! An entry can lack a double-starred parameter. A starred parameter can then also be given by
//! name, as `more_by=[…]`, which Python does not read. The text form needs this for a document that
//! gives a starred parameter and leaves out the parameter before it. Python would bind the items to
//! that parameter.
//!
//! # Values
//!
//! Each value is read as the `Kind` of its parameter takes it. A string is a column's name, a
//! choice, a pattern, a duration, a time zone, a path or a string value, as the `Kind` says. A
//! dtype is written as Python Polars writes it, `pl.Int64` or `pl.List(pl.String)`. A parameter of
//! many takes a list, or one item for a list of one.
//!
//! # Expressions
//!
//! The root of an expression is `pl.<function>(…)`, a connected input by its bare name or
//! `...`. The `...` is a hole that is still to be filled in the editor, so an incomplete document
//! has a text. A numeric literal, `True` or `False` is `pl.lit` of it where it stands alone.
//!
//! Python Polars reads a string as a column name in some methods and as a literal in others. The
//! text form refuses a string where an expression goes. Write `pl.col(…)` or `pl.lit(…)` to say
//! which one is meant. The text form refuses `None` there too, because Python Polars reads `None`
//! as the argument left out where its parameter defaults to `None`.
//!
//! # Step names
//!
//! A step that is read without a name has the name of its entry, then `_2`, `_3` and on. The step
//! editor names a step that it adds in the same way. A comment `# step: <name>` gives another
//! name. It stands on the line before the dot of a step, or before the `pl` of a function of
//! tables or of `pl.select`. The step then keeps its name, and its history, when the text is read
//! back. The name is the identifier of the step, which the locations of edits name. Writing leaves
//! out each name that reading gives back.
//!
//! A name that is no bare word is written as one string. For a step that groups, the comment is
//! before the call that groups. A comment before a call on the group by is refused.
//!
//! # Bare names
//!
//! The bare name of an input or a table is a Python identifier that differs from `lf`, `pl`, `dg`
//! and the Python keywords. [`write()`] refuses a document that holds another name, with its
//! location. [`read`] refuses one of these reserved names as a bare name. The graph does not refuse
//! them for an input, so a document can hold one.
//!
//! # Refusals
//!
//! The constructors that the edits of the step editor use make every call, expression, step and the
//! document. Source text is thus refused for what an edit is refused for, at the span of the part
//! of the source text refused. The notation is a subset of the expressions of Python. An
//! assignment, a loop, an import, a lambda, a comprehension and an operator are outside it. The
//! method of an operator is written instead.
//!
//! The text is a notation of the steps of dageist. Python Polars can run text that holds the
//! functions of Polars. A `dg.<name>` function exists in dageist only, so Python Polars cannot run
//! text that holds one.

#![forbid(unsafe_code)]

mod error;
mod names;
mod read;
mod spans;
mod write;

pub use error::{Problem, ReadError, WriteError, WriteProblem};
pub use read::read;
pub use write::{write, write_expression};
