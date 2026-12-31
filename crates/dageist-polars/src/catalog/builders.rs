//! Polars builders and their catalogue registrations.

pub(super) mod aggregates;
mod arithmetic;
mod binary;
mod binning;
mod business;
mod categorical;
mod column_functions;
mod conditions;
mod datetimes;
mod ewm;
mod frames;
pub(super) mod functions;
mod gathering;
pub(super) mod groups;
mod horizontal;
mod names;
mod ordering;
mod parsing;
mod readers;
pub(super) mod reading;
mod rolling;
mod several_tables;
mod statistics;
mod strings;
mod two_tables;
mod unary;
mod values;
mod writers;

use std::fs::File;

use polars::lazy::frame::LazyGroupBy;
use polars::prelude::{Expr, LazyFrame};

use super::{Arguments, BuildError, Conditional, nested, nested_values, structs};
#[cfg(test)]
use dageist_catalog::EntryKind;

/// The function that builds an entry in Polars from its filled-in arguments.
#[derive(Clone, Copy)]
pub enum Build {
    /// Reads the opened file by a reader's arguments, which gives the table of the start of a
    /// query. The path that the arguments name is not read.
    Reader(fn(File, &Arguments) -> Result<LazyFrame, BuildError>),
    /// Plans the write of the lazy frame into the opened file by a writer's arguments. The path
    /// that the arguments name is not read. Collecting the plan writes the file, and a plan is
    /// collected once: the file is taken then.
    Writer(fn(File, LazyFrame, &Arguments) -> Result<LazyFrame, BuildError>),
    /// Applies an expression method to the expression it follows.
    Expression(fn(Expr, &Arguments) -> Result<Expr, BuildError>),
    /// Applies a step to the frame it follows.
    Frame(fn(LazyFrame, &Arguments) -> Result<LazyFrame, BuildError>),
    /// Begins a group by from the frame it follows: `group_by`, `rolling` or `group_by_dynamic`.
    /// The calls on it are finished by
    /// one call of [`Build::GroupedEnd`], which gives a lazy frame.
    Grouping(fn(LazyFrame, &Arguments) -> Result<LazyGroupBy, BuildError>),
    /// Continues the group by it follows: `having`.
    GroupedMethod(fn(LazyGroupBy, &Arguments) -> Result<LazyGroupBy, BuildError>),
    /// Finishes the group by it follows, in a lazy frame: `agg`, its shortcuts, `head` and `tail`.
    GroupedEnd(fn(LazyGroupBy, &Arguments) -> Result<LazyFrame, BuildError>),
    /// Makes an expression from its arguments alone.
    Function(fn(&Arguments) -> Result<Expr, BuildError>),
    /// Makes the root of a condition from its arguments alone: `when`.
    Condition(fn(&Arguments) -> Result<Conditional, BuildError>),
    /// Continues the condition it follows: `then`, or a further `when`. The
    /// method that cannot follow the condition's state is refused.
    ConditionMethod(fn(Conditional, &Arguments) -> Result<Conditional, BuildError>),
    /// Ends the condition it follows in an expression: `otherwise`. The
    /// method that cannot follow the condition's state is refused.
    ConditionEnd(fn(Conditional, &Arguments) -> Result<Expr, BuildError>),
}

impl std::fmt::Debug for Build {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Reader(_) => "Build::Reader",
            Self::Writer(_) => "Build::Writer",
            Self::Expression(_) => "Build::Expression",
            Self::Frame(_) => "Build::Frame",
            Self::Grouping(_) => "Build::Grouping",
            Self::GroupedMethod(_) => "Build::GroupedMethod",
            Self::GroupedEnd(_) => "Build::GroupedEnd",
            Self::Function(_) => "Build::Function",
            Self::Condition(_) => "Build::Condition",
            Self::ConditionMethod(_) => "Build::ConditionMethod",
            Self::ConditionEnd(_) => "Build::ConditionEnd",
        })
    }
}

#[cfg(test)]
impl Build {
    pub(super) const fn kind(self) -> EntryKind {
        match self {
            Self::Reader(_) => EntryKind::Reader,
            Self::Writer(_) => EntryKind::Writer,
            Self::Expression(_) => EntryKind::Expression,
            Self::Frame(_) => EntryKind::Frame,
            Self::Grouping(_) => EntryKind::Grouping,
            Self::GroupedMethod(_) => EntryKind::GroupedStep,
            Self::GroupedEnd(_) => EntryKind::GroupedEnd,
            Self::Function(_) => EntryKind::Function,
            Self::Condition(_) => EntryKind::Condition,
            Self::ConditionMethod(_) => EntryKind::ConditionStep,
            Self::ConditionEnd(_) => EntryKind::ConditionEnd,
        }
    }
}

/// The entries that look each value of an expression up in a list, with the parameter that holds
/// the list, ordered by entry identifier.
///
/// A connected list given there alone is one list of its values, as Polars asks for them: a series
/// of their dtype is a collection nested as the value is, which Polars deprecates as ambiguous and
/// warns of. The driver builds it as such, so its own code names no entry.
pub(super) const LIST_LOOKUPS: &[(&str, &str)] = &[("Expr.is_in", "other")];

/// Builder registrations, ordered by entry identifier.
pub(super) const BUILDERS: &[(&str, Build)] = &[
    (
        "ChainedThen.otherwise",
        Build::ConditionEnd(conditions::chained_then_otherwise),
    ),
    (
        "ChainedThen.when",
        Build::ConditionMethod(conditions::chained_then_when),
    ),
    (
        "ChainedWhen.then",
        Build::ConditionMethod(conditions::chained_when_then),
    ),
    ("Expr.abs", Build::Expression(arithmetic::abs)),
    ("Expr.add", Build::Expression(arithmetic::add)),
    ("Expr.alias", Build::Expression(names::alias)),
    ("Expr.all", Build::Expression(aggregates::all_values)),
    ("Expr.and_", Build::Expression(arithmetic::and_)),
    ("Expr.any", Build::Expression(aggregates::any_value)),
    ("Expr.append", Build::Expression(statistics::append)),
    (
        "Expr.approx_n_unique",
        Build::Expression(unary::approx_n_unique),
    ),
    (
        "Expr.approx_quantile",
        Build::Expression(aggregates::approx_quantile),
    ),
    ("Expr.arccos", Build::Expression(unary::arccos)),
    ("Expr.arccosh", Build::Expression(unary::arccosh)),
    ("Expr.arcsin", Build::Expression(unary::arcsin)),
    ("Expr.arcsinh", Build::Expression(unary::arcsinh)),
    ("Expr.arctan", Build::Expression(unary::arctan)),
    ("Expr.arctanh", Build::Expression(unary::arctanh)),
    ("Expr.arg_max", Build::Expression(unary::arg_max)),
    ("Expr.arg_min", Build::Expression(unary::arg_min)),
    ("Expr.arg_sort", Build::Expression(ordering::arg_sort)),
    ("Expr.arg_true", Build::Expression(statistics::arg_true)),
    ("Expr.arg_unique", Build::Expression(ordering::arg_unique)),
    ("Expr.arr.agg", Build::Expression(nested::arr_agg)),
    ("Expr.arr.all", Build::Expression(nested::arr_all)),
    ("Expr.arr.any", Build::Expression(nested::arr_any)),
    ("Expr.arr.arg_max", Build::Expression(nested::arr_arg_max)),
    ("Expr.arr.arg_min", Build::Expression(nested::arr_arg_min)),
    (
        "Expr.arr.contains",
        Build::Expression(nested_values::arr_contains),
    ),
    (
        "Expr.arr.count_matches",
        Build::Expression(nested_values::arr_count_matches),
    ),
    ("Expr.arr.dot", Build::Expression(nested_values::arr_dot)),
    ("Expr.arr.eval", Build::Expression(nested::arr_eval)),
    ("Expr.arr.explode", Build::Expression(nested::arr_explode)),
    ("Expr.arr.first", Build::Expression(nested::arr_first)),
    ("Expr.arr.get", Build::Expression(nested_values::arr_get)),
    ("Expr.arr.head", Build::Expression(nested_values::arr_head)),
    ("Expr.arr.join", Build::Expression(nested_values::arr_join)),
    ("Expr.arr.last", Build::Expression(nested::arr_last)),
    ("Expr.arr.len", Build::Expression(nested::arr_len)),
    ("Expr.arr.max", Build::Expression(nested::arr_max)),
    ("Expr.arr.mean", Build::Expression(nested::arr_mean)),
    ("Expr.arr.median", Build::Expression(nested::arr_median)),
    ("Expr.arr.min", Build::Expression(nested::arr_min)),
    ("Expr.arr.n_unique", Build::Expression(nested::arr_n_unique)),
    ("Expr.arr.reverse", Build::Expression(nested::arr_reverse)),
    (
        "Expr.arr.shift",
        Build::Expression(nested_values::arr_shift),
    ),
    (
        "Expr.arr.slice",
        Build::Expression(nested_values::arr_slice),
    ),
    ("Expr.arr.sort", Build::Expression(nested::arr_sort)),
    ("Expr.arr.std", Build::Expression(nested::arr_std)),
    ("Expr.arr.sum", Build::Expression(nested::arr_sum)),
    ("Expr.arr.tail", Build::Expression(nested_values::arr_tail)),
    ("Expr.arr.to_list", Build::Expression(nested::arr_to_list)),
    (
        "Expr.arr.to_struct",
        Build::Expression(structs::arr_to_struct),
    ),
    ("Expr.arr.unique", Build::Expression(nested::arr_unique)),
    ("Expr.arr.var", Build::Expression(nested::arr_var)),
    (
        "Expr.backward_fill",
        Build::Expression(values::backward_fill),
    ),
    ("Expr.bin.contains", Build::Expression(binary::bin_contains)),
    ("Expr.bin.decode", Build::Expression(binary::bin_decode)),
    ("Expr.bin.encode", Build::Expression(binary::bin_encode)),
    (
        "Expr.bin.ends_with",
        Build::Expression(binary::bin_ends_with),
    ),
    ("Expr.bin.find", Build::Expression(binary::bin_find)),
    (
        "Expr.bin.find_many",
        Build::Expression(binary::bin_find_many),
    ),
    ("Expr.bin.get", Build::Expression(binary::bin_get)),
    ("Expr.bin.head", Build::Expression(binary::bin_head)),
    (
        "Expr.bin.reinterpret",
        Build::Expression(binary::bin_reinterpret),
    ),
    ("Expr.bin.size", Build::Expression(binary::bin_size)),
    ("Expr.bin.slice", Build::Expression(binary::bin_slice)),
    (
        "Expr.bin.starts_with",
        Build::Expression(binary::bin_starts_with),
    ),
    ("Expr.bin.tail", Build::Expression(binary::bin_tail)),
    (
        "Expr.bin_intervals",
        Build::Expression(binning::bin_intervals),
    ),
    (
        "Expr.bin_quantiles",
        Build::Expression(binning::bin_quantiles),
    ),
    ("Expr.bin_ranks", Build::Expression(binning::bin_ranks)),
    ("Expr.bitwise_and", Build::Expression(unary::bitwise_and)),
    (
        "Expr.bitwise_count_ones",
        Build::Expression(unary::bitwise_count_ones),
    ),
    (
        "Expr.bitwise_count_zeros",
        Build::Expression(unary::bitwise_count_zeros),
    ),
    (
        "Expr.bitwise_leading_ones",
        Build::Expression(unary::bitwise_leading_ones),
    ),
    (
        "Expr.bitwise_leading_zeros",
        Build::Expression(unary::bitwise_leading_zeros),
    ),
    ("Expr.bitwise_or", Build::Expression(unary::bitwise_or)),
    (
        "Expr.bitwise_trailing_ones",
        Build::Expression(unary::bitwise_trailing_ones),
    ),
    (
        "Expr.bitwise_trailing_zeros",
        Build::Expression(unary::bitwise_trailing_zeros),
    ),
    ("Expr.bitwise_xor", Build::Expression(unary::bitwise_xor)),
    ("Expr.bottom_k", Build::Expression(ordering::bottom_k)),
    ("Expr.bottom_k_by", Build::Expression(ordering::bottom_k_by)),
    ("Expr.cast", Build::Expression(values::cast)),
    (
        "Expr.cat.ends_with",
        Build::Expression(categorical::cat_ends_with),
    ),
    (
        "Expr.cat.len_bytes",
        Build::Expression(categorical::cat_len_bytes),
    ),
    (
        "Expr.cat.len_chars",
        Build::Expression(categorical::cat_len_chars),
    ),
    (
        "Expr.cat.physical",
        Build::Expression(categorical::cat_physical),
    ),
    ("Expr.cat.slice", Build::Expression(categorical::cat_slice)),
    (
        "Expr.cat.starts_with",
        Build::Expression(categorical::cat_starts_with),
    ),
    ("Expr.cat.to", Build::Expression(categorical::cat_to)),
    ("Expr.cbrt", Build::Expression(unary::cbrt)),
    ("Expr.ceil", Build::Expression(unary::ceil)),
    ("Expr.clip", Build::Expression(arithmetic::clip)),
    ("Expr.cos", Build::Expression(unary::cos)),
    ("Expr.cosh", Build::Expression(unary::cosh)),
    ("Expr.cot", Build::Expression(unary::cot)),
    ("Expr.count", Build::Expression(unary::count)),
    ("Expr.cum_count", Build::Expression(aggregates::cum_count)),
    ("Expr.cum_max", Build::Expression(aggregates::cum_max)),
    ("Expr.cum_min", Build::Expression(aggregates::cum_min)),
    ("Expr.cum_prod", Build::Expression(aggregates::cum_prod)),
    ("Expr.cum_sum", Build::Expression(aggregates::cum_sum)),
    (
        "Expr.cumulative_eval",
        Build::Expression(aggregates::cumulative_eval),
    ),
    ("Expr.degrees", Build::Expression(unary::degrees)),
    ("Expr.diff", Build::Expression(ordering::diff)),
    ("Expr.dot", Build::Expression(arithmetic::dot)),
    ("Expr.drop_nans", Build::Expression(unary::drop_nans)),
    ("Expr.drop_nulls", Build::Expression(unary::drop_nulls)),
    (
        "Expr.dt.add_business_days",
        Build::Expression(business::dt_add_business_days),
    ),
    (
        "Expr.dt.base_utc_offset",
        Build::Expression(datetimes::dt_base_utc_offset),
    ),
    (
        "Expr.dt.cast_time_unit",
        Build::Expression(datetimes::dt_cast_time_unit),
    ),
    ("Expr.dt.century", Build::Expression(datetimes::dt_century)),
    ("Expr.dt.combine", Build::Expression(datetimes::dt_combine)),
    (
        "Expr.dt.convert_time_zone",
        Build::Expression(datetimes::dt_convert_time_zone),
    ),
    ("Expr.dt.date", Build::Expression(datetimes::dt_date)),
    ("Expr.dt.day", Build::Expression(datetimes::dt_day)),
    (
        "Expr.dt.days_in_month",
        Build::Expression(datetimes::dt_days_in_month),
    ),
    (
        "Expr.dt.dst_offset",
        Build::Expression(datetimes::dt_dst_offset),
    ),
    ("Expr.dt.epoch", Build::Expression(datetimes::dt_epoch)),
    ("Expr.dt.hour", Build::Expression(datetimes::dt_hour)),
    (
        "Expr.dt.is_business_day",
        Build::Expression(business::dt_is_business_day),
    ),
    (
        "Expr.dt.is_leap_year",
        Build::Expression(datetimes::dt_is_leap_year),
    ),
    (
        "Expr.dt.iso_year",
        Build::Expression(datetimes::dt_iso_year),
    ),
    (
        "Expr.dt.microsecond",
        Build::Expression(datetimes::dt_microsecond),
    ),
    (
        "Expr.dt.millennium",
        Build::Expression(datetimes::dt_millennium),
    ),
    (
        "Expr.dt.millisecond",
        Build::Expression(datetimes::dt_millisecond),
    ),
    ("Expr.dt.minute", Build::Expression(datetimes::dt_minute)),
    ("Expr.dt.month", Build::Expression(datetimes::dt_month)),
    (
        "Expr.dt.month_end",
        Build::Expression(datetimes::dt_month_end),
    ),
    (
        "Expr.dt.month_start",
        Build::Expression(datetimes::dt_month_start),
    ),
    (
        "Expr.dt.nanosecond",
        Build::Expression(datetimes::dt_nanosecond),
    ),
    (
        "Expr.dt.offset_by",
        Build::Expression(datetimes::dt_offset_by),
    ),
    (
        "Expr.dt.ordinal_day",
        Build::Expression(datetimes::dt_ordinal_day),
    ),
    ("Expr.dt.quarter", Build::Expression(datetimes::dt_quarter)),
    ("Expr.dt.replace", Build::Expression(datetimes::dt_replace)),
    (
        "Expr.dt.replace_time_zone",
        Build::Expression(datetimes::dt_replace_time_zone),
    ),
    ("Expr.dt.round", Build::Expression(datetimes::dt_round)),
    ("Expr.dt.second", Build::Expression(datetimes::dt_second)),
    (
        "Expr.dt.strftime",
        Build::Expression(datetimes::dt_strftime),
    ),
    ("Expr.dt.time", Build::Expression(datetimes::dt_time)),
    (
        "Expr.dt.timestamp",
        Build::Expression(datetimes::dt_timestamp),
    ),
    (
        "Expr.dt.to_string",
        Build::Expression(datetimes::dt_to_string),
    ),
    (
        "Expr.dt.total_days",
        Build::Expression(datetimes::dt_total_days),
    ),
    (
        "Expr.dt.total_hours",
        Build::Expression(datetimes::dt_total_hours),
    ),
    (
        "Expr.dt.total_microseconds",
        Build::Expression(datetimes::dt_total_microseconds),
    ),
    (
        "Expr.dt.total_milliseconds",
        Build::Expression(datetimes::dt_total_milliseconds),
    ),
    (
        "Expr.dt.total_minutes",
        Build::Expression(datetimes::dt_total_minutes),
    ),
    (
        "Expr.dt.total_nanoseconds",
        Build::Expression(datetimes::dt_total_nanoseconds),
    ),
    (
        "Expr.dt.total_seconds",
        Build::Expression(datetimes::dt_total_seconds),
    ),
    (
        "Expr.dt.truncate",
        Build::Expression(datetimes::dt_truncate),
    ),
    ("Expr.dt.week", Build::Expression(datetimes::dt_week)),
    ("Expr.dt.weekday", Build::Expression(datetimes::dt_weekday)),
    ("Expr.dt.year", Build::Expression(datetimes::dt_year)),
    ("Expr.entropy", Build::Expression(aggregates::entropy)),
    ("Expr.eq", Build::Expression(arithmetic::eq)),
    ("Expr.eq_missing", Build::Expression(arithmetic::eq_missing)),
    ("Expr.erf", Build::Expression(unary::erf)),
    ("Expr.erfc", Build::Expression(unary::erfc)),
    ("Expr.ewm_mean", Build::Expression(ewm::ewm_mean)),
    ("Expr.ewm_mean_by", Build::Expression(ewm::ewm_mean_by)),
    ("Expr.ewm_std", Build::Expression(ewm::ewm_std)),
    ("Expr.ewm_sum", Build::Expression(ewm::ewm_sum)),
    ("Expr.ewm_sum_by", Build::Expression(ewm::ewm_sum_by)),
    ("Expr.ewm_var", Build::Expression(ewm::ewm_var)),
    (
        "Expr.exclude",
        Build::Expression(column_functions::expr_exclude),
    ),
    ("Expr.exp", Build::Expression(unary::exp)),
    ("Expr.explode", Build::Expression(nested::explode)),
    (
        "Expr.extend_constant",
        Build::Expression(statistics::extend_constant),
    ),
    ("Expr.fill_nan", Build::Expression(values::fill_nan)),
    ("Expr.fill_null", Build::Expression(values::fill_null)),
    ("Expr.filter", Build::Expression(ordering::expr_filter)),
    ("Expr.first", Build::Expression(aggregates::first)),
    ("Expr.floor", Build::Expression(unary::floor)),
    ("Expr.floordiv", Build::Expression(arithmetic::floordiv)),
    ("Expr.forward_fill", Build::Expression(values::forward_fill)),
    ("Expr.gather", Build::Expression(ordering::gather)),
    (
        "Expr.gather_every",
        Build::Expression(ordering::gather_every),
    ),
    ("Expr.ge", Build::Expression(arithmetic::ge)),
    ("Expr.get", Build::Expression(ordering::get)),
    ("Expr.gt", Build::Expression(arithmetic::gt)),
    ("Expr.has_nulls", Build::Expression(unary::has_nulls)),
    ("Expr.hash", Build::Expression(values::hash)),
    ("Expr.head", Build::Expression(ordering::head)),
    ("Expr.hist", Build::Expression(values::hist)),
    ("Expr.implode", Build::Expression(ordering::implode)),
    ("Expr.index_of", Build::Expression(ordering::index_of)),
    ("Expr.interpolate", Build::Expression(values::interpolate)),
    (
        "Expr.interpolate_by",
        Build::Expression(values::interpolate_by),
    ),
    ("Expr.is_between", Build::Expression(arithmetic::is_between)),
    ("Expr.is_close", Build::Expression(arithmetic::is_close)),
    (
        "Expr.is_duplicated",
        Build::Expression(unary::is_duplicated),
    ),
    ("Expr.is_empty", Build::Expression(unary::is_empty)),
    ("Expr.is_finite", Build::Expression(unary::is_finite)),
    (
        "Expr.is_first_distinct",
        Build::Expression(unary::is_first_distinct),
    ),
    ("Expr.is_in", Build::Expression(ordering::is_in)),
    ("Expr.is_infinite", Build::Expression(unary::is_infinite)),
    (
        "Expr.is_last_distinct",
        Build::Expression(unary::is_last_distinct),
    ),
    ("Expr.is_nan", Build::Expression(unary::is_nan)),
    ("Expr.is_not_nan", Build::Expression(unary::is_not_nan)),
    (
        "Expr.is_not_null",
        Build::Expression(arithmetic::is_not_null),
    ),
    ("Expr.is_null", Build::Expression(arithmetic::is_null)),
    ("Expr.is_sorted", Build::Expression(unary::is_sorted)),
    ("Expr.is_unique", Build::Expression(unary::is_unique)),
    ("Expr.item", Build::Expression(aggregates::item)),
    ("Expr.kurtosis", Build::Expression(aggregates::kurtosis)),
    ("Expr.last", Build::Expression(aggregates::last)),
    ("Expr.le", Build::Expression(arithmetic::le)),
    ("Expr.len", Build::Expression(aggregates::len)),
    ("Expr.limit", Build::Expression(ordering::head)),
    ("Expr.list.agg", Build::Expression(nested::list_agg)),
    ("Expr.list.all", Build::Expression(nested::list_all)),
    ("Expr.list.any", Build::Expression(nested::list_any)),
    ("Expr.list.arg_max", Build::Expression(nested::list_arg_max)),
    ("Expr.list.arg_min", Build::Expression(nested::list_arg_min)),
    (
        "Expr.list.concat",
        Build::Expression(nested_values::list_concat),
    ),
    (
        "Expr.list.contains",
        Build::Expression(nested_values::list_contains),
    ),
    (
        "Expr.list.count_matches",
        Build::Expression(nested_values::list_count_matches),
    ),
    (
        "Expr.list.diff",
        Build::Expression(nested_values::list_diff),
    ),
    (
        "Expr.list.drop_nulls",
        Build::Expression(nested::list_drop_nulls),
    ),
    ("Expr.list.eval", Build::Expression(nested::list_eval)),
    ("Expr.list.explode", Build::Expression(nested::explode)),
    ("Expr.list.filter", Build::Expression(nested::list_filter)),
    ("Expr.list.first", Build::Expression(nested::list_first)),
    (
        "Expr.list.gather",
        Build::Expression(nested_values::list_gather),
    ),
    (
        "Expr.list.gather_every",
        Build::Expression(nested_values::list_gather_every),
    ),
    ("Expr.list.get", Build::Expression(nested_values::list_get)),
    (
        "Expr.list.head",
        Build::Expression(nested_values::list_head),
    ),
    ("Expr.list.item", Build::Expression(nested::list_item)),
    (
        "Expr.list.join",
        Build::Expression(nested_values::list_join),
    ),
    ("Expr.list.last", Build::Expression(nested::list_last)),
    ("Expr.list.len", Build::Expression(nested::list_len)),
    ("Expr.list.max", Build::Expression(nested::list_max)),
    ("Expr.list.mean", Build::Expression(nested::list_mean)),
    ("Expr.list.median", Build::Expression(nested::list_median)),
    ("Expr.list.min", Build::Expression(nested::list_min)),
    (
        "Expr.list.n_unique",
        Build::Expression(nested::list_n_unique),
    ),
    ("Expr.list.reverse", Build::Expression(nested::list_reverse)),
    (
        "Expr.list.sample",
        Build::Expression(nested_values::list_sample),
    ),
    (
        "Expr.list.set_difference",
        Build::Expression(nested_values::list_set_difference),
    ),
    (
        "Expr.list.set_intersection",
        Build::Expression(nested_values::list_set_intersection),
    ),
    (
        "Expr.list.set_symmetric_difference",
        Build::Expression(nested_values::list_set_symmetric_difference),
    ),
    (
        "Expr.list.set_union",
        Build::Expression(nested_values::list_set_union),
    ),
    (
        "Expr.list.shift",
        Build::Expression(nested_values::list_shift),
    ),
    (
        "Expr.list.slice",
        Build::Expression(nested_values::list_slice),
    ),
    ("Expr.list.sort", Build::Expression(nested::list_sort)),
    ("Expr.list.std", Build::Expression(nested::list_std)),
    ("Expr.list.sum", Build::Expression(nested::list_sum)),
    (
        "Expr.list.tail",
        Build::Expression(nested_values::list_tail),
    ),
    (
        "Expr.list.to_array",
        Build::Expression(nested_values::list_to_array),
    ),
    (
        "Expr.list.to_struct",
        Build::Expression(structs::list_to_struct),
    ),
    ("Expr.list.unique", Build::Expression(nested::list_unique)),
    ("Expr.list.var", Build::Expression(nested::list_var)),
    ("Expr.log", Build::Expression(arithmetic::log)),
    ("Expr.log10", Build::Expression(arithmetic::log10)),
    ("Expr.log1p", Build::Expression(unary::log1p)),
    ("Expr.lower_bound", Build::Expression(unary::lower_bound)),
    ("Expr.lt", Build::Expression(arithmetic::lt)),
    ("Expr.max", Build::Expression(aggregates::max)),
    ("Expr.max_by", Build::Expression(aggregates::max_by)),
    ("Expr.mean", Build::Expression(unary::mean)),
    ("Expr.median", Build::Expression(unary::median)),
    ("Expr.min", Build::Expression(aggregates::min)),
    ("Expr.min_by", Build::Expression(aggregates::min_by)),
    ("Expr.mod", Build::Expression(arithmetic::modulo)),
    ("Expr.mode", Build::Expression(ordering::mode)),
    ("Expr.mul", Build::Expression(arithmetic::mul)),
    ("Expr.n_unique", Build::Expression(unary::n_unique)),
    ("Expr.name.keep", Build::Expression(names::keep)),
    ("Expr.name.prefix", Build::Expression(names::prefix)),
    (
        "Expr.name.prefix_fields",
        Build::Expression(names::prefix_fields),
    ),
    ("Expr.name.replace", Build::Expression(names::replace)),
    (
        "Expr.name.strip_prefix",
        Build::Expression(names::strip_prefix),
    ),
    (
        "Expr.name.strip_suffix",
        Build::Expression(names::strip_suffix),
    ),
    ("Expr.name.suffix", Build::Expression(names::suffix)),
    (
        "Expr.name.suffix_fields",
        Build::Expression(names::suffix_fields),
    ),
    (
        "Expr.name.to_lowercase",
        Build::Expression(names::to_lowercase),
    ),
    (
        "Expr.name.to_uppercase",
        Build::Expression(names::to_uppercase),
    ),
    ("Expr.nan_max", Build::Expression(unary::nan_max)),
    ("Expr.nan_min", Build::Expression(unary::nan_min)),
    ("Expr.ne", Build::Expression(arithmetic::ne)),
    ("Expr.ne_missing", Build::Expression(arithmetic::ne_missing)),
    ("Expr.neg", Build::Expression(arithmetic::neg)),
    ("Expr.not_", Build::Expression(arithmetic::not_)),
    ("Expr.null_count", Build::Expression(unary::null_count)),
    ("Expr.or_", Build::Expression(arithmetic::or_)),
    ("Expr.over", Build::Expression(ordering::over)),
    ("Expr.pct_change", Build::Expression(ordering::pct_change)),
    ("Expr.peak_max", Build::Expression(unary::peak_max)),
    ("Expr.peak_min", Build::Expression(unary::peak_min)),
    ("Expr.pow", Build::Expression(arithmetic::pow)),
    ("Expr.product", Build::Expression(unary::product)),
    ("Expr.quantile", Build::Expression(aggregates::quantile)),
    ("Expr.radians", Build::Expression(unary::radians)),
    ("Expr.rank", Build::Expression(ordering::rank)),
    ("Expr.reinterpret", Build::Expression(values::reinterpret)),
    ("Expr.repeat_by", Build::Expression(values::repeat_by)),
    ("Expr.replace", Build::Expression(values::replace)),
    (
        "Expr.replace_strict",
        Build::Expression(values::replace_strict),
    ),
    ("Expr.reshape", Build::Expression(values::reshape)),
    ("Expr.reverse", Build::Expression(unary::reverse)),
    ("Expr.rle", Build::Expression(unary::rle)),
    ("Expr.rle_id", Build::Expression(unary::rle_id)),
    (
        "Expr.rolling",
        Build::Expression(groups::rolling_expression),
    ),
    (
        "Expr.rolling_kurtosis",
        Build::Expression(rolling::rolling_kurtosis),
    ),
    ("Expr.rolling_max", Build::Expression(rolling::rolling_max)),
    (
        "Expr.rolling_max_by",
        Build::Expression(rolling::rolling_max_by),
    ),
    (
        "Expr.rolling_mean",
        Build::Expression(rolling::rolling_mean),
    ),
    (
        "Expr.rolling_mean_by",
        Build::Expression(rolling::rolling_mean_by),
    ),
    (
        "Expr.rolling_median",
        Build::Expression(rolling::rolling_median),
    ),
    (
        "Expr.rolling_median_by",
        Build::Expression(rolling::rolling_median_by),
    ),
    ("Expr.rolling_min", Build::Expression(rolling::rolling_min)),
    (
        "Expr.rolling_min_by",
        Build::Expression(rolling::rolling_min_by),
    ),
    (
        "Expr.rolling_quantile",
        Build::Expression(rolling::rolling_quantile),
    ),
    (
        "Expr.rolling_quantile_by",
        Build::Expression(rolling::rolling_quantile_by),
    ),
    (
        "Expr.rolling_rank",
        Build::Expression(rolling::rolling_rank),
    ),
    (
        "Expr.rolling_rank_by",
        Build::Expression(rolling::rolling_rank_by),
    ),
    (
        "Expr.rolling_skew",
        Build::Expression(rolling::rolling_skew),
    ),
    ("Expr.rolling_std", Build::Expression(rolling::rolling_std)),
    (
        "Expr.rolling_std_by",
        Build::Expression(rolling::rolling_std_by),
    ),
    ("Expr.rolling_sum", Build::Expression(rolling::rolling_sum)),
    (
        "Expr.rolling_sum_by",
        Build::Expression(rolling::rolling_sum_by),
    ),
    ("Expr.rolling_var", Build::Expression(rolling::rolling_var)),
    (
        "Expr.rolling_var_by",
        Build::Expression(rolling::rolling_var_by),
    ),
    ("Expr.round", Build::Expression(arithmetic::round)),
    (
        "Expr.round_sig_figs",
        Build::Expression(arithmetic::round_sig_figs),
    ),
    ("Expr.sample", Build::Expression(ordering::sample)),
    (
        "Expr.search_sorted",
        Build::Expression(ordering::search_sorted),
    ),
    ("Expr.set_sorted", Build::Expression(ordering::set_sorted)),
    ("Expr.shift", Build::Expression(ordering::shift)),
    ("Expr.shuffle", Build::Expression(ordering::shuffle)),
    ("Expr.sign", Build::Expression(unary::sign)),
    ("Expr.sin", Build::Expression(unary::sin)),
    ("Expr.sinh", Build::Expression(unary::sinh)),
    ("Expr.skew", Build::Expression(aggregates::skew)),
    ("Expr.slice", Build::Expression(ordering::slice)),
    ("Expr.sort", Build::Expression(ordering::sort_values)),
    ("Expr.sort_by", Build::Expression(ordering::sort_by)),
    ("Expr.sqrt", Build::Expression(unary::sqrt)),
    ("Expr.std", Build::Expression(aggregates::std_deviation)),
    (
        "Expr.str.contains",
        Build::Expression(strings::str_contains),
    ),
    (
        "Expr.str.contains_any",
        Build::Expression(strings::str_contains_any),
    ),
    (
        "Expr.str.count_matches",
        Build::Expression(strings::str_count_matches),
    ),
    ("Expr.str.decode", Build::Expression(strings::str_decode)),
    ("Expr.str.encode", Build::Expression(strings::str_encode)),
    (
        "Expr.str.ends_with",
        Build::Expression(strings::str_ends_with),
    ),
    (
        "Expr.str.escape_regex",
        Build::Expression(strings::str_escape_regex),
    ),
    ("Expr.str.extract", Build::Expression(strings::str_extract)),
    (
        "Expr.str.extract_all",
        Build::Expression(strings::str_extract_all),
    ),
    (
        "Expr.str.extract_groups",
        Build::Expression(strings::str_extract_groups),
    ),
    (
        "Expr.str.extract_many",
        Build::Expression(strings::str_extract_many),
    ),
    ("Expr.str.find", Build::Expression(strings::str_find)),
    (
        "Expr.str.find_many",
        Build::Expression(strings::str_find_many),
    ),
    (
        "Expr.str.from_code_point",
        Build::Expression(unary::str_from_code_point),
    ),
    ("Expr.str.head", Build::Expression(strings::str_head)),
    ("Expr.str.join", Build::Expression(strings::str_join)),
    (
        "Expr.str.json_decode",
        Build::Expression(parsing::str_json_decode),
    ),
    (
        "Expr.str.json_path_match",
        Build::Expression(strings::str_json_path_match),
    ),
    (
        "Expr.str.len_bytes",
        Build::Expression(unary::str_len_bytes),
    ),
    (
        "Expr.str.len_chars",
        Build::Expression(unary::str_len_chars),
    ),
    (
        "Expr.str.normalize",
        Build::Expression(strings::str_normalize),
    ),
    ("Expr.str.pad_end", Build::Expression(strings::str_pad_end)),
    (
        "Expr.str.pad_start",
        Build::Expression(strings::str_pad_start),
    ),
    ("Expr.str.replace", Build::Expression(strings::str_replace)),
    (
        "Expr.str.replace_all",
        Build::Expression(strings::str_replace_all),
    ),
    (
        "Expr.str.replace_many",
        Build::Expression(strings::str_replace_many),
    ),
    ("Expr.str.reverse", Build::Expression(unary::str_reverse)),
    ("Expr.str.slice", Build::Expression(strings::str_slice)),
    ("Expr.str.split", Build::Expression(strings::str_split)),
    (
        "Expr.str.split_exact",
        Build::Expression(structs::str_split_exact),
    ),
    ("Expr.str.splitn", Build::Expression(structs::str_splitn)),
    (
        "Expr.str.starts_with",
        Build::Expression(strings::str_starts_with),
    ),
    (
        "Expr.str.strip_chars",
        Build::Expression(strings::str_strip_chars),
    ),
    (
        "Expr.str.strip_chars_end",
        Build::Expression(strings::str_strip_chars_end),
    ),
    (
        "Expr.str.strip_chars_start",
        Build::Expression(strings::str_strip_chars_start),
    ),
    (
        "Expr.str.strip_prefix",
        Build::Expression(strings::str_strip_prefix),
    ),
    (
        "Expr.str.strip_suffix",
        Build::Expression(strings::str_strip_suffix),
    ),
    (
        "Expr.str.strptime",
        Build::Expression(parsing::str_strptime),
    ),
    ("Expr.str.tail", Build::Expression(strings::str_tail)),
    ("Expr.str.to_date", Build::Expression(parsing::str_to_date)),
    (
        "Expr.str.to_datetime",
        Build::Expression(parsing::str_to_datetime),
    ),
    (
        "Expr.str.to_decimal",
        Build::Expression(parsing::str_to_decimal),
    ),
    (
        "Expr.str.to_integer",
        Build::Expression(parsing::str_to_integer),
    ),
    (
        "Expr.str.to_lowercase",
        Build::Expression(unary::str_to_lowercase),
    ),
    ("Expr.str.to_time", Build::Expression(parsing::str_to_time)),
    (
        "Expr.str.to_titlecase",
        Build::Expression(unary::str_to_titlecase),
    ),
    (
        "Expr.str.to_uppercase",
        Build::Expression(unary::str_to_uppercase),
    ),
    ("Expr.str.zfill", Build::Expression(strings::str_zfill)),
    (
        "Expr.struct.__getitem__",
        Build::Expression(structs::struct_getitem),
    ),
    ("Expr.struct.drop", Build::Expression(structs::struct_drop)),
    ("Expr.struct.eval", Build::Expression(structs::struct_eval)),
    (
        "Expr.struct.field",
        Build::Expression(structs::struct_field),
    ),
    (
        "Expr.struct.json_encode",
        Build::Expression(structs::struct_json_encode),
    ),
    (
        "Expr.struct.rename_fields",
        Build::Expression(structs::struct_rename_fields),
    ),
    (
        "Expr.struct.unnest",
        Build::Expression(structs::struct_unnest),
    ),
    (
        "Expr.struct.with_fields",
        Build::Expression(structs::struct_with_fields),
    ),
    ("Expr.sub", Build::Expression(arithmetic::sub)),
    ("Expr.sum", Build::Expression(aggregates::sum)),
    ("Expr.tail", Build::Expression(ordering::tail)),
    ("Expr.tan", Build::Expression(unary::tan)),
    ("Expr.tanh", Build::Expression(unary::tanh)),
    ("Expr.to_physical", Build::Expression(unary::to_physical)),
    ("Expr.top_k", Build::Expression(ordering::top_k)),
    ("Expr.top_k_by", Build::Expression(ordering::top_k_by)),
    ("Expr.truediv", Build::Expression(arithmetic::truediv)),
    ("Expr.truncate", Build::Expression(arithmetic::truncate)),
    ("Expr.truncdiv", Build::Expression(arithmetic::truncdiv)),
    ("Expr.unique", Build::Expression(ordering::unique)),
    (
        "Expr.unique_counts",
        Build::Expression(ordering::unique_counts),
    ),
    ("Expr.upper_bound", Build::Expression(unary::upper_bound)),
    (
        "Expr.value_counts",
        Build::Expression(structs::value_counts),
    ),
    ("Expr.var", Build::Expression(aggregates::variance)),
    ("Expr.x_log_y", Build::Expression(arithmetic::x_log_y)),
    ("Expr.xor", Build::Expression(arithmetic::xor)),
    ("LazyFrame.bottom_k", Build::Frame(frames::frame_bottom_k)),
    ("LazyFrame.cast", Build::Frame(frames::frame_cast)),
    ("LazyFrame.clear", Build::Frame(frames::frame_clear)),
    ("LazyFrame.count", Build::Frame(frames::frame_count)),
    ("LazyFrame.drop", Build::Frame(frames::frame_drop)),
    ("LazyFrame.drop_nans", Build::Frame(frames::frame_drop_nans)),
    (
        "LazyFrame.drop_nulls",
        Build::Frame(frames::frame_drop_nulls),
    ),
    ("LazyFrame.explode", Build::Frame(frames::frame_explode)),
    ("LazyFrame.fill_nan", Build::Frame(frames::frame_fill_nan)),
    ("LazyFrame.fill_null", Build::Frame(frames::frame_fill_null)),
    ("LazyFrame.filter", Build::Frame(frames::filter)),
    ("LazyFrame.first", Build::Frame(frames::frame_first)),
    ("LazyFrame.gather", Build::Frame(frames::gather)),
    (
        "LazyFrame.gather_every",
        Build::Frame(frames::frame_gather_every),
    ),
    ("LazyFrame.group_by", Build::Grouping(groups::group_by)),
    (
        "LazyFrame.group_by_dynamic",
        Build::Grouping(groups::group_by_dynamic),
    ),
    ("LazyFrame.head", Build::Frame(frames::frame_head)),
    (
        "LazyFrame.interpolate",
        Build::Frame(frames::frame_interpolate),
    ),
    ("LazyFrame.join", Build::Frame(frames::join)),
    (
        "LazyFrame.join_asof",
        Build::Frame(two_tables::frame_join_asof),
    ),
    ("LazyFrame.join_where", Build::Frame(frames::join_where)),
    ("LazyFrame.last", Build::Frame(frames::frame_last)),
    ("LazyFrame.limit", Build::Frame(frames::frame_head)),
    (
        "LazyFrame.match_to_schema",
        Build::Frame(frames::frame_match_to_schema),
    ),
    ("LazyFrame.max", Build::Frame(frames::frame_max)),
    ("LazyFrame.mean", Build::Frame(frames::frame_mean)),
    ("LazyFrame.median", Build::Frame(frames::frame_median)),
    (
        "LazyFrame.merge_sorted",
        Build::Frame(two_tables::frame_merge_sorted),
    ),
    ("LazyFrame.min", Build::Frame(frames::frame_min)),
    (
        "LazyFrame.null_count",
        Build::Frame(frames::frame_null_count),
    ),
    ("LazyFrame.pivot", Build::Frame(frames::pivot)),
    ("LazyFrame.quantile", Build::Frame(frames::frame_quantile)),
    ("LazyFrame.remove", Build::Frame(frames::remove)),
    ("LazyFrame.rename", Build::Frame(frames::rename)),
    ("LazyFrame.reverse", Build::Frame(frames::frame_reverse)),
    ("LazyFrame.rolling", Build::Grouping(groups::rolling)),
    ("LazyFrame.select", Build::Frame(frames::select)),
    ("LazyFrame.select_seq", Build::Frame(frames::select_seq)),
    (
        "LazyFrame.set_sorted",
        Build::Frame(frames::frame_set_sorted),
    ),
    ("LazyFrame.shift", Build::Frame(frames::frame_shift)),
    ("LazyFrame.sink_csv", Build::Writer(writers::sink_csv)),
    ("LazyFrame.sink_ipc", Build::Writer(writers::sink_ipc)),
    ("LazyFrame.sink_ndjson", Build::Writer(writers::sink_ndjson)),
    (
        "LazyFrame.sink_parquet",
        Build::Writer(writers::sink_parquet),
    ),
    ("LazyFrame.slice", Build::Frame(frames::frame_slice)),
    ("LazyFrame.sort", Build::Frame(frames::sort)),
    ("LazyFrame.std", Build::Frame(frames::frame_std)),
    ("LazyFrame.sum", Build::Frame(frames::frame_sum)),
    ("LazyFrame.tail", Build::Frame(frames::frame_tail)),
    ("LazyFrame.top_k", Build::Frame(frames::frame_top_k)),
    ("LazyFrame.unique", Build::Frame(frames::frame_unique)),
    ("LazyFrame.unnest", Build::Frame(frames::frame_unnest)),
    ("LazyFrame.unpivot", Build::Frame(frames::frame_unpivot)),
    ("LazyFrame.update", Build::Frame(two_tables::frame_update)),
    ("LazyFrame.var", Build::Frame(frames::frame_var)),
    ("LazyFrame.with_columns", Build::Frame(frames::with_columns)),
    (
        "LazyFrame.with_columns_seq",
        Build::Frame(frames::with_columns_seq),
    ),
    (
        "LazyFrame.with_row_index",
        Build::Frame(frames::frame_with_row_index),
    ),
    ("LazyGroupBy.agg", Build::GroupedEnd(groups::group_agg)),
    ("LazyGroupBy.all", Build::GroupedEnd(groups::group_all)),
    ("LazyGroupBy.first", Build::GroupedEnd(groups::group_first)),
    (
        "LazyGroupBy.having",
        Build::GroupedMethod(groups::group_having),
    ),
    ("LazyGroupBy.head", Build::GroupedEnd(groups::group_head)),
    ("LazyGroupBy.last", Build::GroupedEnd(groups::group_last)),
    ("LazyGroupBy.len", Build::GroupedEnd(groups::group_len)),
    ("LazyGroupBy.max", Build::GroupedEnd(groups::group_max)),
    ("LazyGroupBy.mean", Build::GroupedEnd(groups::group_mean)),
    (
        "LazyGroupBy.median",
        Build::GroupedEnd(groups::group_median),
    ),
    ("LazyGroupBy.min", Build::GroupedEnd(groups::group_min)),
    (
        "LazyGroupBy.n_unique",
        Build::GroupedEnd(groups::group_n_unique),
    ),
    (
        "LazyGroupBy.quantile",
        Build::GroupedEnd(groups::group_quantile),
    ),
    ("LazyGroupBy.sum", Build::GroupedEnd(groups::group_sum)),
    ("LazyGroupBy.tail", Build::GroupedEnd(groups::group_tail)),
    (
        "Then.otherwise",
        Build::ConditionEnd(conditions::then_otherwise),
    ),
    ("Then.when", Build::ConditionMethod(conditions::then_when)),
    ("When.then", Build::ConditionMethod(conditions::when_then)),
    ("polars.all", Build::Function(column_functions::polars_all)),
    (
        "polars.all_horizontal",
        Build::Function(horizontal::polars_all_horizontal),
    ),
    (
        "polars.any_horizontal",
        Build::Function(horizontal::polars_any_horizontal),
    ),
    (
        "polars.arctan2",
        Build::Function(statistics::polars_arctan2),
    ),
    (
        "polars.arg_sort_by",
        Build::Function(gathering::polars_arg_sort_by),
    ),
    (
        "polars.arg_where",
        Build::Function(gathering::polars_arg_where),
    ),
    (
        "polars.business_day_count",
        Build::Function(business::polars_business_day_count),
    ),
    (
        "polars.coalesce",
        Build::Function(horizontal::polars_coalesce),
    ),
    ("polars.col", Build::Function(functions::polars_col)),
    ("polars.concat", Build::Frame(several_tables::concat_tables)),
    (
        "polars.concat_arr",
        Build::Function(gathering::polars_concat_arr),
    ),
    (
        "polars.concat_list",
        Build::Function(gathering::polars_concat_list),
    ),
    (
        "polars.concat_str",
        Build::Function(horizontal::polars_concat_str),
    ),
    ("polars.corr", Build::Function(statistics::polars_corr)),
    ("polars.cov", Build::Function(statistics::polars_cov)),
    (
        "polars.cum_sum_horizontal",
        Build::Function(horizontal::polars_cum_sum_horizontal),
    ),
    ("polars.date", Build::Function(functions::polars_date)),
    (
        "polars.date_diff",
        Build::Function(functions::polars_date_diff),
    ),
    (
        "polars.date_range",
        Build::Function(functions::polars_date_range),
    ),
    (
        "polars.date_ranges",
        Build::Function(functions::polars_date_ranges),
    ),
    (
        "polars.datetime",
        Build::Function(functions::polars_datetime),
    ),
    (
        "polars.datetime_range",
        Build::Function(functions::polars_datetime_range),
    ),
    (
        "polars.datetime_ranges",
        Build::Function(functions::polars_datetime_ranges),
    ),
    (
        "polars.duration",
        Build::Function(functions::polars_duration),
    ),
    ("polars.element", Build::Function(functions::polars_element)),
    (
        "polars.exclude",
        Build::Function(column_functions::polars_exclude),
    ),
    ("polars.field", Build::Function(structs::polars_field)),
    (
        "polars.first",
        Build::Function(column_functions::polars_first),
    ),
    ("polars.format", Build::Function(gathering::polars_format)),
    (
        "polars.from_epoch",
        Build::Function(functions::polars_from_epoch),
    ),
    (
        "polars.int_range",
        Build::Function(functions::polars_int_range),
    ),
    (
        "polars.int_ranges",
        Build::Function(functions::polars_int_ranges),
    ),
    (
        "polars.last",
        Build::Function(column_functions::polars_last),
    ),
    ("polars.len", Build::Function(gathering::polars_len)),
    (
        "polars.linear_space",
        Build::Function(functions::polars_linear_space),
    ),
    (
        "polars.linear_spaces",
        Build::Function(functions::polars_linear_spaces),
    ),
    ("polars.list", Build::Function(gathering::polars_list)),
    ("polars.lit", Build::Function(functions::polars_lit)),
    (
        "polars.max_horizontal",
        Build::Function(horizontal::polars_max_horizontal),
    ),
    (
        "polars.mean_horizontal",
        Build::Function(horizontal::polars_mean_horizontal),
    ),
    (
        "polars.min_horizontal",
        Build::Function(horizontal::polars_min_horizontal),
    ),
    ("polars.nth", Build::Function(column_functions::polars_nth)),
    (
        "polars.ones",
        Build::Function(column_functions::polars_ones),
    ),
    ("polars.repeat", Build::Function(functions::polars_repeat)),
    (
        "polars.rolling_corr",
        Build::Function(statistics::polars_rolling_corr),
    ),
    (
        "polars.rolling_cov",
        Build::Function(statistics::polars_rolling_cov),
    ),
    (
        "polars.row_index",
        Build::Function(column_functions::polars_row_index),
    ),
    ("polars.scan_csv", Build::Reader(readers::scan_csv)),
    ("polars.scan_ipc", Build::Reader(readers::scan_ipc)),
    ("polars.scan_lines", Build::Reader(readers::scan_lines)),
    ("polars.scan_ndjson", Build::Reader(readers::scan_ndjson)),
    ("polars.scan_parquet", Build::Reader(readers::scan_parquet)),
    ("polars.struct", Build::Function(structs::polars_struct)),
    (
        "polars.sum_horizontal",
        Build::Function(horizontal::polars_sum_horizontal),
    ),
    ("polars.time", Build::Function(functions::polars_time)),
    (
        "polars.time_range",
        Build::Function(functions::polars_time_range),
    ),
    (
        "polars.time_ranges",
        Build::Function(functions::polars_time_ranges),
    ),
    ("polars.union", Build::Frame(several_tables::union_tables)),
    ("polars.when", Build::Condition(conditions::polars_when)),
    (
        "polars.zeros",
        Build::Function(column_functions::polars_zeros),
    ),
];

// ---------------------------------------------------------------------------
// Reading arguments

// ---------------------------------------------------------------------------
// Expression methods

// ---------------------------------------------------------------------------
// Conditions

// ---------------------------------------------------------------------------
// Frame steps

// ---------------------------------------------------------------------------
// Groups

// ---------------------------------------------------------------------------
// Functions
