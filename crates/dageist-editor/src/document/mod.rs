//! The step document: the steps of a transform, saved as versioned JSON and
//! built through the catalogue.
//!
//! A [`Document`] is a list of steps. Each step is a call of a method of a lazy
//! frame, such as `LazyFrame.with_columns`, with arguments for its parameters,
//! and builds on the table the step before it gives. An argument that is an
//! expression holds the call it begins with, then the methods that follow it,
//! those of a `pl.when` expression among them. A step that groups, a call of
//! `group_by`, holds the calls on the group by that follow it the same way: at
//! most one `having`, then exactly one call that finishes the grouping, which
//! [`Step::with_methods`] checks and refuses with the reason where it is not so.
//!
//! [`Document::read`] is strict and names the `Location` of every refusal, down
//! to the method of an expression; [`Document::write`] gives JSON that reads
//! back as the same document. [`Document::run_frame`] asks the engine for the
//! schema resolution of the steps, without execution. It reports the schema of
//! each step and the dtype after every method of an expression, or why the
//! engine refused it. [`Step::walk`] uses the tables of allowed combinations
//! to find the context of each expression and what each method follows.
//! [`Document::rows`] collects the rows after a step from a table held in
//! memory, and [`Document::preview`] gives them as strings. [`Document::run_on`]
//! executes the document on such a table and also counts, for each step, the rows
//! it kept of those it received, with the first values of the columns it added
//! or replaced; each [`Outcome::Valid`] says which columns those are.
//!
//! # Editing
//!
//! Each edit takes a document and gives the edited document, or an [`EditError`]
//! that says why it could not.
//!
//! Every edit is made on the model, not on the JSON: the calls, expressions and
//! steps on the way to what is edited are made again with their
//! constructors, so that an edit is checked as it is made, as reading checks
//! a document. The edited document is as the reader reads it: writing it with
//! [`Document::write`] and reading that gives the same document. A document
//! is edited, never changed in place; an edit that is refused leaves the
//! document as it was.
//!
//! Whether the steps can execute is not decided by an edit. It may leave a step
//! incomplete, with a hole where an expression is still to be picked, or
//! refused, with an argument left out that Polars needs; the report of the
//! document says so.
//!
//! An edit names where it is made by a [`Location`](dageist_engine_contract::Location), as reports
//! and offers name them: a step by its number and, if it has one, its identifier; then the
//! way down through the step's arguments. The segments mean:
//!
//! - [`Segment::Parameter`](dageist_engine_contract::Segment::Parameter): the argument given for a
//!   parameter of the call the way has come to, which is the step's own at first;
//! - [`Segment::Item`](dageist_engine_contract::Segment::Item): an item of a list;
//! - [`Segment::Key`](dageist_engine_contract::Segment::Key) and
//!   [`Segment::Value`](dageist_engine_contract::Segment::Value): the key or the value of an entry
//!   of pairs;
//! - [`Segment::Root`](dageist_engine_contract::Segment::Root) and
//!   [`Segment::Method`](dageist_engine_contract::Segment::Method): the root an expression has
//!   with, and one of the methods after it; and, first in the way into a step that groups,
//!   [`Segment::Method`](dageist_engine_contract::Segment::Method) is one of the calls after
//!   `group_by`, counted from the first, and the way after it goes into that call's arguments.
//!
//! ## What a `Location` does not guard against
//!
//! An edit checks the identifier a `Location` carries against the step at the
//! `Location`'s number, and refuses a `Location` made for another document with
//! [`EditProblem::StepChanged`] when they differ. That catches a step that was
//! moved, or taken away so that another took its number. It does not catch:
//!
//! - **A reused identifier.** An identifier is made from the entry's name, and a name is free again
//!   once a step is taken away: a document where a `sort` was removed and another added gives the
//!   new step the identifier `sort`. A `Location` made for the old step then names the new one, and
//!   the check passes.
//! - **A `Location` with no identifier.**
//!   [`Location::of_step`](dageist_engine_contract::Location::of_step) given `None` is checked
//!   against the step's number alone.
//! - **A way that leads somewhere else.** The way down through the arguments is followed as it
//!   stands. It is refused where it leads nowhere ([`EditProblem::Absent`],
//!   [`EditProblem::DoesNotFit`]), but not where what it leads to is another item, argument or
//!   method than the one it was made for.
//!
//! A host guards against a stale `Location` by keeping a revision of the document
//! with each edit it makes, and refusing an edit that was made against an older
//! revision, before it asks the engine for the edit. The identifier check is a
//! second guard, not a replacement for it.
//!
//! ## Edits that go together
//!
//! One action of a view can be more than one edit, made one after another on
//! the document each gives: picking another table for a join is
//! [`set_argument`](Document::set_argument) of `other` and then of `right_on`,
//! which is set to a column of the new table, and a switch of the comparison
//! of a test that also changes what it is compared with is
//! [`swap_method`](Document::swap_method) and then [`set_argument`](Document::set_argument)
//! of the method's `other`. Each edit is checked on its own, so a document
//! between two of them is a document the reader reads, with a step that the
//! report may say is incomplete or refused.
//!
//! ## The edits
//!
//! | Edit | Methods |
//! | --- | --- |
//! | The steps | [`add_step`](Document::add_step), [`swap_step`](Document::swap_step), [`remove_step`](Document::remove_step), [`move_step`](Document::move_step) |
//! | An argument | [`set_argument`](Document::set_argument), [`clear_argument`](Document::clear_argument), [`add_option`](Document::add_option), [`set_for_item`](Document::set_for_item) |
//! | Lists and pairs | [`insert_item`](Document::insert_item), [`remove_item`](Document::remove_item), [`move_item`](Document::move_item), [`insert_predicate`](Document::insert_predicate), [`insert_pair`](Document::insert_pair), [`remove_pair`](Document::remove_pair), [`move_pair`](Document::move_pair) |
//! | An expression | [`set_root`](Document::set_root), [`set_root_function`](Document::set_root_function), [`insert_method`](Document::insert_method), [`swap_method`](Document::swap_method), [`remove_method`](Document::remove_method), [`move_method`](Document::move_method) |
//! | A step that groups | [`insert_group_call`](Document::insert_group_call), [`swap_group_call`](Document::swap_group_call), [`remove_group_call`](Document::remove_group_call) |
//!
//! What the engine decides a new part is added with, a step, a method, an option
//! or a test, comes from the catalogue's initial settings and the tables of allowed
//! combinations, so no host or view repeats it.
//! [`Expression::hole`](dageist_engine_contract::Expression::hole), [`column_expression`],
//! [`literal_expression`] and [`Expression::input`](dageist_engine_contract::Expression::input)
//! make the expressions of one word that an edit puts where an expression goes.
//! [`value_from_literal`] makes a literal the argument of a parameter.
//!
//! The JSON is read by RFC 8259, strictly: a number keeps the value its digits
//! name, so a float reads back as the `f64` it was written from.
//!
//! The version of the format is [`VERSION`]. A document of any other version is
//! refused; there is no migration before the core API reaches 1.0.

mod defaults;
mod edit;
mod error;
mod json;
mod model;
mod preview;
mod ranges;
mod read;
mod run;
mod summary;
#[cfg(test)]
mod tests;
mod walk;
mod wording;
mod write;

pub use defaults::is_default;
pub use edit::{EditError, EditProblem, Thing, ValueKind, Wanted};
pub use error::{Cause, DocumentRefusal, ReadError};
pub(crate) use json::{NotWritten, WrittenNumber, read_number};
pub use json::{SyntaxError, SyntaxProblem};
pub use model::{
    Document, Step, checked_call, checked_expression, column_expression, column_root,
    literal_expression, value_from_literal,
};
pub use run::{Outcome, Report, RowsError, RunError, StepReport};
pub use walk::{Walk, WalkRefusal, WalkedCall, WalkedExpression};
pub use wording::value_python;

/// The version of the document format this engine reads and writes.
pub const VERSION: u32 = 1;

/// How many arrays and objects may be open inside each other in a document's
/// JSON text, counting the document's own object as the first.
///
/// [`Document::read`] refuses source text nested deeper, and [`Document::new`]
/// refuses steps that would be written nested deeper, so whatever
/// [`Document::write`] gives, [`Document::read`] reads.
pub const MAX_NESTING: usize = 128;
