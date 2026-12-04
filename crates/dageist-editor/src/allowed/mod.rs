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
//! tables embedded in the engine and those rules, whether an entry may stand
//! at a [`Place`], and give a reason for each refusal. Chosen arguments that
//! require a probe are checked through the engine's question interface.
//! [`rule_forbids`](dageist_catalog::allowed::rule_forbids) answers from the rules alone, [`rule_forbids_a_key_known_not_elementwise`]
//! for a join's key whose whole expression holds an aggregate beside a column,
//! or a column compared with a null, and [`rule_forbids_a_repeated_pair_of_key_names`]
//! for a join's key that makes a pair of output names again.
//!
//! [`read_typed`] answers what a text typed into a slot is: a number, a date, a
//! duration or text, as the engine reads it, with the dtype Polars gives it.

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
pub(crate) use dageist_catalog::allowed::refusal_of_a_connected_list;
pub(crate) use dageist_catalog::allowed::{
    Count, Inner, ResultDtype, options, rule_forbids_a_folded_function_in_a_join_key,
    rule_forbids_a_grouped_name_given_twice, rule_forbids_a_key_known_not_elementwise,
    rule_forbids_a_key_that_takes_some_values_in_order,
    rule_forbids_a_literal_beside_values_in_a_group,
    rule_forbids_a_lookup_in_a_list_of_open_numbers, rule_forbids_a_moment_nanoseconds_do_not_hold,
    rule_forbids_a_moment_shifted_in_an_open_number, rule_forbids_a_name_written_twice,
    rule_forbids_a_parameter_given_more_than_one_value, rule_forbids_a_range_that_cannot_be_made,
    rule_forbids_a_repeated_pair_of_key_names, rule_forbids_a_struct_as_the_bound_of_a_literal,
    rule_forbids_a_struct_key_filled_with_a_number, rule_forbids_a_window_over_a_count,
    rule_forbids_a_window_over_a_widened_value,
    rule_forbids_an_open_number_floor_divided_by_a_null, rule_forbids_arrays_of_other_widths,
    rule_forbids_replacement_values_of_other_numbers, rule_forbids_values_of_other_counts,
};
pub(crate) use dageist_catalog::allowed::{
    Loose, Receiver, adapted_dtype, adapts_numbers_only, broadcasts, could_be_taken_by_a_number,
    is_count, is_left_unresolved, is_refused_as_a_count, is_required, keeps_its_dtype,
    operand_adapts, receiver_beside,
};
pub(crate) use dageist_engine_contract::Refusal;
pub use fields::{Field, Fields, Input, RepeatedName};
pub use literal::Literal;
pub use offers::{
    After, Allowance, Chosen, ConditionState, Ending, Offer, Place, Unknown, Verdict, offer,
    offer_input, offers,
};
pub(crate) use offers::{
    refused_as_ambiguous, refused_for_every_number, refused_for_every_receiver_number,
    same_for_any_number,
};
pub use typed::{LARGEST_WHOLE_NUMBER, Read, Typed, Unread, read_typed};
