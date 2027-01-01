//! Making the tables: running each combination of the catalogue in Polars.
//!
//! Every call is built through the catalogue's own build functions, as a
//! document's steps are, and run on the sample tables of [`super::sample`].

use dageist_polars::polars_types::polars_example_dtype;

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use polars::prelude::{DataType, Expr, IntoLazy, LazyFrame};

use dageist_catalog::allowed::default_word;
use dageist_catalog::allowed::table::{
    ContextLine, CountLine, DtypeKey, DtypeLine, ExpressionEnd, OptionLine, OptionValue, Outcome,
    Produces, Reason, ResultLength, TABLE_NAME_BEFORE_CLAUSE, coerces, later_expressions_of,
    measured_classes, option_classes, option_receivers, subject_of,
};
use dageist_catalog::allowed::{
    Context, Nested, Outer, forbids_argument_of_classes, forbids_conversion, forbids_receiver,
    governing, rule_needs_boolean_end,
};
use dageist_catalog::allowed::{Inner, Representative, ResultDtype};
use dageist_catalog::{
    Applies, Counting, Entry, Kind, Parameter, ParameterDefault, Shape as ParamShape,
};
use dageist_engine_contract::Rule;
use dageist_engine_contract::Stage;
use dageist_engine_contract::{BuildError, EngineError, TimeZonePolicy};
use dageist_polars::catalog::{Argument, Arguments};

use super::build::{
    boolean, builder_for, column, condition_with, element, entry, expression, expressions,
    function, grouped, grouped_by, integer, integer_of, method, null_of, one_of, patterns,
    required_choices, required_values, step, string_list,
};
use super::probe::{Plan, measure, outcome};
use super::sample::{Frames, followed};

/// Everything the tables are made of.
pub(super) struct Generated {
    pub dtypes: Vec<DtypeLine>,
    pub contexts: Vec<ContextLine>,
    pub options: Vec<OptionLine>,
    pub counts: Vec<CountLine>,
}

/// Runs `work` on every item, on as many threads as the machine offers up to
/// four, and gives the results in the order of the items.
pub(super) fn in_parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let workers = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4);
    let next = AtomicUsize::new(0);
    let mut done: Vec<(usize, R)> = thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(at) else { break };
                        mine.push((at, work(item)));
                    }
                    mine
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| match handle.join() {
                Ok(mine) => mine,
                Err(payload) => std::panic::resume_unwind(payload),
            })
            .collect()
    });
    done.sort_by_key(|(at, _)| *at);
    done.into_iter().map(|(_, result)| result).collect()
}

pub(super) fn generate() -> Generated {
    let dtypes = dtype_lines();
    let index = DtypeIndex::new(&dtypes);
    let options = option_lines(&index);
    let counts = count_lines();
    let contexts = context_lines(&index, &OptionIndex::new(&options), &counts);
    Generated {
        dtypes,
        contexts,
        options,
        counts,
    }
}

// ---------------------------------------------------------------------------
// Arguments

/// The parameters of `entry` that hold an operand: an expression that is no body. No line of a
/// table says what a body gives, which is given `element()` in each combination.
fn expression_parameters(entry: &'static Entry) -> Vec<&'static Parameter> {
    entry
        .parameters()
        .iter()
        .filter(|parameter| {
            parameter.body().is_none() && matches!(parameter.kind(), Kind::Expression(_))
        })
        .collect()
}

/// An argument for the parameter `parameter` of `entry`: the expression, in a
/// list when the parameter holds a list.
fn argument_for(entry: &Entry, parameter: &str, value: Expr) -> Argument {
    let parameter = entry
        .parameters()
        .iter()
        .find(|candidate| candidate.name() == parameter)
        .expect("the entry has the parameter");
    match parameter.shape() {
        ParamShape::Many => expressions(vec![value]),
        ParamShape::One | ParamShape::PerItem(_) => expression(value),
    }
}

/// The parameters Polars takes only as a scalar, not as a column.
///
/// A quantile is in the list too, though `approx_quantile` takes a column of shares. The sample's
/// columns hold 1 and 3, and 3 is above the range of a share. Thus what Polars does with such a
/// column says nothing of the dtype. As a share, 1 selects the largest value.
///
/// So are the counts that slice a column: the values `head`, `tail`, `limit` and `slice` take, and
/// the `k` of `top_k`, `bottom_k`, `top_k_by` and `bottom_k_by`, which Polars reads as the first
/// value it is given or refuses many values of.
///
/// So is the element `index_of` looks for, which Polars refuses a column of, "'element' must be a
/// scalar value in `index_of`".
///
/// So is the index `get` reads, which Polars refuses a column of at schema resolution: "'index'
/// must be a scalar value in `get`".
///
/// So is the element that `count_matches` of a list or of an array counts, which Polars reads as
/// the first value it is given and refuses a column of, with "invalid series dtype".
///
/// So are the bounds, the number of samples, the value and the number of times of the functions
/// that make a range or a repeat, which Polars reads as a scalar and refuses a column of:
/// "non-scalar start passed".
///
/// So are the patterns of `contains_any` and `replace_many`, and what `replace_many` replaces them
/// by, which Polars reads as one list for the whole column and refuses a list for each row of:
/// "must be a scalar value".
pub(super) const SCALAR_ONLY: [(&str, &str); 42] = [
    ("Expr.sample", "n"),
    ("Expr.sample", "fraction"),
    ("Expr.shift", "n"),
    ("Expr.shift", "fill_value"),
    ("Expr.diff", "n"),
    ("Expr.pct_change", "n"),
    ("Expr.quantile", "quantile"),
    ("Expr.approx_quantile", "quantile"),
    ("Expr.head", "n"),
    ("Expr.limit", "n"),
    ("Expr.tail", "n"),
    ("Expr.slice", "offset"),
    ("Expr.slice", "length"),
    ("Expr.top_k", "k"),
    ("Expr.bottom_k", "k"),
    ("Expr.top_k_by", "k"),
    ("Expr.bottom_k_by", "k"),
    ("Expr.index_of", "element"),
    ("Expr.extend_constant", "value"),
    ("Expr.extend_constant", "n"),
    ("Expr.gather", "indices"),
    ("Expr.get", "index"),
    ("Expr.list.count_matches", "element"),
    ("Expr.arr.count_matches", "element"),
    ("polars.date_range", "start"),
    ("polars.date_range", "end"),
    ("polars.datetime_range", "start"),
    ("polars.datetime_range", "end"),
    ("polars.int_range", "start"),
    ("polars.int_range", "end"),
    ("polars.linear_space", "start"),
    ("polars.linear_space", "end"),
    ("polars.linear_space", "num_samples"),
    ("polars.repeat", "value"),
    ("polars.repeat", "n"),
    ("polars.ones", "n"),
    ("polars.zeros", "n"),
    ("polars.time_range", "start"),
    ("polars.time_range", "end"),
    ("Expr.str.contains_any", "patterns"),
    ("Expr.str.replace_many", "patterns"),
    ("Expr.str.replace_many", "replace_with"),
];

/// Whether the scalar `parameter` of `id`, of the dtype `dtype` after `receiver`, is measured as
/// the first value of a column of its dtype, not as a number cast to it.
///
/// No number casts to a `Struct`, or to a `List` or an `Array` of one, and Polars casts none to a
/// null. So the element that is counted in a list or an array of structs, and the fill of a shift
/// of one or by one, is a value of a column, as a literal that stands for a scalar says nothing of
/// the call. After a list or an array of structs that the method is measured on, a null scalar is
/// one of a column of nulls too. A list or an array that the method is not measured on is read by
/// the class that stands for it, and its null is the number's, as that class's is.
pub(super) fn takes_a_value_of_the_column(
    id: &str,
    parameter: &str,
    receiver: Representative,
    dtype: Representative,
) -> bool {
    match id {
        "Expr.list.count_matches" | "Expr.arr.count_matches" => receiver.is_of_structs(),
        "Expr.shift" if parameter == "fill_value" => {
            receiver.is_of_structs() || dtype.is_of_structs()
        }
        _ => {
            receiver.is_of_structs()
                && dtype == Representative::Null
                && SCALAR_ONLY.contains(&(id, parameter))
                && measured_classes(id).contains(&receiver)
        }
    }
}

/// The components of a date that the functions which make one take, whose calendar has no month and
/// no day of 0, which a Boolean column holds as false.
const DATE_COMPONENTS: [(&str, &str); 4] = [
    ("polars.date", "month"),
    ("polars.date", "day"),
    ("polars.datetime", "month"),
    ("polars.datetime", "day"),
];

/// The parameters whose values a context is measured with as literals: Polars calls a replacement
/// elementwise, as a join's key must be, only where what it replaces and replaces by, and the
/// default of a strict one, are literals, which is how a replacement is written, and refuses one
/// given a column. The dtype table measures them as columns, as every argument is.
const LITERAL_IN_CONTEXTS: [(&str, &str); 5] = [
    ("Expr.replace", "old"),
    ("Expr.replace", "new"),
    ("Expr.replace_strict", "old"),
    ("Expr.replace_strict", "new"),
    ("Expr.replace_strict", "default"),
];

/// The parameters whose value is not a null where the expression is built for a group, which has
/// no other column to give: Polars reads the value of a replacement of every match as the one value
/// every match is replaced by where it is a literal, and refuses a null, as it refuses a null
/// share of a quantile.
const NOT_NULL_FOR_A_GROUP: [(&str, &str); 13] = [
    ("Expr.extend_constant", "n"),
    ("Expr.str.replace_all", "value"),
    ("Expr.quantile", "quantile"),
    ("Expr.approx_quantile", "quantile"),
    ("Expr.head", "n"),
    ("Expr.limit", "n"),
    ("Expr.tail", "n"),
    ("Expr.slice", "offset"),
    ("Expr.slice", "length"),
    ("Expr.top_k", "k"),
    ("Expr.bottom_k", "k"),
    ("Expr.top_k_by", "k"),
    ("Expr.bottom_k_by", "k"),
];

/// The expression that stands for an argument of `dtype` for `parameter` of
/// the entry `entry`: a column of that dtype; the literal 1 of that dtype where
/// Polars takes a scalar only; or a null of that dtype where the expression
/// is built for a group, which has no other column.
fn argument_expression(
    entry: &str,
    parameter: &str,
    dtype: Representative,
    scope: Scope,
) -> Result<Expr, BuildError> {
    if scope.group {
        if parameter == "by" && entry.starts_with("Expr.rolling_") && entry.ends_with("_by") {
            // The key of a window is the values of the group, cast to the dtype of the argument:
            // a key of a scalar beside the values of a group is a count Polars refuses for one
            // group and not for another, and names whichever it finds first.
            Ok(element().cast(polars_example_dtype(dtype)))
        } else if (entry, parameter) == ("Expr.interpolate_by", "by") {
            // The key of `interpolate_by` is as long as the values of the group and holds no null,
            // which Polars refuses where the values hold one: the running count of the values,
            // cast to the dtype of the argument.
            method(super::build::entry("Expr.cum_count"), element(), Vec::new())
                .map(|count| count.cast(polars_example_dtype(dtype)))
        } else if NOT_NULL_FOR_A_GROUP.contains(&(entry, parameter)) {
            one_of(&polars_example_dtype(dtype)).or_else(|_| null_of(&polars_example_dtype(dtype)))
        } else {
            null_of(&polars_example_dtype(dtype))
        }
    } else if DATE_COMPONENTS.contains(&(entry, parameter)) && dtype == Representative::Boolean {
        // A column of true: the month 1 and the day 1, which Polars makes a date of. The sample's
        // column holds a false, which is no month and no day, and whether a row holds one is for
        // the rows to say.
        method(
            super::build::entry("Expr.or_"),
            column(scope.argument),
            vec![("others", expressions(vec![boolean(true)]))],
        )
    } else if matches!(
        (entry, parameter),
        ("polars.repeat", "value")
            | ("Expr.index_of", "element")
            | ("Expr.extend_constant", "value")
            | ("Expr.str.contains_any", "patterns")
            | ("Expr.str.replace_many", "patterns" | "replace_with")
    ) && dtype == Representative::Null
    {
        // A null is the one value of the dtype Null, and no numeric value casts to `Null`.
        null_of(&polars_example_dtype(dtype))
    } else if matches!(
        (entry, parameter),
        ("Expr.str.contains_any", "patterns")
            | ("Expr.str.replace_many", "patterns" | "replace_with")
    ) && dtype == Representative::List(Inner::String)
    {
        // The list of strings is a literal, which is how a document gives one list for the whole
        // column: the first value of a column of lists is a calculation of the rows, which no
        // join's key or window's partition may be.
        string_list(&["a", "b"])
    } else if matches!(
        (entry, parameter),
        ("polars.repeat", "value")
            | ("Expr.index_of", "element")
            | ("Expr.extend_constant", "value")
            | ("Expr.str.contains_any", "patterns")
            | ("Expr.str.replace_many", "patterns" | "replace_with")
    ) && (dtype.is_nested() || dtype == Representative::Struct)
    {
        // No numeric value casts to a `List`, an `Array` or a `Struct`, and Polars repeats,
        // extends a column with and looks up a value of each: the first value of a column of the
        // dtype is a scalar of it.
        method(
            super::build::entry("Expr.first"),
            column(scope.argument),
            Vec::new(),
        )
    } else if matches!((entry, parameter), ("Expr.sample", "n" | "fraction"))
        && matches!(
            dtype,
            Representative::Binary | Representative::Categorical | Representative::Enum
        )
    {
        // A literal of bytes, of a `Categorical` or of an `Enum` is no numeric value, which the
        // engine's build for tests refuses a sample with replacement before Polars is asked: the
        // first value of a column is a scalar of the dtype.
        method(
            super::build::entry("Expr.first"),
            column(scope.argument),
            Vec::new(),
        )
    } else if (entry, parameter) == ("Expr.hist", "bins") {
        // Polars takes no null among the edges, which a column of the sample holds, and edges that
        // increase, so the edges are the values of the column that are no null, each once and in
        // order.
        let values = method(
            super::build::entry("Expr.drop_nulls"),
            column(scope.argument),
            Vec::new(),
        )?;
        let once = method(super::build::entry("Expr.unique"), values, Vec::new())?;
        method(super::build::entry("Expr.sort"), once, Vec::new())
    } else if (entry, parameter) == ("Expr.str.to_integer", "base") {
        // The base 10, which is a scalar of a base, where a column of the sample holds 1, which is
        // no base, and Polars refuses it where it parses a string.
        integer_of(10, &polars_example_dtype(dtype))
    } else if SCALAR_ONLY.contains(&(entry, parameter))
        || (scope.literals && LITERAL_IN_CONTEXTS.contains(&(entry, parameter)))
    {
        one_of(&polars_example_dtype(dtype))
    } else {
        Ok(column(scope.argument))
    }
}

/// A window of two values of a key of the class: counted in rows where the key is an integer of 32
/// or 64 bits, the only integers Polars reads a window of rows of, and a `Duration` otherwise.
fn window_over(key: Representative) -> &'static str {
    match key {
        Representative::Int32
        | Representative::Int64
        | Representative::UInt32
        | Representative::UInt64 => "2i",
        _ => "2d",
    }
}

/// What a call needs besides the parameter under test to mean anything.
/// Python's `over` is refused without something to group or order by, and `*more_exprs` extends
/// `partition_by`, so unless `partition_by` or `order_by` is what is tested, which each stand
/// alone, it is given the key. A rounding to significant figures is given two, which a numeric
/// value of the dtypes has. A cast is given the dtype of its receiver, which it casts to itself,
/// and a reinterpretation `signed`, which every numeric dtype takes. A replacement is given what it
/// replaces by and what it replaces, columns of the receiver's dtype, and a default where it is
/// strict, as the column that stands for an argument, so that a value the columns do not list is
/// not refused; an interval is given the bound that is not tested. What a strict replacement of an
/// array is given that replaces it is not an array, for Polars finds no dtype for an array and a
/// default that is one, which would refuse every dtype that is tested for what it replaces.
fn companions(
    entry: &str,
    parameter: Option<&str>,
    scope: Scope,
    receiver: Representative,
    argument: Representative,
) -> Vec<(&'static str, Argument)> {
    let own = || expression(scope.root());
    let stands_in = |name: &'static str| argument_expression(entry, name, argument, scope);
    // The value that stands for what replaces the dtype of the receiver, or for its default.
    let value = || {
        if matches!(receiver, Representative::Array(_)) && entry == "Expr.replace_strict" {
            expression(scope.partition())
        } else {
            own()
        }
    };
    // What replaces, where what is replaced is tested: one value for a `Boolean`, which Polars
    // replaces by without the join it makes of many. That join meets the values of what is replaced
    // cast to the `Boolean` twice where they are the same there, as integers are, and refuses for
    // it, which no value that is listed shows.
    let replacing = || {
        if receiver == Representative::Boolean {
            one_of(&polars_example_dtype(receiver)).map_or_else(|_| value(), expression)
        } else {
            value()
        }
    };
    let mut given: Vec<(&'static str, Argument)> = match (entry, parameter) {
        // A `Date` or a `Datetime` needs the three parts that a calendar has, the one that is not
        // tested being a day that every year has.
        ("polars.date" | "polars.datetime", tested) => ["year", "month", "day"]
            .into_iter()
            .filter(|part| Some(*part) != tested)
            .map(|part| {
                (
                    part,
                    expression(integer(if part == "year" { 2026 } else { 1 })),
                )
            })
            .collect(),
        // The other bound of a range is a scalar of the dtype that is tested, as the bound is.
        (
            "polars.int_range"
            | "polars.date_range"
            | "polars.datetime_range"
            | "polars.time_range"
            | "polars.linear_space"
            | "polars.int_ranges"
            | "polars.date_ranges"
            | "polars.datetime_ranges"
            | "polars.time_ranges"
            | "polars.linear_spaces",
            Some(tested @ ("start" | "end")),
        ) => {
            let other = if tested == "start" { "end" } else { "start" };
            let mut others: Vec<(&'static str, Argument)> = stands_in(other)
                .ok()
                .map(|bound| vec![(other, expression(bound))])
                .unwrap_or_default();
            if matches!(entry, "polars.linear_space" | "polars.linear_spaces") {
                others.push(("num_samples", expression(integer(3))));
            }
            others
        }
        // The other value of a count of unit boundaries is a column of the dtype that is tested,
        // and the unit is the hour, which `Time` values take and the option table holds
        // with each other unit.
        ("polars.date_diff", tested) => {
            let mut others: Vec<(&'static str, Argument)> = ["start", "end"]
                .into_iter()
                .filter(|name| Some(*name) != tested)
                .filter_map(|name| stands_in(name).ok().map(|held| (name, expression(held))))
                .collect();
            others.push(("unit", Argument::Choice("hour".to_owned())));
            others
        }
        ("polars.linear_space" | "polars.linear_spaces", Some("num_samples")) => vec![
            ("start", expression(integer(0))),
            ("end", expression(integer(10))),
        ],
        // The step of each row's range beside the bounds 0 and 10.
        ("polars.int_ranges", Some("step")) => vec![
            ("start", expression(integer(0))),
            ("end", expression(integer(10))),
        ],
        ("polars.repeat", Some("value")) => vec![("n", expression(integer(3)))],
        ("polars.repeat", Some("n")) => vec![("value", expression(integer(1)))],
        // The ones and the zeros have no other argument to give than the count.
        ("polars.ones" | "polars.zeros", _) => Vec::new(),
        ("Expr.over", Some("partition_by" | "order_by")) => Vec::new(),
        ("Expr.over", _) => vec![("partition_by", expressions(vec![scope.partition()]))],
        ("Expr.round_sig_figs", _) => vec![("digits", Argument::Integer(2))],
        ("Expr.cast", _) => vec![("dtype", Argument::Dtype(polars_example_dtype(receiver)))],
        // A reinterpretation is given `signed`, which every numeric dtype takes, `Decimal` among
        // them, and which `dtype` is given in place of.
        ("Expr.reinterpret", _) => vec![("signed", Argument::Boolean(Some(true)))],
        // The bytes of each value are read as `Int16`, which the two bytes of the sample's values
        // fill. The option table holds each dtype.
        ("Expr.bin.reinterpret", _) => vec![("dtype", Argument::Dtype(DataType::Int16))],
        ("Expr.replace" | "Expr.replace_strict", Some("old")) => vec![("new", replacing())],
        ("Expr.replace" | "Expr.replace_strict", Some("new")) => vec![("old", own())],
        // Polars casts the default and what replaces to their supertype, so each is tested with
        // the other of the dtype the argument has.
        ("Expr.replace_strict", Some("default")) => vec![("old", own())],
        // A slice that is tested for its length begins at an offset: the second character.
        ("Expr.str.slice" | "Expr.bin.slice", Some("length")) => {
            vec![("offset", expression(integer(1)))]
        }
        ("Expr.slice" | "Expr.list.slice" | "Expr.arr.slice", Some("length")) => {
            vec![("offset", expression(integer(1)))]
        }
        // The string of the sample parses as no `Date`, `Datetime` or `Time`, and as no integer: it
        // is given a format that parses none of it and told that a string that does not parse is a
        // null, as the rows decide whether it is, so that the tables say what the method makes.
        ("Expr.str.to_date" | "Expr.str.to_datetime" | "Expr.str.to_time", _) => vec![
            ("format", Argument::String("%d".to_owned())),
            ("strict", Argument::Boolean(Some(false))),
        ],
        ("Expr.str.strptime", _) => vec![
            ("dtype", Argument::Dtype(DataType::Date)),
            ("format", Argument::String("%d".to_owned())),
            ("strict", Argument::Boolean(Some(false))),
        ],
        ("Expr.str.to_integer", _) => vec![("strict", Argument::Boolean(Some(false)))],
        // The codes are cast to categories of the `Enum` that the tables are measured on, and a
        // code of no category is a null, as the rows decide whether there is one. A
        // `Categorical` has the codes that the process has given out, which the option table says.
        ("Expr.cat.to", _) => vec![
            (
                "dtype",
                Argument::Dtype(polars_example_dtype(Representative::Enum)),
            ),
            ("strict", Argument::Boolean(Some(false))),
        ],
        // The dtype of the values is a word of the option table: a `String`, which the JSON `null`
        // of the rows the method is measured on reads as.
        ("Expr.str.json_decode", _) => vec![("dtype", Argument::Dtype(DataType::String))],
        // A time zone every `Datetime` is given, or cast to: one that has no gap or repeat.
        ("Expr.dt.replace_time_zone" | "Expr.dt.convert_time_zone", _) => {
            vec![("time_zone", Argument::TimeZone(Some("UTC".to_owned())))]
        }
        // The format that every dtype of a date or a time takes.
        ("Expr.dt.strftime", _) => vec![("format", Argument::String("iso".to_owned()))],
        // The keys that a sort by must be given, beside the further keys that are tested.
        ("Expr.sort_by", Some("more_by")) => vec![("by", expressions(vec![scope.root()]))],
        // The keys that a top or a bottom by must be given, beside the count that is tested.
        ("Expr.top_k_by" | "Expr.bottom_k_by", Some("k")) => {
            vec![("by", expressions(vec![scope.root()]))]
        }
        // An index out of bounds is a null, where Polars refuses it as the data decide: a table of
        // no rows has no index at all, so a call that refuses one is executed on none of them.
        ("Expr.gather" | "Expr.get", _) => vec![("null_on_oob", Argument::Boolean(Some(true)))],
        // A sample is drawn with replacement, which a table of no rows does not refuse: without it
        // Polars refuses a sample larger than what it follows, as the rows decide, and the default
        // of one value on no rows. A table of no rows has nothing to follow.
        ("Expr.sample" | "Expr.list.sample", _) => {
            vec![("with_replacement", Argument::Boolean(Some(true)))]
        }
        // Every second value: the count that the method takes is an integer literal.
        ("Expr.gather_every", _) => vec![("n", Argument::Integer(2))],
        // The same for a list, whose count is an expression, where the offset is tested.
        ("Expr.list.gather_every", Some("offset")) => vec![("n", expression(integer(2)))],
        // An index out of bounds of a list or an array is a null, as it is of `gather`: the lists
        // of the sample have no third value, and the data decide whether an index is out of bounds.
        ("Expr.list.get" | "Expr.arr.get" | "Expr.list.gather" | "Expr.bin.get", _) => {
            vec![("null_on_oob", Argument::Boolean(Some(true)))]
        }
        // A window of a `Duration` is of the unit its key counts in: two rows of an integer of 32
        // or 64 bits, and two days of a `Date` or a `Datetime`.
        (rolling, _) if rolling.starts_with("Expr.rolling_") && rolling.ends_with("_by") => {
            vec![(
                "window_size",
                Argument::Duration(window_over(argument).to_owned()),
            )]
        }
        // Two expressions that a function reads together: each that is not tested is a column of
        // the dtype of the argument, so that the first alone is judged beside one of its
        // own dtype, and a rolling one is given the window of two values.
        (
            "polars.arctan2"
            | "polars.corr"
            | "polars.cov"
            | "polars.rolling_corr"
            | "polars.rolling_cov",
            tested,
        ) => {
            let (first, second) = if entry == "polars.arctan2" {
                ("y", "x")
            } else {
                ("a", "b")
            };
            let mut others: Vec<(&'static str, Argument)> = [first, second]
                .into_iter()
                .filter(|name| Some(*name) != tested)
                .filter_map(|name| stands_in(name).ok().map(|bound| (name, expression(bound))))
                .collect();
            if entry.starts_with("polars.rolling_") {
                others.push(("window_size", Argument::Integer(2)));
            }
            others
        }
        // The days to add beside the holidays that are tested, and a start that is no business day
        // rolled forward: a date of the sample is a Sunday, which `raise` refuses where the rows
        // are read, and no dtype decides that.
        ("Expr.dt.add_business_days", Some("holidays")) => vec![
            ("n", expression(integer(1))),
            ("roll", Argument::Choice("forward".to_owned())),
        ],
        ("Expr.dt.add_business_days", _) => {
            vec![("roll", Argument::Choice("forward".to_owned()))]
        }
        // The `start` and the `end` of a count are dates, each beside one of its own dtype where
        // one is tested, and dates made of the integers of the sample where the holidays are.
        ("polars.business_day_count", Some(tested @ ("start" | "end"))) => {
            let other = if tested == "start" { "end" } else { "start" };
            stands_in(other)
                .ok()
                .map(|held| vec![(other, expression(held))])
                .unwrap_or_default()
        }
        ("polars.business_day_count", Some("holidays")) => {
            let days = || {
                method(
                    super::build::entry("Expr.cast"),
                    scope.root(),
                    vec![("dtype", Argument::Dtype(DataType::Date))],
                )
                .ok()
                .map(expression)
            };
            ["start", "end"]
                .into_iter()
                .filter_map(|name| days().map(|held| (name, held)))
                .collect()
        }
        // A key that a sort of indices must be given beside the further keys that are tested, and a
        // template of one placeholder beside the one value that is tested, which writes it, as the
        // template of no value is none.
        ("polars.arg_sort_by", Some("more_exprs")) => {
            vec![("exprs", expression(scope.root()))]
        }
        ("polars.format", Some("args")) => vec![("f_string", Argument::String("{}".to_owned()))],
        ("polars.format", None) => vec![("f_string", Argument::String(String::new()))],
        // Values after the ones followed, as many as `n` says: where one is tested the other is 3,
        // or one value of the dtype of the receiver, which the value is cast to.
        ("Expr.extend_constant", Some("value")) => vec![("n", expression(integer(3)))],
        ("Expr.extend_constant", Some("n")) => method(
            super::build::entry("Expr.first"),
            column(scope.receiver),
            Vec::new(),
        )
        .ok()
        .map(|held| vec![("value", expression(held))])
        .unwrap_or_default(),
        // What a string matching many patterns is given beside the one that is tested: a list of
        // two strings, as many as the first list of the sample's lists of strings holds, which
        // Polars pairs with the other, or one string for each.
        ("Expr.str.replace_many", Some("patterns")) => string_list(&["1", "2"])
            .ok()
            .map(|held| vec![("replace_with", expression(held))])
            .unwrap_or_default(),
        ("Expr.str.replace_many", Some("replace_with")) => string_list(&["a", "b"])
            .ok()
            .map(|held| vec![("patterns", expression(held))])
            .unwrap_or_default(),
        // The first field of the struct the tables measure, which a `Struct` of two fields has.
        ("Expr.struct.__getitem__", _) => vec![("item", Argument::Integer(0))],
        // `exclude` of a name the measuring frame lacks, which leaves the column it follows.
        ("Expr.exclude", _) => vec![("columns", Argument::Columns(vec!["zz".to_owned()]))],
        ("Expr.is_between", Some("lower_bound")) => vec![("upper_bound", own())],
        ("Expr.is_between", Some("upper_bound")) => vec![("lower_bound", own())],
        _ => Vec::new(),
    };
    if entry == "Expr.replace_strict" {
        // Where what is replaced is tested, the default is the dtype of the receiver, as what
        // replaces it is.
        let default = match parameter {
            Some("old") => Some(value()),
            Some("default") => None,
            _ => stands_in("default").ok().map(expression),
        };
        given.extend(default.map(|default| ("default", default)));
        if parameter == Some("default") {
            given.extend(stands_in("new").ok().map(|new| ("new", expression(new))));
        }
    }
    // A pattern that a method must be given is the harness's, which every one of them accepts.
    if let Some(entry) = dageist_catalog::entry(entry) {
        given.extend(patterns(entry));
        let choices: Vec<(&'static str, Argument)> = required_choices(entry)
            .into_iter()
            .filter(|(name, _)| !given.iter().any(|(given, _)| given == name))
            .collect();
        given.extend(choices);
        let missing: Vec<(&'static str, Argument)> = required_values(entry)
            .into_iter()
            .filter(|(name, _)| !given.iter().any(|(given, _)| given == name))
            .collect();
        given.extend(missing);
    }
    given
}

// ---------------------------------------------------------------------------
// The dtype table

pub(super) struct DtypeJob {
    pub(super) entry: &'static Entry,
    pub(super) parameter: Option<&'static str>,
    /// The dtype of the value a method follows; `None` for a root function.
    pub(super) receiver: Option<Representative>,
    pub(super) argument: Option<Representative>,
}

/// Whether the entry is one the dtype table has lines for: a method, and a root function that takes
/// expressions.
fn has_dtype_lines(entry: &'static Entry) -> bool {
    match entry.applies() {
        Applies::Expression => true,
        Applies::Function => !expression_parameters(entry).is_empty(),
        Applies::Frame
        | Applies::Grouped
        | Applies::Condition
        | Applies::Reader
        | Applies::Writer => false,
    }
}

fn dtype_jobs() -> Vec<DtypeJob> {
    dtype_jobs_over(|entry| measured_classes(entry.id().as_str()).to_vec())
}

/// The jobs of the dtype table for the receivers, and the arguments, that `classes` gives for
/// each entry.
pub(super) fn dtype_jobs_over(
    classes: impl Fn(&'static Entry) -> Vec<Representative>,
) -> Vec<DtypeJob> {
    let mut jobs = Vec::new();
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| has_dtype_lines(entry))
    {
        // A function has no receiver, and so one set of lines where a method has one for each.
        let receivers: Vec<Option<Representative>> = if entry.applies() == Applies::Expression {
            classes(entry).into_iter().map(Some).collect()
        } else {
            vec![None]
        };
        // A function that coerces its expressions is measured on its first expression alone. That
        // case has no receiver. The function is also measured on each pair of dtypes: the first as
        // the receiver, and the second as the argument of the parameter that holds the ones after
        // it.
        if let (Some(subject), Some(later)) = (subject_of(entry), later_expressions_of(entry)) {
            for argument in classes(entry) {
                jobs.push(DtypeJob {
                    entry,
                    parameter: Some(subject),
                    receiver: None,
                    argument: Some(argument),
                });
            }
            for receiver in classes(entry) {
                for argument in classes(entry) {
                    jobs.push(DtypeJob {
                        entry,
                        parameter: Some(later),
                        receiver: Some(receiver),
                        argument: Some(argument),
                    });
                }
            }
            continue;
        }
        let parameters = expression_parameters(entry);
        let required: Vec<_> = parameters
            .iter()
            .filter(|parameter| parameter.is_needed())
            .map(|parameter| parameter.name())
            .collect();
        if required.is_empty() {
            for receiver in &receivers {
                jobs.push(DtypeJob {
                    entry,
                    parameter: None,
                    receiver: *receiver,
                    argument: None,
                });
            }
        }
        // Python requires at most one; the rest that are needed stand for one another, as the
        // bounds of `clip` do, and are measured one at a time.
        let python_required: Vec<_> = parameters
            .iter()
            .filter(|parameter| parameter.default() == ParameterDefault::Required)
            .map(|parameter| parameter.name())
            .collect();
        for parameter in &parameters {
            // A parameter that Python requires and that is not the one varied is given a fitting
            // default, which `companions` says.
            let supplied: Vec<&str> = companions(
                entry.id().as_str(),
                Some(parameter.name()),
                LEFT,
                Representative::Int64,
                Representative::Int64,
            )
            .iter()
            .map(|(name, _)| *name)
            .collect();
            assert!(
                python_required
                    .iter()
                    .all(|name| *name == parameter.name() || supplied.contains(name)),
                "{} has two parameters that must be given; teach the generator a fitting default \
                 for the one it does not vary",
                entry.id().as_str()
            );
            for receiver in &receivers {
                for argument in classes(entry) {
                    jobs.push(DtypeJob {
                        entry,
                        parameter: Some(parameter.name()),
                        receiver: *receiver,
                        argument: Some(argument),
                    });
                }
            }
        }
    }
    jobs
}

/// Whether the call of `entry` with `options` gives a count of values that its arguments or the
/// data decide, and not what the three rows of a sample table say: it has the result length
/// [`ResultLength::Counted`] whatever it gives there, as `unique` gives three values of three that
/// differ, and `mode` one or all of them.
///
/// A method whose count is an argument's is measured with the argument it is given, and says
/// what that gives.
fn declared_counted(entry: &Entry, options: &[(&str, &str)]) -> bool {
    matches!(Counting::of(entry, options), Some(counting) if !matches!(counting, Counting::TheArgument(_)))
}

/// `outcome`, with the result length [`ResultLength::Counted`] where `entry` is declared to give
/// it.
///
/// A drop of the nulls or the NaNs is the exception that stays [`ResultLength::FrameLength`]: the
/// sample's columns hold a null, which it drops, and the context table measures it on a column that
/// holds none.
fn settled(entry: &Entry, options: &[(&str, &str)], outcome: Outcome) -> Outcome {
    match outcome {
        Outcome::Allowed(Some(produces)) if drops_values(entry) => {
            Outcome::Allowed(Some(Produces {
                result_length: ResultLength::FrameLength,
                ..produces
            }))
        }
        Outcome::Allowed(Some(produces)) if declared_counted(entry, options) => {
            Outcome::Allowed(Some(Produces {
                result_length: ResultLength::Counted,
                ..produces
            }))
        }
        other => other,
    }
}

/// What a rule says of a call that follows `receiver` and is given `arguments`, the dtypes by the
/// names of their parameters: Polars panics on some receivers, and deprecates a collection that
/// `is_in` is given nested as the value it follows is. The tables never run it, and the line says
/// what the rule does.
fn refused_by_a_rule(
    entry: &str,
    receiver: Option<Representative>,
    arguments: &[(&str, Representative)],
) -> Option<Outcome> {
    // The first expression of a function that coerces its expressions is judged beside one of its
    // own dtype, as a pair, and each bound of `time_ranges` alone.
    let receiver = receiver.or_else(|| {
        (coerces(entry) || entry == "polars.time_ranges")
            .then(|| arguments.first().map(|(_, argument)| *argument))
            .flatten()
    })?;
    // A receiver Polars panics on is the rule alone: the line's own combination is the case.
    if let Some(rule) = forbids_receiver(entry, &receiver.example_dtype()) {
        return Some(Outcome::Refused(Reason {
            stage: Stage::Execution,
            text: rule.name().to_owned(),
        }));
    }
    // An argument is named by its class, which the line is of.
    let (rule, said) = arguments.iter().find_map(|(parameter, argument)| {
        forbids_argument_of_classes(entry, parameter, receiver, *argument)
    })?;
    Some(Outcome::Refused(Reason {
        stage: Stage::Execution,
        text: format!("{}{TABLE_NAME_BEFORE_CLAUSE}{said}", rule.name()),
    }))
}

/// A function that takes the supertype of its expressions, given a column of the dtype of the
/// receiver and one of the dtype of the argument, and what else it needs to run.
fn supertype_function(
    entry: &'static Entry,
    receiver: Representative,
    argument: Representative,
) -> Result<Expr, BuildError> {
    let first = subject_of(entry).expect("a function with a subject");
    let later = later_expressions_of(entry).expect("a function that coerces its expressions");
    let id = entry.id().as_str();
    let mut given = if first == later {
        vec![(
            first,
            expressions(vec![column(LEFT.receiver), column(LEFT.argument)]),
        )]
    } else {
        vec![
            (first, expression(column(LEFT.receiver))),
            (later, argument_for(entry, later, column(LEFT.argument))),
        ]
    };
    // What a function needs beside the expressions it coerces, as a rolling one needs its window.
    given.extend(
        companions(id, Some(later), LEFT, receiver, argument)
            .into_iter()
            .filter(|(name, _)| *name != first && *name != later),
    );
    function(id, given)
}

pub(super) fn dtype_line(job: &DtypeJob) -> DtypeLine {
    let given: Vec<(&str, Representative)> = job.parameter.zip(job.argument).into_iter().collect();
    if let Some(outcome) = refused_by_a_rule(job.entry.id().as_str(), job.receiver, &given) {
        return DtypeLine {
            entry: job.entry.id().as_str(),
            parameter: job.parameter,
            receiver: job.receiver,
            argument: job.argument,
            outcome,
        };
    }
    // A root function is measured on columns of the dtype of its argument,
    // beside an integer column.
    let receiver = job.receiver.unwrap_or(Representative::Int64);
    let argument = job.argument.unwrap_or(receiver);
    let frames = Frames::new(receiver, argument, &DataType::Int64).measuring(
        job.entry.id().as_str(),
        receiver,
        argument,
    );
    let plan = |frames: &Frames, empty: bool| -> Result<LazyFrame, BuildError> {
        let mut given = companions(
            job.entry.id().as_str(),
            job.parameter,
            LEFT,
            receiver,
            argument,
        );
        if let (Some(parameter), Some(dtype)) = (job.parameter, job.argument) {
            let id = job.entry.id().as_str();
            let value = if takes_a_value_of_the_column(id, parameter, receiver, dtype) {
                method(
                    super::build::entry("Expr.first"),
                    column(LEFT.argument),
                    Vec::new(),
                )?
            } else {
                argument_expression(id, parameter, dtype, LEFT)?
            };
            given.push((parameter, argument_for(job.entry, parameter, value)));
        }
        let call = if let (true, Some(_)) = (coerces(job.entry.id().as_str()), job.receiver) {
            supertype_function(job.entry, receiver, argument)?
        } else if job.entry.applies() == Applies::Function {
            function(job.entry.id().as_str(), given)?
        } else {
            method(
                job.entry,
                followed(job.entry.id().as_str(), column("a")),
                given,
            )?
        };
        step(
            "LazyFrame.select",
            frames.left(empty),
            vec![("exprs", expressions(vec![call]))],
        )
    };
    DtypeLine {
        entry: job.entry.id().as_str(),
        parameter: job.parameter,
        receiver: job.receiver,
        argument: job.argument,
        outcome: settled(job.entry, &[], outcome(&plan, &frames)),
    }
}

pub(super) fn dtype_lines() -> Vec<DtypeLine> {
    in_parallel(&dtype_jobs(), dtype_line)
}

/// A receiver and the arguments that make a method run, with what it gives.
#[derive(Clone)]
pub(super) struct Candidate {
    receiver: Representative,
    /// Each expression parameter that must be given, and the dtype of its argument.
    arguments: Vec<(&'static str, Representative)>,
    produces: Option<Produces>,
}

pub(super) struct DtypeIndex {
    lines: HashMap<DtypeKey, Outcome>,
}

impl DtypeIndex {
    pub(super) fn new(lines: &[DtypeLine]) -> Self {
        Self {
            lines: lines
                .iter()
                .map(|line| {
                    (
                        (line.entry, line.parameter, line.receiver, line.argument),
                        line.outcome.clone(),
                    )
                })
                .collect(),
        }
    }

    /// The receivers `is_in` runs on, the one that fits best first, each with the first list or
    /// array it is given that runs. Polars takes that collection row by row, one sub-list or
    /// sub-array for each value of the receiver. It deprecates a collection nested as those values
    /// are, which the rule `is-in-takes-a-list` refuses.
    fn list_candidates(&self, entry: &'static Entry) -> Vec<Candidate> {
        let id = entry.id().as_str();
        let order = std::iter::once(Representative::Int64).chain(
            Representative::MEASURED
                .into_iter()
                .filter(|dtype| *dtype != Representative::Int64),
        );
        order
            .filter_map(|receiver| {
                // The list or the array of the receiver's own dtype first, where it has one, then
                // those the tables of the lists read the others as.
                let own = Inner::of_class(receiver)
                    .into_iter()
                    .flat_map(|inner| [Representative::List(inner), Representative::Array(inner)]);
                own.chain([
                    Representative::List(Inner::Int64),
                    Representative::List(Inner::String),
                    Representative::Array(Inner::Int64),
                    // A list of nulls holds a value of any dtype, as a struct is.
                    Representative::List(Inner::Null),
                    Representative::Array(Inner::Null),
                ])
                .find_map(|argument| {
                    match self
                        .lines
                        .get(&(id, Some("other"), Some(receiver), Some(argument)))
                    {
                        Some(Outcome::Allowed(produces)) => Some(Candidate {
                            receiver,
                            arguments: vec![("other", argument)],
                            produces: produces.clone(),
                        }),
                        _ => None,
                    }
                })
            })
            .collect()
    }

    /// The receivers a method runs on, the one that fits best first: `Int64`,
    /// then the others in the table's order. Each is given, for each parameter
    /// that must be given, an argument of its own dtype if that runs, and
    /// otherwise the first that does.
    fn candidates(&self, entry: &'static Entry) -> Vec<Candidate> {
        if entry.id().as_str() == "Expr.is_in" {
            return self.list_candidates(entry);
        }
        let order = std::iter::once(Representative::Int64).chain(
            measured_classes(entry.id().as_str())
                .iter()
                .copied()
                .filter(|dtype| *dtype != Representative::Int64),
        );
        let required: Vec<&'static str> = expression_parameters(entry)
            .into_iter()
            .filter(|parameter| parameter.is_needed())
            .map(Parameter::name)
            .collect();
        let id = entry.id().as_str();
        let mut found = Vec::new();
        'receivers: for receiver in order {
            let mut produces = None;
            if required.is_empty() {
                match self.lines.get(&(id, None, Some(receiver), None)) {
                    Some(Outcome::Allowed(allowed)) => produces = allowed.clone(),
                    _ => continue,
                }
            }
            let mut arguments = Vec::new();
            for parameter in &required {
                let tried = std::iter::once(receiver).chain(
                    Representative::MEASURED
                        .into_iter()
                        .filter(|dtype| *dtype != receiver),
                );
                let fitting = tried.into_iter().find_map(|argument| {
                    match self
                        .lines
                        .get(&(id, Some(*parameter), Some(receiver), Some(argument)))
                    {
                        Some(Outcome::Allowed(allowed)) => Some((argument, allowed.clone())),
                        _ => None,
                    }
                });
                let Some((argument, allowed)) = fitting else {
                    continue 'receivers;
                };
                if arguments.is_empty() {
                    produces = allowed;
                }
                arguments.push((*parameter, argument));
            }
            found.push(Candidate {
                receiver,
                arguments,
                produces,
            });
        }
        // What a method gives may depend on the dtype of its argument, as `fill_nan` of a `Null`
        // gives the dtype of what fills it, so the receivers and arguments that give a `Boolean`
        // follow, for a context that needs one measures such a method where it gives one. They
        // come last, where the ones that fit best are still found first.
        if let [parameter] = required.as_slice() {
            let booleans: Vec<Candidate> = Representative::MEASURED
                .into_iter()
                .flat_map(|receiver| {
                    Representative::MEASURED
                        .into_iter()
                        .map(move |argument| (receiver, argument))
                })
                .filter_map(|(receiver, argument)| {
                    match self
                        .lines
                        .get(&(id, Some(*parameter), Some(receiver), Some(argument)))
                    {
                        Some(Outcome::Allowed(Some(allowed)))
                            if allowed.result.class() == Some(Representative::Boolean)
                                && !found.iter().any(|candidate| {
                                    candidate.receiver == receiver
                                        && candidate.arguments == [(*parameter, argument)]
                                }) =>
                        {
                            Some(Candidate {
                                receiver,
                                arguments: vec![(*parameter, argument)],
                                produces: Some(allowed.clone()),
                            })
                        }
                        _ => None,
                    }
                })
                .take(1)
                .collect();
            found.extend(booleans);
        }
        found
    }
}

// ---------------------------------------------------------------------------
// Where an expression is built

/// The names of the columns an expression is built from, and whether it is
/// the values of a group.
#[derive(Clone, Copy)]
struct Scope {
    receiver: &'static str,
    argument: &'static str,
    boolean: &'static str,
    key: &'static str,
    /// The root of the expression is `element()`, and its arguments are nulls of their dtype, as a
    /// group has no other column.
    group: bool,
    /// The values of a replacement are literals, which a context is measured with.
    literals: bool,
}

const LEFT: Scope = Scope {
    receiver: "a",
    argument: "b",
    boolean: "f",
    key: "k",
    group: false,
    literals: false,
};
const OTHER: Scope = Scope {
    receiver: "ra",
    argument: "rb",
    boolean: "rf",
    key: "rk",
    group: false,
    literals: false,
};
const GROUP: Scope = Scope {
    group: true,
    ..LEFT
};

impl Scope {
    fn root(&self) -> Expr {
        if self.group {
            element()
        } else {
            column(self.receiver)
        }
    }

    /// The expression to partition a window by: the column that `key` names, or the literal `1` in
    /// a group, which has no other column.
    fn partition(&self) -> Expr {
        if self.group {
            integer(1)
        } else {
            column(self.key)
        }
    }
}

/// The method of `candidate` applied to the root of `scope`, with `extra` arguments.
fn method_on(
    entry: &'static Entry,
    candidate: &Candidate,
    scope: Scope,
    extra: Vec<(&'static str, Argument)>,
) -> Result<Expr, BuildError> {
    let id = entry.id().as_str();
    let argument = candidate
        .arguments
        .first()
        .map_or(candidate.receiver, |(_, dtype)| *dtype);
    let mut given = companions(id, None, scope, candidate.receiver, argument);
    // What is given for a parameter stands in place of what it would be given otherwise, and of
    // what the parameter is itself given in place of: a `dtype` that a reinterpretation is given is
    // not given beside the `signed` that stands for it.
    given.retain(|(name, _)| {
        !extra.iter().any(|(given, _)| {
            given == name
                || entry.parameters().iter().any(|parameter| {
                    parameter.name() == *given && parameter.in_place_of() == Some(*name)
                })
        })
    });
    given.extend(extra);
    for (parameter, dtype) in &candidate.arguments {
        let value = argument_expression(id, parameter, *dtype, scope)?;
        given.push((parameter, argument_for(entry, parameter, value)));
    }
    method(entry, followed(id, scope.root()), given)
}

/// The function `entry` with its subject a column of the dtype of the receiver, and `extra`.
fn function_on(
    entry: &'static Entry,
    receiver: Representative,
    scope: Scope,
    extra: Vec<(&'static str, Argument)>,
) -> Result<Expr, BuildError> {
    let id = entry.id().as_str();
    let subject = subject_of(entry).expect("a function with a subject");
    let mut given = companions(id, Some(subject), scope, receiver, receiver);
    given.retain(|(name, _)| !extra.iter().any(|(given, _)| given == name));
    given.extend(extra);
    // The subject of a function that reads it as a scalar is a scalar of the dtype, which a
    // column is not.
    let held = if SCALAR_ONLY.contains(&(id, subject)) {
        argument_expression(id, subject, receiver, scope)?
    } else {
        scope.root()
    };
    given.push((subject, argument_for(entry, subject, held)));
    function(id, given)
}

/// Whether the expression under test must be `Boolean` where it stands, as
/// the rules say.
fn needs_boolean(context: Context) -> bool {
    Rule::ALL
        .into_iter()
        .any(|rule| rule_needs_boolean_end(rule, context))
}

/// The dtype a join key is cast to, where the expression goes on from an entry in a join key: the
/// dtype of the other table's key, which the sample tables give as `key`.
const KEY: DataType = DataType::Int64;

/// What follows the expression under test where the expression goes on from it, so that the context
/// does not refuse it for how it ends: a test for a value where a `Boolean` is required, which any
/// dtype can be given.
fn continued_subject(
    context: Context,
    subject: Expr,
    aggregated: bool,
) -> Result<Expr, BuildError> {
    let tested = if needs_boolean(context) {
        method(entry("Expr.is_not_null"), subject, Vec::new())?
    } else {
        subject
    };
    // What gives a count of values that the data or the arguments decide goes on to a scalar: the
    // count of its values or whether all of them are. No context takes the count itself, so what
    // is measured is whether the method may stand in the context at all. A predicate of a `having`
    // is a scalar for each group, whatever the group gives. The key of a window is not a
    // predicate, and is no aggregate: a window groups by the rows of its group, which an aggregate
    // is not.
    let aggregated = aggregated
        || (context.outer() == Outer::Having
            && !matches!(
                context.nested(),
                Some(Nested::PartitionBy | Nested::OrderBy)
            ));
    match (aggregated, needs_boolean(context)) {
        (false, _) => Ok(tested),
        (true, true) => method(entry("Expr.all"), tested, Vec::new()),
        (true, false) => method(entry("Expr.len"), tested, Vec::new()),
    }
}

/// What follows the whole expression that stands at a position of a step, where the expression goes
/// on from the entry under test: a cast to the key's dtype in a join key, which the catalogue has
/// no entry for yet, and the first value of a group in a pivot's aggregate.
fn continued_held(outer: Outer, held: Expr) -> Result<Expr, BuildError> {
    match outer {
        Outer::JoinLeft | Outer::JoinRight => Ok(held.cast(KEY)),
        Outer::PivotAggregate => method(entry("Expr.first"), held, Vec::new()),
        // One value per group, which a Boolean test of it is, so that what the predicate is made
        // of is measured and not how it ends.
        Outer::Having => method(
            entry("Expr.all"),
            method(entry("Expr.is_not_null"), held, Vec::new())?,
            Vec::new(),
        ),
        Outer::Select | Outer::Filter | Outer::Sort | Outer::GroupKey | Outer::Aggregate => {
            Ok(held)
        }
    }
}

const fn scope_of(outer: Outer) -> Scope {
    match outer {
        Outer::JoinRight => OTHER,
        Outer::PivotAggregate => GROUP,
        _ => LEFT,
    }
}

/// `subject`, standing in `nested`, in the expression that holds it.
fn wrap(nested: Nested, subject: Expr, scope: Scope) -> Result<Expr, BuildError> {
    let base = if scope.group {
        element()
    } else {
        column(scope.boolean)
    };
    let over = entry("Expr.over");
    match nested {
        Nested::PartitionBy => method(
            over,
            base,
            vec![("partition_by", expressions(vec![subject]))],
        ),
        Nested::OrderBy => method(
            over,
            base,
            vec![
                ("partition_by", expressions(vec![scope.partition()])),
                ("order_by", expressions(vec![subject])),
            ],
        ),
        Nested::ConditionPredicate => conditional(subject, boolean(true), boolean(false)),
        Nested::ConditionValue => conditional(boolean(true), subject.clone(), subject),
    }
}

/// `when(predicate).then(then).otherwise(otherwise)`.
fn conditional(predicate: Expr, then: Expr, otherwise: Expr) -> Result<Expr, BuildError> {
    use dageist_polars::catalog::Build;
    let build = |id: &str, given: Vec<(&'static str, Argument)>| {
        let entry = entry(id);
        Arguments::for_entry(entry, given).map(|arguments| (builder_for(entry), arguments))
    };
    let (when, arguments) = build(
        "polars.when",
        vec![("predicates", expressions(vec![predicate]))],
    )?;
    let Build::Condition(when) = when else {
        panic!("polars.when starts a condition")
    };
    let state = when(&arguments)?;
    let (then_build, arguments) = build("When.then", vec![("statement", expression(then))])?;
    let Build::ConditionMethod(then_build) = then_build else {
        panic!("When.then continues a condition")
    };
    let state = then_build(state, &arguments)?;
    let (end, arguments) = build("Then.otherwise", vec![("statement", expression(otherwise))])?;
    let Build::ConditionEnd(end) = end else {
        panic!("Then.otherwise ends a condition")
    };
    end(state, &arguments)
}

/// The step of `outer` holding `held`, built on the sample tables.
fn step_in_context(
    outer: Outer,
    held: Expr,
    frames: &Frames,
    empty: bool,
) -> Result<LazyFrame, BuildError> {
    let left = frames.left(empty);
    let other = || Argument::Table(frames.other(empty));
    match outer {
        Outer::Select => step(
            "LazyFrame.select",
            left,
            vec![("exprs", expressions(vec![held]))],
        ),
        Outer::Filter => step(
            "LazyFrame.filter",
            left,
            vec![("predicates", expressions(vec![held]))],
        ),
        Outer::Sort => step(
            "LazyFrame.sort",
            left,
            vec![("by", expressions(vec![held]))],
        ),
        Outer::JoinLeft => step(
            "LazyFrame.join",
            left,
            vec![
                ("other", other()),
                ("left_on", expressions(vec![held])),
                ("right_on", expressions(vec![column("key")])),
            ],
        ),
        Outer::JoinRight => step(
            "LazyFrame.join",
            left,
            vec![
                ("other", other()),
                ("left_on", expressions(vec![column("key")])),
                ("right_on", expressions(vec![held])),
            ],
        ),
        Outer::GroupKey => grouped(
            left,
            vec![("by", expressions(vec![held]))],
            Vec::new(),
            ("LazyGroupBy.agg", Vec::new()),
        ),
        Outer::Aggregate => grouped(
            left,
            vec![("by", expressions(vec![column("k")]))],
            Vec::new(),
            ("LazyGroupBy.agg", vec![("aggs", expressions(vec![held]))]),
        ),
        Outer::Having => grouped(
            left,
            vec![("by", expressions(vec![column("k")]))],
            vec![(
                "LazyGroupBy.having",
                vec![("predicates", expressions(vec![held]))],
            )],
            ("LazyGroupBy.agg", Vec::new()),
        ),
        Outer::PivotAggregate => step(
            "LazyFrame.pivot",
            left,
            vec![
                ("on", Argument::Columns(vec!["h".to_owned()])),
                ("on_columns", Argument::Table(frames.on_h.clone().lazy())),
                ("index", Argument::Columns(vec!["k".to_owned()])),
                ("values", Argument::Columns(vec!["a".to_owned()])),
                ("aggregate_function", expression(held)),
            ],
        ),
    }
}

/// Builds the expression under test in a scope, owned.
type Maker = Box<dyn Fn(Scope) -> Result<Expr, BuildError> + Sync>;

/// Builds the expression under test in a scope.
type Subject<'a> = &'a (dyn Fn(Scope) -> Result<Expr, BuildError> + Sync);

/// The query plan of the expression `subject` standing in `context`, with the expression ending at
/// it, or going on from it.
fn context_plan(
    context: Context,
    expression_end: ExpressionEnd,
    subject: Subject<'_>,
    aggregated: bool,
    frames: &Frames,
    empty: bool,
) -> Result<LazyFrame, BuildError> {
    let scope = scope_of(context.outer());
    let mut held = subject(scope)?;
    if expression_end == ExpressionEnd::Continues {
        held = continued_subject(context, held, aggregated)?;
    }
    if let Some(nested) = context.nested() {
        held = wrap(nested, held, scope)?;
    }
    if expression_end == ExpressionEnd::Continues {
        held = continued_held(context.outer(), held)?;
    }
    step_in_context(context.outer(), held, frames, empty)
}

/// Whether a key of the dtype cannot be cast to the dtype of the other table's key, as a `List`, an
/// `Array`, a `Struct`, a `Binary`, a `Categorical` and an `Enum` are not numeric.
const fn cannot_be_cast_to_a_key(dtype: &DataType) -> bool {
    matches!(
        dtype,
        DataType::List(_)
            | DataType::Array(_, _)
            | DataType::Struct(_)
            | DataType::Binary
            | DataType::Categorical(..)
            | DataType::Enum(..)
    )
}

/// The dtype the expression that stands at `context` has, which a join key
/// must be matched by.
fn held_dtype(context: Context, subject: Subject<'_>, probe: &Frames) -> DataType {
    let build = || -> Result<DataType, BuildError> {
        // The key reads the columns of the table it stands in: the other table's where it is the
        // right key, which a struct of columns names its fields after.
        let scope = scope_of(context.outer());
        let mut held = subject(scope)?;
        if let Some(nested) = context.nested() {
            held = wrap(nested, held, scope)?;
        }
        let table = if context.outer() == Outer::JoinRight {
            probe.other(false)
        } else {
            probe.left(false)
        };
        let mut frame = step(
            "LazyFrame.select",
            table,
            vec![("exprs", expressions(vec![held]))],
        )?;
        let schema = frame
            .collect_schema()
            .map_err(|error| BuildError::Rejected(EngineError::backend(error)))?;
        let mut columns = schema.iter();
        Ok(columns
            .next()
            .map_or(DataType::Int64, |(_, dtype)| dtype.clone()))
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(build))
        .ok()
        .and_then(Result::ok)
        .unwrap_or(DataType::Int64)
}

// ---------------------------------------------------------------------------
// The context table

/// The lines of the option table, by what they measured, which the context table reads to find
/// the dtype a form of an entry runs on.
struct OptionIndex {
    lines: HashMap<(&'static str, Option<Representative>, Vec<OptionValue>), Outcome>,
}

impl OptionIndex {
    fn new(lines: &[OptionLine]) -> Self {
        Self {
            lines: lines
                .iter()
                .map(|line| {
                    (
                        (line.entry, line.receiver, line.options.clone()),
                        line.outcome.clone(),
                    )
                })
                .collect(),
        }
    }
}

/// An option given in place of another parameter, and the word it is set to.
type Form = (&'static str, &'static str);

/// The forms of an entry that the context table measures apart, for each of them differs from the
/// entry measured with the parameter it takes the place of: Polars runs a fill by a strategy
/// that looks at other rows, such as `forward`, where a join's key must not, and a fill by a value
/// where it may.
fn forms(entry: &'static Entry) -> Vec<Form> {
    let mut forms = Vec::new();
    for parameter in entry.parameters() {
        if parameter.in_place_of().is_none() {
            continue;
        }
        // A dtype given in place of another parameter is no form of its own: `reinterpret` is
        // elementwise whatever it is given, so `signed` and `dtype` stand alike in every context
        // and the plain cell stands for the dtype form. The grid of the contexts holds that claim.
        // So is an expression given in place of another: `sample`'s `fraction` stands for its `n`,
        // both are counted and a context does not read one differently. The grid of the contexts
        // holds that claim.
        if parameter.kind() == Kind::Dtype || matches!(parameter.kind(), Kind::Expression(_)) {
            continue;
        }
        let Kind::Choice(words) = parameter.kind() else {
            panic!(
                "{} {} is given in place of another parameter and is no choice",
                entry.id().as_str(),
                parameter.name()
            );
        };
        forms.extend(words.iter().map(|word| (parameter.name(), *word)));
    }
    forms
}

/// The receivers a form of `entry` is measured on in a context: those the option table allows
/// the form on, `Int64` before the others, with what it gives on each.
fn form_candidates_of(entry: &'static Entry, form: Form, options: &OptionIndex) -> Vec<Candidate> {
    let order = std::iter::once(Representative::Int64).chain(
        Representative::MEASURED
            .into_iter()
            .filter(|dtype| *dtype != Representative::Int64),
    );
    order
        .into_iter()
        .filter_map(|receiver| {
            let key = (
                entry.id().as_str(),
                Some(receiver),
                vec![(form.0, form.1.to_owned())],
            );
            match options.lines.get(&key) {
                Some(Outcome::Allowed(produces)) => Some(Candidate {
                    receiver,
                    arguments: Vec::new(),
                    produces: produces.clone(),
                }),
                _ => None,
            }
        })
        .collect()
}

/// Whether Polars drops a value from what the entry follows when it holds a null, so that the
/// column has fewer values than the table has rows: `drop_nulls` and `drop_nans`. The tables
/// measure the entry in a context on a column that holds none, which they drop nothing from:
/// how many rows a column has is for the rows to say, and a column that holds a null in a step
/// whose other values are as long as the table is refused by Polars for its lengths.
fn drops_values(entry: &Entry) -> bool {
    matches!(entry.id().as_str(), "Expr.drop_nulls" | "Expr.drop_nans")
}

/// The column of the sample that has no null in it and is of the dtype `class`, if it has one: `u`
/// holds integers and `f` and its twin on the other table booleans.
fn without_nulls(scope: Scope, class: Representative) -> Option<&'static str> {
    match class {
        Representative::Int64 => Some("u"),
        Representative::Boolean => Some(scope.boolean),
        _ => None,
    }
}

fn context_lines(
    index: &DtypeIndex,
    options: &OptionIndex,
    counts: &[CountLine],
) -> Vec<ContextLine> {
    let counts: HashMap<(Context, ResultLength), Outcome> = counts
        .iter()
        .map(|line| ((line.context, line.result_length), line.outcome.clone()))
        .collect();
    let mut jobs = Vec::new();
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies().stands_in_an_expression())
        .filter(|entry| {
            dageist_catalog::allowed::table::stands_as(entry.id().as_str()) == entry.id().as_str()
        })
    {
        let forms = if entry.applies() == Applies::Expression {
            forms(entry)
        } else {
            Vec::new()
        };
        for context in Context::all() {
            for expression_end in ExpressionEnd::ALL {
                jobs.push((entry, None, context, expression_end));
                for form in &forms {
                    jobs.push((entry, Some(*form), context, expression_end));
                }
            }
        }
    }
    let candidates: HashMap<&'static str, Vec<Candidate>> = dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Expression)
        .map(|entry| (entry.id().as_str(), index.candidates(entry)))
        .collect();
    let form_candidates: HashMap<(&'static str, Form), Vec<Candidate>> = dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Expression)
        .flat_map(|entry| {
            forms(entry).into_iter().map(|form| {
                (
                    (entry.id().as_str(), form),
                    form_candidates_of(entry, form, options),
                )
            })
        })
        .collect();
    in_parallel(&jobs, |(entry, form, context, expression_end)| {
        context_line(
            entry,
            *form,
            *context,
            *expression_end,
            &candidates,
            &form_candidates,
            &counts,
        )
    })
}

/// The candidate of `interpolate` where the expression ends and the context needs a `Boolean`: a
/// `Boolean` receiver by the method `nearest`, which keeps it. The method that the dtype table
/// measures, `linear`, gives no `Boolean`: its schema says `Float64` of a `Boolean` and of an
/// integer, and every other dtype keeps itself.
fn nearest_boolean(id: &str, context: Context, expression_end: ExpressionEnd) -> Option<Candidate> {
    (id == "Expr.interpolate" && expression_end == ExpressionEnd::Ends && needs_boolean(context))
        .then_some(Candidate {
            receiver: Representative::Boolean,
            arguments: Vec::new(),
            produces: Some(Produces {
                result: ResultDtype::of_class(Representative::Boolean),
                result_length: ResultLength::FrameLength,
            }),
        })
}

fn context_line(
    entry: &'static Entry,
    form: Option<Form>,
    context: Context,
    expression_end: ExpressionEnd,
    candidates: &HashMap<&'static str, Vec<Candidate>>,
    form_candidates: &HashMap<(&'static str, Form), Vec<Candidate>>,
    counts: &HashMap<(Context, ResultLength), Outcome>,
) -> ContextLine {
    let id = entry.id().as_str();
    let form_words: Vec<(&str, &str)> = form.into_iter().collect();
    // A method that gives a count of values that the data or the arguments decide stands in a
    // context when what it goes on to, a scalar, may. The three rows of a sample cannot measure
    // the count itself, which the table of counts does.
    let counted = matches!(entry.applies(), Applies::Expression | Applies::Function)
        && declared_counted(entry, &form_words);
    let rules = governing(id, context);
    let form_options: Vec<OptionValue> = form
        .into_iter()
        .map(|(name, word)| (name, word.to_owned()))
        .collect();
    let (candidate, subject): (Option<Candidate>, Maker) = match entry.applies() {
        Applies::Expression => {
            let all = match form {
                Some(form) => &form_candidates[&(id, form)],
                None => &candidates[id],
            };
            // Where the expression ends, a context that needs a `Boolean` is given a method that
            // gives one. Where it goes on, a test for a value follows, so the method that fits best
            // is measured.
            let nearest = nearest_boolean(id, context, expression_end);
            let chosen = if let Some(candidate) = &nearest {
                Some(candidate)
            } else if expression_end == ExpressionEnd::Ends && needs_boolean(context) {
                all.iter()
                    .find(|candidate| {
                        candidate.produces.as_ref().is_some_and(|produces| {
                            produces.result.class() == Some(Representative::Boolean)
                        })
                    })
                    .or_else(|| all.first())
            } else {
                all.first()
            };
            let Some(chosen) = chosen.cloned() else {
                return ContextLine {
                    entry: id,
                    form: form_options,
                    context,
                    expression_end,
                    receiver: None,
                    argument: None,
                    rules,
                    outcome: Outcome::Refused(Reason {
                        stage: Stage::SchemaResolution,
                        text: "no dtype of the dtype table fits".to_owned(),
                    }),
                };
            };
            let for_subject = chosen.clone();
            let mut given: Vec<(&'static str, Argument)> = form
                .into_iter()
                .map(|(name, word)| (name, Argument::Choice(word.to_owned())))
                .collect();
            if nearest.is_some() {
                given.push(("method", Argument::Choice("nearest".to_owned())));
            }
            // `json_decode` gives the dtype it is given, whatever it follows: where the
            // expression ends and the context needs a `Boolean`, it is given that dtype, as no
            // receiver of the dtype table gives it one.
            if id == "Expr.str.json_decode"
                && expression_end == ExpressionEnd::Ends
                && needs_boolean(context)
            {
                given.push(("dtype", Argument::Dtype(DataType::Boolean)));
            }
            (
                Some(chosen),
                Box::new(move |scope| {
                    let receiver = without_nulls(scope, for_subject.receiver)
                        .filter(|_| drops_values(entry) && !scope.group);
                    let scope = match receiver {
                        Some(receiver) => Scope { receiver, ..scope },
                        None => scope,
                    };
                    let scope = Scope {
                        literals: LITERAL_IN_CONTEXTS.iter().any(|(owner, _)| *owner == id),
                        ..scope
                    };
                    method_on(entry, &for_subject, scope, given.clone())
                }),
            )
        }
        Applies::Function => (
            None,
            Box::new(move |scope| match id {
                "polars.col" if expression_end == ExpressionEnd::Ends && needs_boolean(context) => {
                    Ok(column(scope.boolean))
                }
                "polars.col" => Ok(column(scope.receiver)),
                "polars.lit" if expression_end == ExpressionEnd::Ends && needs_boolean(context) => {
                    Ok(boolean(true))
                }
                "polars.lit" => Ok(integer(1)),
                "polars.element" => Ok(element()),
                // Outside a struct body, where no table measures it: the rule of `field` governs.
                "polars.field" => function(
                    id,
                    vec![(
                        "name",
                        Argument::Many(vec![Argument::Field("x".to_owned())]),
                    )],
                ),
                // A function that makes a `Datetime` is measured on the column, or the values of a
                // group, that its subject is given, beside the parts that complete it.
                "polars.date" | "polars.datetime" => function(
                    id,
                    vec![
                        ("year", expression(integer(2026))),
                        ("month", expression(integer(1))),
                        ("day", expression(scope.root())),
                    ],
                ),
                "polars.time" => function(id, vec![("hour", expression(scope.root()))]),
                "polars.duration" => function(id, vec![("days", expression(scope.root()))]),
                "polars.from_epoch" => function(id, vec![("column", expression(scope.root()))]),
                // A struct of the column, or of the values of a group, which names its one field,
                // and the running sums of it, which are one.
                "polars.struct"
                | "polars.cum_sum_horizontal"
                | "polars.all_horizontal"
                | "polars.any_horizontal"
                | "polars.max_horizontal"
                | "polars.mean_horizontal"
                | "polars.min_horizontal"
                | "polars.sum_horizontal" => {
                    function(id, vec![("exprs", expressions(vec![scope.root()]))])
                }
                // A function that takes a first expression of its own, of the column.
                "polars.coalesce" | "polars.concat_str" | "polars.concat_list" | "polars.list"
                | "polars.concat_arr" | "polars.arg_sort_by" => {
                    function(id, vec![("exprs", expression(scope.root()))])
                }
                // A string formatted of the column, from a template of one placeholder.
                "polars.format" => function(
                    id,
                    vec![
                        ("f_string", Argument::String("{}".to_owned())),
                        ("args", expressions(vec![scope.root()])),
                    ],
                ),
                // The indices where a condition holds, which stands where a count may: the
                // condition is whether the column, or the values of a group, hold a value.
                "polars.arg_where" => function(
                    id,
                    vec![("condition", expression(scope.root().is_not_null()))],
                ),
                // The number of rows, which takes nothing.
                "polars.len" => function(id, Vec::new()),
                // The index of each row, and the columns of the table that an index picks: the
                // first is the column the receiver stands in, the last the integers of the key.
                "polars.row_index" | "polars.first" | "polars.last" => function(id, Vec::new()),
                "polars.nth" => function(
                    id,
                    vec![("indices", Argument::Many(vec![Argument::Integer(0)]))],
                ),
                // Two expressions that a function reads together, the column or the values of a
                // group twice, and the window of two values of a rolling one.
                // The days between two dates, which the column, or the values of a group, are cast
                // to.
                "polars.business_day_count" => {
                    let dates = || {
                        method(
                            super::build::entry("Expr.cast"),
                            scope.root(),
                            vec![("dtype", Argument::Dtype(DataType::Date))],
                        )
                    };
                    function(
                        id,
                        vec![
                            ("start", expression(dates()?)),
                            ("end", expression(dates()?)),
                        ],
                    )
                }
                "polars.arctan2" => function(
                    id,
                    vec![
                        ("y", expression(scope.root())),
                        ("x", expression(scope.root())),
                    ],
                ),
                "polars.corr" | "polars.cov" => function(
                    id,
                    vec![
                        ("a", expression(scope.root())),
                        ("b", expression(scope.root())),
                    ],
                ),
                "polars.rolling_corr" | "polars.rolling_cov" => function(
                    id,
                    vec![
                        ("a", expression(scope.root())),
                        ("b", expression(scope.root())),
                        ("window_size", Argument::Integer(2)),
                    ],
                ),
                // A range or a repeat gives a count, which a context takes where what it goes on
                // to, a scalar, may. It is measured with literal arguments, and one value of the
                // dtype of a bound where the dtype is one of the bounds.
                "polars.int_range" => function(
                    id,
                    vec![
                        ("start", expression(integer(0))),
                        ("end", expression(integer(2))),
                    ],
                ),
                // The days between the dates that the column, or the values of a group, are
                // cast to.
                "polars.date_diff" => {
                    let dates = || {
                        method(
                            super::build::entry("Expr.cast"),
                            scope.root(),
                            vec![("dtype", Argument::Dtype(DataType::Date))],
                        )
                    };
                    function(
                        id,
                        vec![
                            ("start", expression(dates()?)),
                            ("end", expression(dates()?)),
                            ("unit", Argument::Choice("day".to_owned())),
                        ],
                    )
                }
                "polars.date_range" => function(
                    id,
                    vec![
                        ("start", expression(one_of(&DataType::Date)?)),
                        ("end", expression(one_of(&DataType::Date)?)),
                    ],
                ),
                "polars.datetime_range" => function(
                    id,
                    vec![
                        (
                            "start",
                            expression(one_of(&polars_example_dtype(Representative::Datetime))?),
                        ),
                        (
                            "end",
                            expression(one_of(&polars_example_dtype(Representative::Datetime))?),
                        ),
                    ],
                ),
                "polars.time_range" => function(
                    id,
                    vec![
                        ("start", expression(one_of(&DataType::Time)?)),
                        ("end", expression(one_of(&DataType::Time)?)),
                    ],
                ),
                "polars.linear_space" => function(
                    id,
                    vec![
                        ("start", expression(integer(0))),
                        ("end", expression(integer(1))),
                        ("num_samples", expression(integer(3))),
                    ],
                ),
                "polars.repeat" => function(
                    id,
                    vec![
                        ("value", expression(integer(1))),
                        ("n", expression(integer(3))),
                    ],
                ),
                // A range for each row is made of the values of the column, or of the values of a
                // group, so that it gives a list for each row.
                "polars.int_ranges" => function(
                    id,
                    vec![
                        ("start", expression(integer(0))),
                        ("end", expression(scope.root())),
                    ],
                ),
                "polars.date_ranges" | "polars.datetime_ranges" | "polars.time_ranges" => {
                    let dtype = match id {
                        "polars.date_ranges" => DataType::Date,
                        "polars.datetime_ranges" => polars_example_dtype(Representative::Datetime),
                        _ => DataType::Time,
                    };
                    let bound = || {
                        method(
                            super::build::entry("Expr.cast"),
                            scope.root(),
                            vec![("dtype", Argument::Dtype(dtype.clone()))],
                        )
                    };
                    function(
                        id,
                        vec![
                            ("start", expression(bound()?)),
                            ("end", expression(bound()?)),
                        ],
                    )
                }
                "polars.linear_spaces" => function(
                    id,
                    vec![
                        ("start", expression(scope.root())),
                        ("end", expression(scope.root())),
                        ("num_samples", expression(integer(3))),
                    ],
                ),
                "polars.ones" | "polars.zeros" => function(id, vec![("n", expression(integer(3)))]),
                other => panic!("the generator does not know the function {other}"),
            }),
        ),
        Applies::Condition => (None, Box::new(move |_| condition_with(id))),
        Applies::Frame | Applies::Grouped | Applies::Reader | Applies::Writer => {
            unreachable!("steps, reader entries and writer entries do not stand in a context")
        }
    };
    let receiver = candidate.as_ref().map(|candidate| candidate.receiver);
    let argument = candidate
        .as_ref()
        .and_then(|candidate| candidate.arguments.first().map(|(_, dtype)| *dtype));
    let (receiver_dtype, argument_dtype) = (
        receiver.unwrap_or(Representative::Int64),
        argument.unwrap_or_else(|| receiver.unwrap_or(Representative::Int64)),
    );
    let probe = Frames::new(receiver_dtype, argument_dtype, &DataType::Int64).measuring(
        id,
        receiver_dtype,
        argument_dtype,
    );
    // Where the expression ends in a join key, the other table's key has the dtype the key has.
    // Where it goes on, the key is cast to the dtype of the other, which a list, an array, a
    // struct or a binary value cannot be: such a key is no integer, and the call is measured as the
    // end of the expression, with the other table's key the dtype the key has, as Polars joins on
    // one.
    let in_a_join_key = matches!(context.outer(), Outer::JoinLeft | Outer::JoinRight);
    let held = in_a_join_key.then(|| held_dtype(context, &*subject, &probe));
    let measured = match &held {
        Some(dtype)
            if expression_end == ExpressionEnd::Continues
                && !counted
                && cannot_be_cast_to_a_key(dtype) =>
        {
            ExpressionEnd::Ends
        }
        _ => expression_end,
    };
    let key = match &held {
        Some(dtype) if measured == ExpressionEnd::Ends => dtype.clone(),
        _ => KEY,
    };
    let frames = Frames::new(receiver_dtype, argument_dtype, &key).measuring(
        id,
        receiver_dtype,
        argument_dtype,
    );
    let plan = |frames: &Frames, empty: bool| {
        context_plan(context, measured, &*subject, counted, frames, empty)
    };
    let outcome = match (
        counted && expression_end == ExpressionEnd::Ends,
        counts.get(&(context, ResultLength::Counted)),
    ) {
        // Where an expression that ends is a count, the table of counts says what Polars does.
        (true, Some(Outcome::Refused(reason))) => Outcome::Refused(reason.clone()),
        (true, _) => Outcome::Allowed(
            candidate
                .as_ref()
                .and_then(|candidate| candidate.produces.clone()),
        ),
        (false, _) => match measure(&plan, &frames) {
            Err(reason) => Outcome::Refused(reason),
            Ok(_) => Outcome::Allowed(match (&candidate, entry.applies()) {
                (Some(candidate), _) => candidate.produces.clone(),
                // What a count gives is a count, whatever three rows say of it.
                (None, Applies::Function) if counted => {
                    standalone(&*subject, &frames).map(|produces| Produces {
                        result_length: ResultLength::Counted,
                        ..produces
                    })
                }
                (None, Applies::Function) => standalone(&*subject, &frames),
                (None, _) => None,
            }),
        },
    };
    ContextLine {
        entry: id,
        form: form_options,
        context,
        expression_end,
        receiver,
        argument,
        rules,
        outcome,
    }
}

/// What an expression gives on its own in a `select`, if it runs there.
fn standalone(subject: Subject<'_>, frames: &Frames) -> Option<Produces> {
    let plan = |frames: &Frames, empty: bool| {
        step(
            "LazyFrame.select",
            frames.left(empty),
            vec![("exprs", expressions(vec![subject(LEFT)?]))],
        )
    };
    let plan: Plan<'_> = &plan;
    measure(plan, frames)
        .ok()
        .and_then(|measured| measured.produces())
}

// ---------------------------------------------------------------------------
// The table of counts

/// The expression of the result length `shape`, of `Boolean`s where `boolean` says the context
/// needs them. It reads a column in the scope: the column, an aggregation of it, or its first two
/// values.
fn counted_subject(shape: ResultLength, boolean: bool, scope: Scope) -> Result<Expr, BuildError> {
    let values = match (boolean, scope.group) {
        (true, false) => column(scope.boolean),
        // The values of a group are of the column it reads, which a test of each makes `Boolean`.
        (true, true) => method(entry("Expr.is_not_null"), scope.root(), Vec::new())?,
        (false, _) => scope.root(),
    };
    match shape {
        ResultLength::FrameLength => Ok(values),
        ResultLength::Scalar => method(
            entry(if boolean { "Expr.all" } else { "Expr.sum" }),
            values,
            Vec::new(),
        ),
        ResultLength::Counted => method(
            entry("Expr.head"),
            values,
            vec![("n", expression(integer(2)))],
        ),
    }
}

fn count_lines() -> Vec<CountLine> {
    let jobs: Vec<(Context, ResultLength)> = Context::all()
        .into_iter()
        .flat_map(|context| {
            ResultLength::ALL
                .into_iter()
                .map(move |shape| (context, shape))
        })
        .collect();
    in_parallel(&jobs, |(context, shape)| count_line(*context, *shape))
}

/// What Polars does with an expression of the result length `shape` that ends in `context`. The
/// expression reads an integer column, or a `Boolean` one where the context needs it: the column,
/// an aggregation of it, or its first two values.
fn count_line(context: Context, shape: ResultLength) -> CountLine {
    let boolean = needs_boolean(context);
    let subject: Maker = Box::new(move |scope| counted_subject(shape, boolean, scope));
    let probe = Frames::new(
        Representative::Int64,
        Representative::Int64,
        &DataType::Int64,
    );
    // Where the expression ends in a join key, the other table's key has the dtype the key has.
    let in_a_join_key = matches!(context.outer(), Outer::JoinLeft | Outer::JoinRight);
    let key = if in_a_join_key {
        held_dtype(context, &*subject, &probe)
    } else {
        KEY
    };
    let frames = Frames::new(Representative::Int64, Representative::Int64, &key);
    let plan = |frames: &Frames, empty: bool| {
        context_plan(
            context,
            ExpressionEnd::Ends,
            &*subject,
            false,
            frames,
            empty,
        )
    };
    let outcome = match measure(&plan, &frames) {
        Ok(_) => Outcome::Allowed(None),
        Err(reason) => Outcome::Refused(reason),
    };
    CountLine {
        context,
        result_length: shape,
        outcome,
    }
}

// ---------------------------------------------------------------------------
// The option table

/// One option of an entry and the values it is given.
pub(super) struct OptionParameter {
    name: &'static str,
    values: Vec<(String, Argument)>,
    /// Whether every call needs it to mean anything, as a cast needs the dtype it gives.
    needed: bool,
    /// The word of the option that leaves the call as it is when it is not given.
    default: Option<String>,
    /// The parameter the option is given in place of.
    in_place_of: Option<&'static str>,
}

/// The classes of `classes` that a document can hold as a dtype, which a parameter of a dtype
/// takes as its words.
fn document_classes(classes: &[Representative]) -> Vec<Representative> {
    classes
        .iter()
        .copied()
        .filter(|class| {
            dageist_engine_contract::DocumentDtype::new(
                class.example_dtype(),
                TimeZonePolicy::Validate,
            )
            .is_ok()
        })
        .collect()
}

pub(super) fn option_parameters(entry: &'static Entry) -> Vec<OptionParameter> {
    // A Boolean that another parameter is given in place of is always given by a call, so it has no
    // word for not being given.
    let stood_in_for = |name: &str| {
        entry
            .parameters()
            .iter()
            .any(|parameter| parameter.in_place_of() == Some(name))
    };
    entry
        .parameters()
        .iter()
        .filter(|parameter| {
            !dageist_catalog::allowed::table::NOT_MEASURED
                .contains(&(entry.id().as_str(), parameter.name()))
        })
        // The dtype a method casts values to is measured by the cast, for what it accepts is
        // what a cast accepts.
        .filter(|parameter| parameter.casts().is_empty())
        .filter_map(|parameter| {
            let values = match parameter.kind() {
                Kind::Boolean => {
                    let mut values = vec![
                        ("true".to_owned(), Argument::Boolean(Some(true))),
                        ("false".to_owned(), Argument::Boolean(Some(false))),
                    ];
                    if parameter.default() == ParameterDefault::Python("None")
                        && !stood_in_for(parameter.name())
                    {
                        values.push(("unset".to_owned(), Argument::Boolean(None)));
                    }
                    values
                }
                Kind::Choice(words) => words
                    .iter()
                    .map(|word| ((*word).to_owned(), Argument::Choice((*word).to_owned())))
                    .collect(),
                // The dtype a call gives is a word of its own, which the class names.
                Kind::Dtype => document_classes(option_classes(entry.id().as_str()))
                    .into_iter()
                    .map(|class| {
                        (
                            class.name().to_owned(),
                            Argument::Dtype(polars_example_dtype(class)),
                        )
                    })
                    .collect(),
                _ => return None,
            };
            Some(OptionParameter {
                name: parameter.name(),
                values,
                needed: parameter.kind() == Kind::Dtype
                    && parameter.default() == ParameterDefault::Required,
                default: default_word(parameter),
                in_place_of: parameter.in_place_of(),
            })
        })
        .collect()
}

/// One set of options, each by the parameter, the word the table writes and the argument.
pub(super) type OptionSet = Vec<(&'static str, String, Argument)>;

/// The sets of options to run: every value of the option when an entry has
/// one, every pair of values of two options when it has more, except two of which one is given in
/// place of the other, which are each a set of their own. An option that a call needs, as a
/// cast needs its dtype, is in every set, alone and with each value that is not the default of
/// each of the other options.
pub(super) fn option_sets(parameters: &[OptionParameter]) -> Vec<OptionSet> {
    let single = |parameter: &OptionParameter| -> Vec<OptionSet> {
        parameter
            .values
            .iter()
            .map(|(text, argument)| vec![(parameter.name, text.clone(), argument.clone())])
            .collect()
    };
    let (needed, others): (Vec<_>, Vec<_>) =
        parameters.iter().partition(|parameter| parameter.needed);
    if let [needed] = needed.as_slice() {
        let with = |first: &OptionSet, other: Option<(&OptionParameter, &(String, Argument))>| {
            let mut set = first.clone();
            if let Some((parameter, (text, argument))) = other {
                set.push((parameter.name, text.clone(), argument.clone()));
            }
            set
        };
        let mut sets = Vec::new();
        for first in single(needed) {
            sets.push(with(&first, None));
            for other in &others {
                for value in &other.values {
                    if other.default.as_deref() != Some(value.0.as_str()) {
                        sets.push(with(&first, Some((other, value))));
                    }
                }
            }
        }
        return sets;
    }
    if let [only] = parameters {
        return single(only);
    }
    let mut sets = Vec::new();
    // An option given in place of another is a line of its own for each value, not paired with
    // it, as Python takes one of the two.
    let related = |first: &OptionParameter, second: &OptionParameter| {
        first.in_place_of == Some(second.name) || second.in_place_of == Some(first.name)
    };
    for parameter in parameters {
        if parameters.iter().any(|other| related(parameter, other)) {
            sets.extend(single(parameter));
        }
    }
    for (at, first) in parameters.iter().enumerate() {
        for second in &parameters[at + 1..] {
            if related(first, second) {
                continue;
            }
            for (first_text, first_value) in &first.values {
                for (second_text, second_value) in &second.values {
                    sets.push(vec![
                        (first.name, first_text.clone(), first_value.clone()),
                        (second.name, second_text.clone(), second_value.clone()),
                    ]);
                }
            }
        }
    }
    sets
}

/// A step with what it needs besides its options to run on the sample
/// tables, and the options.
fn option_step(
    id: &str,
    frames: &Frames,
    empty: bool,
    options: Vec<(&'static str, Argument)>,
) -> Result<LazyFrame, BuildError> {
    // A window grouping is given the sorted column `u` as its index and windows of two of its
    // values, and finished by an aggregation of nothing, which gives the index.
    if matches!(id, "LazyFrame.rolling" | "LazyFrame.group_by_dynamic") {
        let length = if id == "LazyFrame.rolling" {
            "period"
        } else {
            "every"
        };
        let mut given = vec![
            ("index_column", Argument::Columns(vec!["u".to_owned()])),
            (length, Argument::Duration("2i".to_owned())),
        ];
        given.extend(options);
        return grouped_by(
            id,
            frames.left(empty),
            given,
            Vec::new(),
            ("LazyGroupBy.agg", Vec::new()),
        );
    }
    // A group by is given the key it needs and finished by an aggregation of nothing, which gives
    // the keys.
    if id == "LazyFrame.group_by" {
        let mut given = vec![("by", expressions(vec![column("a")]))];
        given.extend(options);
        return grouped(
            frames.left(empty),
            given,
            Vec::new(),
            ("LazyGroupBy.agg", Vec::new()),
        );
    }
    let mut given = match id {
        "LazyFrame.join" => vec![
            ("other", Argument::Table(frames.other(empty))),
            ("on", expressions(vec![column("u")])),
        ],
        // A predicate reads a column of each table: `u` is in both, so that of the other table is
        // `u_right`.
        "LazyFrame.join_where" => vec![
            ("other", Argument::Table(frames.other(empty))),
            (
                "predicates",
                expressions(vec![column("u").lt(column("u_right"))]),
            ),
        ],
        // An asof join matches by a key that is sorted in both tables, which `u` is.
        "LazyFrame.join_asof" => vec![
            ("other", Argument::Table(frames.other(empty))),
            ("on", Argument::Expression(column("u"))),
        ],
        // A merge takes a table of the same schema as the one it starts from, and a key that both
        // hold.
        "LazyFrame.merge_sorted" => vec![
            ("other", Argument::Table(frames.left(empty))),
            (
                "key",
                Argument::Many(vec![Argument::Columns(vec!["u".to_owned()])]),
            ),
        ],
        "LazyFrame.update" => vec![
            ("other", Argument::Table(frames.other(empty))),
            (
                "on",
                Argument::Many(vec![Argument::Columns(vec!["u".to_owned()])]),
            ),
        ],
        "LazyFrame.pivot" => vec![
            ("on", Argument::Columns(vec!["g".to_owned()])),
            ("on_columns", Argument::Table(frames.on_g.clone().lazy())),
            ("index", Argument::Columns(vec!["k".to_owned()])),
            ("values", Argument::Columns(vec!["a".to_owned()])),
        ],
        "LazyFrame.rename" => vec![(
            "mapping",
            Argument::Pairs(vec![(
                Argument::Columns(vec!["a".to_owned()]),
                Argument::String("renamed".to_owned()),
            )]),
        )],
        "LazyFrame.sort" => vec![("by", expressions(vec![column("a")]))],
        "LazyFrame.top_k" | "LazyFrame.bottom_k" => vec![
            ("k", Argument::Integer(2)),
            ("by", expressions(vec![column("a")])),
        ],
        // The share of a quantile is one float, which Polars reads for each column it computes a
        // quantile of.
        "LazyFrame.quantile" => vec![(
            "quantile",
            Argument::Expression(polars::prelude::lit(0.5_f64)),
        )],
        "LazyFrame.drop" => vec![(
            "columns",
            Argument::Many(vec![Argument::Columns(vec!["a".to_owned()])]),
        )],
        // A fill is given a numeric literal, which `matches_supertype` is read by, unless it is
        // given a strategy in its place, and a unique takes every column as its key.
        "LazyFrame.fill_null" if options.iter().any(|(name, _)| *name == "strategy") => Vec::new(),
        "LazyFrame.fill_null" => vec![("value", Argument::Expression(polars::prelude::lit(0_i64)))],
        "LazyFrame.unique" => Vec::new(),
        // A cast is given the pair of an integer column and a float dtype, and an explode a column
        // of lists, which the sample has none of: the column `a` imploded to one.
        "LazyFrame.cast" => vec![(
            "dtypes",
            Argument::Pairs(vec![(
                Argument::Columns(vec!["k".to_owned()]),
                Argument::Dtype(DataType::Float64),
            )]),
        )],
        "LazyFrame.explode" => vec![("columns", Argument::Columns(vec!["a".to_owned()]))],
        // A `concat` or a `union` is given the table that the form its `how` names takes: the table
        // itself below it, or side by side a table of one other column of as many rows.
        "polars.concat" | "polars.union" => vec![(
            "items",
            Argument::Many(vec![Argument::Table(put_beside(frames, empty, &options))]),
        )],
        // A match is given the columns and dtypes of the table as they are, which Polars gives
        // back whatever the options say: whether an option refuses a table is what its columns
        // and dtypes decide, which no option decides, and the grids hold it.
        "LazyFrame.match_to_schema" => vec![("schema", own_schema(frames.left(empty)))],
        // Polars does not check the claim, so any column of the table serves.
        "LazyFrame.set_sorted" => vec![("column", Argument::Columns(vec!["a".to_owned()]))],
        // A gather is given no index. Whether an index is out of bounds is what the rows decide,
        // and the option table is measured on a table with rows and on one with none, so an index
        // would be refused on the one and taken on the other, which no option decides: the option
        // is measured as Polars takes its words, and the grids hold what the indices do.
        "LazyFrame.gather" => vec![("indices", Argument::Many(Vec::new()))],
        other => panic!("teach the generator what {other} needs to run, as it has options"),
    };
    given.extend(options);
    let left = frames.left(empty);
    let left = if id == "LazyFrame.explode" {
        left.select([polars::prelude::col("a").implode(true)])
    } else {
        left
    };
    step(id, left, given)
}

/// The second table of a `concat` or a `union` given `options`: the columns of the table itself for
/// the forms that put rows below one another, for the horizontal forms a column of another name,
/// and for the align forms the other table, which has the columns `key` and `u` of the table.
fn put_beside(frames: &Frames, empty: bool, options: &[(&'static str, Argument)]) -> LazyFrame {
    let how = options.iter().find_map(|(name, argument)| match argument {
        Argument::Choice(word) if *name == "how" => Some(word.as_str()),
        _ => None,
    });
    match how {
        Some(word) if word.starts_with("horizontal") => frames
            .left(empty)
            .select([polars::prelude::col("u").alias("v")]),
        Some(word) if word.starts_with("align") => frames.other(empty),
        _ => frames.left(empty),
    }
}

/// The columns of `frame` and their dtypes, as the `schema` of a `match_to_schema` holds them.
fn own_schema(mut frame: LazyFrame) -> Argument {
    let schema = frame.collect_schema().expect("the sample has a schema");
    Argument::Pairs(
        schema
            .iter()
            .map(|(name, dtype)| {
                (
                    Argument::Columns(vec![name.to_string()]),
                    Argument::Dtype(dtype.clone()),
                )
            })
            .collect(),
    )
}

/// The candidate of `entry` that follows `receiver` for the option table: the one the dtype table
/// says runs there, and otherwise one whose arguments are of the receiver's own dtype, for the
/// option table measures a method on every dtype, whether or not it runs there without options.
pub(super) fn option_candidate(
    entry: &'static Entry,
    receiver: Representative,
    index: &DtypeIndex,
) -> Candidate {
    index
        .candidates(entry)
        .into_iter()
        .find(|candidate| candidate.receiver == receiver)
        .unwrap_or_else(|| Candidate {
            receiver,
            arguments: expression_parameters(entry)
                .into_iter()
                .filter(|parameter| parameter.is_needed())
                .map(|parameter| (parameter.name(), receiver))
                .collect(),
            produces: None,
        })
}

pub(super) fn option_line(
    entry: &'static Entry,
    set: &[(&'static str, String, Argument)],
    candidate: Option<&Candidate>,
) -> OptionLine {
    let id = entry.id().as_str();
    let receiver = candidate.map(|candidate| candidate.receiver);
    // What the call is given where it stands: the candidate's arguments, or the receiver's own
    // dtype for each that must be given, which the option table measures a method on without a
    // candidate.
    let mut given: Vec<(&str, Representative)> = match candidate {
        Some(candidate) => candidate.arguments.clone(),
        None => Vec::new(),
    };
    // A function is measured on each dtype of its subject, which is the value it is given.
    if let (Some(subject), Some(receiver)) = (subject_of(entry), receiver)
        && given.is_empty()
    {
        given.push((subject, receiver));
    }
    if let Some(outcome) = refused_by_a_rule(id, receiver, &given) {
        return OptionLine {
            entry: id,
            receiver,
            options: set
                .iter()
                .map(|(name, text, _)| (*name, text.clone()))
                .collect(),
            outcome,
        };
    }
    // What Python refuses of the options before it asks Polars, as the dtype `strptime` is given,
    // is never asked of Polars, and the line says what the rule does.
    let words: Vec<(&str, &str)> = set
        .iter()
        .map(|(name, text, _)| (*name, text.as_str()))
        .collect();
    if let Some((rule, said)) = forbids_conversion(id, &[], &[], &[], &words, &[], None) {
        return OptionLine {
            entry: id,
            receiver,
            options: set
                .iter()
                .map(|(name, text, _)| (*name, text.clone()))
                .collect(),
            outcome: Outcome::Refused(Reason {
                stage: Stage::SchemaResolution,
                text: format!("{}{TABLE_NAME_BEFORE_CLAUSE}{said}", rule.name()),
            }),
        };
    }
    let receiver_dtype = receiver.unwrap_or(Representative::Int64);
    let argument = candidate
        .and_then(|candidate| candidate.arguments.first().map(|(_, dtype)| *dtype))
        .unwrap_or(receiver_dtype);
    let frames = Frames::new(receiver_dtype, argument, &DataType::Int64).measuring(
        id,
        receiver_dtype,
        argument,
    );
    let chosen: Vec<(&'static str, Argument)> = set
        .iter()
        .map(|(name, _, argument)| (*name, argument.clone()))
        .collect();
    // What an option is given in place of is not given with it.
    let stood_in: Vec<&str> = entry
        .parameters()
        .iter()
        .filter(|parameter| chosen.iter().any(|(name, _)| *name == parameter.name()))
        .filter_map(|parameter| parameter.in_place_of())
        .collect();
    let candidate = candidate.map(|candidate| Candidate {
        arguments: candidate
            .arguments
            .iter()
            .filter(|(name, _)| !stood_in.contains(name))
            .copied()
            .collect(),
        ..candidate.clone()
    });
    let plan = |frames: &Frames, empty: bool| -> Result<LazyFrame, BuildError> {
        if let Some(candidate) = &candidate {
            let mut extra = chosen.clone();
            if id == "Expr.over" {
                extra.push(("order_by", expressions(vec![column("k")])));
            }
            let call = if entry.applies() == Applies::Function {
                function_on(entry, candidate.receiver, LEFT, extra)?
            } else {
                method_on(entry, candidate, LEFT, extra)?
            };
            step(
                "LazyFrame.select",
                frames.left(empty),
                vec![("exprs", expressions(vec![call]))],
            )
        } else {
            option_step(id, frames, empty, chosen.clone())
        }
    };
    let outcome = match measure(&plan, &frames) {
        Ok(measured) => settled(
            entry,
            &words,
            Outcome::Allowed(candidate.as_ref().and_then(|_| measured.produces())),
        ),
        Err(reason) => Outcome::Refused(reason),
    };
    let options: Vec<OptionValue> = set
        .iter()
        .map(|(name, text, _)| (*name, text.clone()))
        .collect();
    OptionLine {
        entry: id,
        receiver,
        options,
        outcome,
    }
}

fn option_lines(index: &DtypeIndex) -> Vec<OptionLine> {
    let mut jobs = Vec::new();
    for entry in dageist_catalog::entries().iter().filter(|entry| {
        matches!(entry.applies(), Applies::Expression | Applies::Frame) || has_dtype_lines(entry)
    }) {
        let parameters = option_parameters(entry);
        if parameters.is_empty() {
            continue;
        }
        let sets = option_sets(&parameters);
        // A method is measured on each dtype, for what an option allows depends on it, as the
        // strategy of a fill and the dtype of a cast do; a step follows none. A function that takes
        // expressions is measured on each dtype of its subject, as a count since the Unix epoch is
        // taken as a date for days and refused for a date in seconds.
        let candidates: Vec<Option<Candidate>> = if entry.applies() == Applies::Expression {
            option_receivers(entry.id().as_str())
                .into_iter()
                .map(|receiver| Some(option_candidate(entry, receiver, index)))
                .collect()
        } else if entry.applies() == Applies::Function {
            measured_classes(entry.id().as_str())
                .iter()
                .map(|receiver| {
                    Some(Candidate {
                        receiver: *receiver,
                        arguments: Vec::new(),
                        produces: None,
                    })
                })
                .collect()
        } else {
            vec![None]
        };
        for candidate in candidates {
            for set in &sets {
                jobs.push((entry, set.clone(), candidate.clone()));
            }
        }
    }
    in_parallel(&jobs, |(entry, set, candidate)| {
        option_line(entry, set, candidate.as_ref())
    })
}
