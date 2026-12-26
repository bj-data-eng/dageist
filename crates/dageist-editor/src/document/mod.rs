//! The step document: the stored form of a query, saved as versioned JSON and built through the
//! catalogue.
//!
//! A [`Document`] is a query: a [`Start`], a list of steps and, where the query ends in one, a
//! [`Writer`]. The start gives the table of the
//! first step. It is the table connected to what holds the query, an empty table, or the table
//! that a [`Reader`] of a file gives. Each step is a
//! call of a method of a lazy frame, such as `LazyFrame.with_columns`, or of a function of tables,
//! such as `polars.concat`. The step builds on the table that the step before it gives. The call
//! has its arguments by the Python name of each parameter, and a parameter that is left out takes
//! its default: see [`is_default`].
//!
//! An argument that is an expression holds its root. The methods that follow are a
//! list of calls, one for each method or part of a condition. The methods of a `pl.when` expression
//! are among them. A step that groups, a call of `group_by`, `rolling` or `group_by_dynamic`, holds
//! the calls on the group by in the same way. At most one is a `having`, and exactly one finishes
//! the grouping. [`Step::with_methods`] checks this and refuses with the reason where it is not so.
//!
//! # The format
//!
//! The JSON is an object of `version`, of `steps` and, where the query does not start from the
//! connected table, of `start`: `{ "empty": {} }` is an empty table, and
//! `{ "reader": { "id": …, "call": … } }` a reader of a file. Where the query ends in a writer of
//! a file, it has a `writer`, `{ "id": …, "call": … }`, which is left out otherwise. The JSON has
//! a [`VERSION`].
//! [`Document::read`] refuses a document of another version, and the engine upgrades no older
//! document.
//!
//! An expression has a root, then its methods. The root is a function such as `polars.col`,
//! `polars.lit` or `polars.when`, a connected input, `{ "input": "<name>" }`, or a hole. The text
//! `{ "hole": null }` writes a hole, which stands for a part that is still to be picked. A dtype is
//! written as Python prints it, such as `Datetime(time_unit='us', time_zone=None)`.
//!
//! Reading is strict. [`Document::read`] refuses a field, an entry or an argument that is unknown
//! to the catalogue. It also refuses a call in a wrong place. Two examples are a method as the root
//! of an expression and a `then` that lacks its `when`. Each refusal names its `Location`, down to
//! the method of an expression. A repeated key is a [`SyntaxError`] with a line and a column.
//!
//! The JSON follows RFC 8259. A number keeps the value that its digits name, so a float reads back
//! as the `f64` that it was written from. [`Document::write`] gives JSON that reads back as the
//! same document, and it writes each float back to the bit. [`MAX_NESTING`] limits how deep the
//! JSON nests. Reading and construction both enforce it.
//!
//! # Running a document
//!
//! A run takes the table that the first step is given as its source. The caller gives the
//! source that the start names, so no run reads the start.
//!
//! [`Document::run_frame`] asks the engine for the schema resolution of the steps, without
//! execution. The report holds the schema of each step and the dtype after every method of an
//! expression, or the reason why the engine refused it. [`Step::walk`] uses the tables of allowed
//! combinations to find the context of each expression and what each method follows. The report
//! holds these, so a caller can ask for offers at any call. A step after a refused step is reported
//! as [`Outcome::NotRun`].
//!
//! A step with a hole is reported as [`Outcome::Incomplete`] and is not built. Where a step has a
//! hole and a refusal, the report names the hole.
//!
//! The walk judges a step before Polars builds it. Some of what the tables refuse makes Polars
//! panic on a thread of its own, and that panic cannot be recovered.
//!
//! A step that the walk refuses is therefore reported as refused, at the location of the first
//! refusal. [`Document::run_frame`], [`Document::run_on`] and [`Document::rows`] leave its schema
//! unresolved and its rows uncollected. This holds even where Polars would accept the step. Only
//! the schema resolution gives a dtype. The report of such a step gives the account of the walk for
//! each expression in place of a dtype.
//!
//! The reason of a refusal is in the words of the tables. Where the tables record a refusal of
//! Polars for a call, the reason is that error.
//! [`without_the_measuring_frame`](dageist_catalog::allowed::without_the_measuring_frame) removes
//! the names, counts and values of the measuring frame from it. Where a rule refuses, the reason is
//! the statement of the rule, followed by a clause where the rule has one.
//! [`reason_parts`](dageist_catalog::allowed::reason_parts) splits a reason into the statement, the
//! words of the case and the error of Polars. When Polars refuses a step that the walk lets stand,
//! the reason is the error of Polars.
//!
//! [`Document::rows`] collects the rows after a step from a table held in memory.
//! [`Document::preview`] gives them as strings: Polars writes each cell, and each dtype has its
//! name in the tables, such as `Datetime(us)`. The view formats no value. [`Step::summary`] says
//! what a step works on in a few words, and the report of each step carries it.
//!
//! [`Document::run_on`] executes the document on such a table. It collects each step once, and the
//! table of a step is the input of the next step. The report counts the rows that each step
//! received and kept, with the first values of the columns that the step added or replaced. The
//! working window is the table that is counted, because it is held in memory and has a bound.
//! A join that is set to keep the order of its rows gives that order. After another join the order
//! is open, so the first values can differ from the rows of a preview.
//!
//! A step that Polars accepts but cannot collect on those rows is
//! [`StepRows::Failed`](dageist_engine_contract::StepRows::Failed). Each later step that Polars
//! accepts is [`StepRows::NotReached`](dageist_engine_contract::StepRows::NotReached), and it names
//! the step that failed. The engine skipped each such step. A step that ran on a table with zero
//! rows is another case.
//!
//! Each [`Outcome::Valid`] says which columns the step added and which it replaced. A column that
//! the table before the step lacks is added. A column that the table has is replaced when the step
//! writes it or gives it another dtype. `with_columns` and `select` write a column when the
//! expression is not a bare column. The catalogue says which parameters write.
//!
//! # Editing
//!
//! Each edit takes a document and gives the edited document, or an [`EditError`] that says why it
//! could not. A host or a view sends what the user did. It does not build or change the JSON
//! itself.
//!
//! An edit of the steps gives a document with the same start.
//!
//! Every edit is made on the model, not on the JSON. The calls, expressions and steps on the way to
//! the edited part are made again with their constructors. An edit is thus checked as it is made,
//! as reading checks a document, and the edited document reads back as the same document. An edit
//! never changes a document in place. An edit that is refused leaves the document as it was.
//!
//! An edit does not decide whether the steps can execute. It can leave a step incomplete, with a
//! hole where an expression is still to be picked. It can also leave a step refused, with an
//! argument left out that Polars needs. The report of the document says so, as it does for a
//! document written by hand.
//!
//! An edit names where it is made by a [`Location`](dageist_engine_contract::Location), as reports
//! and offers name locations. A step is named by its number and, if it has one, its identifier. The
//! way down through the arguments of the step follows. The segments mean:
//!
//! - [`Segment::Parameter`](dageist_engine_contract::Segment::Parameter): the argument given for a
//!   parameter of the call that the way has reached. The way starts at the call of the step.
//! - [`Segment::Item`](dageist_engine_contract::Segment::Item): an item of a list.
//! - [`Segment::Key`](dageist_engine_contract::Segment::Key) and
//!   [`Segment::Value`](dageist_engine_contract::Segment::Value): the key or the value of an entry
//!   of pairs.
//! - [`Segment::Root`](dageist_engine_contract::Segment::Root) and
//!   [`Segment::Method`](dageist_engine_contract::Segment::Method): the root of an expression, and
//!   one of the methods after it.
//! - [`Segment::Method`](dageist_engine_contract::Segment::Method) is also first in the way into a
//!   step that groups. It is one of the calls after the call that groups, counted from the first.
//!   The way after it goes into the arguments of that call.
//!
//! ## What a `Location` does not guard against
//!
//! An edit checks the identifier that a `Location` carries against the step at the number of the
//! `Location`. It refuses a `Location` made for another document with [`EditProblem::StepChanged`]
//! when they differ. This catches a step that was moved, or taken away so that another step took
//! its number. The check does not catch these cases:
//!
//! - **A reused identifier.** An identifier comes from the name of the entry, and the name is free
//!   again when a step is taken away. If a document loses a `sort` and gains another, the new step
//!   has the identifier `sort`. A `Location` made for the old step then names the new step, and the
//!   check passes.
//! - **A `Location` with no identifier.**
//!   [`Location::of_step`](dageist_engine_contract::Location::of_step) given `None` is checked
//!   against the number of the step only.
//! - **A way that leads somewhere else.** The way down through the arguments is followed as it
//!   stands. It is refused where it leads nowhere ([`EditProblem::Absent`],
//!   [`EditProblem::DoesNotFit`]). It is not refused where it leads to another item, argument or
//!   method than the one that it was made for.
//!
//! A host guards against a stale `Location` with a revision of the document that it keeps with each
//! edit. Before it asks the engine for an edit, it refuses an edit that was made against an older
//! revision. The identifier check is a second guard and does not replace this one.
//!
//! ## Edits that go together
//!
//! One action of a view can be more than one edit, made one after the other on the document that
//! each edit gives. Picking another table for a join is [`set_argument`](Document::set_argument) of
//! `other` and then of `right_on`, which is set to a column of the new table. A switch of the
//! comparison of a test can also change what the test compares with. That switch is
//! [`swap_method`](Document::swap_method) and then [`set_argument`](Document::set_argument) of the
//! `other` of the method. Each edit is checked on its own. The reader reads the document between
//! two edits, and the report can say that one of its steps is incomplete or refused.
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
//! The initial settings of the catalogue and the tables of allowed combinations decide how a new
//! part starts. A new part is a step, a method, an option or a test. No host or view repeats these
//! settings. [`Expression::hole`](dageist_engine_contract::Expression::hole),
//! [`column_expression`], [`literal_expression`] and
//! [`Expression::input`](dageist_engine_contract::Expression::input) make the expressions of one
//! word that an edit puts where an expression goes. [`value_from_literal`] makes a literal the
//! argument of a parameter.
//!
//! # The text form
//!
//! The crate `dageist-text` gives a document a text form. Its crate documentation describes it.

mod defaults;
mod edit;
mod error;
mod json;
mod model;
mod preview;
mod ranges;
mod read;
mod reader;
mod run;
mod summary;
#[cfg(test)]
mod tests;
mod walk;
mod wording;
mod write;
mod writer;

pub use defaults::is_default;
pub use edit::{EditError, EditProblem, Thing, ValueKind, Wanted};
pub use error::{Cause, DocumentRefusal, ReadError};
pub(crate) use json::{NotWritten, WrittenNumber, read_number};
pub use json::{SyntaxError, SyntaxProblem};
pub use model::{
    Document, Reader, Start, Step, Writer, checked_call, checked_expression, column_expression,
    column_root, literal_expression, value_from_literal,
};
pub use reader::{ReaderRefusal, reader_file};
pub use run::{Outcome, Report, RowsError, RunError, StepReport};
pub use walk::{Walk, WalkRefusal, WalkedCall, WalkedExpression};
pub use wording::value_python;
pub use writer::{WriterRefusal, writer_file};

/// The version of the document format this engine reads and writes.
pub const VERSION: u32 = 1;

/// How many arrays and objects may be open inside each other in a document's
/// JSON text, counting the document's own object as the first.
///
/// [`Document::read`] refuses source text nested deeper, and [`Document::new`]
/// refuses steps that would be written nested deeper, so whatever
/// [`Document::write`] gives, [`Document::read`] reads.
pub const MAX_NESTING: usize = 128;
