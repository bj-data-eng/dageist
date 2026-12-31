//! The height that Polars plans for an expression: how many values it gives beside the values that
//! it is evaluated on, as `aexpr_projection_height` in `polars-plan` derives it from its calls and
//! not from the data. `arr.eval` without `as_list` takes only a body whose planned height is that
//! of a column.

use dageist_engine_contract::{Call, Expression, Root, Value};

use crate::struct_body::reads_one_value_of_each_named_column;

/// The height that Polars plans for an expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Height {
    /// As many values as the values it is evaluated on.
    Column,
    /// One value, which Polars broadcasts.
    Scalar,
    /// A length of its own, as a range and a list literal have.
    Range,
    /// A length that only the data decide, as a filter and a slice have.
    Unknown,
}

impl Height {
    /// The height of a call that combines values of these two heights value by value, as
    /// `ExprProjectionHeight::zip_with` of Polars gives it.
    #[must_use]
    pub const fn zip_with(self, other: Self) -> Self {
        match (self, other) {
            (Self::Scalar, held) | (held, Self::Scalar) => held,
            (Self::Range, Self::Column) | (Self::Column, Self::Range) => Self::Column,
            (Self::Range, _) | (_, Self::Range) => Self::Range,
            (Self::Unknown, _) | (_, Self::Unknown) => Self::Unknown,
            (Self::Column, Self::Column) => Self::Column,
        }
    }
}

/// How the height of a call comes of the height of the value it follows and of the heights of the
/// expressions it is given: the fact of each method and function of the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallHeight {
    /// Those of the value and of each expression combined, as an elementwise call and a
    /// length-preserving one have it. A call with a body combines no height of its body, which is
    /// evaluated on the elements of each sub-list or sub-array.
    Combined,
    /// One value whatever it is given, as an aggregation has.
    Scalar,
    /// A length of its own, as a range has.
    Range,
    /// The values of a column, whatever it is given.
    Column,
    /// Those of a range and of each expression combined, as `arg_sort_by` sorts the indices of a
    /// range by the expressions.
    CombinedWithARange,
    /// A length that only the data decide.
    Unknown,
    /// That of the indices that `gather` takes: indices of a column give a column, those of a list
    /// literal a range and any others an unknown length.
    OfTheIndices,
    /// That of the value and of `default`, as `replace_strict` gives it: `old` and `new` are
    /// looked up in.
    OfTheValueAndTheDefault,
    /// That of the value alone: `old` and `new` are looked up in, and `replace` takes no default.
    OfTheValue,
    /// One value, unless the quantile given is of an unknown length, as `approx_quantile` has it.
    OfTheQuantile,
}

/// The planned height of `expression` as the body of a call over the elements of each sub-list or
/// sub-array, where `is_a_list` says whether an input it names is a connected list. A column of the
/// table is one value there, the value of the row, and `element()`, `first()`, `nth(0)` and
/// `col("")` are the elements.
#[must_use]
pub fn planned_height(expression: &Expression, is_a_list: &dyn Fn(&str) -> bool) -> Height {
    let columns = Columns::Row;
    of_expression(expression.root(), expression.methods(), columns, is_a_list)
}

/// The planned height of the expression `root` followed by `methods`, the start of an expression.
/// `in_a_body` says whether it stands in a body over the elements, where a column is one value, the
/// value of the row. On the rows of a table a column is as long as the table or the group.
#[must_use]
pub fn planned_height_of_the_start(
    root: &Root,
    methods: &[Call],
    in_a_body: bool,
    is_a_list: &dyn Fn(&str) -> bool,
) -> Height {
    let columns = if in_a_body {
        Columns::RowBeforeAStruct
    } else {
        Columns::Table
    };
    of_expression(root, methods, columns, is_a_list)
}

/// What a column is where an expression stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Columns {
    /// The value of the row, which is one value, as in a body over the elements.
    Row,
    /// The value of the row too, where a struct body follows the expression.
    RowBeforeAStruct,
    /// The values of the table or of the group.
    Table,
}

fn of_expression(
    root: &Root,
    methods: &[Call],
    columns: Columns,
    is_a_list: &dyn Fn(&str) -> bool,
) -> Height {
    // Polars expands a selection that an `exclude` follows over the columns of the table, and
    // not over the element, so what it reads is a column.
    let excluded = methods
        .first()
        .is_some_and(|method| method.entry_id() == "Expr.exclude");
    let root = match root {
        _ if excluded && columns != Columns::Table => Height::Scalar,
        Root::Call(call) => of_the_root(call, columns, is_a_list),
        Root::Input(name) if is_a_list(name) => Height::Range,
        Root::Input(_) => Height::Scalar,
        Root::Hole => Height::Unknown,
    };
    methods.iter().fold(root, |held, method| {
        of_call(method, Some(held), columns, is_a_list)
    })
}

/// The height of the root call `call`.
fn of_the_root(call: &Call, columns: Columns, is_a_list: &dyn Fn(&str) -> bool) -> Height {
    // `first`, `last` and `all` of names give one value of each column that they name, before a
    // struct body. The judge of the bodies of lists takes such a `first` for the element.
    if columns != Columns::Row && reads_one_value_of_each_named_column(call) {
        return Height::Scalar;
    }
    if crate::constant_body::is_the_element(call) && columns != Columns::Table {
        return Height::Column;
    }
    if SELECTIONS.contains(&call.entry_id()) {
        return match columns {
            // A column that is no element is the value of the row.
            Columns::Row | Columns::RowBeforeAStruct => Height::Scalar,
            Columns::Table => Height::Column,
        };
    }
    of_call(call, None, columns, is_a_list)
}

/// The height of `call`, which follows a value of the height `followed` where it is a method. A
/// call that the catalogue says no height of is of an unknown one.
fn of_call(
    call: &Call,
    followed: Option<Height>,
    columns: Columns,
    is_a_list: &dyn Fn(&str) -> bool,
) -> Height {
    // The expressions given, each with its parameter. A body is none of them.
    let mut given = Vec::new();
    let entry = crate::entry(call.entry_id());
    for argument in call.arguments() {
        let is_a_body = entry
            .and_then(|entry| entry.parameter(argument.parameter()))
            .is_some_and(|parameter| parameter.body().is_some());
        if !is_a_body {
            heights(
                argument.value(),
                (columns, is_a_list),
                argument.parameter(),
                &mut given,
            );
        }
    }
    let combined = |from: Option<Height>, only: Option<&str>| {
        given
            .iter()
            .filter(|(name, _)| only.is_none_or(|only| *name == only))
            .map(|(_, height)| *height)
            .fold(from.unwrap_or(Height::Scalar), Height::zip_with)
    };
    // `over` that explodes what it gives, and `diff` that drops the rows with no value before
    // them, give a length that only the data decide.
    let changes_the_rows = |parameter: &str, word: &str| matches!(call.argument(parameter), Some(Value::Choice(given)) if given == word);
    // `list.diff` takes `null_behavior` too, and drops within each sub-list.
    if changes_the_rows("mapping_strategy", "explode")
        || call.entry_id() == "Expr.diff" && changes_the_rows("null_behavior", "drop")
    {
        return Height::Unknown;
    }
    match call_height(call.entry_id()).unwrap_or(CallHeight::Unknown) {
        CallHeight::Combined => combined(followed, None),
        CallHeight::Scalar => Height::Scalar,
        CallHeight::Range => Height::Range,
        CallHeight::Column => Height::Column,
        CallHeight::CombinedWithARange => combined(Some(Height::Range), None),
        CallHeight::Unknown => Height::Unknown,
        CallHeight::OfTheIndices => match given.iter().find(|(name, _)| *name == "indices") {
            Some((_, Height::Column)) => Height::Column,
            Some((_, Height::Range)) => Height::Range,
            _ => Height::Unknown,
        },
        CallHeight::OfTheValueAndTheDefault => combined(followed, Some("default")),
        CallHeight::OfTheValue => followed.unwrap_or(Height::Unknown),
        CallHeight::OfTheQuantile => combined(None, Some("quantile")),
    }
}

/// The height of each expression that `value` holds, alone, in a list or in pairs, each with the
/// parameter `name` that holds it.
fn heights<'a>(
    value: &Value,
    at: (Columns, &dyn Fn(&str) -> bool),
    name: &'a str,
    found: &mut Vec<(&'a str, Height)>,
) {
    match value {
        Value::Expression(expression) => {
            let height = of_expression(expression.root(), expression.methods(), at.0, at.1);
            found.push((name, height));
        }
        Value::List(items) => items.iter().for_each(|item| heights(item, at, name, found)),
        Value::Pairs(pairs) => pairs.iter().for_each(|(key, held)| {
            heights(key, at, name, found);
            heights(held, at, name, found);
        }),
        _ => {}
    }
}

/// The calls whose height is that of the value and of each expression combined.
const COMBINED: &[&str] = &[
    "ChainedThen.otherwise",
    "ChainedThen.when",
    "ChainedWhen.then",
    "Expr.abs",
    "Expr.add",
    "Expr.alias",
    "Expr.and_",
    "Expr.arccos",
    "Expr.arccosh",
    "Expr.arcsin",
    "Expr.arcsinh",
    "Expr.arctan",
    "Expr.arctanh",
    "Expr.arg_sort",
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
    "Expr.bin_quantiles",
    "Expr.bin_ranks",
    "Expr.bitwise_count_ones",
    "Expr.bitwise_count_zeros",
    "Expr.bitwise_leading_ones",
    "Expr.bitwise_leading_zeros",
    "Expr.bitwise_trailing_ones",
    "Expr.bitwise_trailing_zeros",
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
    "Expr.cum_count",
    "Expr.cum_max",
    "Expr.cum_min",
    "Expr.cum_prod",
    "Expr.cum_sum",
    "Expr.cumulative_eval",
    "Expr.degrees",
    "Expr.diff",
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
    "Expr.ewm_mean",
    "Expr.ewm_mean_by",
    "Expr.ewm_std",
    "Expr.ewm_sum",
    "Expr.ewm_sum_by",
    "Expr.ewm_var",
    "Expr.exclude",
    "Expr.exp",
    "Expr.fill_nan",
    "Expr.fill_null",
    "Expr.floor",
    "Expr.floordiv",
    "Expr.forward_fill",
    "Expr.ge",
    "Expr.gt",
    "Expr.hash",
    "Expr.interpolate",
    "Expr.interpolate_by",
    "Expr.is_between",
    "Expr.is_close",
    "Expr.is_duplicated",
    "Expr.is_finite",
    "Expr.is_first_distinct",
    "Expr.is_in",
    "Expr.is_infinite",
    "Expr.is_last_distinct",
    "Expr.is_nan",
    "Expr.is_not_nan",
    "Expr.is_not_null",
    "Expr.is_null",
    "Expr.is_unique",
    "Expr.le",
    "Expr.list.agg",
    "Expr.list.all",
    "Expr.list.any",
    "Expr.list.arg_max",
    "Expr.list.arg_min",
    "Expr.list.concat",
    "Expr.list.contains",
    "Expr.list.count_matches",
    "Expr.list.diff",
    "Expr.list.drop_nulls",
    "Expr.list.eval",
    "Expr.list.filter",
    "Expr.list.first",
    "Expr.list.gather",
    "Expr.list.gather_every",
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
    "Expr.lt",
    "Expr.mod",
    "Expr.mul",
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
    "Expr.ne",
    "Expr.ne_missing",
    "Expr.neg",
    "Expr.not_",
    "Expr.or_",
    "Expr.pct_change",
    "Expr.peak_max",
    "Expr.peak_min",
    "Expr.pow",
    "Expr.radians",
    "Expr.rank",
    "Expr.reinterpret",
    "Expr.repeat_by",
    "Expr.reverse",
    "Expr.rle_id",
    "Expr.rolling_kurtosis",
    "Expr.rolling_max",
    "Expr.rolling_max_by",
    "Expr.rolling_mean",
    "Expr.rolling_mean_by",
    "Expr.rolling_median",
    "Expr.rolling_median_by",
    "Expr.rolling_min",
    "Expr.rolling_min_by",
    "Expr.rolling_quantile",
    "Expr.rolling_quantile_by",
    "Expr.rolling_rank",
    "Expr.rolling_rank_by",
    "Expr.rolling_skew",
    "Expr.rolling_std",
    "Expr.rolling_std_by",
    "Expr.rolling_sum",
    "Expr.rolling_sum_by",
    "Expr.rolling_var",
    "Expr.rolling_var_by",
    "Expr.round",
    "Expr.round_sig_figs",
    "Expr.set_sorted",
    "Expr.shift",
    "Expr.shuffle",
    "Expr.sign",
    "Expr.sin",
    "Expr.sinh",
    "Expr.sort",
    "Expr.sort_by",
    "Expr.sqrt",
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
    "Expr.struct.eval",
    "Expr.struct.field",
    "Expr.struct.json_encode",
    "Expr.struct.rename_fields",
    "Expr.struct.unnest",
    "Expr.struct.with_fields",
    "Expr.sub",
    "Expr.tan",
    "Expr.tanh",
    "Expr.to_physical",
    "Expr.truediv",
    "Expr.truncate",
    "Expr.truncdiv",
    "Expr.x_log_y",
    "Expr.xor",
    "Then.otherwise",
    "Then.when",
    "When.then",
    "polars.all_horizontal",
    "polars.any_horizontal",
    "polars.arctan2",
    "polars.business_day_count",
    "polars.coalesce",
    "polars.concat_arr",
    "polars.concat_list",
    "polars.concat_str",
    "polars.cum_sum_horizontal",
    "polars.date",
    "polars.date_diff",
    "polars.date_ranges",
    "polars.datetime",
    "polars.datetime_ranges",
    "polars.duration",
    "polars.format",
    "polars.from_epoch",
    "polars.int_ranges",
    "polars.linear_spaces",
    "polars.list",
    "polars.max_horizontal",
    "polars.mean_horizontal",
    "polars.min_horizontal",
    "polars.rolling_corr",
    "polars.rolling_cov",
    "polars.struct",
    "polars.sum_horizontal",
    "polars.time",
    "polars.time_ranges",
    "polars.when",
];

/// The calls that give one value whatever they are given.
const SCALAR: &[&str] = &[
    "Expr.all",
    "Expr.any",
    "Expr.approx_n_unique",
    "Expr.arg_max",
    "Expr.arg_min",
    "Expr.bitwise_and",
    "Expr.bitwise_or",
    "Expr.bitwise_xor",
    "Expr.count",
    "Expr.dot",
    "Expr.entropy",
    "Expr.first",
    "Expr.get",
    "Expr.has_nulls",
    "Expr.implode",
    "Expr.index_of",
    "Expr.is_empty",
    "Expr.is_sorted",
    "Expr.item",
    "Expr.kurtosis",
    "Expr.last",
    "Expr.len",
    "Expr.lower_bound",
    "Expr.max",
    "Expr.max_by",
    "Expr.mean",
    "Expr.median",
    "Expr.min",
    "Expr.min_by",
    "Expr.n_unique",
    "Expr.nan_max",
    "Expr.nan_min",
    "Expr.null_count",
    "Expr.product",
    "Expr.quantile",
    "Expr.skew",
    "Expr.std",
    "Expr.str.join",
    "Expr.sum",
    "Expr.upper_bound",
    "Expr.var",
    "polars.corr",
    "polars.cov",
    "polars.len",
    "polars.lit",
];

/// The calls whose length only the data decide.
const UNKNOWN: &[&str] = &[
    "Expr.append",
    "Expr.arg_true",
    "Expr.arg_unique",
    "Expr.arr.explode",
    "Expr.bottom_k",
    "Expr.bottom_k_by",
    "Expr.drop_nans",
    "Expr.drop_nulls",
    "Expr.explode",
    "Expr.extend_constant",
    "Expr.filter",
    "Expr.gather_every",
    "Expr.head",
    "Expr.hist",
    "Expr.limit",
    "Expr.list.explode",
    "Expr.mode",
    "Expr.reshape",
    "Expr.rle",
    "Expr.sample",
    "Expr.search_sorted",
    "Expr.slice",
    "Expr.tail",
    "Expr.top_k",
    "Expr.top_k_by",
    "Expr.unique",
    "Expr.unique_counts",
    "Expr.value_counts",
    "polars.arg_where",
    "polars.datetime_range",
    "polars.ones",
    "polars.repeat",
    "polars.time_range",
    "polars.zeros",
];

/// The functions that give a length of their own.
const RANGE: &[&str] = &[
    "polars.date_range",
    "polars.int_range",
    "polars.linear_space",
    "polars.row_index",
];

/// The calls that give the values of a column whatever they are given.
const COLUMN: &[&str] = &["Expr.over", "Expr.rolling", "polars.field"];

/// The roots that select columns, or the elements, which [`planned_height`] reads by what they
/// select.
const SELECTIONS: &[&str] = &[
    "polars.all",
    "polars.col",
    "polars.element",
    "polars.exclude",
    "polars.first",
    "polars.last",
    "polars.nth",
];

/// How the height of a call of the method or function `entry_id` comes of what it is given, or
/// `None` where `entry_id` is neither, or is a root that selects columns or the elements.
#[must_use]
pub fn call_height(entry_id: &str) -> Option<CallHeight> {
    let held = [
        (COMBINED, CallHeight::Combined),
        (SCALAR, CallHeight::Scalar),
        (UNKNOWN, CallHeight::Unknown),
        (RANGE, CallHeight::Range),
        (COLUMN, CallHeight::Column),
    ];
    held.iter()
        .find(|(calls, _)| calls.contains(&entry_id))
        .map(|(_, height)| *height)
        .or(match entry_id {
            "Expr.approx_quantile" => Some(CallHeight::OfTheQuantile),
            "Expr.gather" => Some(CallHeight::OfTheIndices),
            "Expr.replace" => Some(CallHeight::OfTheValue),
            "Expr.replace_strict" => Some(CallHeight::OfTheValueAndTheDefault),
            "polars.arg_sort_by" => Some(CallHeight::CombinedWithARange),
            _ => None,
        })
}

#[cfg(test)]
mod tests;
