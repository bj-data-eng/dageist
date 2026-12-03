//! Measured dtype classes, table lookups, and shared eligibility rules.

mod adapt;
mod columns;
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
pub use columns::describe_columns;
pub use context::{Context, Nested, Outer, Position};
pub use count::Count;
pub use dtype::{Inner, Representative, ResultDtype};
pub use eligibility::{
    ReceiverFit, argument_dtypes, check_conversions, check_options, count_refusal, default_word,
    on_receiver, options, read_as_of, recorded_refusal, refusal_of_a_connected_list,
    refuse_a_call_the_tables_refuse_after_lists, refuse_a_count_that_may_not_end,
    refuse_a_receiver_not_judged, refuse_an_argument_not_judged, rule_forbids,
    rule_forbids_a_folded_function_in_a_join_key, rule_forbids_a_grouped_name_given_twice,
    rule_forbids_a_key_known_not_elementwise, rule_forbids_a_key_that_takes_some_values_in_order,
    rule_forbids_a_literal_beside_values_in_a_group,
    rule_forbids_a_lookup_in_a_list_of_open_numbers, rule_forbids_a_moment_nanoseconds_do_not_hold,
    rule_forbids_a_moment_shifted_in_an_open_number, rule_forbids_a_name_written_twice,
    rule_forbids_a_parameter_given_more_than_one_value, rule_forbids_a_range_that_cannot_be_made,
    rule_forbids_a_receiver, rule_forbids_a_repeated_pair_of_key_names,
    rule_forbids_a_struct_as_the_bound_of_a_literal,
    rule_forbids_a_struct_key_filled_with_a_number,
    rule_forbids_a_window_in_a_group_by_that_reads_no_column, rule_forbids_a_window_over_a_count,
    rule_forbids_a_window_over_a_widened_value,
    rule_forbids_an_open_number_floor_divided_by_a_null, rule_forbids_arrays_of_other_widths,
    rule_forbids_group_keys_that_depend_on_the_table,
    rule_forbids_replacement_values_of_other_numbers, rule_forbids_values_of_other_counts,
    rule_refusal, rule_refusal_because,
};
pub use rules::{
    boolean_needed, forbids, forbids_a_folded_function_in_a_key, forbids_argument, forbids_end,
    forbids_non_elementwise_key, forbids_receiver, forbids_repeated_key_names, governing,
    is_a_having_predicate, rule_governs, rule_needs_boolean_end, rule_statement,
};
pub use table::{Outcome, Produces, Reason, Shape, dtype_name, unknown_dtype};

#[cfg(test)]
mod ownership_nested_tests;
