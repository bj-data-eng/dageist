//! Whether a body of `cumulative_eval` keeps its planned dtype where Polars runs it on no prefix.
//!
//! Polars runs the body on the prefixes that hold `min_samples` values. Where none holds them, as
//! on a column of nulls alone or on such a group, the body runs on no group. Where Polars then
//! collects what a call gives of each group without a dtype, it gives `Null` values in place of
//! the planned dtype. A later call on these values can panic, and so can a group beside one that
//! holds values. In `polars-expr/src/expressions/` of the release, it collects so in these places:
//!
//! - `apply.rs`, `apply_single_group_aware`, the branch for overlapping groups, on values that
//!   nothing aggregated yet, such as `cum_sum` or `rank` of the element. A function goes there
//!   where all three of these hold:
//!   1. It has one input in the plan (`ApplyExpr::evaluate_on_groups_impl`).
//!   2. It is not elementwise by its `function_options`, or it is elementwise and fallible by
//!      `is_fallible_top_level`. Each fallible function of the release has several inputs.
//!   3. Polars has no function for groups for it (`function_expr_to_groups_udf`), and its planner
//!      builds no other node in its place, as it does for `arg_max`, `arg_min`, `max_by` and
//!      `min_by`.
//! - `apply.rs`, `apply_multiple_group_aware`, the branch for a dtype that Polars does not plan.
//! - `gather.rs`: `gather`.
//! - `ternary.rs`, `finish_as_iters`: a condition one part of which is one value for each prefix
//!   beside another that is a value for each element, or a literal of several values. `fill_nan` is
//!   such a condition. A literal of one value stands beside either, and Polars holds what a call of
//!   a literal gives in another way, so only `lit`, a connected value and the calls that keep them
//!   count as one.
//! - `structeval.rs`: the bodies of structs.
//!
//! To decide about a new entry, read the three conditions for each form of its arguments: an
//! argument changes the path only where it changes the function, a field that its options, its
//! fallibility or its function for groups reads, or the number of its inputs. A form that takes the
//! path is refused by [`loses_it_as_given`]. Put the entry on the list where a test of the harness
//! finds that it keeps the dtype. An entry that Polars builds as a condition is judged by its parts
//! too, as [`is_of_one_kind`] does, since what it gives follows from how they meet and not from its
//! name.

use dageist_engine_contract::{Call, Expression, Root, Value};

use crate::binning::bins_by_the_data;
use crate::constant_body::{any_call, constrains, expressions};
use crate::height::{Height, planned_height};
use crate::{AGGREGATIONS, Applies, entry};

/// The methods, functions and calls of conditions that keep the dtype of a body. A test of the
/// harness asks Polars of each entry that an expression can hold, and fails for one on this list
/// that loses the dtype and for one off it that keeps it.
pub const CALLS_THAT_KEEP_A_DTYPE: [&str; 408] = [
    "ChainedThen.otherwise",
    "ChainedThen.when",
    "ChainedWhen.then",
    "Expr.abs",
    "Expr.add",
    "Expr.alias",
    "Expr.all",
    "Expr.and_",
    "Expr.any",
    "Expr.append",
    "Expr.arccos",
    "Expr.arccosh",
    "Expr.arcsin",
    "Expr.arcsinh",
    "Expr.arctan",
    "Expr.arctanh",
    "Expr.arg_max",
    "Expr.arg_min",
    "Expr.arr.agg",
    "Expr.arr.all",
    "Expr.arr.any",
    "Expr.arr.arg_max",
    "Expr.arr.arg_min",
    "Expr.arr.contains",
    "Expr.arr.count_matches",
    "Expr.arr.dot",
    "Expr.arr.eval",
    "Expr.arr.first",
    "Expr.arr.get",
    "Expr.arr.head",
    "Expr.arr.join",
    "Expr.arr.last",
    "Expr.arr.len",
    "Expr.arr.max",
    "Expr.arr.mean",
    "Expr.arr.median",
    "Expr.arr.min",
    "Expr.arr.n_unique",
    "Expr.arr.reverse",
    "Expr.arr.shift",
    "Expr.arr.slice",
    "Expr.arr.sort",
    "Expr.arr.std",
    "Expr.arr.sum",
    "Expr.arr.tail",
    "Expr.arr.to_list",
    "Expr.arr.to_struct",
    "Expr.arr.unique",
    "Expr.arr.var",
    "Expr.backward_fill",
    "Expr.bin.contains",
    "Expr.bin.decode",
    "Expr.bin.encode",
    "Expr.bin.ends_with",
    "Expr.bin.find",
    "Expr.bin.find_many",
    "Expr.bin.get",
    "Expr.bin.head",
    "Expr.bin.reinterpret",
    "Expr.bin.size",
    "Expr.bin.slice",
    "Expr.bin.starts_with",
    "Expr.bin.tail",
    "Expr.bin_intervals",
    "Expr.bitwise_and",
    "Expr.bitwise_count_ones",
    "Expr.bitwise_count_zeros",
    "Expr.bitwise_leading_ones",
    "Expr.bitwise_leading_zeros",
    "Expr.bitwise_or",
    "Expr.bitwise_trailing_ones",
    "Expr.bitwise_trailing_zeros",
    "Expr.bitwise_xor",
    "Expr.bottom_k",
    "Expr.bottom_k_by",
    "Expr.cast",
    "Expr.cat.ends_with",
    "Expr.cat.len_bytes",
    "Expr.cat.len_chars",
    "Expr.cat.physical",
    "Expr.cat.slice",
    "Expr.cat.starts_with",
    "Expr.cat.to",
    "Expr.cbrt",
    "Expr.ceil",
    "Expr.clip",
    "Expr.cos",
    "Expr.cosh",
    "Expr.cot",
    "Expr.count",
    "Expr.cumulative_eval",
    "Expr.degrees",
    "Expr.diff",
    "Expr.dot",
    "Expr.drop_nans",
    "Expr.drop_nulls",
    "Expr.dt.add_business_days",
    "Expr.dt.base_utc_offset",
    "Expr.dt.cast_time_unit",
    "Expr.dt.century",
    "Expr.dt.combine",
    "Expr.dt.convert_time_zone",
    "Expr.dt.date",
    "Expr.dt.day",
    "Expr.dt.days_in_month",
    "Expr.dt.dst_offset",
    "Expr.dt.epoch",
    "Expr.dt.hour",
    "Expr.dt.is_business_day",
    "Expr.dt.is_leap_year",
    "Expr.dt.iso_year",
    "Expr.dt.microsecond",
    "Expr.dt.millennium",
    "Expr.dt.millisecond",
    "Expr.dt.minute",
    "Expr.dt.month",
    "Expr.dt.month_end",
    "Expr.dt.month_start",
    "Expr.dt.nanosecond",
    "Expr.dt.offset_by",
    "Expr.dt.ordinal_day",
    "Expr.dt.quarter",
    "Expr.dt.replace",
    "Expr.dt.replace_time_zone",
    "Expr.dt.round",
    "Expr.dt.second",
    "Expr.dt.strftime",
    "Expr.dt.time",
    "Expr.dt.timestamp",
    "Expr.dt.to_string",
    "Expr.dt.total_days",
    "Expr.dt.total_hours",
    "Expr.dt.total_microseconds",
    "Expr.dt.total_milliseconds",
    "Expr.dt.total_minutes",
    "Expr.dt.total_nanoseconds",
    "Expr.dt.total_seconds",
    "Expr.dt.truncate",
    "Expr.dt.week",
    "Expr.dt.weekday",
    "Expr.dt.year",
    "Expr.eq",
    "Expr.eq_missing",
    "Expr.erf",
    "Expr.erfc",
    "Expr.ewm_mean_by",
    "Expr.ewm_sum_by",
    "Expr.exp",
    "Expr.explode",
    "Expr.extend_constant",
    "Expr.fill_nan",
    "Expr.fill_null",
    "Expr.filter",
    "Expr.first",
    "Expr.floor",
    "Expr.floordiv",
    "Expr.forward_fill",
    "Expr.ge",
    "Expr.get",
    "Expr.gt",
    "Expr.has_nulls",
    "Expr.hash",
    "Expr.head",
    "Expr.implode",
    "Expr.index_of",
    "Expr.interpolate_by",
    "Expr.is_between",
    "Expr.is_close",
    "Expr.is_empty",
    "Expr.is_finite",
    "Expr.is_in",
    "Expr.is_infinite",
    "Expr.is_nan",
    "Expr.is_not_nan",
    "Expr.is_not_null",
    "Expr.is_null",
    "Expr.item",
    "Expr.kurtosis",
    "Expr.last",
    "Expr.le",
    "Expr.len",
    "Expr.limit",
    "Expr.list.agg",
    "Expr.list.all",
    "Expr.list.any",
    "Expr.list.arg_max",
    "Expr.list.arg_min",
    "Expr.list.concat",
    "Expr.list.contains",
    "Expr.list.count_matches",
    "Expr.list.drop_nulls",
    "Expr.list.eval",
    "Expr.list.explode",
    "Expr.list.filter",
    "Expr.list.first",
    "Expr.list.gather",
    "Expr.list.get",
    "Expr.list.head",
    "Expr.list.item",
    "Expr.list.join",
    "Expr.list.last",
    "Expr.list.len",
    "Expr.list.max",
    "Expr.list.mean",
    "Expr.list.median",
    "Expr.list.min",
    "Expr.list.n_unique",
    "Expr.list.reverse",
    "Expr.list.sample",
    "Expr.list.set_difference",
    "Expr.list.set_intersection",
    "Expr.list.set_symmetric_difference",
    "Expr.list.set_union",
    "Expr.list.shift",
    "Expr.list.slice",
    "Expr.list.sort",
    "Expr.list.std",
    "Expr.list.sum",
    "Expr.list.tail",
    "Expr.list.to_array",
    "Expr.list.to_struct",
    "Expr.list.unique",
    "Expr.list.var",
    "Expr.log",
    "Expr.log10",
    "Expr.log1p",
    "Expr.lower_bound",
    "Expr.lt",
    "Expr.max",
    "Expr.max_by",
    "Expr.mean",
    "Expr.median",
    "Expr.min",
    "Expr.min_by",
    "Expr.mod",
    "Expr.mul",
    "Expr.n_unique",
    "Expr.name.keep",
    "Expr.name.prefix",
    "Expr.name.prefix_fields",
    "Expr.name.replace",
    "Expr.name.strip_prefix",
    "Expr.name.strip_suffix",
    "Expr.name.suffix",
    "Expr.name.suffix_fields",
    "Expr.name.to_lowercase",
    "Expr.name.to_uppercase",
    "Expr.nan_max",
    "Expr.nan_min",
    "Expr.ne",
    "Expr.ne_missing",
    "Expr.neg",
    "Expr.not_",
    "Expr.null_count",
    "Expr.or_",
    "Expr.over",
    "Expr.pct_change",
    "Expr.pow",
    "Expr.quantile",
    "Expr.radians",
    "Expr.reinterpret",
    "Expr.repeat_by",
    "Expr.replace",
    "Expr.reverse",
    "Expr.rolling_max_by",
    "Expr.rolling_mean_by",
    "Expr.rolling_median_by",
    "Expr.rolling_min_by",
    "Expr.rolling_quantile_by",
    "Expr.rolling_rank_by",
    "Expr.rolling_std_by",
    "Expr.rolling_sum_by",
    "Expr.rolling_var_by",
    "Expr.round",
    "Expr.round_sig_figs",
    "Expr.sample",
    "Expr.search_sorted",
    "Expr.set_sorted",
    "Expr.shift",
    "Expr.sign",
    "Expr.sin",
    "Expr.sinh",
    "Expr.skew",
    "Expr.slice",
    "Expr.sort",
    "Expr.sort_by",
    "Expr.sqrt",
    "Expr.std",
    "Expr.str.contains",
    "Expr.str.contains_any",
    "Expr.str.count_matches",
    "Expr.str.decode",
    "Expr.str.encode",
    "Expr.str.ends_with",
    "Expr.str.escape_regex",
    "Expr.str.extract",
    "Expr.str.extract_all",
    "Expr.str.extract_groups",
    "Expr.str.extract_many",
    "Expr.str.find",
    "Expr.str.find_many",
    "Expr.str.from_code_point",
    "Expr.str.head",
    "Expr.str.json_decode",
    "Expr.str.json_path_match",
    "Expr.str.len_bytes",
    "Expr.str.len_chars",
    "Expr.str.normalize",
    "Expr.str.pad_end",
    "Expr.str.pad_start",
    "Expr.str.replace",
    "Expr.str.replace_all",
    "Expr.str.replace_many",
    "Expr.str.reverse",
    "Expr.str.slice",
    "Expr.str.split",
    "Expr.str.split_exact",
    "Expr.str.splitn",
    "Expr.str.starts_with",
    "Expr.str.strip_chars",
    "Expr.str.strip_chars_end",
    "Expr.str.strip_chars_start",
    "Expr.str.strip_prefix",
    "Expr.str.strip_suffix",
    "Expr.str.strptime",
    "Expr.str.tail",
    "Expr.str.to_date",
    "Expr.str.to_datetime",
    "Expr.str.to_decimal",
    "Expr.str.to_integer",
    "Expr.str.to_lowercase",
    "Expr.str.to_time",
    "Expr.str.to_titlecase",
    "Expr.str.to_uppercase",
    "Expr.str.zfill",
    "Expr.struct.__getitem__",
    "Expr.struct.drop",
    "Expr.struct.field",
    "Expr.struct.json_encode",
    "Expr.struct.rename_fields",
    "Expr.sub",
    "Expr.sum",
    "Expr.tail",
    "Expr.tan",
    "Expr.tanh",
    "Expr.to_physical",
    "Expr.top_k",
    "Expr.top_k_by",
    "Expr.truediv",
    "Expr.truncate",
    "Expr.truncdiv",
    "Expr.unique",
    "Expr.upper_bound",
    "Expr.var",
    "Expr.x_log_y",
    "Expr.xor",
    "Then.otherwise",
    "Then.when",
    "When.then",
    "polars.all_horizontal",
    "polars.any_horizontal",
    "polars.arctan2",
    "polars.arg_sort_by",
    "polars.business_day_count",
    "polars.coalesce",
    "polars.col",
    "polars.concat_arr",
    "polars.concat_list",
    "polars.concat_str",
    "polars.corr",
    "polars.cov",
    "polars.cum_sum_horizontal",
    "polars.date",
    "polars.date_diff",
    "polars.date_range",
    "polars.date_ranges",
    "polars.datetime",
    "polars.datetime_range",
    "polars.datetime_ranges",
    "polars.duration",
    "polars.element",
    "polars.first",
    "polars.format",
    "polars.from_epoch",
    "polars.int_range",
    "polars.int_ranges",
    "polars.last",
    "polars.len",
    "polars.linear_space",
    "polars.linear_spaces",
    "polars.list",
    "polars.lit",
    "polars.max_horizontal",
    "polars.mean_horizontal",
    "polars.min_horizontal",
    "polars.nth",
    "polars.ones",
    "polars.repeat",
    "polars.rolling_corr",
    "polars.rolling_cov",
    "polars.row_index",
    "polars.struct",
    "polars.sum_horizontal",
    "polars.time",
    "polars.time_range",
    "polars.time_ranges",
    "polars.when",
    "polars.zeros",
];

/// Whether each call of `body`, at any depth, is one of [`CALLS_THAT_KEEP_A_DTYPE`], and each
/// condition and `fill_nan` of it [has parts of one kind](is_of_one_kind). `is_a_list` says
/// whether an input that `body` names is a connected list.
#[must_use]
pub fn keeps_its_dtype(body: &Expression, is_a_list: &dyn Fn(&str) -> bool) -> bool {
    let keeps = |call: &Call| call_keeps(call, is_a_list);
    let root = match body.root() {
        Root::Call(root) => keeps(root),
        Root::Input(_) | Root::Hole => true,
    };
    root && body.methods().iter().all(keeps) && is_of_one_kind(body, is_a_list)
}

/// Whether `call`, of an entry on the list, is in a form for which Polars takes another path:
/// there it runs a function of one input that is not elementwise and has no function for groups,
/// as the module says.
///
/// - A call that [bins by the data](bins_by_the_data), such as `bin_intervals` given a count: the
///   function is elementwise only where the breakpoints are written.
/// - `fill_null` with the strategy `min`, `max` or `mean`: the function is elementwise for `zero`
///   and `one` alone, and Polars has a function for groups for `forward` and `backward` alone.
fn loses_it_as_given(call: &Call) -> bool {
    bins_by_the_data(call)
        || call.entry_id() == "Expr.fill_null"
            && matches!(
                call.argument("strategy"),
                Some(Value::Choice(word)) if matches!(word.as_str(), "min" | "max" | "mean")
            )
}

fn call_keeps(call: &Call, is_a_list: &dyn Fn(&str) -> bool) -> bool {
    CALLS_THAT_KEEP_A_DTYPE.contains(&call.entry_id())
        && !loses_it_as_given(call)
        && call
            .arguments()
            .iter()
            .all(|argument| value_keeps(argument.value(), is_a_list))
}

fn value_keeps(value: &Value, is_a_list: &dyn Fn(&str) -> bool) -> bool {
    match value {
        Value::Expression(expression) => keeps_its_dtype(expression, is_a_list),
        Value::List(items) => items.iter().all(|item| value_keeps(item, is_a_list)),
        Value::Pairs(pairs) => pairs
            .iter()
            .all(|(key, entry)| value_keeps(key, is_a_list) && value_keeps(entry, is_a_list)),
        _ => true,
    }
}

/// What a part of a condition gives on the prefixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// One value of a literal or of a connected value, which Polars holds once for every prefix.
    Literal,
    /// One value for each prefix: an aggregation, `len()` or a column.
    OfThePrefix,
    /// A value for each element of each prefix, or the values of a range.
    OfTheElements,
    /// What cannot be told, such as a literal of several values.
    Untold,
}

/// The calls after which a literal, or a connected value, is still one that Polars holds once for
/// every prefix, given literals alone.
const CALLS_THAT_KEEP_A_LITERAL: [&str; 16] = [
    "Expr.add",
    "Expr.alias",
    "Expr.cast",
    "Expr.eq",
    "Expr.eq_missing",
    "Expr.floordiv",
    "Expr.ge",
    "Expr.gt",
    "Expr.le",
    "Expr.lt",
    "Expr.mod",
    "Expr.mul",
    "Expr.ne",
    "Expr.ne_missing",
    "Expr.sub",
    "Expr.truediv",
];

/// The calls whose planned height does not tell how Polars holds what they give where an argument
/// is no literal: it is that of the value they follow, and Polars holds what they read the
/// arguments for in another way. So a part that holds one cannot be told there. A test of the
/// harness asks each entry on the list of the calls that keep a dtype as a part, and fails where
/// the walk keeps a body that loses it.
const CALLS_THAT_UNSETTLE_A_PART: [&str; 2] = ["Expr.is_in", "Expr.sort_by"];

/// What `expression` gives on the prefixes: a literal where it is `lit` or a connected value and
/// the calls that keep one, and otherwise what the [height](planned_height) that Polars plans for
/// it says, where that height [tells it](is_told).
fn part(expression: &Expression, is_a_list: &dyn Fn(&str) -> bool) -> Part {
    let reads = any_call(expression, &|call, _| {
        constrains(call)
            || matches!(
                call.entry_id(),
                "polars.all"
                    | "polars.col"
                    | "polars.element"
                    | "polars.exclude"
                    | "polars.first"
                    | "polars.last"
                    | "polars.len"
                    | "polars.nth"
            )
    });
    if !reads {
        return if is_a_literal(expression, is_a_list) {
            Part::Literal
        } else {
            Part::Untold
        };
    }
    // `first` given columns takes the first value of each. The planned height takes it for the
    // element, so it does not tell how Polars holds the part. To leave each such part untold is
    // stricter than Polars by design: one that is a value for each prefix keeps the dtype where no
    // other part is a value for each element.
    let takes_of_columns = any_call(expression, &|call, _| {
        call.entry_id() == "polars.first" && !call.arguments().is_empty()
    });
    if takes_of_columns || !is_told(expression, is_a_list) {
        return Part::Untold;
    }
    match planned_height(expression, is_a_list) {
        Height::Scalar => Part::OfThePrefix,
        Height::Column | Height::Range => Part::OfTheElements,
        Height::Unknown => Part::Untold,
    }
}

/// Whether `expression` is `lit` or a connected value, followed by the calls that keep a literal
/// alone.
fn is_a_literal(expression: &Expression, is_a_list: &dyn Fn(&str) -> bool) -> bool {
    let root = match expression.root() {
        Root::Call(root) => root.entry_id() == "polars.lit",
        Root::Input(name) => !is_a_list(name),
        Root::Hole => false,
    };
    root && expression.methods().iter().all(|method| {
        CALLS_THAT_KEEP_A_LITERAL.contains(&method.entry_id())
            && method.arguments().iter().all(|argument| {
                let mut held = Vec::new();
                expressions(argument.value(), &mut held);
                held.into_iter().all(|held| is_a_literal(held, is_a_list))
            })
    })
}

/// Whether `method` gives one value for each prefix whatever it follows: the aggregations, whose
/// function or node Polars marks as one that returns a scalar. `lower_bound` and `upper_bound`
/// are apart, as Polars replaces each by a literal.
fn gives_one_value_of_each_prefix(method: &Call) -> bool {
    let id = method.entry_id();
    AGGREGATIONS.contains(&id) && !matches!(id, "Expr.lower_bound" | "Expr.upper_bound")
}

/// Whether the planned height tells how Polars holds `expression`: each call after its last
/// [aggregation](gives_one_value_of_each_prefix) has a known planned height; no call of it, at any
/// depth outside a body, that unsettles a part takes an argument that is no literal; the same holds
/// of each argument; and the expression names no connected list.
fn is_told(expression: &Expression, is_a_list: &dyn Fn(&str) -> bool) -> bool {
    if matches!(expression.root(), Root::Input(name) if is_a_list(name)) {
        return false;
    }
    let calls = match expression.root() {
        Root::Call(root) => Some(root),
        Root::Input(_) | Root::Hole => None,
    }
    .into_iter()
    .chain(expression.methods());
    let each_call = calls.into_iter().all(|call| {
        let held_entry = entry(call.entry_id());
        let unsettles = CALLS_THAT_UNSETTLE_A_PART.contains(&call.entry_id());
        call.arguments().iter().all(|argument| {
            let is_a_body = held_entry
                .and_then(|entry| entry.parameter(argument.parameter()))
                .is_some_and(|parameter| parameter.body().is_some());
            let mut held = Vec::new();
            expressions(argument.value(), &mut held);
            is_a_body
                || held.into_iter().all(|held| {
                    is_told(held, is_a_list) && (!unsettles || is_a_literal(held, is_a_list))
                })
        })
    });
    let aggregated = expression
        .methods()
        .iter()
        .rposition(gives_one_value_of_each_prefix);
    each_call
        && (aggregated.map_or(0, |at| at + 1)..=expression.methods().len()).all(|count| {
            let so_far = Expression::from_parts(
                expression.root().clone(),
                expression.methods()[..count].to_vec(),
            );
            planned_height(&so_far, is_a_list) != Height::Unknown
        })
}

/// The parts that the condition at the root of `body` is made of, where it is one: its predicates,
/// its values and its `otherwise`, and for each constraint the column that it compares.
fn parts_of_a_condition(body: &Expression, is_a_list: &dyn Fn(&str) -> bool) -> Vec<Part> {
    let Root::Call(root) = body.root() else {
        return Vec::new();
    };
    if root.entry_id() != "polars.when" {
        return Vec::new();
    }
    let calls = std::iter::once(root).chain(body.methods().iter().take_while(|method| {
        entry(method.entry_id()).is_some_and(|entry| entry.applies() == Applies::Condition)
    }));
    let mut parts = Vec::new();
    for call in calls {
        if constrains(call) {
            parts.push(Part::OfThePrefix);
        }
        for argument in call.arguments() {
            let mut held = Vec::new();
            expressions(argument.value(), &mut held);
            parts.extend(held.into_iter().map(|held| part(held, is_a_list)));
        }
    }
    parts
}

/// Whether no condition and no `fill_nan` of `body` itself, those in its arguments apart, has one
/// part that is one value for each prefix beside another that is a value for each element, or a
/// part of which it cannot be told. Polars gathers the values of such a condition for each group
/// without a dtype. A literal stands beside either.
pub(crate) fn is_of_one_kind(body: &Expression, is_a_list: &dyn Fn(&str) -> bool) -> bool {
    let meet = |parts: &[Part]| {
        !parts.contains(&Part::Untold)
            && !(parts.contains(&Part::OfThePrefix) && parts.contains(&Part::OfTheElements))
    };
    // `fill_nan` is the condition of what it follows and of its value.
    let filled = body.methods().iter().enumerate().all(|(at, method)| {
        if method.entry_id() != "Expr.fill_nan" {
            return true;
        }
        let followed = Expression::from_parts(body.root().clone(), body.methods()[..at].to_vec());
        let mut parts = vec![part(&followed, is_a_list)];
        for argument in method.arguments() {
            let mut held = Vec::new();
            expressions(argument.value(), &mut held);
            parts.extend(held.into_iter().map(|held| part(held, is_a_list)));
        }
        meet(&parts)
    });
    filled && meet(&parts_of_a_condition(body, is_a_list))
}

#[cfg(test)]
#[path = "kept_dtype/tests.rs"]
mod tests;
