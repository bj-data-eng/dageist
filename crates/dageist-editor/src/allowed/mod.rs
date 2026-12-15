//! Which combinations the catalogue's entries may stand in, found by running
//! Polars and kept as tables.
//!
//! Polars' schema resolution does not refuse every invalid combination:
//! `dt.date` of a `String` column has a schema, and fails only when rows are
//! read. So the tables are built by running each combination on a few rows of
//! the dtype, including a null, and on an empty table, and a combination is
//! allowed only when the schema and both runs succeed. There are three, each a
//! text artifact under `api/catalogue/`, one combination to a line, sorted:
//!
//! - the **dtype table**: each expression method on a receiver of each
//!   [representative dtype](dageist_catalog::allowed::Representative), and, for each expression
//!   parameter, with an argument of each of them;
//! - the **context table**: each entry in each [context](dageist_catalog::allowed::Context), a place
//!   that holds an expression, up to two levels deep, twice: with the chain
//!   going on from the entry, which says whether it may stand there, and with
//!   the chain ending at it, which says whether it may end an expression
//!   there;
//! - the **option table**: each entry with each pair of its options, the flags
//!   and the words of a choice.
//!
//! Some rules are not Polars' to hold, and are named in [`Rule`](dageist_engine_contract::Rule) and applied
//! beside the tables. [`offers`] and [`offer`] answer, from the committed
//! tables the catalogue embeds and those rules, whether an entry may stand
//! at a [`OfferPlace`], and give a reason for each refusal. Chosen arguments that
//! require a probe are checked through the engine's question interface.
//! [`rule_forbids`](dageist_catalog::allowed::rule_forbids) answers from the rules alone, [`rule_forbids_a_key_known_not_elementwise`](dageist_catalog::allowed::rule_forbids_a_key_known_not_elementwise)
//! for a join's key whose whole expression holds an aggregate beside a column,
//! or a column compared with a null, and [`rule_forbids_a_repeated_pair_of_key_names`](dageist_catalog::allowed::rule_forbids_a_repeated_pair_of_key_names)
//! for a join's key that makes a pair of output names again.
//!
//! [`read_typed`] answers what a text typed into a slot is: a number, a flag, a list of
//! them and text, a date or a duration, as the engine reads it, with the dtype Polars gives it.

mod candidates;
mod fields;
mod literal;
mod offers;
#[cfg(test)]
mod tests;
mod typed;

pub use candidates::{
    ArgumentSlot, Candidate, DefaultArgument, Fit, OptionOffer, OptionWord, Slot, default_argument,
    fit, left_out_at_start, option_offers, slots_at_start,
};
pub use fields::{Field, Fields, Input, RepeatedName};
pub use literal::Literal;
pub use offers::chosen::Chosen;
pub use offers::open_numbers::refusal_parts;
pub(crate) use offers::open_numbers::{
    refused_as_ambiguous, refused_for_every_number, refused_for_every_receiver_number,
    same_for_any_number,
};
pub use offers::outcome::{Allowance, Ending, Offer, Unknown, Verdict};
pub use offers::place::{After, ConditionState, OfferPlace};
pub use offers::{offer, offer_input, offers, wrap, wrapped_parameter, wraps};
pub use typed::{LARGEST_WHOLE_NUMBER, Read, Typed, Unread, read_typed};
