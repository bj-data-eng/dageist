//! Measured dtype classes, table lookups, and shared eligibility rules.

mod adapt;
mod categories;
mod columns;
mod context;
mod count;
mod dtype;
mod eligibility;
mod list_literal;
mod measuring_frame;
#[cfg(test)]
mod pack;
mod packed;
mod rules;
mod several_tables;
mod spelling;
mod struct_nulls;
pub mod table;
#[cfg(test)]
mod tests;
pub mod text_form;

pub use adapt::{
    LiteralWithoutDtype, Receiver, adapted_dtype, adapts_to_numeric_only, broadcasts, is_count,
    is_left_unresolved, is_numeric, is_refused_as_a_count, is_required, keeps_its_dtype,
    operand_adapts, receiver_beside,
};
pub use categories::{
    casts_a_literal_to_the_enum, categories_clash, clash_in_order, clash_of,
    combines_among_themselves, combines_with_the_receiver, fills_with_a_string,
    forbids_no_category, gives_the_dtype_of_its_values, gives_the_values_of,
};
pub use columns::describe_columns;
pub use context::{Context, ContextPosition, Nested, Outer};
pub use count::Count;
pub use dtype::{
    Inner, Representative, ResultDtype, categorical_of, holds_categories, inner_struct,
};
pub use eligibility::{
    ReasonParts, ReceiverFit, argument_dtypes, check_casts, check_options, count_refusal,
    default_word, dtype_a_cast_reads, holds_a_null_literal, is_about_counts, measured_as_of,
    on_receiver, options, reason_parts, recorded_refusal, refusal_of_a_connected_list,
    refuse_a_call_the_tables_refuse_after_lists, refuse_a_count_that_may_not_end,
    refuse_a_receiver_not_judged, refuse_an_argument_not_judged, refuse_struct_values_not_measured,
    rule_forbids, rule_forbids_a_cast, rule_forbids_a_column_index_the_table_lacks,
    rule_forbids_a_column_read_in_a_pivot, rule_forbids_a_datetime_nanoseconds_do_not_hold,
    rule_forbids_a_dtype_with_no_one_or_zero, rule_forbids_a_folded_function_in_a_join_key,
    rule_forbids_a_grouped_name_given_twice, rule_forbids_a_key_known_not_elementwise,
    rule_forbids_a_literal_beside_values_in_a_group, rule_forbids_a_name_kept_of_no_column,
    rule_forbids_a_name_written_twice, rule_forbids_a_parameter_given_more_than_one_value,
    rule_forbids_a_range_that_cannot_be_made, rule_forbids_a_receiver,
    rule_forbids_a_receiver_as_called, rule_forbids_a_repeated_pair_of_key_names,
    rule_forbids_an_item_of_another_count, rule_refusal, rule_refusal_because,
};
pub use list_literal::{ListElement, list_literal_dtype};
pub use measuring_frame::without_the_measuring_frame;
pub(crate) use rules::is_made_with_an_alias;
pub use rules::{
    AsofKey, AsofNames, AsofTolerance, FillGiven, ReinterpretGiven, SampleGiven, ShiftFill,
    StringListLiteral, any_holds_binary, boolean_needed, clause_quotes_polars, forbids,
    forbids_a_folded_function_in_a_key, forbids_argument, forbids_argument_of_classes,
    forbids_asof_by_dtypes, forbids_asof_by_names, forbids_asof_key, forbids_asof_keys,
    forbids_asof_nested_by, forbids_asof_tolerance, forbids_cast, forbids_constants,
    forbids_conversion, forbids_decay, forbids_end, forbids_explode_of,
    forbids_explode_without_columns, forbids_extra_columns, forbids_fill_given,
    forbids_first_sorted_column, forbids_gather_indices_of, forbids_integers,
    forbids_matched_dtype, forbids_missing_columns, forbids_non_elementwise_key,
    forbids_overlapping_with_leftmost, forbids_per_key_booleans, forbids_receiver,
    forbids_receiver_with_options, forbids_reinterpret_given, forbids_repeated_key_names,
    forbids_replacement_lists, forbids_sample_given, forbids_shift_fill, forbids_sorted_booleans,
    forbids_unique_key_without_dtype, forbids_unique_keys, forbids_unnest_name, forbids_unnest_of,
    forbids_unpivot_name, forbids_update_fields, forbids_update_keys, forbids_week_mask,
    forbids_weekday_start, forbids_window_index, forbids_window_key, forbids_written,
    forbids_written_without_a_column, format_refusal, governing, holds_binary,
    is_a_having_predicate, is_a_pattern, key_count_rule, rule_governs, rule_needs_boolean_end,
    rule_statement, unpivot_string_supertype, update_string_supertype, width_of_an_array_slice,
};
pub use several_tables::{ConcatRefusal, forbids_concat, supertype};
pub use spelling::{class_of_unknown_dtype, unknown_dtype_of_class};
pub use struct_nulls::{
    gives_another_dtype_beside_a_null, is_a_number, operator_beside_a_null,
    rule_forbids_a_struct_beside_a_null, rule_forbids_a_struct_bound,
};
pub use table::{Outcome, Produces, Reason, ResultLength, dtype_name, unknown_dtype};

#[cfg(test)]
mod measuring_frame_tests;
#[cfg(test)]
mod ownership_nested_tests;
