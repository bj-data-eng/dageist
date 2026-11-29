//! Measured dtype classes, table lookups, and shared eligibility rules.

mod adapt;
mod context;
mod count;
mod dtype;
mod eligibility;
mod rules;
pub mod table;
#[cfg(test)]
mod tests;

pub use adapt::{
    Loose, Receiver, adapted_dtype, adapts_numbers_only, broadcasts, could_be_taken_by_a_number,
    is_count, is_left_unresolved, is_refused_as_a_count, is_required, keeps_its_dtype,
    operand_adapts, receiver_beside,
};
pub use context::{Context, Nested, Outer, Position};
pub use count::Count;
pub use dtype::{Inner, Representative, ResultDtype, dtype_name, unit_name};
pub use eligibility::{
    Refusal, RefusalSource, argument_dtypes, check_conversions, check_options, default_word,
    options, read_as_of, refusal_of_a_connected_list, refuse_a_count_that_may_not_end,
    refuse_a_receiver_not_judged, refuse_an_argument_not_judged, rule_forbids,
    rule_forbids_a_folded_function_in_a_join_key, rule_forbids_a_grouped_name_given_twice,
    rule_forbids_a_key_known_not_elementwise, rule_forbids_a_key_that_takes_some_values_in_order,
    rule_forbids_a_literal_beside_values_in_a_group, rule_forbids_a_name_written_twice,
    rule_forbids_a_parameter_given_more_than_one_value, rule_forbids_a_range_that_cannot_be_made,
    rule_forbids_a_receiver, rule_forbids_a_repeated_pair_of_key_names,
    rule_forbids_a_window_over_a_count, rule_forbids_a_window_over_a_widened_value,
    rule_forbids_arrays_of_other_widths, rule_forbids_replacement_values_of_other_numbers,
    rule_forbids_values_of_other_counts,
};
pub use rules::Rule;
pub use table::{Outcome, Produces, Reason, Shape, Stage};
