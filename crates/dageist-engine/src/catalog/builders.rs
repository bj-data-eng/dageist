//! Polars builders and their catalogue registrations.

use std::sync::Arc;

use polars::chunked_array::cast::CastOptions;
use polars::frame::PivotColumnNaming;
use polars::lazy::dsl::{date_range, time_range};
use polars::lazy::frame::LazyGroupBy;
use polars::prelude::{
    AnyValue, ApproxQuantileMethod, ClosedInterval, ClosedWindow, DataType, DatetimeArgs, Duration,
    DurationArgs, Expr, FillNullStrategy, JoinBuildSide, JoinCoalesce, JoinType, JoinValidation,
    LazyFrame, MaintainOrderJoin, NULL, NamedFrom, NonExistent, Operator, PolarsError,
    QuantileMethod, RankMethod, RankOptions, RoundMode, Scalar, SearchSortedSide, Selector, Series,
    Slice, SortMultipleOptions, SortOptions, TimeUnit, TimeZone, WindowMapping, all,
    all_horizontal, binary_expr, by_name, col, cols, datetime, datetime_range, duration, element,
    int_range, linear_space, lit, repeat, when,
};
use polars::series::ops::NullBehavior;

#[cfg(test)]
use super::EntryKind;
use super::entries::{
    AMBIGUOUS, APPROX_QUANTILE_METHOD, BUILD_SIDE, CLOSED, COLUMN_NAMING, EPOCH_UNIT,
    ERROR_TIGHTNESS, FILL_STRATEGY, HOW, MAINTAIN_ORDER, MAPPING_STRATEGY, NON_EXISTENT,
    NULL_BEHAVIOR, QUANTILE_METHOD, RANK_METHOD, ROUND_MODE, SEARCH_SIDE, TIME_UNIT, VALIDATE,
};
use super::{
    Argument, Arguments, BuildError, Conditional, Entry, EntryId, Kind, PatternMeans, Writes,
    nested, structs,
};

/// The function that builds an entry in Polars from its filled-in arguments.
#[derive(Clone, Copy)]
pub enum Build {
    /// Applies an expression method to the expression it follows.
    Expression(fn(Expr, &Arguments) -> Result<Expr, BuildError>),
    /// Applies a step to the frame it follows.
    Frame(fn(LazyFrame, &Arguments) -> Result<LazyFrame, BuildError>),
    /// Starts a chain of calls on a group by from the frame it follows: `group_by`. The chain is
    /// finished by one call of [`Build::GroupedEnd`], which gives a lazy frame.
    Grouping(fn(LazyFrame, &Arguments) -> Result<LazyGroupBy, BuildError>),
    /// Continues the group by it follows: `having`.
    GroupedStep(fn(LazyGroupBy, &Arguments) -> Result<LazyGroupBy, BuildError>),
    /// Finishes the group by it follows, in a lazy frame: `agg`, its shortcuts, `head` and `tail`.
    GroupedEnd(fn(LazyGroupBy, &Arguments) -> Result<LazyFrame, BuildError>),
    /// Makes an expression from its arguments alone.
    Function(fn(&Arguments) -> Result<Expr, BuildError>),
    /// Starts a condition from its arguments alone: `when`.
    Condition(fn(&Arguments) -> Result<Conditional, BuildError>),
    /// Continues the condition it follows: `then`, or a further `when`. The
    /// link that cannot follow the condition's state is refused.
    ConditionStep(fn(Conditional, &Arguments) -> Result<Conditional, BuildError>),
    /// Ends the condition it follows in an expression: `otherwise`. The link
    /// that cannot follow the condition's state is refused.
    ConditionEnd(fn(Conditional, &Arguments) -> Result<Expr, BuildError>),
}

impl std::fmt::Debug for Build {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Expression(_) => "Build::Expression",
            Self::Frame(_) => "Build::Frame",
            Self::Grouping(_) => "Build::Grouping",
            Self::GroupedStep(_) => "Build::GroupedStep",
            Self::GroupedEnd(_) => "Build::GroupedEnd",
            Self::Function(_) => "Build::Function",
            Self::Condition(_) => "Build::Condition",
            Self::ConditionStep(_) => "Build::ConditionStep",
            Self::ConditionEnd(_) => "Build::ConditionEnd",
        })
    }
}

#[cfg(test)]
impl Build {
    pub(super) const fn kind(self) -> EntryKind {
        match self {
            Self::Expression(_) => EntryKind::Expression,
            Self::Frame(_) => EntryKind::Frame,
            Self::Grouping(_) => EntryKind::Grouping,
            Self::GroupedStep(_) => EntryKind::GroupedStep,
            Self::GroupedEnd(_) => EntryKind::GroupedEnd,
            Self::Function(_) => EntryKind::Function,
            Self::Condition(_) => EntryKind::Condition,
            Self::ConditionStep(_) => EntryKind::ConditionStep,
            Self::ConditionEnd(_) => EntryKind::ConditionEnd,
        }
    }
}

/// Builder registrations, ordered by entry identifier.
pub(super) const BUILDERS: &[(EntryId, Build)] = &[
    (
        EntryId("ChainedThen.otherwise"),
        Build::ConditionEnd(chained_then_otherwise),
    ),
    (
        EntryId("ChainedThen.when"),
        Build::ConditionStep(chained_then_when),
    ),
    (
        EntryId("ChainedWhen.then"),
        Build::ConditionStep(chained_when_then),
    ),
    (EntryId("Expr.abs"), Build::Expression(abs)),
    (EntryId("Expr.add"), Build::Expression(add)),
    (EntryId("Expr.all"), Build::Expression(all_values)),
    (EntryId("Expr.and_"), Build::Expression(and_)),
    (EntryId("Expr.any"), Build::Expression(any_value)),
    (
        EntryId("Expr.approx_n_unique"),
        Build::Expression(approx_n_unique),
    ),
    (
        EntryId("Expr.approx_quantile"),
        Build::Expression(approx_quantile),
    ),
    (EntryId("Expr.arccos"), Build::Expression(arccos)),
    (EntryId("Expr.arccosh"), Build::Expression(arccosh)),
    (EntryId("Expr.arcsin"), Build::Expression(arcsin)),
    (EntryId("Expr.arcsinh"), Build::Expression(arcsinh)),
    (EntryId("Expr.arctan"), Build::Expression(arctan)),
    (EntryId("Expr.arctanh"), Build::Expression(arctanh)),
    (EntryId("Expr.arg_max"), Build::Expression(arg_max)),
    (EntryId("Expr.arg_min"), Build::Expression(arg_min)),
    (EntryId("Expr.arg_sort"), Build::Expression(arg_sort)),
    (EntryId("Expr.arg_unique"), Build::Expression(arg_unique)),
    (EntryId("Expr.arr.all"), Build::Expression(nested::arr_all)),
    (EntryId("Expr.arr.any"), Build::Expression(nested::arr_any)),
    (
        EntryId("Expr.arr.arg_max"),
        Build::Expression(nested::arr_arg_max),
    ),
    (
        EntryId("Expr.arr.arg_min"),
        Build::Expression(nested::arr_arg_min),
    ),
    (
        EntryId("Expr.arr.first"),
        Build::Expression(nested::arr_first),
    ),
    (
        EntryId("Expr.arr.last"),
        Build::Expression(nested::arr_last),
    ),
    (EntryId("Expr.arr.len"), Build::Expression(nested::arr_len)),
    (EntryId("Expr.arr.max"), Build::Expression(nested::arr_max)),
    (
        EntryId("Expr.arr.mean"),
        Build::Expression(nested::arr_mean),
    ),
    (
        EntryId("Expr.arr.median"),
        Build::Expression(nested::arr_median),
    ),
    (EntryId("Expr.arr.min"), Build::Expression(nested::arr_min)),
    (
        EntryId("Expr.arr.n_unique"),
        Build::Expression(nested::arr_n_unique),
    ),
    (
        EntryId("Expr.arr.sort"),
        Build::Expression(nested::arr_sort),
    ),
    (EntryId("Expr.arr.std"), Build::Expression(nested::arr_std)),
    (EntryId("Expr.arr.sum"), Build::Expression(nested::arr_sum)),
    (
        EntryId("Expr.arr.to_list"),
        Build::Expression(nested::arr_to_list),
    ),
    (
        EntryId("Expr.arr.to_struct"),
        Build::Expression(structs::arr_to_struct),
    ),
    (
        EntryId("Expr.arr.unique"),
        Build::Expression(nested::arr_unique),
    ),
    (EntryId("Expr.arr.var"), Build::Expression(nested::arr_var)),
    (
        EntryId("Expr.backward_fill"),
        Build::Expression(backward_fill),
    ),
    (EntryId("Expr.bitwise_and"), Build::Expression(bitwise_and)),
    (
        EntryId("Expr.bitwise_count_ones"),
        Build::Expression(bitwise_count_ones),
    ),
    (
        EntryId("Expr.bitwise_count_zeros"),
        Build::Expression(bitwise_count_zeros),
    ),
    (
        EntryId("Expr.bitwise_leading_ones"),
        Build::Expression(bitwise_leading_ones),
    ),
    (
        EntryId("Expr.bitwise_leading_zeros"),
        Build::Expression(bitwise_leading_zeros),
    ),
    (EntryId("Expr.bitwise_or"), Build::Expression(bitwise_or)),
    (
        EntryId("Expr.bitwise_trailing_ones"),
        Build::Expression(bitwise_trailing_ones),
    ),
    (
        EntryId("Expr.bitwise_trailing_zeros"),
        Build::Expression(bitwise_trailing_zeros),
    ),
    (EntryId("Expr.bitwise_xor"), Build::Expression(bitwise_xor)),
    (EntryId("Expr.bottom_k"), Build::Expression(bottom_k)),
    (EntryId("Expr.cast"), Build::Expression(cast)),
    (EntryId("Expr.cbrt"), Build::Expression(cbrt)),
    (EntryId("Expr.ceil"), Build::Expression(ceil)),
    (EntryId("Expr.clip"), Build::Expression(clip)),
    (EntryId("Expr.cos"), Build::Expression(cos)),
    (EntryId("Expr.cosh"), Build::Expression(cosh)),
    (EntryId("Expr.cot"), Build::Expression(cot)),
    (EntryId("Expr.count"), Build::Expression(count)),
    (EntryId("Expr.cum_count"), Build::Expression(cum_count)),
    (EntryId("Expr.cum_max"), Build::Expression(cum_max)),
    (EntryId("Expr.cum_min"), Build::Expression(cum_min)),
    (EntryId("Expr.cum_prod"), Build::Expression(cum_prod)),
    (EntryId("Expr.cum_sum"), Build::Expression(cum_sum)),
    (EntryId("Expr.degrees"), Build::Expression(degrees)),
    (EntryId("Expr.diff"), Build::Expression(diff)),
    (EntryId("Expr.drop_nans"), Build::Expression(drop_nans)),
    (EntryId("Expr.drop_nulls"), Build::Expression(drop_nulls)),
    (
        EntryId("Expr.dt.base_utc_offset"),
        Build::Expression(dt_base_utc_offset),
    ),
    (
        EntryId("Expr.dt.cast_time_unit"),
        Build::Expression(dt_cast_time_unit),
    ),
    (EntryId("Expr.dt.century"), Build::Expression(dt_century)),
    (EntryId("Expr.dt.combine"), Build::Expression(dt_combine)),
    (
        EntryId("Expr.dt.convert_time_zone"),
        Build::Expression(dt_convert_time_zone),
    ),
    (EntryId("Expr.dt.date"), Build::Expression(dt_date)),
    (EntryId("Expr.dt.day"), Build::Expression(dt_day)),
    (
        EntryId("Expr.dt.days_in_month"),
        Build::Expression(dt_days_in_month),
    ),
    (
        EntryId("Expr.dt.dst_offset"),
        Build::Expression(dt_dst_offset),
    ),
    (EntryId("Expr.dt.epoch"), Build::Expression(dt_epoch)),
    (EntryId("Expr.dt.hour"), Build::Expression(dt_hour)),
    (
        EntryId("Expr.dt.is_leap_year"),
        Build::Expression(dt_is_leap_year),
    ),
    (EntryId("Expr.dt.iso_year"), Build::Expression(dt_iso_year)),
    (
        EntryId("Expr.dt.microsecond"),
        Build::Expression(dt_microsecond),
    ),
    (
        EntryId("Expr.dt.millennium"),
        Build::Expression(dt_millennium),
    ),
    (
        EntryId("Expr.dt.millisecond"),
        Build::Expression(dt_millisecond),
    ),
    (EntryId("Expr.dt.minute"), Build::Expression(dt_minute)),
    (EntryId("Expr.dt.month"), Build::Expression(dt_month)),
    (
        EntryId("Expr.dt.month_end"),
        Build::Expression(dt_month_end),
    ),
    (
        EntryId("Expr.dt.month_start"),
        Build::Expression(dt_month_start),
    ),
    (
        EntryId("Expr.dt.nanosecond"),
        Build::Expression(dt_nanosecond),
    ),
    (
        EntryId("Expr.dt.offset_by"),
        Build::Expression(dt_offset_by),
    ),
    (
        EntryId("Expr.dt.ordinal_day"),
        Build::Expression(dt_ordinal_day),
    ),
    (EntryId("Expr.dt.quarter"), Build::Expression(dt_quarter)),
    (EntryId("Expr.dt.replace"), Build::Expression(dt_replace)),
    (
        EntryId("Expr.dt.replace_time_zone"),
        Build::Expression(dt_replace_time_zone),
    ),
    (EntryId("Expr.dt.round"), Build::Expression(dt_round)),
    (EntryId("Expr.dt.second"), Build::Expression(dt_second)),
    (EntryId("Expr.dt.strftime"), Build::Expression(dt_strftime)),
    (EntryId("Expr.dt.time"), Build::Expression(dt_time)),
    (
        EntryId("Expr.dt.timestamp"),
        Build::Expression(dt_timestamp),
    ),
    (
        EntryId("Expr.dt.to_string"),
        Build::Expression(dt_to_string),
    ),
    (
        EntryId("Expr.dt.total_days"),
        Build::Expression(dt_total_days),
    ),
    (
        EntryId("Expr.dt.total_hours"),
        Build::Expression(dt_total_hours),
    ),
    (
        EntryId("Expr.dt.total_microseconds"),
        Build::Expression(dt_total_microseconds),
    ),
    (
        EntryId("Expr.dt.total_milliseconds"),
        Build::Expression(dt_total_milliseconds),
    ),
    (
        EntryId("Expr.dt.total_minutes"),
        Build::Expression(dt_total_minutes),
    ),
    (
        EntryId("Expr.dt.total_nanoseconds"),
        Build::Expression(dt_total_nanoseconds),
    ),
    (
        EntryId("Expr.dt.total_seconds"),
        Build::Expression(dt_total_seconds),
    ),
    (EntryId("Expr.dt.truncate"), Build::Expression(dt_truncate)),
    (EntryId("Expr.dt.week"), Build::Expression(dt_week)),
    (EntryId("Expr.dt.weekday"), Build::Expression(dt_weekday)),
    (EntryId("Expr.dt.year"), Build::Expression(dt_year)),
    (EntryId("Expr.entropy"), Build::Expression(entropy)),
    (EntryId("Expr.eq"), Build::Expression(eq)),
    (EntryId("Expr.eq_missing"), Build::Expression(eq_missing)),
    (EntryId("Expr.erf"), Build::Expression(erf)),
    (EntryId("Expr.erfc"), Build::Expression(erfc)),
    (EntryId("Expr.exp"), Build::Expression(exp)),
    (EntryId("Expr.fill_nan"), Build::Expression(fill_nan)),
    (EntryId("Expr.fill_null"), Build::Expression(fill_null)),
    (EntryId("Expr.filter"), Build::Expression(expr_filter)),
    (EntryId("Expr.first"), Build::Expression(first)),
    (EntryId("Expr.floor"), Build::Expression(floor)),
    (EntryId("Expr.floordiv"), Build::Expression(floordiv)),
    (
        EntryId("Expr.forward_fill"),
        Build::Expression(forward_fill),
    ),
    (EntryId("Expr.gather"), Build::Expression(gather)),
    (
        EntryId("Expr.gather_every"),
        Build::Expression(gather_every),
    ),
    (EntryId("Expr.ge"), Build::Expression(ge)),
    (EntryId("Expr.gt"), Build::Expression(gt)),
    (EntryId("Expr.has_nulls"), Build::Expression(has_nulls)),
    (EntryId("Expr.head"), Build::Expression(head)),
    (EntryId("Expr.implode"), Build::Expression(implode)),
    (EntryId("Expr.is_between"), Build::Expression(is_between)),
    (EntryId("Expr.is_close"), Build::Expression(is_close)),
    (
        EntryId("Expr.is_duplicated"),
        Build::Expression(is_duplicated),
    ),
    (EntryId("Expr.is_finite"), Build::Expression(is_finite)),
    (
        EntryId("Expr.is_first_distinct"),
        Build::Expression(is_first_distinct),
    ),
    (EntryId("Expr.is_in"), Build::Expression(is_in)),
    (EntryId("Expr.is_infinite"), Build::Expression(is_infinite)),
    (
        EntryId("Expr.is_last_distinct"),
        Build::Expression(is_last_distinct),
    ),
    (EntryId("Expr.is_nan"), Build::Expression(is_nan)),
    (EntryId("Expr.is_not_nan"), Build::Expression(is_not_nan)),
    (EntryId("Expr.is_not_null"), Build::Expression(is_not_null)),
    (EntryId("Expr.is_null"), Build::Expression(is_null)),
    (EntryId("Expr.is_unique"), Build::Expression(is_unique)),
    (EntryId("Expr.kurtosis"), Build::Expression(kurtosis)),
    (EntryId("Expr.last"), Build::Expression(last)),
    (EntryId("Expr.le"), Build::Expression(le)),
    (EntryId("Expr.len"), Build::Expression(len)),
    (EntryId("Expr.limit"), Build::Expression(head)),
    (
        EntryId("Expr.list.all"),
        Build::Expression(nested::list_all),
    ),
    (
        EntryId("Expr.list.any"),
        Build::Expression(nested::list_any),
    ),
    (
        EntryId("Expr.list.arg_max"),
        Build::Expression(nested::list_arg_max),
    ),
    (
        EntryId("Expr.list.arg_min"),
        Build::Expression(nested::list_arg_min),
    ),
    (
        EntryId("Expr.list.drop_nulls"),
        Build::Expression(nested::list_drop_nulls),
    ),
    (
        EntryId("Expr.list.first"),
        Build::Expression(nested::list_first),
    ),
    (
        EntryId("Expr.list.last"),
        Build::Expression(nested::list_last),
    ),
    (
        EntryId("Expr.list.len"),
        Build::Expression(nested::list_len),
    ),
    (
        EntryId("Expr.list.max"),
        Build::Expression(nested::list_max),
    ),
    (
        EntryId("Expr.list.mean"),
        Build::Expression(nested::list_mean),
    ),
    (
        EntryId("Expr.list.median"),
        Build::Expression(nested::list_median),
    ),
    (
        EntryId("Expr.list.min"),
        Build::Expression(nested::list_min),
    ),
    (
        EntryId("Expr.list.n_unique"),
        Build::Expression(nested::list_n_unique),
    ),
    (
        EntryId("Expr.list.reverse"),
        Build::Expression(nested::list_reverse),
    ),
    (
        EntryId("Expr.list.sort"),
        Build::Expression(nested::list_sort),
    ),
    (
        EntryId("Expr.list.std"),
        Build::Expression(nested::list_std),
    ),
    (
        EntryId("Expr.list.sum"),
        Build::Expression(nested::list_sum),
    ),
    (
        EntryId("Expr.list.to_struct"),
        Build::Expression(structs::list_to_struct),
    ),
    (
        EntryId("Expr.list.unique"),
        Build::Expression(nested::list_unique),
    ),
    (
        EntryId("Expr.list.var"),
        Build::Expression(nested::list_var),
    ),
    (EntryId("Expr.log"), Build::Expression(log)),
    (EntryId("Expr.log1p"), Build::Expression(log1p)),
    (EntryId("Expr.lt"), Build::Expression(lt)),
    (EntryId("Expr.max"), Build::Expression(max)),
    (EntryId("Expr.mean"), Build::Expression(mean)),
    (EntryId("Expr.median"), Build::Expression(median)),
    (EntryId("Expr.min"), Build::Expression(min)),
    (EntryId("Expr.mod"), Build::Expression(modulo)),
    (EntryId("Expr.mode"), Build::Expression(mode)),
    (EntryId("Expr.mul"), Build::Expression(mul)),
    (EntryId("Expr.n_unique"), Build::Expression(n_unique)),
    (EntryId("Expr.nan_max"), Build::Expression(nan_max)),
    (EntryId("Expr.nan_min"), Build::Expression(nan_min)),
    (EntryId("Expr.ne"), Build::Expression(ne)),
    (EntryId("Expr.ne_missing"), Build::Expression(ne_missing)),
    (EntryId("Expr.neg"), Build::Expression(neg)),
    (EntryId("Expr.not_"), Build::Expression(not_)),
    (EntryId("Expr.null_count"), Build::Expression(null_count)),
    (EntryId("Expr.or_"), Build::Expression(or_)),
    (EntryId("Expr.over"), Build::Expression(over)),
    (EntryId("Expr.pct_change"), Build::Expression(pct_change)),
    (EntryId("Expr.pow"), Build::Expression(pow)),
    (EntryId("Expr.product"), Build::Expression(product)),
    (EntryId("Expr.quantile"), Build::Expression(quantile)),
    (EntryId("Expr.radians"), Build::Expression(radians)),
    (EntryId("Expr.rank"), Build::Expression(rank)),
    (EntryId("Expr.replace"), Build::Expression(replace)),
    (
        EntryId("Expr.replace_strict"),
        Build::Expression(replace_strict),
    ),
    (EntryId("Expr.reverse"), Build::Expression(reverse)),
    (EntryId("Expr.rle_id"), Build::Expression(rle_id)),
    (EntryId("Expr.round"), Build::Expression(round)),
    (
        EntryId("Expr.round_sig_figs"),
        Build::Expression(round_sig_figs),
    ),
    (
        EntryId("Expr.search_sorted"),
        Build::Expression(search_sorted),
    ),
    (EntryId("Expr.shift"), Build::Expression(shift)),
    (EntryId("Expr.sign"), Build::Expression(sign)),
    (EntryId("Expr.sin"), Build::Expression(sin)),
    (EntryId("Expr.sinh"), Build::Expression(sinh)),
    (EntryId("Expr.skew"), Build::Expression(skew)),
    (EntryId("Expr.slice"), Build::Expression(slice)),
    (EntryId("Expr.sort"), Build::Expression(sort_values)),
    (EntryId("Expr.sort_by"), Build::Expression(sort_by)),
    (EntryId("Expr.sqrt"), Build::Expression(sqrt)),
    (EntryId("Expr.std"), Build::Expression(std_deviation)),
    (
        EntryId("Expr.str.contains"),
        Build::Expression(str_contains),
    ),
    (
        EntryId("Expr.str.count_matches"),
        Build::Expression(str_count_matches),
    ),
    (
        EntryId("Expr.str.ends_with"),
        Build::Expression(str_ends_with),
    ),
    (
        EntryId("Expr.str.escape_regex"),
        Build::Expression(str_escape_regex),
    ),
    (EntryId("Expr.str.extract"), Build::Expression(str_extract)),
    (
        EntryId("Expr.str.extract_all"),
        Build::Expression(str_extract_all),
    ),
    (
        EntryId("Expr.str.extract_groups"),
        Build::Expression(str_extract_groups),
    ),
    (EntryId("Expr.str.find"), Build::Expression(str_find)),
    (EntryId("Expr.str.head"), Build::Expression(str_head)),
    (EntryId("Expr.str.join"), Build::Expression(str_join)),
    (
        EntryId("Expr.str.len_bytes"),
        Build::Expression(str_len_bytes),
    ),
    (
        EntryId("Expr.str.len_chars"),
        Build::Expression(str_len_chars),
    ),
    (EntryId("Expr.str.pad_end"), Build::Expression(str_pad_end)),
    (
        EntryId("Expr.str.pad_start"),
        Build::Expression(str_pad_start),
    ),
    (EntryId("Expr.str.replace"), Build::Expression(str_replace)),
    (
        EntryId("Expr.str.replace_all"),
        Build::Expression(str_replace_all),
    ),
    (EntryId("Expr.str.reverse"), Build::Expression(str_reverse)),
    (EntryId("Expr.str.slice"), Build::Expression(str_slice)),
    (EntryId("Expr.str.split"), Build::Expression(str_split)),
    (
        EntryId("Expr.str.split_exact"),
        Build::Expression(structs::str_split_exact),
    ),
    (
        EntryId("Expr.str.splitn"),
        Build::Expression(structs::str_splitn),
    ),
    (
        EntryId("Expr.str.starts_with"),
        Build::Expression(str_starts_with),
    ),
    (
        EntryId("Expr.str.strip_chars"),
        Build::Expression(str_strip_chars),
    ),
    (
        EntryId("Expr.str.strip_chars_end"),
        Build::Expression(str_strip_chars_end),
    ),
    (
        EntryId("Expr.str.strip_chars_start"),
        Build::Expression(str_strip_chars_start),
    ),
    (
        EntryId("Expr.str.strip_prefix"),
        Build::Expression(str_strip_prefix),
    ),
    (
        EntryId("Expr.str.strip_suffix"),
        Build::Expression(str_strip_suffix),
    ),
    (EntryId("Expr.str.tail"), Build::Expression(str_tail)),
    (
        EntryId("Expr.str.to_lowercase"),
        Build::Expression(str_to_lowercase),
    ),
    (
        EntryId("Expr.str.to_titlecase"),
        Build::Expression(str_to_titlecase),
    ),
    (
        EntryId("Expr.str.to_uppercase"),
        Build::Expression(str_to_uppercase),
    ),
    (EntryId("Expr.str.zfill"), Build::Expression(str_zfill)),
    (
        EntryId("Expr.struct.drop"),
        Build::Expression(structs::struct_drop),
    ),
    (
        EntryId("Expr.struct.field"),
        Build::Expression(structs::struct_field),
    ),
    (
        EntryId("Expr.struct.json_encode"),
        Build::Expression(structs::struct_json_encode),
    ),
    (
        EntryId("Expr.struct.rename_fields"),
        Build::Expression(structs::struct_rename_fields),
    ),
    (
        EntryId("Expr.struct.unnest"),
        Build::Expression(structs::struct_unnest),
    ),
    (EntryId("Expr.sub"), Build::Expression(sub)),
    (EntryId("Expr.sum"), Build::Expression(sum)),
    (EntryId("Expr.tail"), Build::Expression(tail)),
    (EntryId("Expr.tan"), Build::Expression(tan)),
    (EntryId("Expr.tanh"), Build::Expression(tanh)),
    (EntryId("Expr.top_k"), Build::Expression(top_k)),
    (EntryId("Expr.truediv"), Build::Expression(truediv)),
    (EntryId("Expr.truncate"), Build::Expression(truncate)),
    (EntryId("Expr.unique"), Build::Expression(unique)),
    (
        EntryId("Expr.unique_counts"),
        Build::Expression(unique_counts),
    ),
    (
        EntryId("Expr.value_counts"),
        Build::Expression(structs::value_counts),
    ),
    (EntryId("Expr.var"), Build::Expression(variance)),
    (EntryId("Expr.xor"), Build::Expression(xor)),
    (EntryId("LazyFrame.drop"), Build::Frame(frame_drop)),
    (
        EntryId("LazyFrame.drop_nans"),
        Build::Frame(frame_drop_nans),
    ),
    (
        EntryId("LazyFrame.drop_nulls"),
        Build::Frame(frame_drop_nulls),
    ),
    (EntryId("LazyFrame.fill_nan"), Build::Frame(frame_fill_nan)),
    (EntryId("LazyFrame.filter"), Build::Frame(filter)),
    (EntryId("LazyFrame.first"), Build::Frame(frame_first)),
    (
        EntryId("LazyFrame.gather_every"),
        Build::Frame(frame_gather_every),
    ),
    (EntryId("LazyFrame.group_by"), Build::Grouping(group_by)),
    (EntryId("LazyFrame.head"), Build::Frame(frame_head)),
    (EntryId("LazyFrame.join"), Build::Frame(join)),
    (EntryId("LazyFrame.last"), Build::Frame(frame_last)),
    (EntryId("LazyFrame.limit"), Build::Frame(frame_head)),
    (EntryId("LazyFrame.pivot"), Build::Frame(pivot)),
    (EntryId("LazyFrame.rename"), Build::Frame(rename)),
    (EntryId("LazyFrame.reverse"), Build::Frame(frame_reverse)),
    (EntryId("LazyFrame.select"), Build::Frame(select)),
    (EntryId("LazyFrame.slice"), Build::Frame(frame_slice)),
    (EntryId("LazyFrame.sort"), Build::Frame(sort)),
    (EntryId("LazyFrame.tail"), Build::Frame(frame_tail)),
    (
        EntryId("LazyFrame.with_columns"),
        Build::Frame(with_columns),
    ),
    (
        EntryId("LazyFrame.with_row_index"),
        Build::Frame(frame_with_row_index),
    ),
    (EntryId("LazyGroupBy.agg"), Build::GroupedEnd(group_agg)),
    (EntryId("LazyGroupBy.all"), Build::GroupedEnd(group_all)),
    (EntryId("LazyGroupBy.first"), Build::GroupedEnd(group_first)),
    (
        EntryId("LazyGroupBy.having"),
        Build::GroupedStep(group_having),
    ),
    (EntryId("LazyGroupBy.head"), Build::GroupedEnd(group_head)),
    (EntryId("LazyGroupBy.last"), Build::GroupedEnd(group_last)),
    (EntryId("LazyGroupBy.len"), Build::GroupedEnd(group_len)),
    (EntryId("LazyGroupBy.max"), Build::GroupedEnd(group_max)),
    (EntryId("LazyGroupBy.mean"), Build::GroupedEnd(group_mean)),
    (
        EntryId("LazyGroupBy.median"),
        Build::GroupedEnd(group_median),
    ),
    (EntryId("LazyGroupBy.min"), Build::GroupedEnd(group_min)),
    (
        EntryId("LazyGroupBy.n_unique"),
        Build::GroupedEnd(group_n_unique),
    ),
    (
        EntryId("LazyGroupBy.quantile"),
        Build::GroupedEnd(group_quantile),
    ),
    (EntryId("LazyGroupBy.sum"), Build::GroupedEnd(group_sum)),
    (EntryId("LazyGroupBy.tail"), Build::GroupedEnd(group_tail)),
    (
        EntryId("Then.otherwise"),
        Build::ConditionEnd(then_otherwise),
    ),
    (EntryId("Then.when"), Build::ConditionStep(then_when)),
    (EntryId("When.then"), Build::ConditionStep(when_then)),
    (EntryId("polars.col"), Build::Function(polars_col)),
    (EntryId("polars.date"), Build::Function(polars_date)),
    (
        EntryId("polars.date_range"),
        Build::Function(polars_date_range),
    ),
    (EntryId("polars.datetime"), Build::Function(polars_datetime)),
    (
        EntryId("polars.datetime_range"),
        Build::Function(polars_datetime_range),
    ),
    (EntryId("polars.duration"), Build::Function(polars_duration)),
    (EntryId("polars.element"), Build::Function(polars_element)),
    (
        EntryId("polars.from_epoch"),
        Build::Function(polars_from_epoch),
    ),
    (
        EntryId("polars.int_range"),
        Build::Function(polars_int_range),
    ),
    (
        EntryId("polars.linear_space"),
        Build::Function(polars_linear_space),
    ),
    (EntryId("polars.lit"), Build::Function(polars_lit)),
    (EntryId("polars.repeat"), Build::Function(polars_repeat)),
    (
        EntryId("polars.struct"),
        Build::Function(structs::polars_struct),
    ),
    (EntryId("polars.time"), Build::Function(polars_time)),
    (
        EntryId("polars.time_range"),
        Build::Function(polars_time_range),
    ),
    (EntryId("polars.when"), Build::Condition(polars_when)),
];

// ---------------------------------------------------------------------------
// Reading arguments

/// Polars refused the arguments the way Python refuses them, with a message.
fn refused(message: &'static str) -> BuildError {
    BuildError::Polars(PolarsError::InvalidOperation(message.into()))
}

/// The flag given for `parameter`, or `None` when it is unset.
fn optional_flag(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Option<bool>, BuildError> {
    match arguments.get(parameter) {
        None | Some(Argument::Flag(None)) => Ok(None),
        Some(Argument::Flag(Some(value))) => Ok(Some(*value)),
        Some(other) => Err(Arguments::wrong(parameter, "a flag", other)),
    }
}

/// The flags of a parameter of shape per item: one for each of `count` items.
/// One flag applies to every item, as Python's `extend_bool` does.
fn per_item_flags(
    arguments: &Arguments,
    parameter: &'static str,
    count: usize,
    default: bool,
) -> Result<Vec<bool>, BuildError> {
    let one = |argument: &Argument| match argument {
        Argument::Flag(value) => Ok(value.unwrap_or(default)),
        other => Err(Arguments::wrong(parameter, "a flag", other)),
    };
    match arguments.get(parameter) {
        None => Ok(vec![default; count]),
        Some(Argument::Many(items)) if items.len() == count => items.iter().map(one).collect(),
        Some(Argument::Many(_)) => Err(BuildError::WrongKind {
            parameter,
            expected: "one flag, or one for each item",
            found: "a list of another length",
        }),
        Some(single) => Ok(vec![one(single)?; count]),
    }
}

/// The whole number given for `parameter` as a `u32`, as Python's binding takes it, or
/// `default` when it was not given.
fn unsigned(
    arguments: &Arguments,
    parameter: &'static str,
    default: u32,
) -> Result<u32, BuildError> {
    match arguments.get(parameter) {
        None => Ok(default),
        Some(Argument::Integer(value)) => {
            u32::try_from(*value).map_err(|_| BuildError::OutOfRange {
                parameter,
                expected: "a whole number from 0 to 4294967295",
            })
        }
        Some(other) => Err(Arguments::wrong(parameter, "a whole number", other)),
    }
}

/// The whole number given for `parameter` as a `u32`, as Python's binding takes it, or `None`
/// when it was not given.
fn optional_unsigned(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Option<u32>, BuildError> {
    match arguments.get(parameter) {
        None => Ok(None),
        Some(_) => unsigned(arguments, parameter, 0).map(Some),
    }
}

/// The number with a fraction given for `parameter`, or `default` when it was not given. A whole
/// number is the number with a fraction it equals, as Python's `float` takes it.
fn float(arguments: &Arguments, parameter: &'static str, default: f64) -> Result<f64, BuildError> {
    match arguments.get(parameter) {
        None => Ok(default),
        Some(Argument::Float(value)) => Ok(*value),
        #[allow(clippy::cast_precision_loss)]
        Some(Argument::Integer(value)) => Ok(*value as f64),
        Some(other) => Err(Arguments::wrong(parameter, "a number", other)),
    }
}

/// The dtype given for `parameter`, if one was.
fn optional_dtype(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Option<DataType>, BuildError> {
    match arguments.get(parameter) {
        None => Ok(None),
        Some(Argument::Dtype(dtype)) => Ok(Some(dtype.clone())),
        Some(other) => Err(Arguments::wrong(parameter, "a dtype", other)),
    }
}

/// The whole number given for the required `parameter` as an `i32`, as Python's binding takes it.
fn signed(arguments: &Arguments, parameter: &'static str) -> Result<i32, BuildError> {
    match arguments.get(parameter) {
        None => Err(BuildError::Missing { parameter }),
        Some(Argument::Integer(value)) => {
            i32::try_from(*value).map_err(|_| BuildError::OutOfRange {
                parameter,
                expected: "a whole number from -2147483648 to 2147483647",
            })
        }
        Some(other) => Err(Arguments::wrong(parameter, "a whole number", other)),
    }
}

/// The whole number given for `parameter`, which Python passes on as it is, or `default` when it
/// was not given.
fn whole(arguments: &Arguments, parameter: &'static str, default: i64) -> Result<i64, BuildError> {
    match arguments.get(parameter) {
        None => Ok(default),
        Some(Argument::Integer(value)) => Ok(*value),
        Some(other) => Err(Arguments::wrong(parameter, "a whole number", other)),
    }
}

/// The index of a group that Python passes on as an unsigned whole number, or `default` when it
/// was not given: a negative number is refused, as Python's binding refuses it.
fn index(
    arguments: &Arguments,
    parameter: &'static str,
    default: usize,
) -> Result<usize, BuildError> {
    match arguments.get(parameter) {
        None => Ok(default),
        Some(Argument::Integer(value)) => {
            usize::try_from(*value).map_err(|_| BuildError::OutOfRange {
                parameter,
                expected: "a whole number from 0",
            })
        }
        Some(other) => Err(Arguments::wrong(parameter, "a whole number", other)),
    }
}

/// The pattern `pattern` of a call that takes `literal`, as a literal: plain text where `literal`
/// is true, and otherwise a regular expression, which Polars is asked is one.
fn pattern_with_literal(arguments: &Arguments) -> Result<(Expr, bool), BuildError> {
    let literal = arguments.flag("literal", false)?;
    let means = if literal {
        PatternMeans::PlainText
    } else {
        PatternMeans::RegularExpression
    };
    Ok((lit(arguments.pattern("pattern", means)?), literal))
}

/// The one character given for `parameter`, as Python's binding takes it, or `default` when it
/// was not given: a text of another length is refused.
fn one_character(
    arguments: &Arguments,
    parameter: &'static str,
    default: char,
) -> Result<char, BuildError> {
    match arguments.get(parameter) {
        None => Ok(default),
        Some(Argument::String(text)) => {
            let mut characters = text.chars();
            match (characters.next(), characters.next()) {
                (Some(character), None) => Ok(character),
                _ => Err(BuildError::OutOfRange {
                    parameter,
                    expected: "one character",
                }),
            }
        }
        Some(other) => Err(Arguments::wrong(parameter, "text", other)),
    }
}

/// The name in one key or value of a pairs argument of kind column.
fn name_of(parameter: &'static str, argument: &Argument) -> Result<String, BuildError> {
    match argument {
        Argument::Columns(names) if names.len() == 1 => Ok(names[0].clone()),
        Argument::Columns(_) => Err(BuildError::WrongKind {
            parameter,
            expected: "one column name",
            found: "column names",
        }),
        other => Err(Arguments::wrong(parameter, "a column name", other)),
    }
}

/// The entries of a pairs argument whose keys are column names and whose
/// values are expressions.
fn named_expressions(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Vec<(String, Expr)>, BuildError> {
    arguments
        .pairs(parameter)?
        .iter()
        .map(|(key, value)| match value {
            Argument::Expression(expr) => Ok((name_of(parameter, key)?, expr.clone())),
            other => Err(Arguments::wrong(parameter, "an expression", other)),
        })
        .collect()
}

/// The expressions of `*exprs` followed by those of `**named_exprs`, each of
/// the latter named for its key.
fn positional_and_named(arguments: &Arguments) -> Result<Vec<Expr>, BuildError> {
    let mut exprs = arguments.expressions("exprs")?;
    for (name, expr) in named_expressions(arguments, "named_exprs")? {
        exprs.push(expr.alias(name));
    }
    Ok(exprs)
}

/// The expressions a step writes as columns of the table it gives, each
/// named as it is written: those of the parameters whose [`Writes`] is
/// [`Writes::Columns`], where a pair gives its expression the name of its
/// key. An expression that is a bare column reference passes the column on
/// and is not written.
///
/// # Errors
///
/// When `arguments` are not those the entry builds from.
pub(crate) fn written_columns(
    entry: &Entry,
    arguments: &Arguments,
) -> Result<Vec<Expr>, BuildError> {
    let mut written = Vec::new();
    for parameter in entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.writes() == Writes::Columns)
    {
        match parameter.kind() {
            Kind::Expression(_) => written.extend(arguments.expressions(parameter.name())?),
            Kind::Pairs(..) => written.extend(
                named_expressions(arguments, parameter.name())?
                    .into_iter()
                    .map(|(name, expr)| expr.alias(name)),
            ),
            // No other kind holds an expression that is written.
            _ => {}
        }
    }
    // A bare column reference, or a selection of columns by name, gives them back as they are.
    written.retain(|expr| !matches!(expr, Expr::Column(_) | Expr::Selector(_)));
    Ok(written)
}

/// The conditions of `*predicates` followed by the equalities of
/// `**constraints`, each a column that must equal its value.
fn predicates_and_constraints(arguments: &Arguments) -> Result<Vec<Expr>, BuildError> {
    let mut predicates = arguments.expressions("predicates")?;
    for (name, value) in named_expressions(arguments, "constraints")? {
        predicates.push(col(name).eq(value));
    }
    Ok(predicates)
}

/// The column names given for a required parameter.
fn required_columns(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Vec<String>, BuildError> {
    match arguments.get(parameter) {
        None => Err(BuildError::Missing { parameter }),
        Some(_) => arguments.columns(parameter),
    }
}

/// The keys of a join, as given for `parameter`, if any were.
fn join_keys(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Option<Vec<Expr>>, BuildError> {
    arguments
        .get(parameter)
        .map(|_| arguments.expressions(parameter))
        .transpose()
}

// ---------------------------------------------------------------------------
// Expression methods

fn shift(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let n = arguments.expression("n")?.unwrap_or_else(|| lit(1));
    Ok(match arguments.expression("fill_value")? {
        Some(fill_value) => expr.shift_and_fill(n, fill_value),
        None => expr.shift(n),
    })
}

fn sort_values(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.sort(SortOptions {
        descending: arguments.flag("descending", false)?,
        nulls_last: arguments.flag("nulls_last", false)?,
        multithreaded: true,
        maintain_order: false,
        limit: None,
    }))
}

fn arg_sort(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.arg_sort(
        arguments.flag("descending", false)?,
        arguments.flag("nulls_last", false)?,
    ))
}

fn sort_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    if arguments.get("by").is_none() {
        return Err(BuildError::Missing { parameter: "by" });
    }
    let mut by = arguments.expressions("by")?;
    by.extend(arguments.expressions("more_by")?);
    let options = SortMultipleOptions {
        descending: per_item_flags(arguments, "descending", by.len(), false)?,
        nulls_last: per_item_flags(arguments, "nulls_last", by.len(), false)?,
        maintain_order: arguments.flag("maintain_order", false)?,
        multithreaded: arguments.flag("multithreaded", true)?,
        limit: None,
    };
    Ok(expr.sort_by(by, options))
}

fn diff(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let n = arguments.expression("n")?.unwrap_or_else(|| lit(1));
    let null_behavior = match arguments.choice("null_behavior", NULL_BEHAVIOR, "ignore")? {
        "drop" => NullBehavior::Drop,
        _ => NullBehavior::Ignore,
    };
    Ok(expr.diff(n, null_behavior))
}

fn pct_change(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let n = arguments.expression("n")?.unwrap_or_else(|| lit(1));
    Ok(expr.pct_change(n))
}

fn rank(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let method = match arguments.choice("method", RANK_METHOD, "average")? {
        "min" => RankMethod::Min,
        "max" => RankMethod::Max,
        "dense" => RankMethod::Dense,
        "ordinal" => RankMethod::Ordinal,
        "random" => RankMethod::Random,
        _ => RankMethod::Average,
    };
    let seed = match arguments.get("seed") {
        None | Some(Argument::Flag(None)) => None,
        Some(Argument::Integer(value)) => {
            Some(u64::try_from(*value).map_err(|_| BuildError::OutOfRange {
                parameter: "seed",
                expected: "a whole number from 0",
            })?)
        }
        Some(other) => return Err(Arguments::wrong("seed", "a whole number", other)),
    };
    let options = RankOptions {
        method,
        descending: arguments.flag("descending", false)?,
    };
    Ok(expr.rank(options, seed))
}

/// The count of values a method that cuts a column takes, as Python passes it on: an expression
/// that is a number typed in or another one, and 10 where it is not given.
fn cut_by(
    arguments: &Arguments,
    parameter: &'static str,
    default: i32,
) -> Result<Expr, BuildError> {
    Ok(arguments
        .expression(parameter)?
        .unwrap_or_else(|| lit(default)))
}

fn head(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.slice(lit(0), cut_by(arguments, "n", 10)?))
}

/// Python takes `tail` of an expression as a slice that starts as many values before the end as
/// the count is, which it makes an unsigned count signed to negate.
fn tail(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let n = cut_by(arguments, "n", 10)?;
    let offset = -n
        .clone()
        .cast_with_options(DataType::Int64, CastOptions::Overflowing);
    Ok(expr.slice(offset, n))
}

fn slice(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let Some(offset) = arguments.expression("offset")? else {
        return Err(BuildError::Missing {
            parameter: "offset",
        });
    };
    let length = arguments.expression("length")?.unwrap_or_else(|| lit(NULL));
    Ok(expr.slice(offset, length))
}

fn top_k(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.top_k(cut_by(arguments, "k", 5)?))
}

fn bottom_k(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.bottom_k(cut_by(arguments, "k", 5)?))
}

fn gather_every(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    if arguments.get("n").is_none() {
        return Err(BuildError::Missing { parameter: "n" });
    }
    Ok(expr.gather_every(index(arguments, "n", 0)?, index(arguments, "offset", 0)?))
}

fn gather(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let Some(indices) = arguments.expression("indices")? else {
        return Err(BuildError::Missing {
            parameter: "indices",
        });
    };
    Ok(expr.gather(indices, arguments.flag("null_on_oob", false)?))
}

fn arg_unique(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.arg_unique())
}

fn unique(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(if arguments.flag("maintain_order", false)? {
        expr.unique_stable()
    } else {
        expr.unique()
    })
}

fn mode(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.mode(arguments.flag("maintain_order", false)?))
}

fn unique_counts(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.unique_counts())
}

fn implode(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.implode(arguments.flag("maintain_order", true)?))
}

/// Python makes one predicate of the several it is given, which hold all together, and of each
/// constraint a comparison of the column with the value.
fn expr_filter(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let mut predicates = predicates_and_constraints(arguments)?;
    match predicates.len() {
        0 => Err(BuildError::Missing {
            parameter: "predicates",
        }),
        1 => Ok(expr.filter(predicates.remove(0))),
        _ => Ok(expr.filter(all_horizontal(&predicates)?)),
    }
}

fn is_in(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let Some(other) = arguments.expression("other")? else {
        return Err(BuildError::Missing { parameter: "other" });
    };
    Ok(expr.is_in(other, arguments.flag("nulls_equal", false)?))
}

fn search_sorted(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let Some(element) = arguments.expression("element")? else {
        return Err(BuildError::Missing {
            parameter: "element",
        });
    };
    let side = match arguments.choice("side", SEARCH_SIDE, "any")? {
        "left" => SearchSortedSide::Left,
        "right" => SearchSortedSide::Right,
        _ => SearchSortedSide::Any,
    };
    Ok(expr.search_sorted(element, side, arguments.flag("descending", false)?))
}

fn sum(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.sum())
}

fn min(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.min())
}

fn max(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.max())
}

fn len(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.len())
}

fn first(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(if arguments.flag("ignore_nulls", false)? {
        expr.first_non_null()
    } else {
        expr.first()
    })
}

fn last(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(if arguments.flag("ignore_nulls", false)? {
        expr.last_non_null()
    } else {
        expr.last()
    })
}

fn cum_sum(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cum_sum(arguments.flag("reverse", false)?))
}

fn cum_count(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cum_count(arguments.flag("reverse", false)?))
}

fn cum_max(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cum_max(arguments.flag("reverse", false)?))
}

fn cum_min(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cum_min(arguments.flag("reverse", false)?))
}

fn cum_prod(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.cum_prod(arguments.flag("reverse", false)?))
}

/// The delta degrees of freedom, which Python's binding takes as an unsigned 8-bit number.
pub(super) fn ddof(arguments: &Arguments) -> Result<u8, BuildError> {
    match arguments.get("ddof") {
        None => Ok(1),
        Some(Argument::Integer(value)) => {
            u8::try_from(*value).map_err(|_| BuildError::OutOfRange {
                parameter: "ddof",
                expected: "a whole number from 0 to 255",
            })
        }
        Some(other) => Err(Arguments::wrong("ddof", "a whole number", other)),
    }
}

fn std_deviation(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.std(ddof(arguments)?))
}

fn variance(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.var(ddof(arguments)?))
}

fn quantile(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let quantile = arguments.required_expression("quantile")?;
    let method = match arguments.choice("interpolation", QUANTILE_METHOD, "nearest")? {
        "higher" => QuantileMethod::Higher,
        "lower" => QuantileMethod::Lower,
        "midpoint" => QuantileMethod::Midpoint,
        "linear" => QuantileMethod::Linear,
        "equiprobable" => QuantileMethod::Equiprobable,
        _ => QuantileMethod::Nearest,
    };
    Ok(expr.quantile(quantile, method))
}

fn approx_quantile(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let quantile = arguments.required_expression("quantile")?;
    let method = match arguments.choice("method", APPROX_QUANTILE_METHOD, "auto")? {
        "kll" => ApproxQuantileMethod::KLL,
        "req_lo" => ApproxQuantileMethod::ReqSketch { hra: false },
        "req_hi" => ApproxQuantileMethod::ReqSketch { hra: true },
        "req_both" => ApproxQuantileMethod::DoubleReqSketch,
        _ => ApproxQuantileMethod::Auto,
    };
    let formal = arguments.choice("error_tightness", ERROR_TIGHTNESS, "empirical")? == "formal";
    let error = float(arguments, "error", 0.001)?;
    Ok(expr.approx_quantile(quantile, error, formal, method))
}

fn skew(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.skew(arguments.flag("bias", true)?))
}

fn kurtosis(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.kurtosis(
        arguments.flag("fisher", true)?,
        arguments.flag("bias", true)?,
    ))
}

fn entropy(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.entropy(
        float(arguments, "base", std::f64::consts::E)?,
        arguments.flag("normalize", true)?,
    ))
}

fn all_values(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.all(arguments.flag("ignore_nulls", true)?))
}

fn any_value(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.any(arguments.flag("ignore_nulls", true)?))
}

fn add(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let other = arguments.required_expression("other")?;
    Ok(binary_expr(expr, Operator::Plus, other))
}

fn sub(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let other = arguments.required_expression("other")?;
    Ok(binary_expr(expr, Operator::Minus, other))
}

fn mul(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let other = arguments.required_expression("other")?;
    Ok(binary_expr(expr, Operator::Multiply, other))
}

fn truediv(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let other = arguments.required_expression("other")?;
    Ok(binary_expr(expr, Operator::TrueDivide, other))
}

fn floordiv(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let other = arguments.required_expression("other")?;
    Ok(binary_expr(expr, Operator::FloorDivide, other))
}

fn modulo(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let other = arguments.required_expression("other")?;
    Ok(binary_expr(expr, Operator::Modulus, other))
}

fn pow(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.pow(arguments.required_expression("exponent")?))
}

fn neg(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(-expr)
}

fn abs(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.abs())
}

/// As Python folds `self & *others`: each operand meets what the ones before it gave, and
/// with none the expression is as it was.
fn and_(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(arguments
        .expressions("others")?
        .into_iter()
        .fold(expr, Expr::and))
}

/// As Python folds `self | *others`.
fn or_(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(arguments
        .expressions("others")?
        .into_iter()
        .fold(expr, Expr::or))
}

fn xor(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.xor(arguments.required_expression("other")?))
}

fn not_(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.not())
}

/// Each function applies the method of the same name that Polars' `Expr` has, as the binding
/// does, to the expression it follows: they take nothing else.
macro_rules! unary {
    ($($name:ident),+ $(,)?) => {
        $(
            fn $name(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
                Ok(expr.$name())
            }
        )+
    };
}

unary!(
    sqrt,
    cbrt,
    exp,
    log1p,
    sign,
    ceil,
    floor,
    sin,
    cos,
    tan,
    cot,
    arcsin,
    arccos,
    arctan,
    sinh,
    cosh,
    tanh,
    arcsinh,
    arccosh,
    arctanh,
    degrees,
    radians,
    erf,
    erfc,
    drop_nulls,
    drop_nans,
    is_nan,
    is_not_nan,
    is_finite,
    is_infinite,
    is_duplicated,
    is_unique,
    is_first_distinct,
    is_last_distinct,
    has_nulls,
    null_count,
    reverse,
    rle_id,
    n_unique,
    count,
    mean,
    median,
    product,
    arg_max,
    arg_min,
    nan_max,
    nan_min,
    approx_n_unique,
    bitwise_and,
    bitwise_or,
    bitwise_xor,
    bitwise_count_ones,
    bitwise_count_zeros,
    bitwise_leading_ones,
    bitwise_leading_zeros,
    bitwise_trailing_ones,
    bitwise_trailing_zeros,
);

/// The methods of the `str` namespace that take nothing, each the method of the same name that
/// Polars' `StringNameSpace` has.
macro_rules! unary_str {
    ($($name:ident => $method:ident),+ $(,)?) => {
        $(
            fn $name(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
                Ok(expr.str().$method())
            }
        )+
    };
}

unary_str!(
    str_to_lowercase => to_lowercase,
    str_to_uppercase => to_uppercase,
    str_to_titlecase => to_titlecase,
    str_len_chars => len_chars,
    str_len_bytes => len_bytes,
    str_reverse => reverse,
);

/// The base defaults to `math.e`, which Python makes a number of no dtype, as it does a base
/// given. Polars leaves the logarithm of a whole number to such a base an unresolved float, which
/// a join's key or a sort key does not resolve, so the default is a `Float64`, which gives the
/// logarithm of a whole number the `Float64` every other place does.
fn log(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let base = arguments.expression("base")?.unwrap_or_else(|| {
        lit(Scalar::new(
            DataType::Float64,
            AnyValue::Float64(std::f64::consts::E),
        ))
    });
    Ok(expr.log(base))
}

fn round(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let mode = match arguments.choice("mode", ROUND_MODE, "half_to_even")? {
        "half_away_from_zero" => RoundMode::HalfAwayFromZero,
        _ => RoundMode::HalfToEven,
    };
    Ok(expr.round(unsigned(arguments, "decimals", 0)?, mode))
}

fn round_sig_figs(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.round_sig_figs(signed(arguments, "digits")?))
}

fn truncate(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.truncate(unsigned(arguments, "decimals", 0)?))
}

/// As the binding does: one bound clips on that side, both clip on both, and neither leaves the
/// expression as it was.
fn clip(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(
        match (
            arguments.expression("lower_bound")?,
            arguments.expression("upper_bound")?,
        ) {
            (Some(lower), Some(upper)) => expr.clip(lower, upper),
            (Some(lower), None) => expr.clip_min(lower),
            (None, Some(upper)) => expr.clip_max(upper),
            (None, None) => expr,
        },
    )
}

/// As Python's `fill_null` takes its arguments: a value or a strategy, and not both, and a limit
/// only with the strategy `forward` or `backward`; each refusal is Python's own.
fn fill_null(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let value = arguments.expression("value")?;
    let strategy = match arguments.get("strategy") {
        None => None,
        Some(_) => Some(arguments.choice("strategy", FILL_STRATEGY, "forward")?),
    };
    let limit = optional_unsigned(arguments, "limit")?;
    if value.is_some() && strategy.is_some() {
        return Err(refused("cannot specify both `value` and `strategy`"));
    }
    if value.is_none() && strategy.is_none() {
        return Err(refused("must specify either a fill `value` or `strategy`"));
    }
    if !matches!(strategy, Some("forward" | "backward")) && limit.is_some() {
        return Err(refused(
            "can only specify `limit` when strategy is set to 'backward' or 'forward'",
        ));
    }
    Ok(match (value, strategy) {
        (Some(value), _) => expr.fill_null(value),
        (None, Some(strategy)) => expr.fill_null_with_strategy(match strategy {
            "forward" => FillNullStrategy::Forward(limit),
            "backward" => FillNullStrategy::Backward(limit),
            "min" => FillNullStrategy::Min,
            "max" => FillNullStrategy::Max,
            "mean" => FillNullStrategy::Mean,
            "zero" => FillNullStrategy::Zero,
            _ => FillNullStrategy::One,
        }),
        (None, None) => expr,
    })
}

fn forward_fill(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(
        expr.fill_null_with_strategy(FillNullStrategy::Forward(optional_unsigned(
            arguments, "limit",
        )?)),
    )
}

fn backward_fill(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(
        expr.fill_null_with_strategy(FillNullStrategy::Backward(optional_unsigned(
            arguments, "limit",
        )?)),
    )
}

fn fill_nan(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.fill_nan(arguments.required_expression("value")?))
}

/// As the binding does: `wrap_numerical` wraps what overflows, and otherwise `strict` says
/// whether a value that cannot be converted is refused or becomes a null.
fn cast(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let dtype =
        optional_dtype(arguments, "dtype")?.ok_or(BuildError::Missing { parameter: "dtype" })?;
    let options = if arguments.flag("wrap_numerical", false)? {
        CastOptions::Overflowing
    } else if arguments.flag("strict", true)? {
        CastOptions::Strict
    } else {
        CastOptions::NonStrict
    };
    Ok(expr.cast_with_options(dtype, options))
}

/// As the binding does, from the expressions the step gives: Python's mapping and its sequences
/// are sugar for two expressions, which the catalogue holds as they are.
fn replace(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.replace(
        arguments.required_expression("old")?,
        arguments.required_expression("new")?,
    ))
}

fn replace_strict(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.replace_strict(
        arguments.required_expression("old")?,
        arguments.required_expression("new")?,
        arguments.expression("default")?,
        optional_dtype(arguments, "return_dtype")?,
    ))
}

fn is_between(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let closed = match arguments.choice("closed", CLOSED, "both")? {
        "left" => ClosedInterval::Left,
        "right" => ClosedInterval::Right,
        "none" => ClosedInterval::None,
        _ => ClosedInterval::Both,
    };
    Ok(expr.is_between(
        arguments.required_expression("lower_bound")?,
        arguments.required_expression("upper_bound")?,
        closed,
    ))
}

fn is_close(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.is_close(
        arguments.required_expression("other")?,
        float(arguments, "abs_tol", 0.0)?,
        float(arguments, "rel_tol", 1e-9)?,
        arguments.flag("nans_equal", false)?,
    ))
}

fn eq_missing(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.eq_missing(arguments.required_expression("other")?))
}

fn ne_missing(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.neq_missing(arguments.required_expression("other")?))
}

/// The characters a trim takes off, which Python makes the null literal where none are given, and
/// then Polars trims whitespace.
fn characters(arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(arguments
        .expression("characters")?
        .unwrap_or_else(|| lit(NULL)))
}

fn str_strip_chars(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().strip_chars(characters(arguments)?))
}

fn str_strip_chars_start(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().strip_chars_start(characters(arguments)?))
}

fn str_strip_chars_end(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().strip_chars_end(characters(arguments)?))
}

fn str_strip_prefix(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .str()
        .strip_prefix(arguments.required_expression("prefix")?))
}

fn str_strip_suffix(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .str()
        .strip_suffix(arguments.required_expression("suffix")?))
}

fn str_starts_with(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .str()
        .starts_with(arguments.required_expression("prefix")?))
}

fn str_ends_with(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .str()
        .ends_with(arguments.required_expression("suffix")?))
}

/// As Python's `slice` takes its arguments: a length that is not given is the null literal, which
/// is the rest of the text.
fn str_slice(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().slice(
        arguments.required_expression("offset")?,
        arguments.expression("length")?.unwrap_or_else(|| lit(NULL)),
    ))
}

fn str_head(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().head(arguments.required_expression("n")?))
}

fn str_tail(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().tail(arguments.required_expression("n")?))
}

fn str_pad_start(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().pad_start(
        arguments.required_expression("length")?,
        one_character(arguments, "fill_char", ' ')?,
    ))
}

fn str_pad_end(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().pad_end(
        arguments.required_expression("length")?,
        one_character(arguments, "fill_char", ' ')?,
    ))
}

fn str_zfill(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().zfill(arguments.required_expression("length")?))
}

/// As Python's `split` takes its arguments: by plain text where `literal` is true, and otherwise by
/// a pattern, which Polars splits at each match. `strict` is for a pattern: it decides whether a
/// pattern that is no regex is refused when rows run or gives a null, so beside plain text it
/// changes nothing.
fn str_split(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let by = arguments.required_expression("by")?;
    let inclusive = arguments.flag("inclusive", false)?;
    Ok(if arguments.flag("literal", true)? {
        if inclusive {
            expr.str().split_inclusive(by)
        } else {
            expr.str().split(by)
        }
    } else {
        let strict = arguments.flag("strict", true)?;
        if inclusive {
            expr.str().split_regex_inclusive(by, strict)
        } else {
            expr.str().split_regex(by, strict)
        }
    })
}

/// One text, as Python's `join` gives it: every value of the column joined by the delimiter, a
/// null being skipped unless it is asked to make the whole a null.
fn str_join(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let delimiter = arguments.string("delimiter")?.unwrap_or_default();
    Ok(expr
        .str()
        .join(&delimiter, arguments.flag("ignore_nulls", true)?))
}

fn str_contains(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (pattern, literal) = pattern_with_literal(arguments)?;
    // `strict` is for a pattern, as `literal` true takes plain text that is never refused.
    Ok(if literal {
        expr.str().contains_literal(pattern)
    } else {
        expr.str()
            .contains(pattern, arguments.flag("strict", true)?)
    })
}

fn str_count_matches(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (pattern, literal) = pattern_with_literal(arguments)?;
    Ok(expr.str().count_matches(pattern, literal))
}

fn str_find(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (pattern, literal) = pattern_with_literal(arguments)?;
    Ok(if literal {
        expr.str().find_literal(pattern)
    } else {
        expr.str().find(pattern, arguments.flag("strict", true)?)
    })
}

/// As Python's `replace` takes its arguments: the first `n` matches are replaced, and all of them
/// where `n` is below zero.
fn str_replace(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (pattern, literal) = pattern_with_literal(arguments)?;
    Ok(expr.str().replace_n(
        pattern,
        arguments.required_expression("value")?,
        literal,
        whole(arguments, "n", 1)?,
    ))
}

fn str_replace_all(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let (pattern, literal) = pattern_with_literal(arguments)?;
    Ok(expr
        .str()
        .replace_all(pattern, arguments.required_expression("value")?, literal))
}

fn str_extract(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().extract(
        lit(arguments.pattern("pattern", PatternMeans::RegularExpression)?),
        index(arguments, "group_index", 1)?,
    ))
}

fn str_extract_all(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().extract_all(lit(
        arguments.pattern("pattern", PatternMeans::RegularExpression)?
    )))
}

fn str_extract_groups(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let pattern = arguments.pattern("pattern", PatternMeans::RegularExpression)?;
    Ok(expr.str().extract_groups(&pattern)?)
}

fn str_escape_regex(expr: Expr, _arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.str().escape_regex())
}

fn dt_date(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().date())
}

fn dt_time(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().time())
}

fn dt_offset_by(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().offset_by(arguments.required_expression("by")?))
}

fn dt_truncate(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().truncate(arguments.required_expression("every")?))
}

fn dt_round(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().round(arguments.required_expression("every")?))
}

fn dt_month_start(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().month_start())
}

fn dt_total_days(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().total_days(arguments.flag("fractional", false)?))
}

fn dt_century(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().century())
}

fn dt_day(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().day())
}

fn dt_days_in_month(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().days_in_month())
}

fn dt_iso_year(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().iso_year())
}

fn dt_millennium(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().millennium())
}

fn dt_month(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().month())
}

fn dt_month_end(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().month_end())
}

fn dt_ordinal_day(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().ordinal_day())
}

fn dt_quarter(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().quarter())
}

fn dt_week(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().week())
}

fn dt_weekday(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().weekday())
}

fn dt_year(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().year())
}

fn dt_is_leap_year(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().is_leap_year())
}

fn dt_hour(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().hour())
}

fn dt_minute(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().minute())
}

fn dt_millisecond(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().millisecond())
}

fn dt_microsecond(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().microsecond())
}

fn dt_nanosecond(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().nanosecond())
}

/// The second of the minute, with the fraction of it as Python writes it: the whole second and
/// the nanoseconds of it over a billion.
fn dt_second(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(if arguments.flag("fractional", false)? {
        expr.clone().dt().second() + expr.dt().nanosecond() / lit(1_000_000_000.0)
    } else {
        expr.dt().second()
    })
}

fn dt_total_hours(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().total_hours(arguments.flag("fractional", false)?))
}

fn dt_total_minutes(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .total_minutes(arguments.flag("fractional", false)?))
}

fn dt_total_seconds(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .total_seconds(arguments.flag("fractional", false)?))
}

fn dt_total_milliseconds(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .total_milliseconds(arguments.flag("fractional", false)?))
}

fn dt_total_microseconds(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .total_microseconds(arguments.flag("fractional", false)?))
}

fn dt_total_nanoseconds(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .total_nanoseconds(arguments.flag("fractional", false)?))
}

/// The time unit given for `parameter`, which is one of `words`.
fn time_unit(
    arguments: &Arguments,
    parameter: &'static str,
    words: &[&'static str],
    default: Option<&'static str>,
) -> Result<TimeUnit, BuildError> {
    let word = match (arguments.get(parameter), default) {
        (None, None) => return Err(BuildError::Missing { parameter }),
        (_, default) => arguments.choice(parameter, words, default.unwrap_or(words[0]))?,
    };
    Ok(match word {
        "ns" => TimeUnit::Nanoseconds,
        "ms" => TimeUnit::Milliseconds,
        _ => TimeUnit::Microseconds,
    })
}

fn dt_base_utc_offset(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().base_utc_offset())
}

fn dt_dst_offset(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().dst_offset())
}

/// A moment in the zone, which keeps its instant and changes the clock it is read by. Python takes
/// a zone only, so none is refused.
fn dt_convert_time_zone(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let zone = arguments
        .time_zone("time_zone", false)?
        .unwrap_or(TimeZone::UTC);
    Ok(expr.dt().convert_time_zone(zone))
}

/// A moment in the zone that keeps its clock and changes its instant, or in none where the zone is
/// none. A clock that is read twice or never is resolved by the words given.
fn dt_replace_time_zone(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let zone = arguments.time_zone("time_zone", true)?;
    let ambiguous = arguments.choice("ambiguous", AMBIGUOUS, "raise")?;
    let non_existent = match arguments.choice("non_existent", NON_EXISTENT, "raise")? {
        "null" => NonExistent::Null,
        _ => NonExistent::Raise,
    };
    Ok(expr
        .dt()
        .replace_time_zone(zone, lit(ambiguous), non_existent))
}

fn dt_combine(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.dt().combine(
        arguments.required_expression("time")?,
        time_unit(arguments, "time_unit", TIME_UNIT, Some("us"))?,
    ))
}

/// A part of a moment that is left as it is where it is not given: Python gives each a null.
fn dt_replace(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let part = |name: &'static str| -> Result<Expr, BuildError> {
        Ok(arguments.expression(name)?.unwrap_or_else(|| lit(NULL)))
    };
    let ambiguous = arguments.choice("ambiguous", AMBIGUOUS, "raise")?;
    Ok(expr.dt().replace(
        part("year")?,
        part("month")?,
        part("day")?,
        part("hour")?,
        part("minute")?,
        part("second")?,
        part("microsecond")?,
        lit(ambiguous),
    ))
}

fn dt_strftime(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let format = arguments.string("format")?.ok_or(BuildError::Missing {
        parameter: "format",
    })?;
    Ok(expr.dt().strftime(&format))
}

/// A moment as text, in ISO form where Python's `to_string` is given no format.
fn dt_to_string(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    let format = arguments
        .string("format")?
        .unwrap_or_else(|| "iso".to_owned());
    Ok(expr.dt().to_string(&format))
}

fn dt_cast_time_unit(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .cast_time_unit(time_unit(arguments, "time_unit", TIME_UNIT, None)?))
}

fn dt_timestamp(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr
        .dt()
        .timestamp(time_unit(arguments, "time_unit", TIME_UNIT, Some("us"))?))
}

/// The time since the start of 1970 in the unit asked for, as Python works it out: a time stamp
/// in the three units of a time unit, a whole number of seconds from one in milliseconds, and a
/// whole number of days from the date.
fn dt_epoch(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(match arguments.choice("time_unit", EPOCH_UNIT, "us")? {
        "s" => expr
            .dt()
            .timestamp(TimeUnit::Milliseconds)
            .floor_div(lit(1000_i64)),
        "d" => expr.cast(DataType::Date).cast(DataType::Int32),
        _ => expr
            .dt()
            .timestamp(time_unit(arguments, "time_unit", TIME_UNIT, Some("us"))?),
    })
}

fn over(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    // As in Python, `*more_exprs` extends `partition_by` and means nothing without it.
    let partition_by = match arguments.get("partition_by") {
        None => None,
        Some(_) => {
            let mut partition_by = arguments.expressions("partition_by")?;
            partition_by.extend(arguments.expressions("more_exprs")?);
            Some(partition_by)
        }
    };
    let order_by = match arguments.get("order_by") {
        None => None,
        Some(_) => Some((
            arguments.expressions("order_by")?,
            SortOptions {
                descending: arguments.flag("descending", false)?,
                nulls_last: arguments.flag("nulls_last", false)?,
                maintain_order: true,
                ..SortOptions::default()
            },
        )),
    };
    let mapping = match arguments.choice("mapping_strategy", MAPPING_STRATEGY, "group_to_rows")? {
        "join" => WindowMapping::Join,
        "explode" => WindowMapping::Explode,
        _ => WindowMapping::GroupsToRows,
    };
    Ok(expr.over_with_options(partition_by, order_by, mapping)?)
}

fn eq(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.eq(arguments.required_expression("other")?))
}

fn ne(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.neq(arguments.required_expression("other")?))
}

fn gt(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.gt(arguments.required_expression("other")?))
}

fn ge(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.gt_eq(arguments.required_expression("other")?))
}

fn lt(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.lt(arguments.required_expression("other")?))
}

fn le(expr: Expr, arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.lt_eq(arguments.required_expression("other")?))
}

fn is_null(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.is_null())
}

fn is_not_null(expr: Expr, _: &Arguments) -> Result<Expr, BuildError> {
    Ok(expr.is_not_null())
}

// ---------------------------------------------------------------------------
// Conditions

/// The one condition `*predicates` and `**constraints` make, which holds where
/// every one of them does, as Python's `when` takes them.
fn condition(arguments: &Arguments) -> Result<Expr, BuildError> {
    let mut predicates = predicates_and_constraints(arguments)?;
    match predicates.len() {
        0 => Err(refused(
            "at least one predicate or constraint must be provided",
        )),
        1 => Ok(predicates.remove(0)),
        _ => Ok(all_horizontal(&predicates)?),
    }
}

fn polars_when(arguments: &Arguments) -> Result<Conditional, BuildError> {
    Ok(Conditional::When(when(condition(arguments)?)))
}

fn when_then(after: Conditional, arguments: &Arguments) -> Result<Conditional, BuildError> {
    match after {
        Conditional::When(when) => Ok(Conditional::Then(
            when.then(arguments.required_expression("statement")?),
        )),
        other => Err(other.out_of_order("when")),
    }
}

fn then_when(after: Conditional, arguments: &Arguments) -> Result<Conditional, BuildError> {
    match after {
        Conditional::Then(then) => Ok(Conditional::ChainedWhen(then.when(condition(arguments)?))),
        other => Err(other.out_of_order("then")),
    }
}

fn then_otherwise(after: Conditional, arguments: &Arguments) -> Result<Expr, BuildError> {
    match after {
        Conditional::Then(then) => Ok(then.otherwise(arguments.required_expression("statement")?)),
        other => Err(other.out_of_order("then")),
    }
}

fn chained_when_then(after: Conditional, arguments: &Arguments) -> Result<Conditional, BuildError> {
    match after {
        Conditional::ChainedWhen(when) => Ok(Conditional::ChainedThen(
            when.then(arguments.required_expression("statement")?),
        )),
        other => Err(other.out_of_order("chained when")),
    }
}

fn chained_then_when(after: Conditional, arguments: &Arguments) -> Result<Conditional, BuildError> {
    match after {
        Conditional::ChainedThen(then) => {
            Ok(Conditional::ChainedWhen(then.when(condition(arguments)?)))
        }
        other => Err(other.out_of_order("chained then")),
    }
}

fn chained_then_otherwise(after: Conditional, arguments: &Arguments) -> Result<Expr, BuildError> {
    match after {
        Conditional::ChainedThen(then) => {
            Ok(then.otherwise(arguments.required_expression("statement")?))
        }
        other => Err(other.out_of_order("chained then")),
    }
}

// ---------------------------------------------------------------------------
// Frame steps

fn filter(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let mut predicates = predicates_and_constraints(arguments)?;
    // Python keeps the table as it is when it is given nothing to filter by.
    Ok(match predicates.len() {
        0 => frame,
        1 => frame.filter(predicates.remove(0)),
        _ => frame.filter(all_horizontal(&predicates)?),
    })
}

fn sort(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    if arguments.get("by").is_none() {
        return Err(BuildError::Missing { parameter: "by" });
    }
    let mut by = arguments.expressions("by")?;
    by.extend(arguments.expressions("more_by")?);
    let options = SortMultipleOptions {
        descending: per_item_flags(arguments, "descending", by.len(), false)?,
        nulls_last: per_item_flags(arguments, "nulls_last", by.len(), false)?,
        maintain_order: arguments.flag("maintain_order", false)?,
        multithreaded: arguments.flag("multithreaded", true)?,
        limit: None,
    };
    Ok(frame.sort_by_exprs(by, options))
}

/// The number of rows `tail` takes: Python's binding passes it on as an index, an unsigned 32-bit
/// number in the Polars the engine builds, so a negative one and one that is too large are refused.
fn row_count(arguments: &Arguments) -> Result<u32, BuildError> {
    unsigned(arguments, "n", 5)
}

/// `head` and `limit` are a slice of the first rows, which Python gives the number of rows as the
/// length of a slice, a whole number of the platform: a negative one is refused, and one above 32 bits
/// is not.
fn frame_head(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.slice(Slice::head(index(arguments, "n", 5)?)))
}

fn frame_tail(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.tail(row_count(arguments)?))
}

fn frame_slice(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let offset = match arguments.get("offset") {
        None => {
            return Err(BuildError::Missing {
                parameter: "offset",
            });
        }
        Some(Argument::Integer(offset)) => *offset,
        Some(other) => return Err(Arguments::wrong("offset", "a whole number", other)),
    };
    // Python runs a slice that is given no length to the end of the table, and refuses a length
    // below nothing; a slice of nothing is the table.
    let length = match arguments.get("length") {
        None => None,
        Some(_) => Some(index(arguments, "length", 0)?),
    };
    Ok(match Slice::new(offset, length) {
        Some(slice) => frame.slice(slice),
        None => frame,
    })
}

fn frame_first(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.slice(Slice::head(1)))
}

fn frame_last(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.tail(1))
}

/// The name of the column Python's `LazyFrame` gives a table for a step that selects over every
/// column, so that a table of no columns keeps its height.
const HEIGHT_COLUMN: &str = "__POLARS_INTERNAL_HEIGHT_COLUMN";

/// As Python's `_height_preserving` runs `operation`: on the table with a column of its own that
/// holds one empty struct for each row, which it drops from what the operation gives. A table of
/// no columns has the height of its rows that way, and an operation that gathers or keeps rows
/// gives it the height it gathers.
fn height_preserving(
    frame: LazyFrame,
    operation: impl FnOnce(LazyFrame) -> LazyFrame,
) -> LazyFrame {
    let height = lit(Scalar::new(
        DataType::Struct(Vec::new()),
        AnyValue::StructOwned(Box::new((Vec::new(), Vec::new()))),
    ))
    .alias(HEIGHT_COLUMN);
    operation(frame.with_columns([height])).drop(by_name([HEIGHT_COLUMN], true, true))
}

/// Python gathers every `n`th row of every column, from the `offset`th, and takes both as unsigned
/// numbers. Polars refuses an `n` of zero when it runs the rows.
fn frame_gather_every(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    if arguments.get("n").is_none() {
        return Err(BuildError::Missing { parameter: "n" });
    }
    let n = index(arguments, "n", 0)?;
    let offset = index(arguments, "offset", 0)?;
    Ok(height_preserving(frame, |frame| {
        frame.select([col("*").gather_every(n, offset)])
    }))
}

fn frame_reverse(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::reverse))
}

/// As Python's `drop` takes its columns: by name, each name read as a pattern where it is one, and
/// a name the table lacks refused where `strict` is true.
fn frame_drop(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let names = arguments.columns("columns")?;
    Ok(frame.drop(by_name(names, arguments.flag("strict", true)?, true)))
}

/// The columns `drop_nulls` and `drop_nans` look at, if the step names them.
fn subset(arguments: &Arguments) -> Result<Option<Selector>, BuildError> {
    arguments
        .get("subset")
        .map(|_| arguments.columns("subset").map(cols))
        .transpose()
}

fn frame_drop_nulls(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.drop_nulls(subset(arguments)?))
}

fn frame_drop_nans(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.drop_nans(subset(arguments)?))
}

/// As Python's `fill_nan` makes a value that is not an expression: a literal, as `lit` makes one
/// without a dtype.
fn frame_fill_nan(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let value = arguments
        .get("value")
        .ok_or(BuildError::Missing { parameter: "value" })?;
    Ok(frame.fill_nan(untyped_literal("value", value)?))
}

fn frame_with_row_index(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let name = arguments
        .string("name")?
        .unwrap_or_else(|| "index".to_owned());
    Ok(frame.with_row_index(name, Some(unsigned(arguments, "offset", 0)?)))
}

fn select(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.select(positional_and_named(arguments)?))
}

fn with_columns(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.with_columns(positional_and_named(arguments)?))
}

fn rename(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    if arguments.get("mapping").is_none() {
        return Err(BuildError::Missing {
            parameter: "mapping",
        });
    }
    let (mut existing, mut new) = (Vec::new(), Vec::new());
    for (from, to) in arguments.pairs("mapping")? {
        existing.push(name_of("mapping", &from)?);
        new.push(match to {
            Argument::String(name) => name,
            other => return Err(Arguments::wrong("mapping", "a new name", &other)),
        });
    }
    Ok(frame.rename(existing, new, arguments.flag("strict", true)?))
}

fn join(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let other = arguments.table("other")?;
    let how = match arguments.choice("how", HOW, "inner")? {
        "left" => JoinType::Left,
        "right" => JoinType::Right,
        "full" => JoinType::Full,
        "semi" => JoinType::Semi,
        "anti" => JoinType::Anti,
        "cross" => JoinType::Cross,
        _ => JoinType::Inner,
    };
    let (on, left_on, right_on) = (
        join_keys(arguments, "on")?,
        join_keys(arguments, "left_on")?,
        join_keys(arguments, "right_on")?,
    );
    let uses_left_right = left_on.is_some() || right_on.is_some();
    if on.is_some() && uses_left_right {
        return Err(refused("cannot use `on` with `left_on` or `right_on`"));
    }
    if left_on.is_some() != right_on.is_some() {
        return Err(refused("`left_on` needs a matching `right_on`"));
    }
    let coalesce = match optional_flag(arguments, "coalesce")? {
        None => JoinCoalesce::JoinSpecific,
        Some(true) => JoinCoalesce::CoalesceColumns,
        Some(false) => JoinCoalesce::KeepColumns,
    };
    let (left_on, right_on, coalesce) = if how == JoinType::Cross {
        if on.is_some() || uses_left_right {
            return Err(refused("a cross join takes no join keys"));
        }
        (Vec::new(), Vec::new(), JoinCoalesce::JoinSpecific)
    } else if let Some(on) = on {
        (on.clone(), on, coalesce)
    } else if let (Some(left_on), Some(right_on)) = (left_on, right_on) {
        (left_on, right_on, coalesce)
    } else {
        return Err(refused("give `on`, or `left_on` and `right_on`"));
    };
    let validate = match arguments.choice("validate", VALIDATE, "m:m")? {
        "m:1" => JoinValidation::ManyToOne,
        "1:m" => JoinValidation::OneToMany,
        "1:1" => JoinValidation::OneToOne,
        _ => JoinValidation::ManyToMany,
    };
    let maintain_order = match arguments.choice("maintain_order", MAINTAIN_ORDER, "none")? {
        "left" => MaintainOrderJoin::Left,
        "right" => MaintainOrderJoin::Right,
        "left_right" => MaintainOrderJoin::LeftRight,
        "right_left" => MaintainOrderJoin::RightLeft,
        _ => MaintainOrderJoin::None,
    };
    let build_side = match arguments.choice("build_side", BUILD_SIDE, "auto")? {
        "prefer_left" => Some(JoinBuildSide::PreferLeft),
        "prefer_right" => Some(JoinBuildSide::PreferRight),
        "force_left" => Some(JoinBuildSide::ForceLeft),
        "force_right" => Some(JoinBuildSide::ForceRight),
        _ => None,
    };
    let suffix = arguments
        .string("suffix")?
        .unwrap_or_else(|| "_right".to_owned());
    Ok(frame
        .join_builder()
        .with(other)
        .left_on(left_on)
        .right_on(right_on)
        .allow_parallel(arguments.flag("allow_parallel", true)?)
        .force_parallel(arguments.flag("force_parallel", false)?)
        .join_nulls(arguments.flag("nulls_equal", false)?)
        .how(how)
        .suffix(suffix)
        .validate(validate)
        .coalesce(coalesce)
        .maintain_order(maintain_order)
        .build_side(build_side)
        .finish()?)
}

fn pivot(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    crate::startup::ensure();
    let on = cols(required_columns(arguments, "on")?);
    // The values the new columns are named for, collected from the table given.
    let on_columns = Arc::new(arguments.table("on_columns")?.collect()?);
    let index = arguments.get("index").map(|_| arguments.columns("index"));
    let values = arguments.get("values").map(|_| arguments.columns("values"));
    let (index, values) = match (index.transpose()?, values.transpose()?) {
        (Some(index), Some(values)) => (cols(index), cols(values)),
        (Some(index), None) => {
            let index = cols(index);
            (index.clone(), all() - on.clone() - index)
        }
        (None, Some(values)) => {
            let values = cols(values);
            (all() - on.clone() - values.clone(), values)
        }
        (None, None) => return Err(refused("pivot needs `index` or `values`")),
    };
    let aggregate = match arguments.expression("aggregate_function")? {
        Some(aggregate) => aggregate,
        None => element().item(true),
    };
    let column_naming = match arguments.choice("column_naming", COLUMN_NAMING, "auto")? {
        "combine" => PivotColumnNaming::Combine,
        _ => PivotColumnNaming::Auto,
    };
    let separator = arguments
        .string("separator")?
        .unwrap_or_else(|| "_".to_owned());
    Ok(frame.pivot(
        on,
        on_columns,
        index,
        values,
        aggregate,
        arguments.flag("maintain_order", false)?,
        separator.into(),
        column_naming,
    ))
}

// ---------------------------------------------------------------------------
// Groups

/// Python's `group_by`: the keys given by position, then those given by name, each named for its
/// name, grouped by in a stable order where `maintain_order` is true.
fn group_by(frame: LazyFrame, arguments: &Arguments) -> Result<LazyGroupBy, BuildError> {
    let keys = group_keys(arguments)?;
    Ok(if arguments.flag("maintain_order", false)? {
        frame.group_by_stable(keys)
    } else {
        frame.group_by(keys)
    })
}

/// The keys a call of `group_by` groups by: those given by position, then those given by name.
pub(crate) fn group_keys(arguments: &Arguments) -> Result<Vec<Expr>, BuildError> {
    positional_and_named_by(arguments, "by", "named_by")
}

/// The expressions of the starred parameter `positional` followed by those of the double-starred
/// `named`, each of the latter named for its key.
fn positional_and_named_by(
    arguments: &Arguments,
    positional: &'static str,
    named: &'static str,
) -> Result<Vec<Expr>, BuildError> {
    let mut exprs = arguments.expressions(positional)?;
    for (name, expr) in named_expressions(arguments, named)? {
        exprs.push(expr.alias(name));
    }
    Ok(exprs)
}

/// Python's `having` adds each predicate to the group by in turn, and Polars keeps the groups that
/// every one holds for.
fn group_having(grouped: LazyGroupBy, arguments: &Arguments) -> Result<LazyGroupBy, BuildError> {
    Ok(arguments
        .expressions("predicates")?
        .into_iter()
        .fold(grouped, LazyGroupBy::having))
}

fn group_agg(grouped: LazyGroupBy, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(grouped.agg(positional_and_named_by(arguments, "aggs", "named_aggs")?))
}

/// What Python's shortcuts of a group by aggregate: every column that is not a key, by `agg` of
/// `col("*")` with a method, which Polars expands to the columns the keys do not name.
fn group_every_column(
    grouped: LazyGroupBy,
    method: impl FnOnce(Expr) -> Expr,
) -> Result<LazyFrame, BuildError> {
    Ok(grouped.agg([method(col("*"))]))
}

fn group_all(grouped: LazyGroupBy, _: &Arguments) -> Result<LazyFrame, BuildError> {
    group_every_column(grouped, |every| every)
}

fn group_first(grouped: LazyGroupBy, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let ignore_nulls = arguments.flag("ignore_nulls", false)?;
    group_every_column(grouped, |every| {
        if ignore_nulls {
            every.first_non_null()
        } else {
            every.first()
        }
    })
}

fn group_last(grouped: LazyGroupBy, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let ignore_nulls = arguments.flag("ignore_nulls", false)?;
    group_every_column(grouped, |every| {
        if ignore_nulls {
            every.last_non_null()
        } else {
            every.last()
        }
    })
}

fn group_len(grouped: LazyGroupBy, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let count = polars::prelude::len();
    Ok(grouped.agg([match arguments.string("name")? {
        Some(name) => count.alias(name),
        None => count,
    }]))
}

fn group_max(grouped: LazyGroupBy, _: &Arguments) -> Result<LazyFrame, BuildError> {
    group_every_column(grouped, Expr::max)
}

fn group_mean(grouped: LazyGroupBy, _: &Arguments) -> Result<LazyFrame, BuildError> {
    group_every_column(grouped, Expr::mean)
}

fn group_median(grouped: LazyGroupBy, _: &Arguments) -> Result<LazyFrame, BuildError> {
    group_every_column(grouped, Expr::median)
}

fn group_min(grouped: LazyGroupBy, _: &Arguments) -> Result<LazyFrame, BuildError> {
    group_every_column(grouped, Expr::min)
}

fn group_n_unique(grouped: LazyGroupBy, _: &Arguments) -> Result<LazyFrame, BuildError> {
    group_every_column(grouped, Expr::n_unique)
}

fn group_sum(grouped: LazyGroupBy, _: &Arguments) -> Result<LazyFrame, BuildError> {
    group_every_column(grouped, Expr::sum)
}

fn group_quantile(grouped: LazyGroupBy, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    if arguments.get("quantile").is_none() {
        return Err(BuildError::Missing {
            parameter: "quantile",
        });
    }
    let quantile = float(arguments, "quantile", 0.0)?;
    let method = match arguments.choice("interpolation", QUANTILE_METHOD, "nearest")? {
        "higher" => QuantileMethod::Higher,
        "lower" => QuantileMethod::Lower,
        "midpoint" => QuantileMethod::Midpoint,
        "linear" => QuantileMethod::Linear,
        "equiprobable" => QuantileMethod::Equiprobable,
        _ => QuantileMethod::Nearest,
    };
    group_every_column(grouped, |every| every.quantile(lit(quantile), method))
}

/// Python's binding takes the number of rows of `head` and `tail` as a whole number of the
/// platform, so a negative one is refused.
fn group_head(grouped: LazyGroupBy, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(grouped.head(Some(index(arguments, "n", 5)?)))
}

fn group_tail(grouped: LazyGroupBy, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(grouped.tail(Some(index(arguments, "n", 5)?)))
}

// ---------------------------------------------------------------------------
// Functions

fn polars_col(arguments: &Arguments) -> Result<Expr, BuildError> {
    let mut names = required_columns(arguments, "name")?;
    let one_name = names.len() == 1;
    let more = arguments.columns("more_names")?;
    if one_name && more.is_empty() {
        return Ok(col(names.remove(0)));
    }
    names.extend(more);
    Ok(cols(names).as_expr())
}

fn polars_element(_: &Arguments) -> Result<Expr, BuildError> {
    Ok(element())
}

/// A literal as Python's `lit` makes one of a value it is given without a dtype: a number typed
/// without a dtype stays loose, as in Python, and Polars gives it the dtype its other operand
/// needs, or the narrowest it fits.
fn untyped_literal(parameter: &'static str, value: &Argument) -> Result<Expr, BuildError> {
    match value {
        Argument::Integer(value) => Ok(lit(*value)),
        Argument::Float(value) => Ok(lit(*value)),
        Argument::String(value) => Ok(lit(value.as_str())),
        Argument::Flag(Some(value)) => Ok(lit(*value)),
        Argument::Flag(None) => Ok(lit(NULL)),
        other => Err(Arguments::wrong(
            parameter,
            "a number, text or a flag",
            other,
        )),
    }
}

fn polars_lit(arguments: &Arguments) -> Result<Expr, BuildError> {
    if arguments.flag("allow_object", false)? {
        return Err(refused(
            "allow_object is for a Python object, which a step cannot hold",
        ));
    }
    let value = arguments
        .get("value")
        .ok_or(BuildError::Missing { parameter: "value" })?;
    let dtype = match arguments.get("dtype") {
        None => None,
        Some(Argument::Dtype(dtype)) => Some(dtype),
        Some(other) => return Err(Arguments::wrong("dtype", "a dtype", other)),
    };
    let Some(dtype) = dtype else {
        return untyped_literal("value", value);
    };
    Ok(lit(typed_literal(value, dtype)?))
}

/// The scalar that `polars.lit` makes of `value` given `dtype`: Python casts a one-value series
/// of the value to the dtype, strictly, and makes a scalar of it. It is the one place a document's
/// literal becomes a typed value of Polars, which the walk asks as the step engine does.
pub(crate) fn typed_literal(value: &Argument, dtype: &DataType) -> Result<Scalar, BuildError> {
    let name = "literal".into();
    let series = match value {
        Argument::Integer(value) => Series::new(name, [*value]),
        Argument::Float(value) => Series::new(name, [*value]),
        Argument::String(value) => Series::new(name, [value.as_str()]),
        Argument::Flag(Some(value)) => Series::new(name, [*value]),
        Argument::Flag(None) => Series::new_null(name, 1),
        other => return Err(Arguments::wrong("value", "a number, text or a flag", other)),
    }
    .strict_cast(dtype)?;
    Ok(Scalar::new(
        series.dtype().clone(),
        series.get(0)?.into_static(),
    ))
}

/// A part of a date or a time that is not given, which Python makes the number 0.
fn part_or_zero(arguments: &Arguments, parameter: &'static str) -> Result<Expr, BuildError> {
    Ok(arguments.expression(parameter)?.unwrap_or_else(|| lit(0)))
}

/// `polars.date`: Python makes a moment of the three parts and keeps its date, named `date`.
fn polars_date(arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(datetime(DatetimeArgs::new(
        arguments.required_expression("year")?,
        arguments.required_expression("month")?,
        arguments.required_expression("day")?,
    ))
    .cast(DataType::Date)
    .alias("date"))
}

/// `polars.time`: Python makes a moment on the first of January 1970 of the parts and keeps its
/// time, named `time`.
fn polars_time(arguments: &Arguments) -> Result<Expr, BuildError> {
    Ok(datetime(DatetimeArgs {
        hour: part_or_zero(arguments, "hour")?,
        minute: part_or_zero(arguments, "minute")?,
        second: part_or_zero(arguments, "second")?,
        microsecond: part_or_zero(arguments, "microsecond")?,
        ..DatetimeArgs::default()
    })
    .cast(DataType::Time)
    .alias("time"))
}

/// `polars.datetime`: a moment of the parts, in the unit and the zone given, where a clock read
/// twice is resolved by the word `ambiguous`.
fn polars_datetime(arguments: &Arguments) -> Result<Expr, BuildError> {
    let time_zone = match arguments.get("time_zone") {
        None => None,
        Some(_) => arguments.time_zone("time_zone", true)?,
    };
    Ok(datetime(DatetimeArgs {
        year: arguments.required_expression("year")?,
        month: arguments.required_expression("month")?,
        day: arguments.required_expression("day")?,
        hour: part_or_zero(arguments, "hour")?,
        minute: part_or_zero(arguments, "minute")?,
        second: part_or_zero(arguments, "second")?,
        microsecond: part_or_zero(arguments, "microsecond")?,
        time_unit: time_unit(arguments, "time_unit", TIME_UNIT, Some("us"))?,
        time_zone,
        ambiguous: lit(arguments.choice("ambiguous", AMBIGUOUS, "raise")?),
    }))
}

/// `polars.duration`: a length of time of the parts, in the unit given, or in nanoseconds where
/// nanoseconds are given and no unit is, as Python infers it, and in microseconds otherwise.
fn polars_duration(arguments: &Arguments) -> Result<Expr, BuildError> {
    let time_unit = if arguments.get("time_unit").is_some() {
        time_unit(arguments, "time_unit", TIME_UNIT, None)?
    } else if arguments.get("nanoseconds").is_some() {
        TimeUnit::Nanoseconds
    } else {
        TimeUnit::Microseconds
    };
    Ok(duration(DurationArgs {
        weeks: part_or_zero(arguments, "weeks")?,
        days: part_or_zero(arguments, "days")?,
        hours: part_or_zero(arguments, "hours")?,
        minutes: part_or_zero(arguments, "minutes")?,
        seconds: part_or_zero(arguments, "seconds")?,
        milliseconds: part_or_zero(arguments, "milliseconds")?,
        microseconds: part_or_zero(arguments, "microseconds")?,
        nanoseconds: part_or_zero(arguments, "nanoseconds")?,
        time_unit,
    }))
}

/// `polars.from_epoch`: a count since the start of 1970 as Python reads it: a date for days, a
/// moment in microseconds for seconds and milliseconds, which it scales by an `Int64`, and a
/// moment in the unit itself for microseconds and nanoseconds.
fn polars_from_epoch(arguments: &Arguments) -> Result<Expr, BuildError> {
    let count = arguments.required_expression("column")?;
    let scaled = |scale: i64| {
        binary_expr(
            count.clone(),
            Operator::Multiply,
            lit(Scalar::new(DataType::Int64, AnyValue::Int64(scale))),
        )
        .cast(DataType::Datetime(TimeUnit::Microseconds, None))
    };
    Ok(match arguments.choice("time_unit", EPOCH_UNIT, "s")? {
        "d" => count.cast(DataType::Date),
        "s" => scaled(1_000_000),
        "ms" => scaled(1_000),
        "ns" => count.cast(DataType::Datetime(TimeUnit::Nanoseconds, None)),
        _ => count.cast(DataType::Datetime(TimeUnit::Microseconds, None)),
    })
}

/// `eager` is Python's choice of a series over a plan, which a step never makes.
pub(super) fn lazily(arguments: &Arguments) -> Result<(), BuildError> {
    if arguments.flag("eager", false)? {
        return Err(refused(
            "eager makes a series where a step makes a plan, so a step is always lazy",
        ));
    }
    Ok(())
}

/// How a range treats its two ends, as the word of `closed` says.
fn closed_window(arguments: &Arguments) -> Result<ClosedWindow, BuildError> {
    Ok(match arguments.choice("closed", CLOSED, "both")? {
        "left" => ClosedWindow::Left,
        "right" => ClosedWindow::Right,
        "none" => ClosedWindow::None,
        _ => ClosedWindow::Both,
    })
}

/// The interval a range steps by, which Polars parses from the text and refuses where it is none.
fn interval(
    arguments: &Arguments,
    default: &'static str,
) -> Result<(String, Duration), BuildError> {
    let text = match arguments.get("interval") {
        None => default.to_owned(),
        Some(_) => arguments.duration("interval")?,
    };
    let parsed = Duration::try_parse(&text)?;
    Ok((text, parsed))
}

/// `polars.int_range`: whole numbers from `start` up to but not including `end`, stepping by
/// `step`. Python reads one bound as the end, from 0.
fn polars_int_range(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let start = arguments.expression("start")?.unwrap_or_else(|| lit(0));
    let (start, end) = match arguments.expression("end")? {
        Some(end) => (start, end),
        None => (lit(0), start),
    };
    let dtype = optional_dtype(arguments, "dtype")?.unwrap_or(DataType::Int64);
    Ok(int_range(start, end, whole(arguments, "step", 1)?, dtype))
}

/// `polars.date_range`: the dates from `start` to `end`, an interval apart.
fn polars_date_range(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let (_, interval) = interval(arguments, "1d")?;
    Ok(date_range(
        Some(arguments.required_expression("start")?),
        Some(arguments.required_expression("end")?),
        Some(interval),
        None,
        closed_window(arguments)?,
    )?)
}

/// `polars.datetime_range`: the moments from `start` to `end`, an interval apart, in the unit and
/// the zone given. Python counts in nanoseconds where the interval says them and no unit is given.
fn polars_datetime_range(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let (text, interval) = interval(arguments, "1d")?;
    let time_unit = match arguments.get("time_unit") {
        None if text.contains("ns") => Some(TimeUnit::Nanoseconds),
        None => None,
        Some(_) => Some(time_unit(arguments, "time_unit", TIME_UNIT, None)?),
    };
    let time_zone = match arguments.get("time_zone") {
        None => None,
        Some(_) => arguments.time_zone("time_zone", true)?,
    };
    Ok(datetime_range(
        Some(arguments.required_expression("start")?),
        Some(arguments.required_expression("end")?),
        Some(interval),
        None,
        closed_window(arguments)?,
        time_unit,
        time_zone,
    )?)
}

/// A time of day, as the nanoseconds since midnight Python's `time` is.
pub(crate) fn time_of_day(hours: i64, minutes: i64, seconds: i64, microseconds: i64) -> Expr {
    let nanoseconds = (((hours * 60 + minutes) * 60 + seconds) * 1_000_000 + microseconds) * 1_000;
    lit(Scalar::new(DataType::Time, AnyValue::Time(nanoseconds)))
}

/// `polars.time_range`: the times of day from `start`, midnight, to `end`, the last microsecond of
/// the day, an interval apart. Python refuses an interval of days, weeks, months and years.
fn polars_time_range(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let (text, interval) = interval(arguments, "1h")?;
    for unit in ["y", "mo", "w", "d"] {
        if text.contains(unit) {
            return Err(BuildError::Polars(PolarsError::InvalidOperation(
                format!("invalid interval unit for time_range: found '{unit}'").into(),
            )));
        }
    }
    let start = arguments
        .expression("start")?
        .unwrap_or_else(|| time_of_day(0, 0, 0, 0));
    let end = arguments
        .expression("end")?
        .unwrap_or_else(|| time_of_day(23, 59, 59, 999_999));
    Ok(time_range(start, end, interval, closed_window(arguments)?))
}

/// `polars.linear_space`: `num_samples` numbers or moments evenly from `start` to `end`.
fn polars_linear_space(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let closed = match arguments.choice("closed", CLOSED, "both")? {
        "left" => ClosedInterval::Left,
        "right" => ClosedInterval::Right,
        "none" => ClosedInterval::None,
        _ => ClosedInterval::Both,
    };
    Ok(linear_space(
        arguments.required_expression("start")?,
        arguments.required_expression("end")?,
        arguments.required_expression("num_samples")?,
        closed,
    ))
}

/// `polars.repeat`: `n` copies of one value, as the dtype given where one is.
fn polars_repeat(arguments: &Arguments) -> Result<Expr, BuildError> {
    lazily(arguments)?;
    let value = arguments.required_expression("value")?;
    let value = match optional_dtype(arguments, "dtype")? {
        Some(dtype) => value.cast(dtype),
        None => value,
    };
    Ok(repeat(value, arguments.required_expression("n")?))
}
