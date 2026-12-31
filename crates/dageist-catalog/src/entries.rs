//! The catalogue metadata, ordered by identifier so that [`super::entry`] can search it.
//!
//! Each entry names one Python-level Polars item and lists its parameters as Python's signature
//! in `api/polars/python.txt` does. A starred parameter (`*exprs`) has shape many and default
//! `()`. A double-starred parameter (`**named_exprs`) has kind pairs and default `{}`.

use crate::choices::{
    AMBIGUOUS, APPROX_QUANTILE_METHOD, ASOF_STRATEGY, BUILD_SIDE, BUSINESS_ROLL, CLOSED,
    COLUMN_NAMING, CONCAT_HOW, CORRELATION_METHOD, CSV_ENCODING, CSV_QUOTE_STYLE, DATE_DIFF_UNIT,
    ENDIANNESS, EPOCH_UNIT, ERROR_TIGHTNESS, EXTERNAL_COMPRESSION, EXTRA_COLUMNS, FILL_STRATEGY,
    HOW, INTERPOLATION, IPC_COMPRESSION, JOIN_WHERE_HOW, LABEL, MAINTAIN_ORDER, MAPPING_STRATEGY,
    MISSING_COLUMNS, NON_EXISTENT, NULL_BEHAVIOR, PARQUET_COMPRESSION, QUANTILE_METHOD,
    RANK_METHOD, ROLLING_RANK_METHOD, ROUND_MODE, SEARCH_SIDE, SIZE_UNIT, START_BY, TIME_UNIT,
    TRANSFER_ENCODING, UNICODE_FORM, UNIQUE_KEEP, UPCAST, UPDATE_HOW, VALIDATE,
};

use super::{
    AsManyAs, Body, BodyGives, Decay, Dtypes, DurationUse, Entry, EntryId, EntryKind, Family, Held,
    Kind, LaterForm, Laziness, LengthLimit, Parameter, ParameterDefault, Role, ScalarForm, Shape,
    UnreadDtype, ValueType, Variadic,
};

const ANY: &[Dtypes] = &[Dtypes::Any];
/// The kind of a reader's columns and dtypes, such as its `schema`.
const COLUMN_DTYPE_PAIRS: Kind = Kind::Pairs(&Kind::Column, &Kind::Dtype);

/// A dict of a string and a string, such as the key and the value of each entry of the metadata
/// of a Parquet file.
const STRING_PAIRS: Kind = Kind::Pairs(
    &Kind::Value(ValueType::String),
    &Kind::Value(ValueType::String),
);
/// The dtypes of which Polars' CSV reader reads no value.
const CSV_UNREAD: &[UnreadDtype] = &[
    UnreadDtype::Null,
    UnreadDtype::Duration,
    UnreadDtype::List,
    UnreadDtype::Binary,
];
const NDJSON_UNREAD: &[UnreadDtype] =
    &[UnreadDtype::TimeAtAnyDepth, UnreadDtype::DurationAtAnyDepth];
const INTEGER: &[Dtypes] = &[Dtypes::Integer];
const BOOLEAN: &[Dtypes] = &[Dtypes::Boolean];
const STRING: &[Dtypes] = &[Dtypes::String];
const BINARY: &[Dtypes] = &[Dtypes::Binary];
const LIST: &[Dtypes] = &[Dtypes::List];
const ARRAY: &[Dtypes] = &[Dtypes::Array];
const STRUCT: &[Dtypes] = &[Dtypes::Struct];

// What Polars accepts on the receiver, from the functions that run it: `cum_sum` adds
// numeric values, durations and (as counts of `True`) Booleans; `cum_max` orders anything with a
// numeric physical representation, strings, binary values and Booleans; `Date` and `Time` pass
// through `dt.date` and `dt.time` unchanged.
const CUM_SUM: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Boolean, Dtypes::Duration];
const CUM_MAX: &[Dtypes] = &[
    Dtypes::Numeric,
    Dtypes::Temporal,
    Dtypes::String,
    Dtypes::Binary,
    Dtypes::Boolean,
];
// What Polars orders, finds the least, the greatest and a quantile of, counts the distinct values
// of and compares by order: what `cum_max` orders, and a `Categorical` and an `Enum`, which
// `cum_max` refuses.
const ORDERED: &[Dtypes] = &[
    Dtypes::Numeric,
    Dtypes::Temporal,
    Dtypes::String,
    Dtypes::Binary,
    Dtypes::Categorical,
    Dtypes::Boolean,
];
// What `pct_change` takes: what `cum_max` orders but a binary value, which Polars casts to no
// float.
const PERCENTAGE: &[Dtypes] = &[
    Dtypes::Numeric,
    Dtypes::Temporal,
    Dtypes::String,
    Dtypes::Boolean,
];
// What Polars replaces the values of: every dtype it orders, and a list, an array and a struct,
// whose values it compares as a whole.
const REPLACEABLE: &[Dtypes] = &[
    Dtypes::Numeric,
    Dtypes::Temporal,
    Dtypes::String,
    Dtypes::Binary,
    Dtypes::Categorical,
    Dtypes::Boolean,
    Dtypes::List,
    Dtypes::Array,
    Dtypes::Struct,
];
const SUBTRACTABLE: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Temporal];
const DATE_PART: &[Dtypes] = &[Dtypes::Datetime, Dtypes::Date];
const TIME_PART: &[Dtypes] = &[Dtypes::Datetime, Dtypes::Time];
const DURATION: &[Dtypes] = &[Dtypes::Duration];
// What Polars takes a time unit of: a `Datetime` and a `Duration` are held in one, and changed to
// another by `cast_time_unit`.
// What Polars takes a time zone of: a `Datetime`, which it gives a time zone where it is naive,
// converts to another and, where it is time-zone-aware, reads the offsets of. A naive `Datetime` is
// refused the offsets.
const ZONED: &[Dtypes] = &[Dtypes::Datetime];
// The `Time` `combine` puts on a `Date` or a `Datetime`.
const TIME: &[Dtypes] = &[Dtypes::Time];
// What Polars formats as a string: `Datetime`, `Date`, `Time` and `Duration`.
const WRITABLE: &[Dtypes] = &[Dtypes::Temporal];
const HAS_A_UNIT: &[Dtypes] = &[Dtypes::Datetime, Dtypes::Duration];
// What Polars counts since the Unix epoch: a `Datetime`, and a numeric value or a `Boolean`, which
// it takes as the count of microseconds of a `Datetime`. `Time`, `Duration` and `String` it
// refuses.
const EPOCH_COUNTABLE: &[Dtypes] = &[
    Dtypes::Numeric,
    Dtypes::Boolean,
    Dtypes::Datetime,
    Dtypes::Date,
];

// What Polars accepts on the receiver of arithmetic and logic, from the functions that run
// them: a coarse group is claimed when Polars accepts it with some dtype of operand, and the
// tables of allowed combinations say which operands, and which members of the group, such as
// the unsigned integers for `neg`, Polars refuses.
//
// `+` adds numeric values, concatenates strings and binary values, counts Booleans, adds durations
// to each other and to dates and datetimes, and has no kernel for a `Time`; `*` and `/` take
// numeric values, Booleans and durations; `//` and `%` take numeric values and Booleans, and `**`
// numeric values; `neg` takes the signed numeric dtypes and durations, `abs` numeric values and
// durations.
const ADDABLE: &[Dtypes] = &[
    Dtypes::Numeric,
    Dtypes::String,
    Dtypes::Binary,
    Dtypes::Categorical,
    Dtypes::Boolean,
    Dtypes::Datetime,
    Dtypes::Date,
    Dtypes::Duration,
];
const SCALABLE: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Boolean, Dtypes::Duration];
const DIVISIBLE: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Boolean];
const NUMERIC: &[Dtypes] = &[Dtypes::Numeric];
// What Polars gives the least and the greatest value of a dtype of: the numeric and the temporal
// dtypes, and a `Categorical` and an `Enum`, whose bounds are of their codes.
const BOUNDED: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Temporal, Dtypes::Categorical];
const CATEGORICAL: &[Dtypes] = &[Dtypes::Categorical];
// What `cat.to` casts to the physical dtype of the categories and takes as codes: a numeric value,
// the number a temporal value is stored as and a `Boolean`. Polars takes a string too, which the
// rule of `cat.to` refuses.
const CAST_TO_CATEGORIES: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Temporal, Dtypes::Boolean];
const NUMERIC_OR_DURATION: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Duration];
// `and`, `or`, `xor` and `not` combine and negate Booleans, and the bits of integers.
const BITWISE: &[Dtypes] = &[Dtypes::Integer, Dtypes::Boolean];

// What Polars accepts on the receiver of the statistics, from the functions that run them: `mean`
// and `median` take numeric values, Booleans (the share of `True`), and `Datetime`, `Time` and
// `Duration`, whose mean is another of the same; `skew` and `kurtosis` cast what they follow to a
// float, so they take the same; `std`, `var`, `product`, `entropy` and `cum_prod` take numeric
// values and Booleans, and a quantile takes numeric values and the temporal dtypes but no Boolean.
// The tables of allowed combinations say which members of a group, such as a `Decimal`, Polars
// refuses.
const MEANABLE: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Boolean, Dtypes::Temporal];
// `MOMENTS` is for `skew` and `kurtosis`, the third and fourth standardized statistical moments.
const MOMENTS: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Boolean, Dtypes::Temporal];
const QUANTILE: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Temporal];

// What Polars accepts on the receiver of the nulls, checks and conversions, from the functions
// that run them: `is_nan`, `is_finite` and the like take numeric values, as does `fill_nan`, which
// is a condition on `is_not_nan`; `is_close` takes numeric values, and a `Date`, a `Time` or a
// `Duration`, a Boolean and a `Decimal` beside a numeric value; `is_between` orders what `cum_max`
// orders. The rest take every dtype, and the tables of allowed combinations say which a given
// argument or option, such as the dtype a cast gives or the strategy a fill takes, Polars refuses.
const CLOSE: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Temporal, Dtypes::Boolean];

// What Polars accepts on the receiver of the elementwise maths, from the functions that run it.
// Roots, logarithms, the exponential and `erf` take numeric values and Booleans and give a float:
// a `Float32` stays one, and every other dtype gives a `Float64`. The trigonometric functions take
// numeric values and give a float. `sign` and the roundings take numeric values and give the dtype
// they are given. `clip` also takes dates, times and durations. The tables of
// allowed combinations say which members of a group, such as a `Decimal` or the integers for the
// roundings, Polars refuses. Polars resolves a root of any dtype, to a `Float64` where its schema
// says the dtype it was given, which is no resolution: the tables refuse it, and so does the
// accepts check.
const NUMERIC_OR_BOOLEAN: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Boolean];
const CLIPPABLE: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Temporal];

// What Polars accepts on the receiver of the methods of the `str` namespace, from the functions
// that run them: `String`, and no other dtype, a `Null` included, except for `join`, which casts
// what it joins to `String` and refuses a dtype it cannot cast, as a list, an array or a duration.
// The tables of allowed combinations show which, and what each argument may be, for Polars casts
// some of them: a count of characters may be a float or a `Boolean`, and a prefix to test for may
// be numeric.
const JOINABLE: &[Dtypes] = &[
    Dtypes::Numeric,
    Dtypes::String,
    Dtypes::Binary,
    Dtypes::Categorical,
    Dtypes::Boolean,
    Dtypes::Datetime,
    Dtypes::Date,
    Dtypes::Time,
];

// What Polars accepts on the receiver of the rolling statistics, from the functions that run them:
// `rolling_sum` takes numeric values and the count of `True` of Booleans; `rolling_min` and
// `rolling_max` take the dtypes that are ordered; `rolling_mean`, `rolling_median`,
// `rolling_quantile` and `rolling_rank` take numeric values, Booleans and the temporal dtypes;
// `rolling_std` and `rolling_var` take numeric values and Booleans; `rolling_skew` and
// `rolling_kurtosis` take numeric values. The tables of allowed combinations say which members of
// a group, such as a `Decimal` or a duration, Polars refuses.
const ROLLING_SUM: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Boolean];
const ROLLING_EXTREME: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Boolean, Dtypes::Temporal];
// What `peak_max` and `peak_min` find the peaks of: what a rolling window finds the extremes of,
// and a `Categorical` and an `Enum`.
const PEAKED: &[Dtypes] = &[
    Dtypes::Numeric,
    Dtypes::Boolean,
    Dtypes::Temporal,
    Dtypes::Categorical,
];
const ROLLING_AVERAGE: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Boolean, Dtypes::Temporal];
/// The standard deviation and the variance of a window: Polars refuses a `Duration`, and for a
/// `Date`, a `Datetime` and a `Time` gives the dtype of what it follows at schema resolution and
/// floats at execution.
const ROLLING_DEVIATION: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Boolean];
// What Polars takes as the key of a time-based window: `Datetime` and `Date`, and the integers of
// 32 and 64 bits for a window of a count of rows. The tables say which.
const WINDOW_KEY: &[Dtypes] = &[Dtypes::Integer, Dtypes::Date, Dtypes::Datetime];

/// `window_size` of a rolling method of a count of values, which Python passes on as an unsigned
/// integer of the width of a pointer.
const WINDOW_SIZE: Parameter = required("window_size", Kind::Value(ValueType::Integer), Shape::One);

/// `weights` of a rolling method of a count of values: what each value of the window is multiplied
/// by. Python takes a list of floats, which no parameter kind holds. The parameter is thus in the
/// signature and not offered.
const WEIGHTS: Parameter = optional(
    "weights",
    Kind::Value(ValueType::Float),
    Shape::Many,
    "None",
)
.not_offered();

/// `min_samples` of a rolling method of a count of values: how many values of the window must be
/// given for it to give one, the size of the window where it is not set.
const MIN_SAMPLES: Parameter = optional(
    "min_samples",
    Kind::Value(ValueType::Integer),
    Shape::One,
    "None",
)
.keyword_only();

/// `min_samples` of a time-based rolling method, which is a count of values that is set.
const fn min_samples_by(default: &'static str) -> Parameter {
    optional(
        "min_samples",
        Kind::Value(ValueType::Integer),
        Shape::One,
        default,
    )
    .keyword_only()
}

/// `min_samples` of `cumulative_eval`: how many values that are not null a prefix must hold for the
/// body to be evaluated on it.
const PREFIX_MIN_SAMPLES: Parameter = optional(
    "min_samples",
    Kind::Value(ValueType::Integer),
    Shape::One,
    "1",
)
.keyword_only();

/// `center` of a rolling method of a count of values: whether a result is written at the middle of
/// its window and not at its end.
const CENTER: Parameter = boolean("center", "False").keyword_only();

/// `by` of a time-based rolling method: the column the window follows. Polars refuses a
/// key of other numbers of values than the values it follows, one value beside many included.
const ROLLING_KEY: Parameter = required("by", Kind::Expression(WINDOW_KEY), Shape::One)
    .not_broadcasting()
    .given_exactly_as_many_as_the_receiver();

/// What Polars takes as the key of `interpolate_by`: the integer and float dtypes of 32 and 64
/// bits, `Date` and `Datetime`. The tables say which.
const INTERPOLATION_DTYPES: &[Dtypes] = &[Dtypes::Numeric, Dtypes::Date, Dtypes::Datetime];

/// `by` of `interpolate_by`: the key the nulls are filled by. Polars refuses a key of other numbers
/// of values than the values it follows, one value beside many included.
const INTERPOLATION_KEY: Parameter =
    required("by", Kind::Expression(INTERPOLATION_DTYPES), Shape::One)
        .not_broadcasting()
        .given_exactly_as_many_as_the_receiver();

/// `window_size` of a time-based rolling method: a duration string, which counts rows where the
/// key is an integer and is a `Duration` where it is a `Date` or a `Datetime`.
const WINDOW_LENGTH: Parameter = required("window_size", Kind::Duration, Shape::One)
    .holding_a_duration_string(DurationUse::Window);

/// `closed` of a time-based rolling method: which sides of the window hold their bound.
const CLOSED_WINDOW: Parameter =
    optional("closed", Kind::Choice(CLOSED), Shape::One, "'right'").keyword_only();

/// One of the four ways of telling an exponentially weighted method over the rows how fast its
/// weights fall, of which Python takes exactly one: `_prepare_alpha` checks it against its range
/// and turns it into the smoothing factor Polars is asked with, as [`Decay`] says. A step that
/// gives none is given the centre of mass.
const fn decay(way: Decay) -> Parameter {
    optional(
        way.parameter(),
        Kind::Value(ValueType::Float),
        Shape::One,
        "None",
    )
    .keyword_only()
    .decaying(way)
}

/// `adjust` of an exponentially weighted method: whether the weights are divided by their sum, as
/// the average of the values seen so far, or the values enter a recursion.
const EWM_ADJUST: Parameter = boolean("adjust", "True").keyword_only();

/// `bias` of an exponentially weighted standard deviation and variance: whether the result is not
/// corrected for the bias of its estimate.
const EWM_BIAS: Parameter = boolean("bias", "False").keyword_only();

/// `ignore_nulls` of an exponentially weighted method: whether the weights follow the indices of
/// the values that are not null, or the indices of every row.
const EWM_IGNORE_NULLS: Parameter = boolean("ignore_nulls", "False").keyword_only();

/// `half_life` of a time-based exponentially weighted method: the duration in which a weight falls
/// to a half, a duration string that is no month, and for a time-zone-aware key no day or week,
/// which Polars takes as a constant duration.
const EWM_HALF_LIFE: Parameter = required("half_life", Kind::Duration, Shape::One)
    .keyword_only()
    .holding_a_duration_string(DurationUse::HalfLife);

/// `allow_empty` of `item`: whether no value gives a null and not an error.
const ALLOW_EMPTY: Parameter = boolean("allow_empty", "False").keyword_only();

/// `method` of `interpolate`.
const INTERPOLATION_METHOD: Parameter = optional(
    "method",
    Kind::Choice(INTERPOLATION),
    Shape::One,
    "'linear'",
);

/// `ddof` of a rolling standard deviation and variance: Python takes it by its name only there.
const ROLLING_DDOF: Parameter = DDOF.keyword_only();

/// `quantile` of a rolling quantile: a quantile from 0 to 1, which Python takes as a float.
const ROLLING_SHARE: Parameter = required("quantile", Kind::Value(ValueType::Float), Shape::One);

/// `interpolation` of a rolling quantile.
const ROLLING_INTERPOLATION: Parameter = optional(
    "interpolation",
    Kind::Choice(QUANTILE_METHOD),
    Shape::One,
    "'nearest'",
);

/// `method` of a rolling rank: how values that are equal share their ranks.
const ROLLING_RANK_TIES: Parameter = optional(
    "method",
    Kind::Choice(ROLLING_RANK_METHOD),
    Shape::One,
    "'average'",
);

/// `seed` of a rolling rank, which `random` ties are drawn by.
const ROLLING_SEED: Parameter =
    optional("seed", Kind::Value(ValueType::Integer), Shape::One, "None").keyword_only();

const EXPRESSION: Kind = Kind::Expression(ANY);
/// `week_mask` of the business-day calls: seven Booleans, Monday first, each saying whether the day
/// is a business day. Python reads any sequence of seven Booleans, which a step writes as the list.
const WEEK_MASK: Parameter = optional(
    "week_mask",
    Kind::Boolean,
    Shape::Many,
    "(True, True, True, True, True, False, False)",
);

/// `holidays` of the business-day calls: the dates that are no business day, a list of dates that
/// Python takes of an iterable of dates, as a literal, and of an expression as it is. Polars takes
/// one list of them, and does not broadcast a scalar receiver to many values.
const HOLIDAYS: Parameter =
    optional("holidays", Kind::Expression(LIST), Shape::One, "()").not_broadcasting();

/// A new column's name and the expression that gives it: `**named_exprs`.
const NAMED_EXPRESSIONS: Kind = Kind::Pairs(&Kind::Column, &EXPRESSION);

/// A method of the `dt` namespace: it takes the temporal values it `accepts` and is swapped for the
/// others of its family.
const fn temporal(
    id: &'static str,
    accepts: &'static [Dtypes],
    parameters: &'static [Parameter],
) -> Entry {
    Entry {
        id: EntryId(id),
        family: Family::Temporal,
        accepts,
        parameters,
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    }
}

const fn required(name: &'static str, kind: Kind, shape: Shape) -> Parameter {
    Parameter::new(name, kind, shape, ParameterDefault::Required)
}

const fn optional(name: &'static str, kind: Kind, shape: Shape, python: &'static str) -> Parameter {
    Parameter::new(name, kind, shape, ParameterDefault::Python(python))
}

/// A parameter of Python's signature that stays at its default, `python`, for the reason `held`:
/// it is not offered and each argument for it is refused. Each one of a reader entry is
/// keyword-only.
const fn held(name: &'static str, python: &'static str, held: Held) -> Parameter {
    optional(name, Kind::Held(held), Shape::One, python)
        .not_offered()
        .keyword_only()
}

/// `*name`: any number of arguments of `kind`.
const fn starred(name: &'static str, kind: Kind) -> Parameter {
    optional(name, kind, Shape::Many, "()").with_variadic(Variadic::Args)
}

/// `**name`: entries of a new column's name and its expression.
const fn double_starred(name: &'static str) -> Parameter {
    optional(name, NAMED_EXPRESSIONS, Shape::One, "{}").with_variadic(Variadic::Kwargs)
}

/// A Boolean with Python's default as written, which may be `None` where Polars decides.
const fn boolean(name: &'static str, default: &'static str) -> Parameter {
    optional(name, Kind::Boolean, Shape::One, default)
}

/// The `strftime` format of the methods that parse a string as a temporal value: a string literal,
/// as chrono reads it, or `None`, which leaves Polars to infer the format from the rows.
const FORMAT: Parameter = optional("format", Kind::Value(ValueType::String), Shape::One, "None");

/// The parameters `top_k_by` and `bottom_k_by` take: the keys that rank the rows, which are a list
/// of expressions Python takes one or a list of, the count of rows, which Polars takes as a scalar,
/// as `top_k`'s is, and whether each key ranks the other way, one Boolean or one for each key.
const K_BY: &[Parameter] = &[
    required("by", EXPRESSION, Shape::Many),
    optional("k", Kind::Expression(INTEGER), Shape::One, "5")
        .with_role(Role::Count)
        .not_broadcasting()
        .reading_a_scalar(ScalarForm::Scalar),
    optional("reverse", Kind::Boolean, Shape::PerItem("by"), "False").keyword_only(),
];

/// The parameters `LazyFrame.top_k` and `bottom_k` take: the number of rows, which Python's binding
/// reads as an unsigned 32-bit integer, the keys that rank the rows and whether each key ranks the
/// other way, one Boolean or one for each key.
const FRAME_K: &[Parameter] = &[
    required("k", Kind::Value(ValueType::Integer), Shape::One),
    required("by", EXPRESSION, Shape::Many).keyword_only(),
    optional("reverse", Kind::Boolean, Shape::PerItem("by"), "False").keyword_only(),
];

/// `n` of `shift`, a method of an expression and a step alike: how many rows the values move, a
/// scalar for Polars, where an integer literal without an explicit dtype keeps the dtype of a
/// count.
const SHIFT_COUNT: Parameter = optional("n", Kind::Expression(INTEGER), Shape::One, "1")
    .with_role(Role::Count)
    .not_broadcasting()
    .reading_a_scalar(ScalarForm::Scalar);

/// `fill_value` of `shift`, which fills the rows the values moved from.
const SHIFT_FILL: Parameter = optional("fill_value", EXPRESSION, Shape::One, "None")
    .keyword_only()
    .with_role(Role::Filler)
    .not_broadcasting()
    .reading_a_scalar(ScalarForm::Scalar);

/// The parameters of `fill_null`, a method of an expression and a step alike: the value that fills
/// the nulls or the strategy that does, and how many consecutive nulls a forward or backward
/// strategy fills.
const FILL_VALUE: Parameter = optional("value", EXPRESSION, Shape::One, "None")
    .with_role(Role::Filler)
    .with_at_least_one();
const FILL_BY_STRATEGY: Parameter =
    optional("strategy", Kind::Choice(FILL_STRATEGY), Shape::One, "None")
        .given_in_place_of("value");

/// The key `min_by` and `max_by` pick the value by: another column of the same rows. Each gives a
/// scalar, which is the same for a literal beside a column as for two columns. Thus no value of the
/// receiver is broadcast to the many values of the key.
const BY_KEY: Parameter = required("by", EXPRESSION, Shape::One).not_broadcasting();

/// The parameter every comparison and every method of arithmetic or logic on two values takes.
const OTHER: Parameter = required("other", EXPRESSION, Shape::One).with_role(Role::Operand);

/// The parameter `dot` takes, which is multiplied by the value it follows and summed. The scalar
/// that `dot` gives is the same for a literal beside a column as for two columns. Thus no value of
/// the receiver is broadcast to the many values of the operand.
const DOT_OTHER: Parameter = OTHER.not_broadcasting();

/// The parameter `is_close` takes, which only a numeric value adapts to the one it follows.
const CLOSE_OTHER: Parameter = OTHER.adapting_to_numeric_only();

/// The parameter `truediv` takes, which is divided by.
const DIVISOR: Parameter = required("other", EXPRESSION, Shape::One).with_role(Role::Divisor);

/// The parameter `floordiv` and `truncdiv` take, which is divided by with the quotient rounded to
/// an integer, down or toward zero. A numeric literal without an explicit dtype adapts, and a null
/// without an explicit dtype beside it is refused, for both.
const ROUNDED_DIVISOR: Parameter =
    required("other", EXPRESSION, Shape::One).with_role(Role::RoundedDivisor);

/// A bound of `clip`: one of two, of which a step gives at least one, as a clip with neither is
/// the expression as it was.
const fn bound(name: &'static str) -> Parameter {
    optional(name, EXPRESSION, Shape::One, "None")
        .with_role(Role::Bound)
        .with_at_least_one()
}

/// `decimals`: how many decimals a value is rounded or truncated to, which Python passes on as an
/// unsigned 32-bit integer.
const DECIMALS: Parameter = optional("decimals", Kind::Value(ValueType::Integer), Shape::One, "0");

/// `ddof`: the delta degrees of freedom of a variance and a standard deviation, which Python
/// passes on as an unsigned 8-bit integer. The values are divided by their count less it.
const DDOF: Parameter = optional("ddof", Kind::Value(ValueType::Integer), Shape::One, "1");

/// `limit`: how many consecutive nulls a forward or backward fill fills, which Python passes on
/// as an unsigned 32-bit integer. Unset, it fills them all.
const LIMIT: Parameter = optional("limit", Kind::Value(ValueType::Integer), Shape::One, "None");

/// A count of characters that a method of the `str` namespace takes: the count to keep, or the
/// offset to begin at. An integer literal without an explicit dtype keeps its dtype and adapts to
/// no other, as `shift`'s `n` does.
const fn characters_counted(name: &'static str) -> Parameter {
    required(name, EXPRESSION, Shape::One).with_role(Role::Count)
}

/// The length a method of the `str` namespace pads a string to, which it casts to an unsigned
/// integer.
const fn a_length(name: &'static str) -> Parameter {
    required(name, EXPRESSION, Shape::One).with_role(Role::Length)
}

/// `other`: the list a method sets beside the one it follows, as a set of its elements. It is a
/// column, an expression or a list literal. Polars takes the elements of a list literal to a
/// supertype with the receiver's.
const PEER: Parameter = required("other", EXPRESSION, Shape::One).with_role(Role::Peer);

/// `item`: what `contains` looks for in each sub-list or sub-array, which Polars takes as the value
/// it is and does not adapt to the inner dtype.
const ITEM: Parameter = required("item", EXPRESSION, Shape::One).with_role(Role::Member);

/// `element`: what `count_matches` counts in each sub-list or sub-array, which is compared with the
/// elements and so adapts to the inner dtype, and which Polars reads as a scalar.
const ELEMENT: Parameter = required("element", EXPRESSION, Shape::One)
    .with_role(Role::Element)
    .not_broadcasting()
    .reading_a_scalar(ScalarForm::Scalar);

/// `patterns` of `str.find_many`, `str.extract_many` and `bin.find_many`: what to look for in each
/// value, as a list literal written with `polars.lit` or an expression that gives a list of
/// strings, and for `bin.find_many` of strings or binary values. Polars searches each value for the
/// patterns in the list of the same row. It broadcasts one list to every row.
const MANY_PATTERNS: Parameter = required("patterns", Kind::Expression(LIST), Shape::One);

/// `patterns` of `str.contains_any` and `str.replace_many`: the strings to look for in every
/// string, as one list for the whole column, which a list literal written with `polars.lit` is, or
/// an expression that gives one list. Polars takes the first list it is given and refuses a list
/// for each row.
const PATTERNS_FOR_THE_COLUMN: Parameter = required("patterns", Kind::Expression(LIST), Shape::One)
    .not_broadcasting()
    .reading_a_scalar(ScalarForm::Scalar);

/// `replace_with` of `str.replace_many`: what each pattern is replaced by, as one list for the
/// whole column, of as many strings as the patterns or of one string for all of them. Python's
/// signature gives it `NO_DEFAULT` only so that the mapping of the patterns to what replaces them
/// can be given as the first argument, which a step does not hold: a call is refused without it.
const REPLACE_WITH: Parameter = optional(
    "replace_with",
    Kind::Expression(LIST),
    Shape::One,
    "NO_DEFAULT",
)
.with_at_least_one()
.not_broadcasting()
.reading_a_scalar(ScalarForm::Scalar);

/// `ascii_case_insensitive`: whether the patterns of a string-matching method match the letters of
/// the ASCII range of either case.
const ASCII_CASE_INSENSITIVE: Parameter = boolean("ascii_case_insensitive", "False").keyword_only();

/// `overlapping`: whether the matches that `find_many` and `extract_many` give may overlap, which
/// Python refuses together with `leftmost`.
const OVERLAPPING: Parameter = boolean("overlapping", "False").keyword_only();

/// `leftmost`: whether the leftmost match is the one that is taken, as the order of the
/// patterns breaks a tie.
const LEFTMOST: Parameter = boolean("leftmost", "False").keyword_only();

/// What `bin.contains`, `starts_with`, `ends_with` and `find` look for in each binary value: a
/// `Binary` or a `String`, whose bytes Polars looks for. A string literal serves, since a step
/// document writes no literal of bytes.
const fn sought(name: &'static str) -> Parameter {
    required(
        name,
        Kind::Expression(&[Dtypes::Binary, Dtypes::String]),
        Shape::One,
    )
}

/// A count of bytes that a method of the `bin` namespace takes, or the index of one. An integer
/// literal without an explicit dtype keeps its dtype and adapts to no other.
const fn bytes_counted(name: &'static str, python: &'static str) -> Parameter {
    optional(name, Kind::Expression(INTEGER), Shape::One, python).with_role(Role::Count)
}

/// `encoding` of `decode` and `encode` of `str` and `bin`.
const ENCODING: Parameter = required("encoding", Kind::Choice(TRANSFER_ENCODING), Shape::One);

/// `characters`: what `strip_chars` and its two sides take off the string, which is whitespace
/// where it is not given.
const CHARACTERS: Parameter = optional("characters", EXPRESSION, Shape::One, "None");

/// `fill_char`: the one character that `pad_start` and `pad_end` add, which Python's binding takes
/// as a single character.
const FILL_CHAR: Parameter = optional(
    "fill_char",
    Kind::Value(ValueType::String),
    Shape::One,
    "' '",
);

/// `pattern`: the regular expression a method of the `str` namespace looks for. Polars takes a
/// pattern as an expression, so that a column of them is one for each row; the catalogue holds a
/// string literal, which is what the editor works on.
const PATTERN: Parameter = required("pattern", Kind::Pattern, Shape::One);

/// A `pattern` that is a literal string where `literal` is true, and so no regular expression.
const PATTERN_OR_LITERAL: Parameter = PATTERN.with_literal_parameter("literal");

/// `literal`: whether the pattern is a literal string. Python's default for the methods that search
/// and replace is a regular expression.
const LITERAL: Parameter = boolean("literal", "False").keyword_only();

/// `strict`: whether a pattern that is no regular expression is refused. Polars asks it of each
/// row's pattern where they are a column, which a split's separator may be, so it is offered there.
const STRICT: Parameter = boolean("strict", "True").keyword_only();

/// `strict` of a method whose pattern is a literal. The editor refuses a pattern that is not a
/// regular expression for each value of `strict`. Polars gives nulls for it where `strict` is
/// false. `strict` is in Python's signature, and the editor does not offer it.
const STRICT_NOT_OFFERED: Parameter = STRICT.not_offered();

/// What a replacement puts in place of what the pattern matches. Where the pattern is a regular
/// expression, `$1` and `${name}` stand for the string of a group of the match, and `$$` for a
/// dollar sign. Polars broadcasts a scalar string to each value of the expression.
const REPLACEMENT: Parameter = required("value", EXPRESSION, Shape::One);

/// A tolerance `is_close` takes: a float `>= 0`, which Python passes on as a float.
const fn tolerance(name: &'static str, default: &'static str) -> Parameter {
    optional(name, Kind::Value(ValueType::Float), Shape::One, default).keyword_only()
}

/// `*predicates`: conditions that must all hold, which `when` and `filter` take.
const PREDICATES: Parameter = starred("predicates", Kind::Expression(BOOLEAN));
/// `**constraints`: columns that must equal a value, which `when` and `filter` take.
const CONSTRAINTS: Parameter = double_starred("constraints");
/// The value a `then` or an `otherwise` gives.
const STATEMENT: Parameter = required("statement", EXPRESSION, Shape::One);

/// Every entry, ordered by identifier.
pub(super) const ENTRIES: &[Entry] = &[
    Entry {
        id: EntryId("ChainedThen.otherwise"),
        family: Family::Condition,
        accepts: &[],
        parameters: &[STATEMENT],
        laziness: Laziness::Lazy,
        kind: EntryKind::ConditionEnd,
    },
    Entry {
        id: EntryId("ChainedThen.when"),
        family: Family::Condition,
        accepts: &[],
        parameters: &[PREDICATES, CONSTRAINTS],
        laziness: Laziness::Lazy,
        kind: EntryKind::ConditionStep,
    },
    Entry {
        id: EntryId("ChainedWhen.then"),
        family: Family::Condition,
        accepts: &[],
        parameters: &[STATEMENT],
        laziness: Laziness::Lazy,
        kind: EntryKind::ConditionStep,
    },
    Entry {
        id: EntryId("Expr.abs"),
        family: Family::Arithmetic,
        accepts: NUMERIC_OR_DURATION,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.add"),
        family: Family::Arithmetic,
        accepts: ADDABLE,
        parameters: &[OTHER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.alias"),
        family: Family::Names,
        accepts: ANY,
        parameters: &[required("name", Kind::Value(ValueType::String), Shape::One)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.all"),
        family: Family::Aggregate,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[boolean("ignore_nulls", "True").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.and_"),
        family: Family::Logic,
        accepts: BITWISE,
        parameters: &[starred("others", EXPRESSION)
            .with_role(Role::Operand)
            .with_at_least_one()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.any"),
        family: Family::Aggregate,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[boolean("ignore_nulls", "True").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.append"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[
            required("other", EXPRESSION, Shape::One)
                .with_role(Role::Operand)
                .not_broadcasting(),
            boolean("upcast", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.approx_n_unique"),
        family: Family::Aggregate,
        accepts: ORDERED,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.approx_quantile"),
        family: Family::Aggregate,
        accepts: ORDERED,
        parameters: &[
            required("quantile", Kind::Expression(NUMERIC), Shape::One)
                .with_role(Role::Share)
                .not_broadcasting()
                .reading_a_scalar(ScalarForm::Scalar),
            optional(
                "method",
                Kind::Choice(APPROX_QUANTILE_METHOD),
                Shape::One,
                "'auto'",
            )
            .keyword_only(),
            optional("error", Kind::Value(ValueType::Float), Shape::One, "0.001").keyword_only(),
            optional(
                "error_tightness",
                Kind::Choice(ERROR_TIGHTNESS),
                Shape::One,
                "'empirical'",
            )
            .keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arccos"),
        family: Family::Trigonometry,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arccosh"),
        family: Family::Trigonometry,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arcsin"),
        family: Family::Trigonometry,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arcsinh"),
        family: Family::Trigonometry,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arctan"),
        family: Family::Trigonometry,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arctanh"),
        family: Family::Trigonometry,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arg_max"),
        family: Family::Aggregate,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arg_min"),
        family: Family::Aggregate,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arg_sort"),
        family: Family::Order,
        accepts: ANY,
        parameters: &[
            boolean("descending", "False").keyword_only(),
            boolean("nulls_last", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arg_true"),
        family: Family::Rows,
        accepts: BOOLEAN,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arg_unique"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.agg"),
        family: Family::Aggregate,
        accepts: ARRAY,
        parameters: &[required("expr", EXPRESSION, Shape::One)
            .evaluated_over(Body::ArrayElements)
            .giving(BodyGives::Aggregated)
            .not_broadcasting()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.all"),
        family: Family::Aggregate,
        accepts: ARRAY,
        parameters: &[boolean("ignore_nulls", "True").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.any"),
        family: Family::Aggregate,
        accepts: ARRAY,
        parameters: &[boolean("ignore_nulls", "True").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.arg_max"),
        family: Family::Aggregate,
        accepts: ARRAY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.arg_min"),
        family: Family::Aggregate,
        accepts: ARRAY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.contains"),
        family: Family::Compare,
        accepts: ARRAY,
        parameters: &[ITEM, boolean("nulls_equal", "True").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.count_matches"),
        family: Family::Search,
        accepts: ARRAY,
        parameters: &[ELEMENT],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.dot"),
        family: Family::Aggregate,
        accepts: ARRAY,
        parameters: &[PEER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.eval"),
        family: Family::Conversion,
        accepts: ARRAY,
        parameters: &[
            required("expr", EXPRESSION, Shape::One)
                .evaluated_over(Body::ArrayElements)
                .giving(BodyGives::Arrayed)
                .not_broadcasting(),
            boolean("as_list", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.explode"),
        family: Family::Rows,
        accepts: ARRAY,
        parameters: &[
            boolean("empty_as_null", "False").keyword_only(),
            boolean("keep_nulls", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.first"),
        family: Family::Rows,
        accepts: ARRAY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.get"),
        family: Family::Rows,
        accepts: ARRAY,
        parameters: &[
            required("index", Kind::Expression(INTEGER), Shape::One).with_role(Role::Count),
            boolean("null_on_oob", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.head"),
        family: Family::Rows,
        accepts: ARRAY,
        parameters: &[
            optional("n", Kind::Expression(INTEGER), Shape::One, "5").with_role(Role::Count),
            boolean("as_array", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.join"),
        family: Family::Substrings,
        accepts: ARRAY,
        parameters: &[
            required("separator", Kind::Expression(STRING), Shape::One).not_broadcasting(),
            boolean("ignore_nulls", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.last"),
        family: Family::Rows,
        accepts: ARRAY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.len"),
        family: Family::Aggregate,
        accepts: ARRAY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.max"),
        family: Family::Aggregate,
        accepts: ARRAY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.mean"),
        family: Family::Aggregate,
        accepts: ARRAY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.median"),
        family: Family::Aggregate,
        accepts: ARRAY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.min"),
        family: Family::Aggregate,
        accepts: ARRAY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.n_unique"),
        family: Family::Aggregate,
        accepts: ARRAY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.reverse"),
        family: Family::Order,
        accepts: ARRAY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.shift"),
        family: Family::Rows,
        accepts: ARRAY,
        parameters: &[
            optional("n", Kind::Expression(INTEGER), Shape::One, "1").with_role(Role::Count)
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.slice"),
        family: Family::Rows,
        accepts: ARRAY,
        parameters: &[
            required("offset", Kind::Expression(INTEGER), Shape::One).with_role(Role::Count),
            optional("length", Kind::Expression(INTEGER), Shape::One, "None")
                .with_role(Role::Count),
            boolean("as_array", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.sort"),
        family: Family::Order,
        accepts: ARRAY,
        parameters: &[
            boolean("descending", "False").keyword_only(),
            boolean("nulls_last", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.std"),
        family: Family::Aggregate,
        accepts: ARRAY,
        parameters: &[DDOF],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.sum"),
        family: Family::Aggregate,
        accepts: ARRAY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.tail"),
        family: Family::Rows,
        accepts: ARRAY,
        parameters: &[
            optional("n", Kind::Expression(INTEGER), Shape::One, "5").with_role(Role::Count),
            boolean("as_array", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.to_list"),
        family: Family::Conversion,
        accepts: ARRAY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.to_struct"),
        family: Family::Conversion,
        accepts: ARRAY,
        parameters: &[optional(
            "fields",
            Kind::Value(ValueType::String),
            Shape::Many,
            "None",
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.unique"),
        family: Family::Rows,
        accepts: ARRAY,
        parameters: &[boolean("maintain_order", "False").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.arr.var"),
        family: Family::Aggregate,
        accepts: ARRAY,
        parameters: &[DDOF],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.backward_fill"),
        family: Family::Nulls,
        accepts: ANY,
        parameters: &[LIMIT],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bin.contains"),
        family: Family::Compare,
        accepts: BINARY,
        parameters: &[sought("literal")],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bin.decode"),
        family: Family::Conversion,
        accepts: BINARY,
        parameters: &[ENCODING, boolean("strict", "True").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bin.encode"),
        family: Family::Conversion,
        accepts: BINARY,
        parameters: &[ENCODING],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bin.ends_with"),
        family: Family::Compare,
        accepts: BINARY,
        parameters: &[sought("suffix")],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bin.find"),
        family: Family::Search,
        accepts: BINARY,
        parameters: &[sought("literal")],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bin.find_many"),
        family: Family::Search,
        accepts: BINARY,
        parameters: &[MANY_PATTERNS, ASCII_CASE_INSENSITIVE, OVERLAPPING, LEFTMOST],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bin.get"),
        family: Family::Rows,
        accepts: BINARY,
        parameters: &[
            required("index", Kind::Expression(INTEGER), Shape::One).with_role(Role::Count),
            boolean("null_on_oob", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bin.head"),
        family: Family::Substrings,
        accepts: BINARY,
        parameters: &[bytes_counted("n", "5")],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    // `reinterpret` reads the bytes of each value as `dtype`, a numeric or a temporal dtype or an
    // `Array` of one, which a document has no word for. A value whose size is not that of the
    // dtype gives null.
    Entry {
        id: EntryId("Expr.bin.reinterpret"),
        family: Family::Conversion,
        accepts: BINARY,
        parameters: &[
            required("dtype", Kind::Dtype, Shape::One).keyword_only(),
            optional(
                "endianness",
                Kind::Choice(ENDIANNESS),
                Shape::One,
                "'little'",
            )
            .keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bin.size"),
        family: Family::Substrings,
        accepts: BINARY,
        parameters: &[optional("unit", Kind::Choice(SIZE_UNIT), Shape::One, "'b'")],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bin.slice"),
        family: Family::Substrings,
        accepts: BINARY,
        parameters: &[
            required("offset", Kind::Expression(INTEGER), Shape::One).with_role(Role::Count),
            optional("length", Kind::Expression(INTEGER), Shape::One, "None")
                .with_role(Role::Length),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bin.starts_with"),
        family: Family::Compare,
        accepts: BINARY,
        parameters: &[sought("prefix")],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bin.tail"),
        family: Family::Substrings,
        accepts: BINARY,
        parameters: &[bytes_counted("n", "5")],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    // The binning methods. Python takes a count of bins or a list of breakpoints or fractions in
    // one parameter, and a list of labels or `False` in `labels`, so each is a literal or a list
    // literal. The walk and the builder refuse the other literals.
    Entry {
        id: EntryId("Expr.bin_intervals"),
        family: Family::Conversion,
        accepts: ORDERED,
        parameters: &[
            required("intervals", Kind::Value(ValueType::AnyOrList), Shape::One),
            required("labels", Kind::Value(ValueType::AnyOrList), Shape::One).keyword_only(),
            boolean("include_intervals", "False").keyword_only(),
            boolean("right_closed", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bin_quantiles"),
        family: Family::Conversion,
        accepts: NUMERIC,
        parameters: &[
            required("quantiles", Kind::Value(ValueType::AnyOrList), Shape::One),
            required("labels", Kind::Value(ValueType::AnyOrList), Shape::One).keyword_only(),
            boolean("include_intervals", "False").keyword_only(),
            boolean("right_closed", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bin_ranks"),
        family: Family::Conversion,
        accepts: ORDERED,
        parameters: &[
            required("ranks", Kind::Value(ValueType::AnyOrList), Shape::One),
            required("labels", Kind::Value(ValueType::AnyOrList), Shape::One).keyword_only(),
            boolean("include_intervals", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bitwise_and"),
        family: Family::Aggregate,
        accepts: BITWISE,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bitwise_count_ones"),
        family: Family::Logic,
        accepts: BITWISE,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bitwise_count_zeros"),
        family: Family::Logic,
        accepts: BITWISE,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bitwise_leading_ones"),
        family: Family::Logic,
        accepts: BITWISE,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bitwise_leading_zeros"),
        family: Family::Logic,
        accepts: BITWISE,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bitwise_or"),
        family: Family::Aggregate,
        accepts: BITWISE,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bitwise_trailing_ones"),
        family: Family::Logic,
        accepts: BITWISE,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bitwise_trailing_zeros"),
        family: Family::Logic,
        accepts: BITWISE,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bitwise_xor"),
        family: Family::Aggregate,
        accepts: BITWISE,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bottom_k"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[optional("k", Kind::Expression(INTEGER), Shape::One, "5")
            .with_role(Role::Count)
            .not_broadcasting()
            .reading_a_scalar(ScalarForm::Scalar)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.bottom_k_by"),
        family: Family::Rows,
        accepts: ANY,
        parameters: K_BY,
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cast"),
        family: Family::Conversion,
        accepts: ANY,
        parameters: &[
            required("dtype", Kind::Dtype, Shape::One),
            boolean("strict", "True").keyword_only(),
            boolean("wrap_numerical", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    // The methods of the `cat` namespace take a `Categorical` or an `Enum`. Polars panics on
    // another dtype in the five that read the strings of the categories.
    Entry {
        id: EntryId("Expr.cat.ends_with"),
        family: Family::Compare,
        accepts: CATEGORICAL,
        parameters: &[required(
            "suffix",
            Kind::Value(ValueType::String),
            Shape::One,
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cat.len_bytes"),
        family: Family::Substrings,
        accepts: CATEGORICAL,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cat.len_chars"),
        family: Family::Substrings,
        accepts: CATEGORICAL,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cat.physical"),
        family: Family::Conversion,
        accepts: CATEGORICAL,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cat.slice"),
        family: Family::Substrings,
        accepts: CATEGORICAL,
        parameters: &[
            required("offset", Kind::Value(ValueType::Integer), Shape::One),
            optional(
                "length",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "None",
            ),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cat.starts_with"),
        family: Family::Compare,
        accepts: CATEGORICAL,
        parameters: &[required(
            "prefix",
            Kind::Value(ValueType::String),
            Shape::One,
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    // `to` takes codes: each value is cast to the physical dtype of the categories.
    Entry {
        id: EntryId("Expr.cat.to"),
        family: Family::Conversion,
        accepts: CAST_TO_CATEGORIES,
        parameters: &[
            required("dtype", Kind::Dtype, Shape::One),
            boolean("strict", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cbrt"),
        family: Family::Maths,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.ceil"),
        family: Family::Rounding,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.clip"),
        family: Family::Arithmetic,
        accepts: CLIPPABLE,
        parameters: &[bound("lower_bound"), bound("upper_bound")],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cos"),
        family: Family::Trigonometry,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cosh"),
        family: Family::Trigonometry,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cot"),
        family: Family::Trigonometry,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.count"),
        family: Family::Aggregate,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cum_count"),
        family: Family::Cumulative,
        accepts: ANY,
        parameters: &[boolean("reverse", "False").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cum_max"),
        family: Family::Cumulative,
        accepts: CUM_MAX,
        parameters: &[boolean("reverse", "False").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cum_min"),
        family: Family::Cumulative,
        accepts: CUM_MAX,
        parameters: &[boolean("reverse", "False").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cum_prod"),
        family: Family::Cumulative,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[boolean("reverse", "False").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cum_sum"),
        family: Family::Cumulative,
        accepts: CUM_SUM,
        parameters: &[boolean("reverse", "False").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.cumulative_eval"),
        family: Family::Cumulative,
        accepts: ANY,
        parameters: &[
            required("expr", EXPRESSION, Shape::One)
                .evaluated_over(Body::PrefixElements)
                .giving(BodyGives::ValuePerPrefix)
                .not_broadcasting(),
            PREFIX_MIN_SAMPLES,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.degrees"),
        family: Family::Trigonometry,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.diff"),
        family: Family::Rows,
        accepts: SUBTRACTABLE,
        parameters: &[
            optional("n", Kind::Expression(INTEGER), Shape::One, "1")
                .with_role(Role::Count)
                .not_broadcasting()
                .reading_a_scalar(ScalarForm::Scalar),
            optional(
                "null_behavior",
                Kind::Choice(NULL_BEHAVIOR),
                Shape::One,
                "'ignore'",
            ),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.dot"),
        family: Family::Aggregate,
        accepts: SCALABLE,
        parameters: &[DOT_OTHER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.drop_nans"),
        family: Family::Nulls,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.drop_nulls"),
        family: Family::Nulls,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.dt.add_business_days"),
        family: Family::Temporal,
        accepts: DATE_PART,
        parameters: &[
            required("n", Kind::Expression(INTEGER), Shape::One).with_role(Role::Count),
            WEEK_MASK.keyword_only(),
            HOLIDAYS.keyword_only(),
            optional("roll", Kind::Choice(BUSINESS_ROLL), Shape::One, "'raise'").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    temporal("Expr.dt.base_utc_offset", ZONED, &[]),
    temporal(
        "Expr.dt.cast_time_unit",
        HAS_A_UNIT,
        &[required("time_unit", Kind::Choice(TIME_UNIT), Shape::One)],
    ),
    temporal("Expr.dt.century", DATE_PART, &[]),
    temporal(
        "Expr.dt.combine",
        DATE_PART,
        &[
            required("time", Kind::Expression(TIME), Shape::One),
            optional("time_unit", Kind::Choice(TIME_UNIT), Shape::One, "'us'"),
        ],
    ),
    temporal(
        "Expr.dt.convert_time_zone",
        ZONED,
        &[required("time_zone", Kind::TimeZone, Shape::One)],
    ),
    Entry {
        id: EntryId("Expr.dt.date"),
        family: Family::Temporal,
        accepts: DATE_PART,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    temporal("Expr.dt.day", DATE_PART, &[]),
    temporal("Expr.dt.days_in_month", DATE_PART, &[]),
    temporal("Expr.dt.dst_offset", ZONED, &[]),
    temporal(
        "Expr.dt.epoch",
        EPOCH_COUNTABLE,
        &[optional(
            "time_unit",
            Kind::Choice(EPOCH_UNIT),
            Shape::One,
            "'us'",
        )],
    ),
    temporal("Expr.dt.hour", TIME_PART, &[]),
    temporal(
        "Expr.dt.is_business_day",
        DATE_PART,
        &[WEEK_MASK.keyword_only(), HOLIDAYS.keyword_only()],
    ),
    temporal("Expr.dt.is_leap_year", DATE_PART, &[]),
    temporal("Expr.dt.iso_year", DATE_PART, &[]),
    temporal("Expr.dt.microsecond", TIME_PART, &[]),
    temporal("Expr.dt.millennium", DATE_PART, &[]),
    temporal("Expr.dt.millisecond", TIME_PART, &[]),
    temporal("Expr.dt.minute", TIME_PART, &[]),
    temporal("Expr.dt.month", DATE_PART, &[]),
    temporal("Expr.dt.month_end", DATE_PART, &[]),
    Entry {
        id: EntryId("Expr.dt.month_start"),
        family: Family::Temporal,
        accepts: DATE_PART,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    temporal("Expr.dt.nanosecond", TIME_PART, &[]),
    Entry {
        id: EntryId("Expr.dt.offset_by"),
        family: Family::Temporal,
        accepts: DATE_PART,
        // `str | Expr`: a duration string is the expression that holds it.
        parameters: &[required("by", Kind::Expression(STRING), Shape::One)
            .holding_a_duration_string(DurationUse::Offset)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    temporal("Expr.dt.ordinal_day", DATE_PART, &[]),
    temporal("Expr.dt.quarter", DATE_PART, &[]),
    temporal(
        "Expr.dt.replace",
        DATE_PART,
        &[
            optional("year", EXPRESSION, Shape::One, "None")
                .keyword_only()
                .not_broadcasting_in_a_window(),
            optional("month", EXPRESSION, Shape::One, "None")
                .keyword_only()
                .not_broadcasting_in_a_window(),
            optional("day", EXPRESSION, Shape::One, "None")
                .keyword_only()
                .not_broadcasting_in_a_window(),
            optional("hour", EXPRESSION, Shape::One, "None")
                .keyword_only()
                .not_broadcasting_in_a_window(),
            optional("minute", EXPRESSION, Shape::One, "None")
                .keyword_only()
                .not_broadcasting_in_a_window(),
            optional("second", EXPRESSION, Shape::One, "None")
                .keyword_only()
                .not_broadcasting_in_a_window(),
            optional("microsecond", EXPRESSION, Shape::One, "None")
                .keyword_only()
                .not_broadcasting_in_a_window(),
            optional("ambiguous", Kind::Choice(AMBIGUOUS), Shape::One, "'raise'").keyword_only(),
        ],
    ),
    temporal(
        "Expr.dt.replace_time_zone",
        ZONED,
        &[
            required("time_zone", Kind::TimeZone, Shape::One).or_no_time_zone(),
            optional("ambiguous", Kind::Choice(AMBIGUOUS), Shape::One, "'raise'").keyword_only(),
            optional(
                "non_existent",
                Kind::Choice(NON_EXISTENT),
                Shape::One,
                "'raise'",
            )
            .keyword_only(),
        ],
    ),
    temporal(
        "Expr.dt.round",
        DATE_PART,
        // `str | timedelta | Expr`: a duration string is the expression that holds it.
        &[required("every", Kind::Expression(STRING), Shape::One)
            .holding_a_duration_string(DurationUse::Round)],
    ),
    temporal(
        "Expr.dt.second",
        TIME_PART,
        &[boolean("fractional", "False").keyword_only()],
    ),
    temporal(
        "Expr.dt.strftime",
        WRITABLE,
        &[required(
            "format",
            Kind::Value(ValueType::String),
            Shape::One,
        )],
    ),
    Entry {
        id: EntryId("Expr.dt.time"),
        family: Family::Temporal,
        accepts: TIME_PART,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    temporal(
        "Expr.dt.timestamp",
        EPOCH_COUNTABLE,
        &[optional(
            "time_unit",
            Kind::Choice(TIME_UNIT),
            Shape::One,
            "'us'",
        )],
    ),
    temporal(
        "Expr.dt.to_string",
        WRITABLE,
        &[optional(
            "format",
            Kind::Value(ValueType::String),
            Shape::One,
            "None",
        )],
    ),
    Entry {
        id: EntryId("Expr.dt.total_days"),
        family: Family::Temporal,
        accepts: DURATION,
        parameters: &[boolean("fractional", "False").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    temporal(
        "Expr.dt.total_hours",
        DURATION,
        &[boolean("fractional", "False").keyword_only()],
    ),
    temporal(
        "Expr.dt.total_microseconds",
        DURATION,
        &[boolean("fractional", "False").keyword_only()],
    ),
    temporal(
        "Expr.dt.total_milliseconds",
        DURATION,
        &[boolean("fractional", "False").keyword_only()],
    ),
    temporal(
        "Expr.dt.total_minutes",
        DURATION,
        &[boolean("fractional", "False").keyword_only()],
    ),
    temporal(
        "Expr.dt.total_nanoseconds",
        DURATION,
        &[boolean("fractional", "False").keyword_only()],
    ),
    temporal(
        "Expr.dt.total_seconds",
        DURATION,
        &[boolean("fractional", "False").keyword_only()],
    ),
    temporal(
        "Expr.dt.truncate",
        DATE_PART,
        // `str | timedelta | Expr`: a duration string is the expression that holds it.
        &[required("every", Kind::Expression(STRING), Shape::One)
            .holding_a_duration_string(DurationUse::Truncate)],
    ),
    temporal("Expr.dt.week", DATE_PART, &[]),
    temporal("Expr.dt.weekday", DATE_PART, &[]),
    temporal("Expr.dt.year", DATE_PART, &[]),
    Entry {
        id: EntryId("Expr.entropy"),
        family: Family::Aggregate,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[
            optional("base", Kind::Value(ValueType::Float), Shape::One, "math.e"),
            boolean("normalize", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.eq"),
        family: Family::Compare,
        accepts: ANY,
        parameters: &[OTHER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.eq_missing"),
        family: Family::Compare,
        accepts: ANY,
        parameters: &[OTHER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.erf"),
        family: Family::Maths,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.erfc"),
        family: Family::Maths,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.ewm_mean"),
        family: Family::Rolling,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[
            decay(Decay::Com),
            decay(Decay::Span),
            decay(Decay::HalfLife),
            decay(Decay::Alpha),
            EWM_ADJUST,
            min_samples_by("1"),
            EWM_IGNORE_NULLS,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.ewm_mean_by"),
        family: Family::Rolling,
        accepts: NUMERIC,
        parameters: &[ROLLING_KEY, EWM_HALF_LIFE],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.ewm_std"),
        family: Family::Rolling,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[
            decay(Decay::Com),
            decay(Decay::Span),
            decay(Decay::HalfLife),
            decay(Decay::Alpha),
            EWM_ADJUST,
            EWM_BIAS,
            min_samples_by("1"),
            EWM_IGNORE_NULLS,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.ewm_sum"),
        family: Family::Rolling,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[
            decay(Decay::Com),
            decay(Decay::Span),
            decay(Decay::HalfLife),
            decay(Decay::Alpha),
            min_samples_by("1"),
            EWM_IGNORE_NULLS,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.ewm_sum_by"),
        family: Family::Rolling,
        accepts: NUMERIC,
        parameters: &[ROLLING_KEY, EWM_HALF_LIFE],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.ewm_var"),
        family: Family::Rolling,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[
            decay(Decay::Com),
            decay(Decay::Span),
            decay(Decay::HalfLife),
            decay(Decay::Alpha),
            EWM_ADJUST,
            EWM_BIAS,
            min_samples_by("1"),
            EWM_IGNORE_NULLS,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.exclude"),
        family: Family::Names,
        accepts: &[Dtypes::Any],
        parameters: &[
            required("columns", Kind::Column, Shape::One),
            starred("more_columns", Kind::Column),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.exp"),
        family: Family::Maths,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.explode"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[
            boolean("empty_as_null", "False").keyword_only(),
            boolean("keep_nulls", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.extend_constant"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[
            required("value", EXPRESSION, Shape::One)
                .with_role(Role::Filler)
                .not_broadcasting()
                .reading_a_scalar(ScalarForm::Scalar),
            required("n", Kind::Expression(INTEGER), Shape::One)
                .with_role(Role::Count)
                .not_broadcasting()
                .reading_a_scalar(ScalarForm::Scalar),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.fill_nan"),
        family: Family::Nulls,
        accepts: NUMERIC,
        parameters: &[required("value", EXPRESSION, Shape::One).with_role(Role::Filler)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.fill_null"),
        family: Family::Nulls,
        accepts: ANY,
        parameters: &[FILL_VALUE, FILL_BY_STRATEGY, LIMIT],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.filter"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[PREDICATES.with_at_least_one(), CONSTRAINTS],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.first"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[boolean("ignore_nulls", "False").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.floor"),
        family: Family::Rounding,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.floordiv"),
        family: Family::Arithmetic,
        accepts: DIVISIBLE,
        parameters: &[ROUNDED_DIVISOR],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.forward_fill"),
        family: Family::Nulls,
        accepts: ANY,
        parameters: &[LIMIT],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.gather"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[
            required("indices", Kind::Expression(INTEGER), Shape::One),
            boolean("null_on_oob", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.gather_every"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[
            required("n", Kind::Value(ValueType::Integer), Shape::One),
            optional("offset", Kind::Value(ValueType::Integer), Shape::One, "0"),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.ge"),
        family: Family::Compare,
        accepts: ORDERED,
        parameters: &[OTHER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.get"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[
            required("index", Kind::Expression(INTEGER), Shape::One)
                .with_role(Role::Count)
                .not_broadcasting()
                .reading_a_scalar(ScalarForm::Scalar),
            boolean("null_on_oob", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.gt"),
        family: Family::Compare,
        accepts: ORDERED,
        parameters: &[OTHER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.has_nulls"),
        family: Family::Nulls,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.hash"),
        family: Family::Conversion,
        accepts: ANY,
        parameters: &[optional(
            "seed",
            Kind::Value(ValueType::Integer),
            Shape::One,
            "0",
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.head"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[optional("n", Kind::Expression(INTEGER), Shape::One, "10")
            .with_role(Role::Count)
            .not_broadcasting()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.hist"),
        family: Family::Rows,
        accepts: NUMERIC,
        parameters: &[
            optional("bins", Kind::Expression(NUMERIC), Shape::One, "None")
                .or_numeric_list()
                .not_broadcasting(),
            optional(
                "bin_count",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "None",
            )
            .keyword_only(),
            boolean("include_category", "False").keyword_only(),
            boolean("include_breakpoint", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.implode"),
        family: Family::Aggregate,
        accepts: ANY,
        parameters: &[boolean("maintain_order", "True").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.index_of"),
        family: Family::Aggregate,
        accepts: ANY,
        parameters: &[required("element", EXPRESSION, Shape::One)
            .with_role(Role::Filler)
            .not_broadcasting()
            .reading_a_scalar(ScalarForm::Scalar)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.interpolate"),
        family: Family::Nulls,
        accepts: ANY,
        parameters: &[INTERPOLATION_METHOD],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.interpolate_by"),
        family: Family::Nulls,
        accepts: NUMERIC,
        parameters: &[INTERPOLATION_KEY],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.is_between"),
        family: Family::Compare,
        accepts: ORDERED,
        parameters: &[
            required("lower_bound", EXPRESSION, Shape::One).with_role(Role::Operand),
            required("upper_bound", EXPRESSION, Shape::One)
                .with_role(Role::Operand)
                .sharing_a_dtype_with("lower_bound"),
            optional("closed", Kind::Choice(CLOSED), Shape::One, "'both'"),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.is_close"),
        family: Family::Compare,
        accepts: CLOSE,
        parameters: &[
            CLOSE_OTHER,
            tolerance("abs_tol", "0.0"),
            tolerance("rel_tol", "1e-09"),
            boolean("nans_equal", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.is_duplicated"),
        family: Family::Checks,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.is_empty"),
        family: Family::Checks,
        accepts: ANY,
        parameters: &[boolean("ignore_nulls", "False").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.is_finite"),
        family: Family::Checks,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.is_first_distinct"),
        family: Family::Checks,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.is_in"),
        family: Family::Compare,
        accepts: ANY,
        parameters: &[
            required("other", EXPRESSION, Shape::One),
            boolean("nulls_equal", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.is_infinite"),
        family: Family::Checks,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.is_last_distinct"),
        family: Family::Checks,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.is_nan"),
        family: Family::Checks,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.is_not_nan"),
        family: Family::Checks,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.is_not_null"),
        family: Family::Compare,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.is_null"),
        family: Family::Compare,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.is_sorted"),
        family: Family::Checks,
        accepts: ANY,
        parameters: &[
            boolean("descending", "False").keyword_only(),
            boolean("nulls_last", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.is_unique"),
        family: Family::Checks,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.item"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[ALLOW_EMPTY],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.kurtosis"),
        family: Family::Aggregate,
        accepts: MOMENTS,
        parameters: &[
            boolean("fisher", "True").keyword_only(),
            boolean("bias", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.last"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[boolean("ignore_nulls", "False").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.le"),
        family: Family::Compare,
        accepts: ORDERED,
        parameters: &[OTHER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.len"),
        family: Family::Aggregate,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.limit"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[optional("n", Kind::Expression(INTEGER), Shape::One, "10")
            .with_role(Role::Count)
            .not_broadcasting()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.agg"),
        family: Family::Aggregate,
        accepts: LIST,
        parameters: &[required("expr", EXPRESSION, Shape::One)
            .evaluated_over(Body::ListElements)
            .giving(BodyGives::Aggregated)
            .not_broadcasting()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.all"),
        family: Family::Aggregate,
        accepts: LIST,
        parameters: &[boolean("ignore_nulls", "True").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.any"),
        family: Family::Aggregate,
        accepts: LIST,
        parameters: &[boolean("ignore_nulls", "True").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.arg_max"),
        family: Family::Aggregate,
        accepts: LIST,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.arg_min"),
        family: Family::Aggregate,
        accepts: LIST,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.concat"),
        family: Family::Substrings,
        accepts: ANY,
        parameters: &[required("other", EXPRESSION, Shape::Many).with_role(Role::Peer)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.contains"),
        family: Family::Compare,
        accepts: LIST,
        parameters: &[ITEM, boolean("nulls_equal", "True").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.count_matches"),
        family: Family::Search,
        accepts: LIST,
        parameters: &[ELEMENT],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.diff"),
        family: Family::Rows,
        accepts: LIST,
        parameters: &[
            optional("n", Kind::Value(ValueType::Integer), Shape::One, "1"),
            optional(
                "null_behavior",
                Kind::Choice(NULL_BEHAVIOR),
                Shape::One,
                "'ignore'",
            ),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.drop_nulls"),
        family: Family::Nulls,
        accepts: LIST,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.eval"),
        family: Family::Conversion,
        accepts: LIST,
        parameters: &[
            required("expr", EXPRESSION, Shape::One)
                .evaluated_over(Body::ListElements)
                .not_broadcasting(),
            boolean("parallel", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.explode"),
        family: Family::Rows,
        accepts: LIST,
        parameters: &[
            boolean("empty_as_null", "False").keyword_only(),
            boolean("keep_nulls", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.filter"),
        family: Family::Rows,
        accepts: LIST,
        parameters: &[required("predicate", Kind::Expression(BOOLEAN), Shape::One)
            .evaluated_over(Body::ListElements)
            .giving(BodyGives::Filtered)
            .not_broadcasting()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.first"),
        family: Family::Rows,
        accepts: LIST,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.gather"),
        family: Family::Rows,
        accepts: LIST,
        parameters: &[
            required("indices", EXPRESSION, Shape::One),
            boolean("null_on_oob", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.gather_every"),
        family: Family::Rows,
        accepts: LIST,
        parameters: &[
            required("n", Kind::Expression(INTEGER), Shape::One).with_role(Role::Count),
            optional("offset", Kind::Expression(INTEGER), Shape::One, "0").with_role(Role::Count),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.get"),
        family: Family::Rows,
        accepts: LIST,
        parameters: &[
            required("index", Kind::Expression(INTEGER), Shape::One).with_role(Role::Count),
            boolean("null_on_oob", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.head"),
        family: Family::Rows,
        accepts: LIST,
        parameters: &[
            optional("n", Kind::Expression(INTEGER), Shape::One, "5").with_role(Role::Count)
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.item"),
        family: Family::Rows,
        accepts: LIST,
        parameters: &[ALLOW_EMPTY],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.join"),
        family: Family::Substrings,
        accepts: LIST,
        parameters: &[
            required("separator", Kind::Expression(STRING), Shape::One),
            boolean("ignore_nulls", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.last"),
        family: Family::Rows,
        accepts: LIST,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.len"),
        family: Family::Aggregate,
        accepts: LIST,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.max"),
        family: Family::Aggregate,
        accepts: LIST,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.mean"),
        family: Family::Aggregate,
        accepts: LIST,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.median"),
        family: Family::Aggregate,
        accepts: LIST,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.min"),
        family: Family::Aggregate,
        accepts: LIST,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.n_unique"),
        family: Family::Aggregate,
        accepts: LIST,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.reverse"),
        family: Family::Order,
        accepts: LIST,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.sample"),
        family: Family::Rows,
        accepts: LIST,
        parameters: &[
            optional("n", Kind::Expression(INTEGER), Shape::One, "None").with_role(Role::Count),
            optional("fraction", Kind::Expression(NUMERIC), Shape::One, "None")
                .keyword_only()
                .with_role(Role::Share)
                .given_in_place_of("n"),
            boolean("with_replacement", "False").keyword_only(),
            boolean("shuffle", "None").keyword_only(),
            optional("seed", Kind::Value(ValueType::Integer), Shape::One, "None").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.set_difference"),
        family: Family::Compare,
        accepts: LIST,
        parameters: &[PEER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.set_intersection"),
        family: Family::Compare,
        accepts: LIST,
        parameters: &[PEER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.set_symmetric_difference"),
        family: Family::Compare,
        accepts: LIST,
        parameters: &[PEER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.set_union"),
        family: Family::Compare,
        accepts: LIST,
        parameters: &[PEER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.shift"),
        family: Family::Rows,
        accepts: LIST,
        parameters: &[
            optional("n", Kind::Expression(INTEGER), Shape::One, "1").with_role(Role::Count)
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.slice"),
        family: Family::Rows,
        accepts: LIST,
        parameters: &[
            required("offset", Kind::Expression(INTEGER), Shape::One).with_role(Role::Count),
            optional("length", Kind::Expression(INTEGER), Shape::One, "None")
                .with_role(Role::Count),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.sort"),
        family: Family::Order,
        accepts: LIST,
        parameters: &[
            boolean("descending", "False").keyword_only(),
            boolean("nulls_last", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.std"),
        family: Family::Aggregate,
        accepts: LIST,
        parameters: &[DDOF],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.sum"),
        family: Family::Aggregate,
        accepts: LIST,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.tail"),
        family: Family::Rows,
        accepts: LIST,
        parameters: &[
            optional("n", Kind::Expression(INTEGER), Shape::One, "5").with_role(Role::Count)
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.to_array"),
        family: Family::Conversion,
        accepts: LIST,
        parameters: &[required(
            "width",
            Kind::Value(ValueType::Integer),
            Shape::One,
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.to_struct"),
        family: Family::Conversion,
        accepts: LIST,
        parameters: &[required(
            "fields",
            Kind::Value(ValueType::String),
            Shape::Many,
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.unique"),
        family: Family::Rows,
        accepts: LIST,
        parameters: &[boolean("maintain_order", "False").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.list.var"),
        family: Family::Aggregate,
        accepts: LIST,
        parameters: &[DDOF],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.log"),
        family: Family::Maths,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[optional("base", EXPRESSION, Shape::One, "math.e").with_role(Role::Base)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.log10"),
        family: Family::Maths,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.log1p"),
        family: Family::Maths,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.lower_bound"),
        family: Family::Aggregate,
        accepts: BOUNDED,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.lt"),
        family: Family::Compare,
        accepts: ORDERED,
        parameters: &[OTHER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.max"),
        family: Family::Aggregate,
        accepts: ORDERED,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.max_by"),
        family: Family::Aggregate,
        accepts: ANY,
        parameters: &[BY_KEY],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.mean"),
        family: Family::Aggregate,
        accepts: MEANABLE,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.median"),
        family: Family::Aggregate,
        accepts: MEANABLE,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.min"),
        family: Family::Aggregate,
        accepts: ORDERED,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.min_by"),
        family: Family::Aggregate,
        accepts: ANY,
        parameters: &[BY_KEY],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.mod"),
        family: Family::Arithmetic,
        accepts: DIVISIBLE,
        parameters: &[OTHER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.mode"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[boolean("maintain_order", "False").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.mul"),
        family: Family::Arithmetic,
        accepts: SCALABLE,
        parameters: &[OTHER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.n_unique"),
        family: Family::Aggregate,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.name.keep"),
        family: Family::Names,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.name.prefix"),
        family: Family::Names,
        accepts: ANY,
        parameters: &[required(
            "prefix",
            Kind::Value(ValueType::String),
            Shape::One,
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.name.prefix_fields"),
        family: Family::Structs,
        accepts: STRUCT,
        parameters: &[required(
            "prefix",
            Kind::Value(ValueType::String),
            Shape::One,
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.name.replace"),
        family: Family::Names,
        accepts: ANY,
        parameters: &[
            PATTERN_OR_LITERAL,
            required("value", Kind::Value(ValueType::String), Shape::One),
            LITERAL,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.name.strip_prefix"),
        family: Family::Names,
        accepts: ANY,
        parameters: &[required(
            "prefix",
            Kind::Value(ValueType::String),
            Shape::One,
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.name.strip_suffix"),
        family: Family::Names,
        accepts: ANY,
        parameters: &[required(
            "suffix",
            Kind::Value(ValueType::String),
            Shape::One,
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.name.suffix"),
        family: Family::Names,
        accepts: ANY,
        parameters: &[required(
            "suffix",
            Kind::Value(ValueType::String),
            Shape::One,
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.name.suffix_fields"),
        family: Family::Structs,
        accepts: STRUCT,
        parameters: &[required(
            "suffix",
            Kind::Value(ValueType::String),
            Shape::One,
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.name.to_lowercase"),
        family: Family::Names,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.name.to_uppercase"),
        family: Family::Names,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.nan_max"),
        family: Family::Aggregate,
        accepts: ORDERED,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.nan_min"),
        family: Family::Aggregate,
        accepts: ORDERED,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.ne"),
        family: Family::Compare,
        accepts: ANY,
        parameters: &[OTHER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.ne_missing"),
        family: Family::Compare,
        accepts: ANY,
        parameters: &[OTHER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.neg"),
        family: Family::Arithmetic,
        accepts: NUMERIC_OR_DURATION,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.not_"),
        family: Family::Logic,
        accepts: BITWISE,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.null_count"),
        family: Family::Nulls,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.or_"),
        family: Family::Logic,
        accepts: BITWISE,
        parameters: &[starred("others", EXPRESSION)
            .with_role(Role::Operand)
            .with_at_least_one()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.over"),
        family: Family::Window,
        accepts: ANY,
        parameters: &[
            optional("partition_by", EXPRESSION, Shape::Many, "None"),
            starred("more_exprs", EXPRESSION),
            optional("order_by", EXPRESSION, Shape::Many, "None").keyword_only(),
            boolean("descending", "False").keyword_only(),
            boolean("nulls_last", "False").keyword_only(),
            optional(
                "mapping_strategy",
                Kind::Choice(MAPPING_STRATEGY),
                Shape::One,
                "'group_to_rows'",
            )
            .keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.pct_change"),
        family: Family::Rows,
        accepts: PERCENTAGE,
        parameters: &[optional("n", Kind::Expression(INTEGER), Shape::One, "1")
            .with_role(Role::Count)
            .not_broadcasting()
            .reading_a_scalar(ScalarForm::Scalar)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.peak_max"),
        family: Family::Checks,
        accepts: PEAKED,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.peak_min"),
        family: Family::Checks,
        accepts: PEAKED,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.pow"),
        family: Family::Arithmetic,
        accepts: NUMERIC,
        parameters: &[required("exponent", EXPRESSION, Shape::One).with_role(Role::Exponent)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.product"),
        family: Family::Aggregate,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.quantile"),
        family: Family::Aggregate,
        accepts: QUANTILE,
        parameters: &[
            required("quantile", Kind::Expression(NUMERIC), Shape::One)
                .with_role(Role::Share)
                .not_broadcasting()
                .reading_a_scalar(ScalarForm::Scalar),
            optional(
                "interpolation",
                Kind::Choice(QUANTILE_METHOD),
                Shape::One,
                "'nearest'",
            ),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.radians"),
        family: Family::Trigonometry,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rank"),
        family: Family::Order,
        accepts: ANY,
        parameters: &[
            optional("method", Kind::Choice(RANK_METHOD), Shape::One, "'average'"),
            boolean("descending", "False").keyword_only(),
            optional("seed", Kind::Value(ValueType::Integer), Shape::One, "None").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    // `reinterpret` reads the bits of an integer, a float or a `Decimal` as another numeric dtype
    // of the same width. `accepts` claims the numeric dtypes `Dtypes::Numeric` holds, which leaves
    // `Decimal` unclaimed, as no group of dtypes holds it, and Polars takes it. A step always
    // gives `signed`, and `dtype` is given in its place: Python refuses a call that gives
    // neither or both.
    Entry {
        id: EntryId("Expr.reinterpret"),
        family: Family::Conversion,
        accepts: NUMERIC,
        parameters: &[
            boolean("signed", "None").keyword_only().with_at_least_one(),
            optional("dtype", Kind::Dtype, Shape::One, "None")
                .keyword_only()
                .given_in_place_of("signed"),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.repeat_by"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[required("by", Kind::Expression(NUMERIC), Shape::One).with_role(Role::Count)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.replace"),
        family: Family::Conversion,
        accepts: REPLACEABLE,
        parameters: &[
            required("old", EXPRESSION, Shape::One)
                .with_role(Role::Bound)
                .not_broadcasting(),
            optional("new", EXPRESSION, Shape::One, "NO_DEFAULT")
                .with_role(Role::Bound)
                .with_at_least_one()
                .given_as_many_as(AsManyAs::Parameter("old"))
                .not_broadcasting(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.replace_strict"),
        family: Family::Conversion,
        accepts: REPLACEABLE,
        parameters: &[
            required("old", EXPRESSION, Shape::One)
                .with_role(Role::Bound)
                .not_broadcasting(),
            optional("new", EXPRESSION, Shape::One, "NO_DEFAULT")
                .with_at_least_one()
                .given_as_many_as(AsManyAs::Parameter("old"))
                .not_broadcasting(),
            optional("default", EXPRESSION, Shape::One, "NO_DEFAULT")
                .keyword_only()
                .sharing_a_dtype_with("new")
                .given_as_many_as(AsManyAs::TheReceiver)
                .not_broadcasting(),
            optional("return_dtype", Kind::Dtype, Shape::One, "None")
                .keyword_only()
                .casting(&["new", "default"])
                .casting_non_strict_beside("default"),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.reshape"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[required(
            "dimensions",
            Kind::Value(ValueType::Integer),
            Shape::Many,
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.reverse"),
        family: Family::Order,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rle"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rle_id"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling"),
        family: Family::Window,
        accepts: ANY,
        parameters: &[
            // Python reads an expression too, which Polars broadcasts where it is a scalar, so
            // that every row is in every window, and which the engine does not offer.
            required("index_column", Kind::Column, Shape::One),
            required("period", Kind::Duration, Shape::One)
                .keyword_only()
                .holding_a_duration_string(DurationUse::RollingPeriod),
            optional("offset", Kind::Duration, Shape::One, "None")
                .keyword_only()
                .holding_a_duration_string(DurationUse::RollingOffset),
            CLOSED_WINDOW,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_kurtosis"),
        family: Family::Rolling,
        accepts: NUMERIC,
        parameters: &[
            WINDOW_SIZE,
            boolean("fisher", "True").keyword_only(),
            boolean("bias", "True").keyword_only(),
            MIN_SAMPLES,
            CENTER,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_max"),
        family: Family::Rolling,
        accepts: ROLLING_EXTREME,
        parameters: &[WINDOW_SIZE, WEIGHTS, MIN_SAMPLES, CENTER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_max_by"),
        family: Family::Rolling,
        accepts: ROLLING_EXTREME,
        parameters: &[
            ROLLING_KEY,
            WINDOW_LENGTH,
            min_samples_by("1"),
            CLOSED_WINDOW,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_mean"),
        family: Family::Rolling,
        accepts: ROLLING_AVERAGE,
        parameters: &[WINDOW_SIZE, WEIGHTS, MIN_SAMPLES, CENTER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_mean_by"),
        family: Family::Rolling,
        accepts: ROLLING_AVERAGE,
        parameters: &[
            ROLLING_KEY,
            WINDOW_LENGTH,
            min_samples_by("1"),
            CLOSED_WINDOW,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_median"),
        family: Family::Rolling,
        accepts: ROLLING_AVERAGE,
        parameters: &[WINDOW_SIZE, WEIGHTS, MIN_SAMPLES, CENTER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_median_by"),
        family: Family::Rolling,
        accepts: ROLLING_AVERAGE,
        parameters: &[
            ROLLING_KEY,
            WINDOW_LENGTH,
            min_samples_by("1"),
            CLOSED_WINDOW,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_min"),
        family: Family::Rolling,
        accepts: ROLLING_EXTREME,
        parameters: &[WINDOW_SIZE, WEIGHTS, MIN_SAMPLES, CENTER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_min_by"),
        family: Family::Rolling,
        accepts: ROLLING_EXTREME,
        parameters: &[
            ROLLING_KEY,
            WINDOW_LENGTH,
            min_samples_by("1"),
            CLOSED_WINDOW,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_quantile"),
        family: Family::Rolling,
        accepts: ROLLING_AVERAGE,
        parameters: &[
            ROLLING_SHARE,
            ROLLING_INTERPOLATION,
            optional(
                "window_size",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "2",
            ),
            WEIGHTS,
            MIN_SAMPLES,
            CENTER,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_quantile_by"),
        family: Family::Rolling,
        accepts: ROLLING_AVERAGE,
        parameters: &[
            ROLLING_KEY,
            WINDOW_LENGTH,
            ROLLING_SHARE.keyword_only(),
            ROLLING_INTERPOLATION.keyword_only(),
            min_samples_by("1"),
            CLOSED_WINDOW,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_rank"),
        family: Family::Rolling,
        accepts: ROLLING_AVERAGE,
        parameters: &[
            WINDOW_SIZE,
            ROLLING_RANK_TIES,
            ROLLING_SEED,
            MIN_SAMPLES,
            CENTER,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_rank_by"),
        family: Family::Rolling,
        accepts: ROLLING_AVERAGE,
        parameters: &[
            ROLLING_KEY,
            WINDOW_LENGTH,
            ROLLING_RANK_TIES,
            ROLLING_SEED,
            min_samples_by("1"),
            CLOSED_WINDOW,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_skew"),
        family: Family::Rolling,
        accepts: NUMERIC,
        parameters: &[
            WINDOW_SIZE,
            boolean("bias", "True").keyword_only(),
            MIN_SAMPLES,
            CENTER,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_std"),
        family: Family::Rolling,
        accepts: ROLLING_DEVIATION,
        parameters: &[WINDOW_SIZE, WEIGHTS, MIN_SAMPLES, CENTER, ROLLING_DDOF],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_std_by"),
        family: Family::Rolling,
        accepts: ROLLING_DEVIATION,
        parameters: &[
            ROLLING_KEY,
            WINDOW_LENGTH,
            min_samples_by("1"),
            CLOSED_WINDOW,
            ROLLING_DDOF,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_sum"),
        family: Family::Rolling,
        accepts: ROLLING_SUM,
        parameters: &[WINDOW_SIZE, WEIGHTS, MIN_SAMPLES, CENTER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_sum_by"),
        family: Family::Rolling,
        accepts: ROLLING_SUM,
        parameters: &[
            ROLLING_KEY,
            WINDOW_LENGTH,
            min_samples_by("0"),
            CLOSED_WINDOW,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_var"),
        family: Family::Rolling,
        accepts: ROLLING_DEVIATION,
        parameters: &[WINDOW_SIZE, WEIGHTS, MIN_SAMPLES, CENTER, ROLLING_DDOF],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.rolling_var_by"),
        family: Family::Rolling,
        accepts: ROLLING_DEVIATION,
        parameters: &[
            ROLLING_KEY,
            WINDOW_LENGTH,
            min_samples_by("1"),
            CLOSED_WINDOW,
            ROLLING_DDOF,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.round"),
        family: Family::Rounding,
        accepts: NUMERIC,
        parameters: &[
            DECIMALS,
            optional(
                "mode",
                Kind::Choice(ROUND_MODE),
                Shape::One,
                "'half_to_even'",
            ),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.round_sig_figs"),
        family: Family::Rounding,
        accepts: NUMERIC,
        parameters: &[required(
            "digits",
            Kind::Value(ValueType::Integer),
            Shape::One,
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.sample"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[
            optional("n", Kind::Expression(INTEGER), Shape::One, "None")
                .with_role(Role::Count)
                .not_broadcasting()
                .reading_a_scalar(ScalarForm::Scalar),
            optional("fraction", Kind::Expression(NUMERIC), Shape::One, "None")
                .keyword_only()
                .with_role(Role::Share)
                .not_broadcasting()
                .reading_a_scalar(ScalarForm::Scalar)
                .given_in_place_of("n"),
            boolean("with_replacement", "False").keyword_only(),
            boolean("shuffle", "None").keyword_only(),
            optional("seed", Kind::Value(ValueType::Integer), Shape::One, "None").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.search_sorted"),
        family: Family::Order,
        accepts: ANY,
        parameters: &[
            required("element", EXPRESSION, Shape::One),
            optional("side", Kind::Choice(SEARCH_SIDE), Shape::One, "'any'"),
            boolean("descending", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.set_sorted"),
        family: Family::Order,
        accepts: ANY,
        parameters: &[
            boolean("descending", "False").keyword_only(),
            boolean("nulls_last", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.shift"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[SHIFT_COUNT, SHIFT_FILL],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.shuffle"),
        family: Family::Order,
        accepts: ANY,
        parameters: &[optional(
            "seed",
            Kind::Value(ValueType::Integer),
            Shape::One,
            "None",
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.sign"),
        family: Family::Arithmetic,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.sin"),
        family: Family::Trigonometry,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.sinh"),
        family: Family::Trigonometry,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.skew"),
        family: Family::Aggregate,
        accepts: MOMENTS,
        parameters: &[boolean("bias", "True").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.slice"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[
            required("offset", Kind::Expression(INTEGER), Shape::One)
                .with_role(Role::Count)
                .not_broadcasting()
                .reading_a_scalar(ScalarForm::Scalar),
            optional("length", Kind::Expression(INTEGER), Shape::One, "None")
                .with_role(Role::Count)
                .not_broadcasting()
                .reading_a_scalar(ScalarForm::Scalar),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.sort"),
        family: Family::Order,
        accepts: ANY,
        parameters: &[
            boolean("descending", "False").keyword_only(),
            boolean("nulls_last", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.sort_by"),
        family: Family::Order,
        accepts: ANY,
        parameters: &[
            required("by", EXPRESSION, Shape::Many),
            starred("more_by", EXPRESSION),
            optional("descending", Kind::Boolean, Shape::PerItem("by"), "False").keyword_only(),
            optional("nulls_last", Kind::Boolean, Shape::PerItem("by"), "False").keyword_only(),
            boolean("multithreaded", "True").keyword_only(),
            boolean("maintain_order", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.sqrt"),
        family: Family::Maths,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.std"),
        family: Family::Aggregate,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[DDOF],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.contains"),
        family: Family::Compare,
        accepts: STRING,
        parameters: &[PATTERN_OR_LITERAL, LITERAL, STRICT_NOT_OFFERED],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.contains_any"),
        family: Family::Compare,
        accepts: STRING,
        parameters: &[PATTERNS_FOR_THE_COLUMN, ASCII_CASE_INSENSITIVE],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.count_matches"),
        family: Family::Search,
        accepts: STRING,
        parameters: &[PATTERN_OR_LITERAL, LITERAL],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.decode"),
        family: Family::Conversion,
        accepts: STRING,
        parameters: &[ENCODING, boolean("strict", "True").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.encode"),
        family: Family::Conversion,
        accepts: STRING,
        parameters: &[ENCODING],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.ends_with"),
        family: Family::Compare,
        accepts: STRING,
        parameters: &[required("suffix", EXPRESSION, Shape::One)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.escape_regex"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.extract"),
        family: Family::Search,
        accepts: STRING,
        parameters: &[
            PATTERN,
            optional(
                "group_index",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "1",
            ),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.extract_all"),
        family: Family::Search,
        accepts: STRING,
        parameters: &[PATTERN],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.extract_groups"),
        family: Family::Search,
        accepts: STRING,
        parameters: &[PATTERN.naming_the_fields_of_the_result()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.extract_many"),
        family: Family::Search,
        accepts: STRING,
        parameters: &[MANY_PATTERNS, ASCII_CASE_INSENSITIVE, OVERLAPPING, LEFTMOST],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.find"),
        family: Family::Search,
        accepts: STRING,
        parameters: &[PATTERN_OR_LITERAL, LITERAL, STRICT_NOT_OFFERED],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.find_many"),
        family: Family::Search,
        accepts: STRING,
        parameters: &[MANY_PATTERNS, ASCII_CASE_INSENSITIVE, OVERLAPPING, LEFTMOST],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.from_code_point"),
        family: Family::Conversion,
        accepts: INTEGER,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.head"),
        family: Family::Substrings,
        accepts: STRING,
        parameters: &[characters_counted("n")],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.join"),
        family: Family::Substrings,
        accepts: JOINABLE,
        parameters: &[
            optional(
                "delimiter",
                Kind::Value(ValueType::String),
                Shape::One,
                "''",
            ),
            boolean("ignore_nulls", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.json_decode"),
        family: Family::Conversion,
        accepts: STRING,
        parameters: &[required("dtype", Kind::Dtype, Shape::One)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.json_path_match"),
        family: Family::Substrings,
        accepts: STRING,
        parameters: &[
            required("json_path", Kind::Value(ValueType::String), Shape::One).holding_a_json_path(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.len_bytes"),
        family: Family::Substrings,
        accepts: STRING,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.len_chars"),
        family: Family::Substrings,
        accepts: STRING,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.normalize"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[optional(
            "form",
            Kind::Choice(UNICODE_FORM),
            Shape::One,
            "'NFC'",
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.pad_end"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[a_length("length"), FILL_CHAR],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.pad_start"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[a_length("length"), FILL_CHAR],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.replace"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[
            PATTERN_OR_LITERAL,
            REPLACEMENT,
            LITERAL,
            optional("n", Kind::Value(ValueType::Integer), Shape::One, "1").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.replace_all"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[PATTERN_OR_LITERAL, REPLACEMENT, LITERAL],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.replace_many"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[
            PATTERNS_FOR_THE_COLUMN,
            REPLACE_WITH,
            ASCII_CASE_INSENSITIVE,
            LEFTMOST,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.reverse"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.slice"),
        family: Family::Substrings,
        accepts: STRING,
        parameters: &[
            characters_counted("offset"),
            optional("length", EXPRESSION, Shape::One, "None").with_role(Role::Length),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.split"),
        family: Family::Substrings,
        accepts: STRING,
        parameters: &[
            // A column of separators is Polars' to check, row by row; a string literal is a
            // pattern where `literal` is false, and is refused as one.
            required("by", EXPRESSION, Shape::One).with_literal_parameter("literal"),
            boolean("inclusive", "False").keyword_only(),
            boolean("literal", "True").keyword_only(),
            boolean("strict", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.split_exact"),
        family: Family::Substrings,
        accepts: STRING,
        parameters: &[
            // Where the table has no rows, Polars refuses a scalar string beside a column of
            // separators. Thus `by` is a scalar or has as many values as the receiver.
            required("by", EXPRESSION, Shape::One).not_broadcasting(),
            required("n", Kind::Value(ValueType::Integer), Shape::One),
            boolean("inclusive", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.splitn"),
        family: Family::Substrings,
        accepts: STRING,
        parameters: &[
            required("by", EXPRESSION, Shape::One).not_broadcasting(),
            required("n", Kind::Value(ValueType::Integer), Shape::One),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.starts_with"),
        family: Family::Compare,
        accepts: STRING,
        parameters: &[required("prefix", EXPRESSION, Shape::One)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.strip_chars"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[CHARACTERS],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.strip_chars_end"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[CHARACTERS],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.strip_chars_start"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[CHARACTERS],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.strip_prefix"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[required("prefix", EXPRESSION, Shape::One)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.strip_suffix"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[required("suffix", EXPRESSION, Shape::One)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.strptime"),
        family: Family::Conversion,
        accepts: STRING,
        parameters: &[
            required("dtype", Kind::Dtype, Shape::One),
            FORMAT,
            boolean("strict", "True").keyword_only(),
            boolean("exact", "True").keyword_only(),
            boolean("cache", "True").keyword_only(),
            optional("ambiguous", Kind::Choice(AMBIGUOUS), Shape::One, "'raise'").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.tail"),
        family: Family::Substrings,
        accepts: STRING,
        parameters: &[characters_counted("n")],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.to_date"),
        family: Family::Conversion,
        accepts: STRING,
        parameters: &[
            FORMAT,
            boolean("strict", "True").keyword_only(),
            boolean("exact", "True").keyword_only(),
            boolean("cache", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.to_datetime"),
        family: Family::Conversion,
        accepts: STRING,
        parameters: &[
            FORMAT,
            optional("time_unit", Kind::Choice(TIME_UNIT), Shape::One, "None").keyword_only(),
            optional("time_zone", Kind::TimeZone, Shape::One, "None")
                .keyword_only()
                .or_no_time_zone(),
            boolean("strict", "True").keyword_only(),
            boolean("exact", "True").keyword_only(),
            boolean("cache", "True").keyword_only(),
            optional("ambiguous", Kind::Choice(AMBIGUOUS), Shape::One, "'raise'").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.to_decimal"),
        family: Family::Conversion,
        accepts: STRING,
        parameters: &[
            required("scale", Kind::Value(ValueType::Integer), Shape::One).keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.to_integer"),
        family: Family::Conversion,
        accepts: STRING,
        parameters: &[
            optional("base", EXPRESSION, Shape::One, "10").keyword_only(),
            optional("dtype", Kind::Dtype, Shape::One, "Int64").keyword_only(),
            boolean("strict", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.to_lowercase"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.to_time"),
        family: Family::Conversion,
        accepts: STRING,
        parameters: &[
            FORMAT,
            boolean("strict", "True").keyword_only(),
            boolean("cache", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.to_titlecase"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.to_uppercase"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.str.zfill"),
        family: Family::Strings,
        accepts: STRING,
        parameters: &[a_length("length")],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.struct.__getitem__"),
        family: Family::Structs,
        accepts: STRUCT,
        // Python takes a name as well, which is `struct.field`: the editor offers it for that.
        parameters: &[required(
            "item",
            Kind::Value(ValueType::Integer),
            Shape::One,
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.struct.drop"),
        family: Family::Structs,
        accepts: STRUCT,
        parameters: &[
            required("names", Kind::Field, Shape::Many),
            boolean("strict", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.struct.eval"),
        family: Family::Structs,
        accepts: STRUCT,
        parameters: &[
            starred("exprs", EXPRESSION).evaluated_over(Body::StructFields),
            double_starred("named_exprs").evaluated_over(Body::StructFields),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.struct.field"),
        family: Family::Structs,
        accepts: STRUCT,
        parameters: &[
            required("name", Kind::Field, Shape::One),
            // Several names are several columns, which no position of the editor holds one of.
            starred("more_names", Kind::Field).not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.struct.json_encode"),
        family: Family::Structs,
        accepts: STRUCT,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.struct.rename_fields"),
        family: Family::Structs,
        accepts: STRUCT,
        parameters: &[required(
            "names",
            Kind::Value(ValueType::String),
            Shape::Many,
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.struct.unnest"),
        family: Family::Structs,
        accepts: STRUCT,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.struct.with_fields"),
        family: Family::Structs,
        accepts: STRUCT,
        parameters: &[
            starred("exprs", EXPRESSION).evaluated_over(Body::StructFields),
            double_starred("named_exprs").evaluated_over(Body::StructFields),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.sub"),
        family: Family::Arithmetic,
        accepts: SUBTRACTABLE,
        parameters: &[OTHER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.sum"),
        family: Family::Aggregate,
        accepts: CUM_SUM,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.tail"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[optional("n", Kind::Expression(INTEGER), Shape::One, "10")
            .with_role(Role::Count)
            .not_broadcasting()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.tan"),
        family: Family::Trigonometry,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.tanh"),
        family: Family::Trigonometry,
        accepts: NUMERIC,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.to_physical"),
        family: Family::Conversion,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.top_k"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[optional("k", Kind::Expression(INTEGER), Shape::One, "5")
            .with_role(Role::Count)
            .not_broadcasting()
            .reading_a_scalar(ScalarForm::Scalar)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.top_k_by"),
        family: Family::Rows,
        accepts: ANY,
        parameters: K_BY,
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.truediv"),
        family: Family::Arithmetic,
        accepts: SCALABLE,
        parameters: &[DIVISOR],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.truncate"),
        family: Family::Rounding,
        accepts: NUMERIC,
        parameters: &[DECIMALS],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.truncdiv"),
        family: Family::Arithmetic,
        accepts: DIVISIBLE,
        parameters: &[ROUNDED_DIVISOR],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.unique"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[boolean("maintain_order", "False").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.unique_counts"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.upper_bound"),
        family: Family::Aggregate,
        accepts: BOUNDED,
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.value_counts"),
        family: Family::Rows,
        accepts: ANY,
        parameters: &[
            boolean("sort", "False").keyword_only(),
            boolean("parallel", "False").keyword_only().not_offered(),
            optional("name", Kind::Value(ValueType::String), Shape::One, "None").keyword_only(),
            boolean("normalize", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.var"),
        family: Family::Aggregate,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[DDOF],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.x_log_y"),
        family: Family::Maths,
        accepts: NUMERIC_OR_BOOLEAN,
        parameters: &[
            required("y", EXPRESSION, Shape::One).with_role(Role::Operand),
            optional("base", Kind::Value(ValueType::Float), Shape::One, "math.e"),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("Expr.xor"),
        family: Family::Logic,
        accepts: BITWISE,
        parameters: &[OTHER],
        laziness: Laziness::Lazy,
        kind: EntryKind::Expression,
    },
    Entry {
        id: EntryId("LazyFrame.bottom_k"),
        family: Family::Steps,
        accepts: &[],
        parameters: FRAME_K,
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.cast"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("dtypes", Kind::ColumnDtypes, Shape::One),
            boolean("strict", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.clear"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[optional(
            "n",
            Kind::Value(ValueType::Integer),
            Shape::One,
            "0",
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.count"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.drop"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            starred("columns", Kind::Column),
            boolean("strict", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.drop_nans"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[optional("subset", Kind::Column, Shape::One, "None")],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.drop_nulls"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[optional("subset", Kind::Column, Shape::One, "None")],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.explode"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("columns", Kind::Column, Shape::One),
            starred("more_columns", Kind::Column),
            boolean("empty_as_null", "False").keyword_only(),
            boolean("keep_nulls", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.fill_nan"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[required("value", Kind::Value(ValueType::Any), Shape::One)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.fill_null"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            FILL_VALUE,
            FILL_BY_STRATEGY,
            LIMIT,
            boolean("matches_supertype", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.filter"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[PREDICATES, CONSTRAINTS],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.first"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.gather"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("indices", Kind::Expression(INTEGER), Shape::One).or_list_of_integers(),
            boolean("null_on_oob", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.gather_every"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("n", Kind::Value(ValueType::Integer), Shape::One),
            optional("offset", Kind::Value(ValueType::Integer), Shape::One, "0"),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.group_by"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            starred("by", EXPRESSION).grouping_by_key(),
            boolean("maintain_order", "False").keyword_only(),
            double_starred("named_by").grouping_by_key(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Grouping,
    },
    Entry {
        id: EntryId("LazyFrame.group_by_dynamic"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("index_column", Kind::Column, Shape::One).indexing_windows(),
            required("every", Kind::Duration, Shape::One)
                .keyword_only()
                .holding_a_duration_string(DurationUse::DynamicEvery { aligned: true }),
            optional("period", Kind::Duration, Shape::One, "None")
                .keyword_only()
                .holding_a_duration_string(DurationUse::DynamicPeriod),
            optional("offset", Kind::Duration, Shape::One, "None")
                .keyword_only()
                .holding_a_duration_string(DurationUse::DynamicOffset),
            boolean("include_boundaries", "False").keyword_only(),
            optional("closed", Kind::Choice(CLOSED), Shape::One, "'left'").keyword_only(),
            optional("label", Kind::Choice(LABEL), Shape::One, "'left'").keyword_only(),
            optional("group_by", EXPRESSION, Shape::Many, "None")
                .keyword_only()
                .grouping_by_key(),
            optional("start_by", Kind::Choice(START_BY), Shape::One, "'window'").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Grouping,
    },
    Entry {
        id: EntryId("LazyFrame.head"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[optional(
            "n",
            Kind::Value(ValueType::Integer),
            Shape::One,
            "5",
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.interpolate"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.join"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("other", Kind::Table, Shape::One),
            optional("on", EXPRESSION, Shape::Many, "None"),
            optional("how", Kind::Choice(HOW), Shape::One, "'inner'"),
            optional("left_on", EXPRESSION, Shape::Many, "None").keyword_only(),
            optional("right_on", EXPRESSION, Shape::Many, "None")
                .reading_columns_of("other")
                .keyword_only(),
            optional(
                "suffix",
                Kind::Value(ValueType::String),
                Shape::One,
                "'_right'",
            )
            .keyword_only(),
            optional("validate", Kind::Choice(VALIDATE), Shape::One, "'m:m'").keyword_only(),
            boolean("nulls_equal", "False").keyword_only(),
            boolean("coalesce", "None").keyword_only(),
            optional(
                "maintain_order",
                Kind::Choice(MAINTAIN_ORDER),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional("build_side", Kind::Choice(BUILD_SIDE), Shape::One, "'auto'").keyword_only(),
            boolean("allow_parallel", "True").keyword_only(),
            boolean("force_parallel", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.join_asof"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("other", Kind::Table, Shape::One),
            optional("left_on", EXPRESSION, Shape::One, "None").keyword_only(),
            optional("right_on", EXPRESSION, Shape::One, "None")
                .reading_columns_of("other")
                .keyword_only(),
            optional("on", EXPRESSION, Shape::One, "None").keyword_only(),
            optional("by_left", Kind::Column, Shape::Many, "None").keyword_only(),
            optional("by_right", Kind::Column, Shape::Many, "None")
                .reading_columns_of("other")
                .keyword_only(),
            optional("by", Kind::Column, Shape::Many, "None").keyword_only(),
            optional(
                "strategy",
                Kind::Choice(ASOF_STRATEGY),
                Shape::One,
                "'backward'",
            )
            .keyword_only(),
            optional(
                "suffix",
                Kind::Value(ValueType::String),
                Shape::One,
                "'_right'",
            )
            .keyword_only(),
            optional("tolerance", Kind::Value(ValueType::Any), Shape::One, "None").keyword_only(),
            boolean("allow_parallel", "True").keyword_only(),
            boolean("force_parallel", "False").keyword_only(),
            boolean("coalesce", "True").keyword_only(),
            boolean("allow_exact_matches", "True").keyword_only(),
            boolean("check_sortedness", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.join_where"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("other", Kind::Table, Shape::One),
            PREDICATES,
            optional("how", Kind::Choice(JOIN_WHERE_HOW), Shape::One, "'inner'").keyword_only(),
            optional(
                "suffix",
                Kind::Value(ValueType::String),
                Shape::One,
                "'_right'",
            )
            .keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.last"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.limit"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[optional(
            "n",
            Kind::Value(ValueType::Integer),
            Shape::One,
            "5",
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.match_to_schema"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required(
                "schema",
                Kind::Pairs(&Kind::Column, &Kind::Dtype),
                Shape::One,
            ),
            optional(
                "missing_columns",
                Kind::Choice(MISSING_COLUMNS),
                Shape::One,
                "'raise'",
            )
            .keyword_only(),
            optional(
                "missing_struct_fields",
                Kind::Choice(MISSING_COLUMNS),
                Shape::One,
                "'raise'",
            )
            .keyword_only()
            .not_offered(),
            optional(
                "extra_columns",
                Kind::Choice(EXTRA_COLUMNS),
                Shape::One,
                "'raise'",
            )
            .keyword_only(),
            optional(
                "extra_struct_fields",
                Kind::Choice(EXTRA_COLUMNS),
                Shape::One,
                "'raise'",
            )
            .keyword_only()
            .not_offered(),
            optional("integer_cast", Kind::Choice(UPCAST), Shape::One, "'forbid'").keyword_only(),
            optional("float_cast", Kind::Choice(UPCAST), Shape::One, "'forbid'").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.max"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.mean"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.median"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.merge_sorted"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("other", Kind::Table, Shape::One),
            required("key", Kind::Column, Shape::Many),
            boolean("maintain_order", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.min"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.null_count"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.pivot"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("on", Kind::Column, Shape::One),
            // A table of the values to make columns for, not a Python series or data frame.
            required("on_columns", Kind::Table, Shape::One),
            optional("index", Kind::Column, Shape::One, "None").keyword_only(),
            optional("values", Kind::Column, Shape::One, "None").keyword_only(),
            optional("aggregate_function", EXPRESSION, Shape::One, "None")
                .evaluated_over(Body::GroupValues)
                .keyword_only(),
            boolean("maintain_order", "False").keyword_only(),
            optional(
                "separator",
                Kind::Value(ValueType::String),
                Shape::One,
                "'_'",
            )
            .keyword_only(),
            optional(
                "column_naming",
                Kind::Choice(COLUMN_NAMING),
                Shape::One,
                "'auto'",
            )
            .keyword_only(),
        ],
        // Building the step collects the table given for `on_columns`, which runs its query.
        laziness: Laziness::NeedsCollect,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.quantile"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("quantile", Kind::Expression(NUMERIC), Shape::One)
                .with_role(Role::Share)
                .not_broadcasting()
                .reading_a_scalar(ScalarForm::Scalar),
            optional(
                "interpolation",
                Kind::Choice(QUANTILE_METHOD),
                Shape::One,
                "'nearest'",
            ),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.remove"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[PREDICATES, CONSTRAINTS],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.rename"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            // Python also takes a function from the old name to the new; a step holds none.
            required(
                "mapping",
                Kind::Pairs(&Kind::Column, &Kind::Value(ValueType::String)),
                Shape::One,
            ),
            boolean("strict", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.reverse"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.rolling"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("index_column", Kind::Column, Shape::One).indexing_windows(),
            required("period", Kind::Duration, Shape::One)
                .keyword_only()
                .holding_a_duration_string(DurationUse::RollingPeriod),
            optional("offset", Kind::Duration, Shape::One, "None")
                .keyword_only()
                .holding_a_duration_string(DurationUse::RollingOffset),
            optional("closed", Kind::Choice(CLOSED), Shape::One, "'right'").keyword_only(),
            optional("group_by", EXPRESSION, Shape::Many, "None")
                .keyword_only()
                .grouping_by_key(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Grouping,
    },
    Entry {
        id: EntryId("LazyFrame.select"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            starred("exprs", EXPRESSION).writing(),
            double_starred("named_exprs").writing(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.select_seq"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            starred("exprs", EXPRESSION).writing(),
            double_starred("named_exprs").writing(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.set_sorted"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("column", Kind::Column, Shape::One),
            starred("more_columns", Kind::Column),
            optional(
                "descending",
                Kind::Boolean,
                Shape::PerItem("column"),
                "False",
            )
            .keyword_only(),
            optional(
                "nulls_last",
                Kind::Boolean,
                Shape::PerItem("column"),
                "False",
            )
            .keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.shift"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[SHIFT_COUNT, SHIFT_FILL],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.sink_csv"),
        family: Family::Writers,
        accepts: &[],
        parameters: &[
            required("path", Kind::Path, Shape::One),
            boolean("include_bom", "False").keyword_only(),
            optional(
                "compression",
                Kind::Choice(EXTERNAL_COMPRESSION),
                Shape::One,
                "'uncompressed'",
            )
            .keyword_only(),
            optional(
                "compression_level",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "None",
            )
            .keyword_only(),
            boolean("check_extension", "True").keyword_only(),
            boolean("include_header", "True").keyword_only(),
            optional(
                "separator",
                Kind::Value(ValueType::String),
                Shape::One,
                "','",
            )
            .keyword_only(),
            optional(
                "line_terminator",
                Kind::Value(ValueType::String),
                Shape::One,
                "'\\n'",
            )
            .keyword_only(),
            optional(
                "quote_char",
                Kind::Value(ValueType::String),
                Shape::One,
                "'\"'",
            )
            .keyword_only(),
            held("batch_size", "1024", Held::WriteChoice),
            optional(
                "datetime_format",
                Kind::Value(ValueType::String),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional(
                "date_format",
                Kind::Value(ValueType::String),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional(
                "time_format",
                Kind::Value(ValueType::String),
                Shape::One,
                "None",
            )
            .keyword_only(),
            boolean("float_scientific", "None").keyword_only(),
            optional(
                "float_precision",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "None",
            )
            .keyword_only(),
            boolean("decimal_comma", "False").keyword_only(),
            optional(
                "null_value",
                Kind::Value(ValueType::String),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional(
                "quote_style",
                Kind::Choice(CSV_QUOTE_STYLE),
                Shape::One,
                "None",
            )
            .keyword_only(),
            boolean("maintain_order", "True").keyword_only(),
            held("storage_options", "None", Held::WriteCredential),
            held("credential_provider", "'auto'", Held::WriteCredential),
            held("sync_on_close", "None", Held::WriteChoice),
            boolean("mkdir", "False").keyword_only(),
            held("lazy", "False", Held::WriteChoice),
            held("engine", "'auto'", Held::WriteChoice),
            held(
                "optimizations",
                "DEFAULT_QUERY_OPT_FLAGS",
                Held::WriteChoice,
            ),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Writer,
    },
    Entry {
        id: EntryId("LazyFrame.sink_ipc"),
        family: Family::Writers,
        accepts: &[],
        parameters: &[
            required("path", Kind::Path, Shape::One),
            optional(
                "compression",
                Kind::Choice(IPC_COMPRESSION),
                Shape::One,
                "'uncompressed'",
            )
            .keyword_only(),
            held("compat_level", "None", Held::PythonObject),
            optional(
                "record_batch_size",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "None",
            )
            .keyword_only(),
            boolean("maintain_order", "True").keyword_only(),
            held("storage_options", "None", Held::WriteCredential),
            held("credential_provider", "'auto'", Held::WriteCredential),
            held("sync_on_close", "None", Held::WriteChoice),
            boolean("mkdir", "False").keyword_only(),
            held("lazy", "False", Held::WriteChoice),
            held("engine", "'auto'", Held::WriteChoice),
            held(
                "optimizations",
                "DEFAULT_QUERY_OPT_FLAGS",
                Held::WriteChoice,
            ),
            held("_record_batch_statistics", "False", Held::Private),
            held("sinked_paths_callback", "None", Held::PythonObject),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Writer,
    },
    Entry {
        id: EntryId("LazyFrame.sink_ndjson"),
        family: Family::Writers,
        accepts: &[],
        parameters: &[
            required("path", Kind::Path, Shape::One),
            optional(
                "compression",
                Kind::Choice(EXTERNAL_COMPRESSION),
                Shape::One,
                "'uncompressed'",
            )
            .keyword_only(),
            optional(
                "compression_level",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "None",
            )
            .keyword_only(),
            boolean("check_extension", "True").keyword_only(),
            boolean("maintain_order", "True").keyword_only(),
            held("storage_options", "None", Held::WriteCredential),
            held("credential_provider", "'auto'", Held::WriteCredential),
            held("sync_on_close", "None", Held::WriteChoice),
            boolean("mkdir", "False").keyword_only(),
            held("lazy", "False", Held::WriteChoice),
            held("engine", "'auto'", Held::WriteChoice),
            held(
                "optimizations",
                "DEFAULT_QUERY_OPT_FLAGS",
                Held::WriteChoice,
            ),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Writer,
    },
    Entry {
        id: EntryId("LazyFrame.sink_parquet"),
        family: Family::Writers,
        accepts: &[],
        parameters: &[
            required("path", Kind::Path, Shape::One),
            optional(
                "compression",
                Kind::Choice(PARQUET_COMPRESSION),
                Shape::One,
                "'zstd'",
            )
            .keyword_only(),
            optional(
                "compression_level",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "None",
            )
            .keyword_only(),
            boolean("statistics", "True")
                .keyword_only()
                .without_the_form(LaterForm::StatisticsByName),
            optional(
                "row_group_size",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional(
                "data_page_size",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "None",
            )
            .keyword_only(),
            boolean("maintain_order", "True").keyword_only(),
            held("storage_options", "None", Held::WriteCredential),
            held("credential_provider", "'auto'", Held::WriteCredential),
            held("sync_on_close", "None", Held::WriteChoice),
            optional("metadata", STRING_PAIRS, Shape::One, "None").keyword_only(),
            held("arrow_schema", "None", Held::PythonObject),
            held("encryption", "None", Held::PythonObject),
            boolean("mkdir", "False").keyword_only(),
            held("lazy", "False", Held::WriteChoice),
            held("engine", "'auto'", Held::WriteChoice),
            held(
                "optimizations",
                "DEFAULT_QUERY_OPT_FLAGS",
                Held::WriteChoice,
            ),
            held("sinked_paths_callback", "None", Held::PythonObject),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Writer,
    },
    Entry {
        id: EntryId("LazyFrame.slice"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("offset", Kind::Value(ValueType::Integer), Shape::One),
            optional(
                "length",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "None",
            ),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.sort"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("by", EXPRESSION, Shape::Many),
            starred("more_by", EXPRESSION),
            optional("descending", Kind::Boolean, Shape::PerItem("by"), "False").keyword_only(),
            optional("nulls_last", Kind::Boolean, Shape::PerItem("by"), "False").keyword_only(),
            boolean("maintain_order", "False").keyword_only(),
            boolean("multithreaded", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.std"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[DDOF],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.sum"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.tail"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[optional(
            "n",
            Kind::Value(ValueType::Integer),
            Shape::One,
            "5",
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.top_k"),
        family: Family::Steps,
        accepts: &[],
        parameters: FRAME_K,
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.unique"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            optional("subset", EXPRESSION, Shape::Many, "None"),
            optional("keep", Kind::Choice(UNIQUE_KEEP), Shape::One, "'any'").keyword_only(),
            boolean("maintain_order", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.unnest"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            optional("columns", Kind::Column, Shape::One, "None"),
            starred("more_columns", Kind::Column),
            optional(
                "separator",
                Kind::Value(ValueType::String),
                Shape::One,
                "None",
            )
            .keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.unpivot"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            optional("on", Kind::Column, Shape::One, "None"),
            optional("index", Kind::Column, Shape::One, "None").keyword_only(),
            optional(
                "variable_name",
                Kind::Value(ValueType::String),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional(
                "value_name",
                Kind::Value(ValueType::String),
                Shape::One,
                "None",
            )
            .keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.update"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            required("other", Kind::Table, Shape::One),
            optional("on", Kind::Column, Shape::Many, "None"),
            optional("how", Kind::Choice(UPDATE_HOW), Shape::One, "'left'"),
            optional("left_on", Kind::Column, Shape::Many, "None").keyword_only(),
            optional("right_on", Kind::Column, Shape::Many, "None")
                .reading_columns_of("other")
                .keyword_only(),
            boolean("include_nulls", "False").keyword_only(),
            optional(
                "maintain_order",
                Kind::Choice(MAINTAIN_ORDER),
                Shape::One,
                "'left'",
            )
            .keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.var"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[DDOF],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.with_columns"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            starred("exprs", EXPRESSION).writing(),
            double_starred("named_exprs").writing(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.with_columns_seq"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            starred("exprs", EXPRESSION).writing(),
            double_starred("named_exprs").writing(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyFrame.with_row_index"),
        family: Family::Steps,
        accepts: &[],
        parameters: &[
            optional(
                "name",
                Kind::Value(ValueType::String),
                Shape::One,
                "'index'",
            ),
            optional("offset", Kind::Value(ValueType::Integer), Shape::One, "0"),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("LazyGroupBy.agg"),
        family: Family::Grouped,
        accepts: &[],
        parameters: &[starred("aggs", EXPRESSION), double_starred("named_aggs")],
        laziness: Laziness::Lazy,
        kind: EntryKind::GroupedEnd,
    },
    Entry {
        id: EntryId("LazyGroupBy.all"),
        family: Family::Grouped,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::GroupedEnd,
    },
    Entry {
        id: EntryId("LazyGroupBy.first"),
        family: Family::Grouped,
        accepts: &[],
        parameters: &[boolean("ignore_nulls", "False").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::GroupedEnd,
    },
    Entry {
        id: EntryId("LazyGroupBy.having"),
        family: Family::Grouped,
        accepts: &[],
        parameters: &[PREDICATES],
        laziness: Laziness::Lazy,
        kind: EntryKind::GroupedStep,
    },
    Entry {
        id: EntryId("LazyGroupBy.head"),
        family: Family::Grouped,
        accepts: &[],
        parameters: &[optional(
            "n",
            Kind::Value(ValueType::Integer),
            Shape::One,
            "5",
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::GroupedEnd,
    },
    Entry {
        id: EntryId("LazyGroupBy.last"),
        family: Family::Grouped,
        accepts: &[],
        parameters: &[boolean("ignore_nulls", "False").keyword_only()],
        laziness: Laziness::Lazy,
        kind: EntryKind::GroupedEnd,
    },
    Entry {
        id: EntryId("LazyGroupBy.len"),
        family: Family::Grouped,
        accepts: &[],
        parameters: &[optional(
            "name",
            Kind::Value(ValueType::String),
            Shape::One,
            "None",
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::GroupedEnd,
    },
    Entry {
        id: EntryId("LazyGroupBy.max"),
        family: Family::Grouped,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::GroupedEnd,
    },
    Entry {
        id: EntryId("LazyGroupBy.mean"),
        family: Family::Grouped,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::GroupedEnd,
    },
    Entry {
        id: EntryId("LazyGroupBy.median"),
        family: Family::Grouped,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::GroupedEnd,
    },
    Entry {
        id: EntryId("LazyGroupBy.min"),
        family: Family::Grouped,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::GroupedEnd,
    },
    Entry {
        id: EntryId("LazyGroupBy.n_unique"),
        family: Family::Grouped,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::GroupedEnd,
    },
    Entry {
        id: EntryId("LazyGroupBy.quantile"),
        family: Family::Grouped,
        accepts: &[],
        parameters: &[
            required("quantile", Kind::Value(ValueType::Float), Shape::One),
            optional(
                "interpolation",
                Kind::Choice(QUANTILE_METHOD),
                Shape::One,
                "'nearest'",
            ),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::GroupedEnd,
    },
    Entry {
        id: EntryId("LazyGroupBy.sum"),
        family: Family::Grouped,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::GroupedEnd,
    },
    Entry {
        id: EntryId("LazyGroupBy.tail"),
        family: Family::Grouped,
        accepts: &[],
        parameters: &[optional(
            "n",
            Kind::Value(ValueType::Integer),
            Shape::One,
            "5",
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::GroupedEnd,
    },
    Entry {
        id: EntryId("Then.otherwise"),
        family: Family::Condition,
        accepts: &[],
        parameters: &[STATEMENT],
        laziness: Laziness::Lazy,
        kind: EntryKind::ConditionEnd,
    },
    Entry {
        id: EntryId("Then.when"),
        family: Family::Condition,
        accepts: &[],
        parameters: &[PREDICATES, CONSTRAINTS],
        laziness: Laziness::Lazy,
        kind: EntryKind::ConditionStep,
    },
    Entry {
        id: EntryId("When.then"),
        family: Family::Condition,
        accepts: &[],
        parameters: &[STATEMENT],
        laziness: Laziness::Lazy,
        kind: EntryKind::ConditionStep,
    },
    Entry {
        id: EntryId("polars.all"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            // Python reads the names of columns, which it then takes `all` of; the editor offers
            // `polars.col` and `Expr.all` for that, and this entry is every column of the table.
            starred("names", Kind::Column).not_offered(),
            boolean("ignore_nulls", "True").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.all_horizontal"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[starred("exprs", EXPRESSION).with_at_least_one()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.any_horizontal"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[starred("exprs", EXPRESSION).with_at_least_one()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.arctan2"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("y", EXPRESSION, Shape::One),
            required("x", EXPRESSION, Shape::One),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.arg_sort_by"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("exprs", EXPRESSION, Shape::One),
            starred("more_exprs", EXPRESSION),
            optional(
                "descending",
                Kind::Boolean,
                Shape::PerItem("exprs"),
                "False",
            )
            .keyword_only(),
            optional(
                "nulls_last",
                Kind::Boolean,
                Shape::PerItem("exprs"),
                "False",
            )
            .keyword_only(),
            boolean("multithreaded", "True")
                .keyword_only()
                .not_offered(),
            boolean("maintain_order", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.arg_where"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("condition", Kind::Expression(BOOLEAN), Shape::One),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.business_day_count"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("start", EXPRESSION, Shape::One),
            required("end", EXPRESSION, Shape::One),
            // Python deprecates passing the two after `end` by position, and the catalogue offers
            // no deprecated form, so both are given by name.
            WEEK_MASK.keyword_only(),
            HOLIDAYS.keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.coalesce"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("exprs", EXPRESSION, Shape::One),
            starred("more_exprs", EXPRESSION),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.col"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("name", Kind::Column, Shape::One),
            starred("more_names", Kind::Column),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.concat"),
        family: Family::Steps,
        accepts: &[],
        // The table of the step is the first of the tables, and `items` holds those after it.
        parameters: &[
            required("items", Kind::Table, Shape::Many),
            optional("how", Kind::Choice(CONCAT_HOW), Shape::One, "'vertical'").keyword_only(),
            boolean("rechunk", "False").keyword_only(),
            boolean("parallel", "True").keyword_only(),
            // Deprecated, so no step gives it: `omitted.rs` lists it.
            boolean("strict", "None").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("polars.concat_arr"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("exprs", EXPRESSION, Shape::One),
            starred("more_exprs", EXPRESSION),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.concat_list"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("exprs", EXPRESSION, Shape::One),
            starred("more_exprs", EXPRESSION),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.concat_str"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("exprs", EXPRESSION, Shape::One),
            starred("more_exprs", EXPRESSION),
            optional(
                "separator",
                Kind::Value(ValueType::String),
                Shape::One,
                "''",
            )
            .keyword_only(),
            boolean("ignore_nulls", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.corr"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("a", EXPRESSION, Shape::One),
            required("b", EXPRESSION, Shape::One),
            optional(
                "method",
                Kind::Choice(CORRELATION_METHOD),
                Shape::One,
                "'pearson'",
            )
            .keyword_only(),
            boolean("propagate_nans", "False").keyword_only(),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.cov"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("a", EXPRESSION, Shape::One),
            required("b", EXPRESSION, Shape::One),
            ROLLING_DDOF,
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.cum_sum_horizontal"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[starred("exprs", EXPRESSION).with_at_least_one()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.date"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("year", EXPRESSION, Shape::One),
            required("month", EXPRESSION, Shape::One),
            required("day", EXPRESSION, Shape::One),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.date_diff"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("start", EXPRESSION, Shape::One),
            required("end", EXPRESSION, Shape::One),
            required("unit", Kind::Choice(DATE_DIFF_UNIT), Shape::One),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.date_range"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("start", EXPRESSION, Shape::One).reading_a_scalar(ScalarForm::Scalar),
            required("end", EXPRESSION, Shape::One).reading_a_scalar(ScalarForm::Scalar),
            optional("interval", Kind::Duration, Shape::One, "'1d'"),
            optional("closed", Kind::Choice(CLOSED), Shape::One, "'both'").keyword_only(),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.date_ranges"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("start", EXPRESSION, Shape::One),
            required("end", EXPRESSION, Shape::One),
            optional("interval", Kind::Duration, Shape::One, "'1d'"),
            optional("closed", Kind::Choice(CLOSED), Shape::One, "'both'").keyword_only(),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.datetime"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("year", EXPRESSION, Shape::One),
            required("month", EXPRESSION, Shape::One),
            required("day", EXPRESSION, Shape::One),
            optional("hour", EXPRESSION, Shape::One, "None"),
            optional("minute", EXPRESSION, Shape::One, "None"),
            optional("second", EXPRESSION, Shape::One, "None"),
            optional("microsecond", EXPRESSION, Shape::One, "None"),
            optional("time_unit", Kind::Choice(TIME_UNIT), Shape::One, "'us'").keyword_only(),
            optional("time_zone", Kind::TimeZone, Shape::One, "None")
                .keyword_only()
                .or_no_time_zone(),
            optional("ambiguous", Kind::Choice(AMBIGUOUS), Shape::One, "'raise'").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.datetime_range"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("start", EXPRESSION, Shape::One).reading_a_scalar(ScalarForm::Scalar),
            required("end", EXPRESSION, Shape::One).reading_a_scalar(ScalarForm::Scalar),
            optional("interval", Kind::Duration, Shape::One, "'1d'"),
            optional("closed", Kind::Choice(CLOSED), Shape::One, "'both'").keyword_only(),
            optional("time_unit", Kind::Choice(TIME_UNIT), Shape::One, "None").keyword_only(),
            optional("time_zone", Kind::TimeZone, Shape::One, "None")
                .keyword_only()
                .or_no_time_zone(),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.datetime_ranges"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("start", EXPRESSION, Shape::One),
            required("end", EXPRESSION, Shape::One),
            optional("interval", Kind::Duration, Shape::One, "'1d'"),
            optional("closed", Kind::Choice(CLOSED), Shape::One, "'both'").keyword_only(),
            optional("time_unit", Kind::Choice(TIME_UNIT), Shape::One, "None").keyword_only(),
            optional("time_zone", Kind::TimeZone, Shape::One, "None")
                .keyword_only()
                .or_no_time_zone(),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.duration"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            optional("weeks", EXPRESSION, Shape::One, "None").keyword_only(),
            optional("days", EXPRESSION, Shape::One, "None").keyword_only(),
            optional("hours", EXPRESSION, Shape::One, "None").keyword_only(),
            optional("minutes", EXPRESSION, Shape::One, "None").keyword_only(),
            optional("seconds", EXPRESSION, Shape::One, "None").keyword_only(),
            optional("milliseconds", EXPRESSION, Shape::One, "None").keyword_only(),
            optional("microseconds", EXPRESSION, Shape::One, "None").keyword_only(),
            optional("nanoseconds", EXPRESSION, Shape::One, "None").keyword_only(),
            optional("time_unit", Kind::Choice(TIME_UNIT), Shape::One, "None").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.element"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.exclude"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("columns", Kind::Column, Shape::One),
            starred("more_columns", Kind::Column),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.field"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[required("name", Kind::Field, Shape::Many)],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.first"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            // Python reads the names of columns, which it then takes the first value of; the
            // editor offers `polars.col` and `Expr.first` for that, and this entry is the first
            // column of the table.
            starred("columns", Kind::Column).not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.format"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("f_string", Kind::Value(ValueType::String), Shape::One),
            starred("args", EXPRESSION),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.from_epoch"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("column", EXPRESSION, Shape::One),
            optional("time_unit", Kind::Choice(EPOCH_UNIT), Shape::One, "'s'"),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.int_range"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            optional("start", EXPRESSION, Shape::One, "0").reading_a_scalar(ScalarForm::Scalar),
            optional("end", EXPRESSION, Shape::One, "None").reading_a_scalar(ScalarForm::Scalar),
            optional("step", Kind::Value(ValueType::Integer), Shape::One, "1"),
            optional("dtype", Kind::Dtype, Shape::One, "Int64").keyword_only(),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.int_ranges"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            optional("start", EXPRESSION, Shape::One, "0"),
            optional("end", EXPRESSION, Shape::One, "None"),
            optional("step", EXPRESSION, Shape::One, "1"),
            optional("dtype", Kind::Dtype, Shape::One, "Int64").keyword_only(),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.last"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            // As `polars.first`'s `columns`: the last value of the columns named.
            starred("columns", Kind::Column).not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.len"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.linear_space"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("start", EXPRESSION, Shape::One).reading_a_scalar(ScalarForm::Scalar),
            required("end", EXPRESSION, Shape::One).reading_a_scalar(ScalarForm::Scalar),
            required("num_samples", EXPRESSION, Shape::One).reading_a_scalar(ScalarForm::Scalar),
            optional("closed", Kind::Choice(CLOSED), Shape::One, "'both'").keyword_only(),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.linear_spaces"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("start", EXPRESSION, Shape::One),
            required("end", EXPRESSION, Shape::One),
            required("num_samples", EXPRESSION, Shape::One),
            optional("closed", Kind::Choice(CLOSED), Shape::One, "'both'").keyword_only(),
            boolean("as_array", "False").keyword_only(),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.list"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("exprs", EXPRESSION, Shape::One),
            starred("more_exprs", EXPRESSION),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.lit"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("value", Kind::Value(ValueType::AnyOrList), Shape::One),
            optional("dtype", Kind::Dtype, Shape::One, "None"),
            boolean("allow_object", "False").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.max_horizontal"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[starred("exprs", EXPRESSION).with_at_least_one()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.mean_horizontal"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            starred("exprs", EXPRESSION).with_at_least_one(),
            boolean("ignore_nulls", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.min_horizontal"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[starred("exprs", EXPRESSION).with_at_least_one()],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.nth"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            starred("indices", Kind::Value(ValueType::Integer)),
            boolean("strict", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.ones"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("n", EXPRESSION, Shape::One).reading_a_scalar(ScalarForm::Scalar),
            optional("dtype", Kind::Dtype, Shape::One, "Float64"),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.repeat"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("value", EXPRESSION, Shape::One).reading_a_scalar(ScalarForm::Scalar),
            required("n", EXPRESSION, Shape::One).reading_a_scalar(ScalarForm::Scalar),
            optional("dtype", Kind::Dtype, Shape::One, "None").keyword_only(),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.rolling_corr"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("a", EXPRESSION, Shape::One),
            required("b", EXPRESSION, Shape::One),
            WINDOW_SIZE.keyword_only(),
            MIN_SAMPLES,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.rolling_cov"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("a", EXPRESSION, Shape::One),
            required("b", EXPRESSION, Shape::One),
            WINDOW_SIZE.keyword_only(),
            MIN_SAMPLES,
            ROLLING_DDOF,
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.row_index"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[optional(
            "name",
            Kind::Value(ValueType::String),
            Shape::One,
            "'index'",
        )],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.scan_csv"),
        family: Family::Readers,
        accepts: &[],
        parameters: &[
            required("source", Kind::Path, Shape::One),
            boolean("has_header", "True").keyword_only(),
            optional(
                "separator",
                Kind::Value(ValueType::String),
                Shape::One,
                "','",
            )
            .keyword_only(),
            optional(
                "comment_prefix",
                Kind::Value(ValueType::String),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional(
                "quote_char",
                Kind::Value(ValueType::String),
                Shape::One,
                "'\"'",
            )
            .keyword_only()
            .or_none(),
            optional(
                "skip_rows",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "0",
            )
            .keyword_only(),
            optional(
                "skip_lines",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "0",
            )
            .keyword_only(),
            optional("schema", COLUMN_DTYPE_PAIRS, Shape::One, "None")
                .keyword_only()
                .reading_no(CSV_UNREAD),
            optional("schema_overrides", COLUMN_DTYPE_PAIRS, Shape::One, "None")
                .keyword_only()
                .reading_no(CSV_UNREAD)
                .without_the_form(LaterForm::ListOfDtypes),
            optional(
                "null_values",
                Kind::Value(ValueType::String),
                Shape::Many,
                "None",
            )
            .keyword_only()
            .without_the_form(LaterForm::DictOfStrings),
            boolean("empty_string_is_null", "True").keyword_only(),
            boolean("ignore_errors", "False").keyword_only(),
            held("with_column_names", "None", Held::PythonObject),
            boolean("infer_schema", "True").keyword_only(),
            optional(
                "infer_schema_length",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "N_INFER_DEFAULT",
            )
            .keyword_only()
            .or_none()
            .limited(LengthLimit::Reserved),
            held(
                "infer_schema_files",
                "_N_INFER_FILES_DEFAULT",
                Held::SeveralFiles,
            ),
            optional(
                "n_rows",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional("encoding", Kind::Choice(CSV_ENCODING), Shape::One, "'utf8'").keyword_only(),
            held("low_memory", "False", Held::RunChoice),
            optional(
                "skip_rows_after_header",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "0",
            )
            .keyword_only(),
            optional(
                "row_index_name",
                Kind::Value(ValueType::String),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional(
                "row_index_offset",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "0",
            )
            .keyword_only(),
            boolean("try_parse_dates", "False").keyword_only(),
            optional(
                "eol_char",
                Kind::Value(ValueType::String),
                Shape::One,
                "'\\n'",
            )
            .keyword_only(),
            optional(
                "new_columns",
                Kind::Value(ValueType::String),
                Shape::Many,
                "None",
            )
            .keyword_only()
            .as_a_list_alone(),
            boolean("truncate_ragged_lines", "None").keyword_only(),
            boolean("raise_if_empty", "None").keyword_only(),
            boolean("decimal_comma", "False").keyword_only(),
            held("glob", "True", Held::SeveralFiles),
            held("storage_options", "None", Held::Credential),
            held("credential_provider", "'auto'", Held::Credential),
            held("include_file_paths", "None", Held::MachinePath),
            optional(
                "extra_columns",
                Kind::Choice(EXTRA_COLUMNS),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional(
                "missing_columns",
                Kind::Choice(MISSING_COLUMNS),
                Shape::One,
                "None",
            )
            .keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Reader,
    },
    Entry {
        id: EntryId("polars.scan_ipc"),
        family: Family::Readers,
        accepts: &[],
        parameters: &[
            required("source", Kind::Path, Shape::One),
            optional(
                "n_rows",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional(
                "row_index_name",
                Kind::Value(ValueType::String),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional(
                "row_index_offset",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "0",
            )
            .keyword_only(),
            held("glob", "True", Held::SeveralFiles),
            held("storage_options", "None", Held::Credential),
            held("credential_provider", "'auto'", Held::Credential),
            held("hive_partitioning", "None", Held::NotYetOffered),
            held("hive_schema", "None", Held::NotYetOffered),
            held("try_parse_hive_dates", "True", Held::NotYetOffered),
            held("include_file_paths", "None", Held::MachinePath),
            held("_record_batch_statistics", "False", Held::Private),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Reader,
    },
    Entry {
        id: EntryId("polars.scan_lines"),
        family: Family::Readers,
        accepts: &[],
        parameters: &[
            required("source", Kind::Path, Shape::One),
            optional("name", Kind::Value(ValueType::String), Shape::One, "'line'").keyword_only(),
            optional(
                "n_rows",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional(
                "row_index_name",
                Kind::Value(ValueType::String),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional(
                "row_index_offset",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "0",
            )
            .keyword_only(),
            held("glob", "True", Held::SeveralFiles),
            held("storage_options", "None", Held::Credential),
            held("credential_provider", "'auto'", Held::Credential),
            held("include_file_paths", "None", Held::MachinePath),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Reader,
    },
    Entry {
        id: EntryId("polars.scan_ndjson"),
        family: Family::Readers,
        accepts: &[],
        parameters: &[
            required("source", Kind::Path, Shape::One),
            optional("schema", COLUMN_DTYPE_PAIRS, Shape::One, "None")
                .keyword_only()
                .reading_no(NDJSON_UNREAD),
            optional("schema_overrides", COLUMN_DTYPE_PAIRS, Shape::One, "None")
                .keyword_only()
                .reading_no(NDJSON_UNREAD),
            optional(
                "infer_schema_length",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "N_INFER_DEFAULT",
            )
            .keyword_only()
            .or_none()
            .limited(LengthLimit::Positive),
            held("batch_size", "1024", Held::RunChoice),
            optional(
                "n_rows",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "None",
            )
            .keyword_only(),
            held("low_memory", "False", Held::RunChoice),
            optional(
                "row_index_name",
                Kind::Value(ValueType::String),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional(
                "row_index_offset",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "0",
            )
            .keyword_only(),
            boolean("ignore_errors", "False").keyword_only(),
            held("storage_options", "None", Held::Credential),
            held("credential_provider", "'auto'", Held::Credential),
            held("include_file_paths", "None", Held::MachinePath),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Reader,
    },
    Entry {
        id: EntryId("polars.scan_parquet"),
        family: Family::Readers,
        accepts: &[],
        parameters: &[
            required("source", Kind::Path, Shape::One),
            optional(
                "n_rows",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional(
                "row_index_name",
                Kind::Value(ValueType::String),
                Shape::One,
                "None",
            )
            .keyword_only(),
            optional(
                "row_index_offset",
                Kind::Value(ValueType::Integer),
                Shape::One,
                "0",
            )
            .keyword_only(),
            held("parallel", "'auto'", Held::RunChoice),
            held("use_statistics", "True", Held::RunChoice),
            held("hive_partitioning", "None", Held::NotYetOffered),
            held("glob", "True", Held::SeveralFiles),
            held("hidden_file_prefix", "None", Held::SeveralFiles),
            optional("schema", COLUMN_DTYPE_PAIRS, Shape::One, "None").keyword_only(),
            held("hive_schema", "None", Held::NotYetOffered),
            held("try_parse_hive_dates", "True", Held::NotYetOffered),
            held("low_memory", "False", Held::RunChoice),
            held("cache", "True", Held::RunChoice),
            held("storage_options", "None", Held::Credential),
            held("credential_provider", "'auto'", Held::Credential),
            held("include_file_paths", "None", Held::MachinePath),
            optional(
                "missing_columns",
                Kind::Choice(MISSING_COLUMNS),
                Shape::One,
                "'raise'",
            )
            .keyword_only(),
            optional(
                "extra_columns",
                Kind::Choice(EXTRA_COLUMNS),
                Shape::One,
                "'raise'",
            )
            .keyword_only(),
            held("cast_options", "None", Held::PythonObject),
            held("decryption", "None", Held::PythonObject),
            held("_expand_paths", "True", Held::Private),
            held("_column_mapping", "None", Held::Private),
            held("_default_values", "None", Held::Private),
            held("_deletion_files", "None", Held::Private),
            held("_table_statistics", "None", Held::Private),
            held("_table_statistics_tight", "False", Held::Private),
            held("_hive_partitions", "None", Held::Private),
            held("_row_count", "None", Held::Private),
            held("_source_sizes", "None", Held::Private),
            held("_resolve_heavy_sources", "None", Held::Private),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Reader,
    },
    Entry {
        id: EntryId("polars.struct"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            starred("exprs", EXPRESSION).with_at_least_one(),
            optional(
                "schema",
                Kind::Pairs(&Kind::Column, &Kind::Dtype),
                Shape::One,
                "None",
            )
            .keyword_only()
            .not_offered(),
            boolean("eager", "False").keyword_only().not_offered(),
            double_starred("named_exprs"),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.sum_horizontal"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            starred("exprs", EXPRESSION).with_at_least_one(),
            boolean("ignore_nulls", "True").keyword_only(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.time"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            optional("hour", EXPRESSION, Shape::One, "None"),
            optional("minute", EXPRESSION, Shape::One, "None"),
            optional("second", EXPRESSION, Shape::One, "None"),
            optional("microsecond", EXPRESSION, Shape::One, "None"),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.time_range"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            optional("start", EXPRESSION, Shape::One, "None").reading_a_scalar(ScalarForm::Scalar),
            optional("end", EXPRESSION, Shape::One, "None").reading_a_scalar(ScalarForm::Scalar),
            optional("interval", Kind::Duration, Shape::One, "'1h'"),
            optional("closed", Kind::Choice(CLOSED), Shape::One, "'both'").keyword_only(),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.time_ranges"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            optional("start", EXPRESSION, Shape::One, "None"),
            optional("end", EXPRESSION, Shape::One, "None"),
            optional("interval", Kind::Duration, Shape::One, "'1h'"),
            optional("closed", Kind::Choice(CLOSED), Shape::One, "'both'").keyword_only(),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
    Entry {
        id: EntryId("polars.union"),
        family: Family::Steps,
        accepts: &[],
        // The table of the step is the first of the tables, and `items` holds those after it.
        parameters: &[
            required("items", Kind::Table, Shape::Many),
            optional("how", Kind::Choice(CONCAT_HOW), Shape::One, "'vertical'").keyword_only(),
            // Deprecated, so no step gives it: `omitted.rs` lists it.
            boolean("strict", "None").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Frame,
    },
    Entry {
        id: EntryId("polars.when"),
        family: Family::Condition,
        accepts: &[],
        parameters: &[PREDICATES, CONSTRAINTS],
        laziness: Laziness::Lazy,
        kind: EntryKind::Condition,
    },
    Entry {
        id: EntryId("polars.zeros"),
        family: Family::Functions,
        accepts: &[],
        parameters: &[
            required("n", EXPRESSION, Shape::One).reading_a_scalar(ScalarForm::Scalar),
            optional("dtype", Kind::Dtype, Shape::One, "Float64"),
            boolean("eager", "False").keyword_only().not_offered(),
        ],
        laziness: Laziness::Lazy,
        kind: EntryKind::Function,
    },
];
