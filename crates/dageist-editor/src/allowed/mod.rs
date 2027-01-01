//! Which combinations the catalogue's entries may stand in, found by running
//! Polars and kept as tables.
//!
//! Polars' schema resolution does not refuse every invalid combination:
//! `dt.date` of a `String` column has a schema, and fails only at execution.
//! So the tables are built by executing each combination on a few rows of
//! the dtype, including a null, and on an empty table, and a combination is
//! allowed only when the schema and both executions succeed. There are four
//! tables, committed as text under `api/catalogue/`, whose `format.txt` gives
//! their form:
//!
//! - the **table of counts**: each context that an expression can end in. For each context, the
//!   table says if an expression gives a scalar, one value per row or a counted number of values.
//! - the **dtype table**: each expression method on a receiver of each [representative
//!   dtype](dageist_catalog::allowed::Representative), and, for each expression parameter, with an
//!   argument of each of them.
//! - the **context table**: each entry in each [context](dageist_catalog::allowed::Context), up to
//!   two levels deep, twice: with the expression continuing after the entry, which says whether it
//!   may stand there, and with the expression ending at it, which says whether it may end an
//!   expression there.
//! - the **option table**: each entry with each pair of its options, the Booleans and the words of
//!   a choice.
//!
//! Some rules are not Polars' to hold, and are named in [`Rule`](dageist_engine_contract::Rule) and
//! applied beside the tables. [`offers()`] and [`offer`] answer, from the committed tables the
//! catalogue embeds and those rules, whether an entry may stand at a [`InsertionPoint`]. They give
//! a reason for each refusal. Chosen arguments that require a probe are checked through the
//! engine's question interface. [`rule_forbids`](dageist_catalog::allowed::rule_forbids) answers
//! from the rules alone,
//! [`rule_forbids_a_key_known_not_elementwise`](dageist_catalog::allowed::rule_forbids_a_key_known_not_elementwise)
//! for a join's key whose whole expression holds an aggregate beside a column, or a column compared
//! with a null, and
//! [`rule_forbids_a_repeated_pair_of_key_names`](dageist_catalog::allowed::rule_forbids_a_repeated_pair_of_key_names)
//! for a join's key that makes a pair of output names again.
//!
//! [`read_literal`] answers what a string entered for an argument is, as the engine reads it, with
//! the dtype Polars gives it. It can be an integer, a float, a Boolean, a list of these and
//! strings, a date or a duration.

mod candidates;
mod fields;
mod literal;
mod literal_reading;
mod offers;
#[cfg(test)]
mod tests;

pub use candidates::{
    ArgumentSlot, Candidate, DefaultArgument, Fit, OptionOffer, OptionWord, Slot, default_argument,
    fit, left_out_at_start, option_offers, unset_parameters_at_root,
};
pub use fields::{DuplicateFieldName, Field, Fields, StructArgument};
pub(crate) use fields::{column_at, dtype_of_categories};
pub use literal::Literal;
pub use literal_reading::{LiteralTarget, MAX_SAFE_INTEGER, Read, Unread, read_literal};
pub(crate) use offers::chosen::RolledResult;
pub use offers::chosen::{Bins, Chosen};
pub use offers::insertion_point::{After, ConditionState, InsertionPoint};
pub(crate) use offers::keeps_the_width;
pub use offers::literals_without_dtype::refusal_parts;
pub(crate) use offers::literals_without_dtype::{
    refused_as_ambiguous, refused_for_every_literal_without_dtype,
    refused_for_every_receiver_without_dtype, same_for_any_literal_without_dtype,
};
pub use offers::outcome::{Allowance, Ending, Offer, Unknown, Verdict};
pub use offers::{offer, offer_input, offers, wrap, wrapped_parameter, wraps};
