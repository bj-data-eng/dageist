//! What is chosen for the call that is offered: the dtypes of its arguments, its options and
//! what the expression knows of the value it follows.

use super::super::fields::{Fields, StructArgument};
use dageist_catalog::allowed::table::ResultLength;
use dageist_catalog::allowed::{Representative, ResultDtype};
use dageist_catalog::call::Constant;
use dageist_catalog::datetime::Parts as DatetimeParts;
use dageist_engine_contract::limits::LimitExceeded;
use dageist_engine_contract::polars::DurationUse;
use dageist_engine_contract::{Dtype, Rule, TimeUnit};

/// What a binning method gives, as far as its arguments and the value it follows say it: the
/// tables, measured with one list of breakpoints and no labels, say what none of the calls gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bins {
    /// The dtype of a bin: an `Enum` of the labels, or `UInt32`. `None` where the call does not
    /// say which.
    pub dtype: Option<Dtype>,
    /// Whether the call gives a `Struct` of the bin and the two breakpoints beside it.
    pub with_intervals: bool,
    /// The dtype of those breakpoints, where the walk knows it.
    pub breakpoint: Option<Dtype>,
}

/// What the walk says `Expr.rolling` gives of the expression it follows, which the tables,
/// measured on columns, do not say of every expression.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RolledResult<'a> {
    /// The dtype the call gives.
    pub result: &'a ResultDtype,
    /// Whether the call follows a column, as the tables measured it, so that what they say of
    /// how an expression ends there holds.
    pub of_a_column: bool,
}

/// What has been chosen for a call of an entry, so far as it decides what the
/// entry gives: the dtypes of the arguments given to its expression
/// parameters, the options set, and the dtype of the value an entry makes that
/// the tables cannot give.
///
/// No choice made is the [`Default`]: an entry that takes an expression it needs is
/// then judged for any dtype of argument that fits.
#[derive(Debug, Clone, Copy, Default)]
pub struct Chosen<'a> {
    pub(in crate::allowed) arguments: &'a [(&'a str, Representative)],
    pub(in crate::allowed) options: &'a [(&'a str, &'a str)],
    pub(super) unclassed: &'a [&'a str],
    pub(in crate::allowed) patterns: &'a [(&'a str, &'a str)],
    /// The JSON paths given to the parameters that hold one, each by the parameter's name and the
    /// string as entered.
    pub(in crate::allowed) json_paths: &'a [(&'a str, &'a str)],
    pub(super) durations: &'a [(&'a str, &'a str, DurationUse)],
    /// A round is given an `every` that is no string literal, which Polars parses at execution.
    pub(super) non_literal_every: bool,
    /// The components of the `Datetime` that `polars.datetime` is given.
    pub(super) datetime: Option<DatetimeParts>,
    /// What a call of `str.zfill` asks for, where it is given a `length` literal that Polars
    /// cannot write.
    pub(super) zfill_too_wide: Option<LimitExceeded>,
    /// The rule and the words that refuse the week mask the call is given, where it is one.
    pub(super) week_mask: Option<&'a (Rule, String)>,
    /// The rule and the words that refuse the lists of strings `replace_many` is given, where they
    /// are list literals.
    pub(super) replacement_lists: Option<&'a (Rule, String)>,
    /// What the walk says of the bins of a binning method.
    pub(in crate::allowed) bins: Option<&'a Bins>,
    pub(super) time_zones: &'a [(&'a str, Option<&'a str>)],
    pub(in crate::allowed) unit: Option<TimeUnit>,
    pub(in crate::allowed) width: Option<usize>,
    pub(in crate::allowed) zone: Option<&'a str>,
    pub(super) zone_clash: Option<(&'a str, &'a str)>,
    pub(super) gives: Option<Representative>,
    /// The dtype a call that gives the values another shape gives, which the walk works out of the
    /// dimensions it is given and the dtype it follows.
    pub(super) shaped: Option<&'a ResultDtype>,
    /// Whether the call gives the value of its body and not a `List`.
    pub(super) value_of_a_body: bool,
    /// What the walk says `Expr.rolling` gives of the expression it follows.
    pub(super) rolled: Option<RolledResult<'a>>,
    pub(super) result_length: Option<ResultLength>,
    /// The fields of the struct the call follows, where the expression knows them.
    pub(in crate::allowed) fields: Option<&'a Fields>,
    /// The fields of each argument that is a struct whose fields the expression knows, by the
    /// parameter that holds it.
    pub(in crate::allowed) argument_fields: &'a [(&'a str, &'a Fields)],
    /// The arguments that are a numeric literal without an explicit dtype, which adapts to what it
    /// is combined with.
    pub(in crate::allowed) literals_without_dtype: &'a [&'a str],
    /// The call follows a numeric literal without an explicit dtype, which stays dynamic in the
    /// result.
    pub(in crate::allowed) follows_a_literal_without_dtype: bool,
    /// How many other expressions stand beside this one in the list it is an item of: the other
    /// predicates of a filter.
    pub(in crate::allowed) among_others: usize,
    /// The expression is a null literal, which a `having` casts to a `Boolean` whatever its dtype,
    /// as every value of it is null.
    pub(in crate::allowed) null_literal: bool,
    /// The names the call is given, each by the parameter that holds it: the name of a field to
    /// read or drop, the new names of the fields, the name of a count.
    pub(in crate::allowed) names: &'a [(&'a str, &'a str)],
    /// The integers the call is given, each by the parameter that holds it.
    pub(in crate::allowed) integers: &'a [(&'a str, i64)],
    /// The floats the call is given, each by the parameter that holds it, where the call is a call
    /// of a document; `None` where the call is an offer, which is given no float yet.
    pub(in crate::allowed) floats: Option<&'a [(&'a str, f64)]>,
    /// What Polars reads of each expression the call is given, each by the parameter that holds
    /// it: the indices and the counts, as constant integers or as null.
    pub(in crate::allowed) constants: &'a [(&'a str, Constant)],
    /// The dtype a call that parses a string as a temporal value makes, where the call decides it:
    /// a `Date`, a `Time`, or a `Datetime` in the time unit and the time zone the call or its
    /// format gives.
    pub(super) strptime_dtype: Option<&'a Dtype>,
    /// The `Categorical` or `Enum` of the value the method follows, or inside its lists and
    /// arrays, where the expression knows it.
    pub(in crate::allowed) categories: Option<&'a Dtype>,
    /// The dtype in full of the value the method follows, where the expression follows it
    /// exactly: a column read, a typed value or a call that gathers expressions, through the calls
    /// that give the dtype they follow.
    pub(in crate::allowed) followed: Option<&'a Dtype>,
    /// The name the value the call follows is written under, where the expression knows it.
    pub(in crate::allowed) output_name: Option<&'a str>,
    /// What a call that makes a struct of what it is given is given, one for each.
    pub(in crate::allowed) struct_arguments: &'a [StructArgument<'a>],
}

impl<'a> Chosen<'a> {
    /// The dtypes of the arguments given to expression parameters, each by the
    /// parameter's name.
    #[must_use]
    pub const fn with_arguments(mut self, arguments: &'a [(&'a str, Representative)]) -> Self {
        self.arguments = arguments;
        self
    }

    /// The expression parameters that are given and whose dtype is not known, by name. The tables
    /// are not asked of them, but that they are given may decide what another is: `replace_strict`
    /// casts its replacements leniently where it is given a default.
    #[must_use]
    pub const fn with_unclassed(mut self, unclassed: &'a [&'a str]) -> Self {
        self.unclassed = unclassed;
        self
    }

    /// The options set, each by the parameter's name and the value as the option table writes it
    /// (`true`, `false`, `unset`, or the word of a choice), as
    /// [`options`](dageist_catalog::allowed::options) takes them. A method is refused for the
    /// options that Polars refuses.
    #[must_use]
    pub const fn with_options(mut self, options: &'a [(&'a str, &'a str)]) -> Self {
        self.options = options;
        self
    }

    /// The patterns given to pattern parameters, each by the parameter's name and the string as
    /// entered, where the string is a regular expression: a pattern that a Boolean such as
    /// `literal` makes a literal string is not one. A pattern Polars cannot compile is refused, and
    /// the capture groups of one given to a parameter that names the fields of what the method
    /// gives are what it gives.
    #[must_use]
    pub const fn with_patterns(mut self, patterns: &'a [(&'a str, &'a str)]) -> Self {
        self.patterns = patterns;
        self
    }

    /// The JSON paths given to the parameters that hold one, each by the parameter's name and the
    /// string as entered. A path Polars cannot compile is refused in Polars' words.
    #[must_use]
    pub const fn with_json_paths(mut self, json_paths: &'a [(&'a str, &'a str)]) -> Self {
        self.json_paths = json_paths;
        self
    }

    /// The durations given to parameters that hold a duration string, each by the parameter's name
    /// and the string as entered. A string Polars does not parse as a duration is refused in
    /// Polars' words, whatever follows it.
    #[must_use]
    pub const fn with_durations(
        mut self,
        durations: &'a [(&'a str, &'a str, DurationUse)],
    ) -> Self {
        self.durations = durations;
        self
    }

    /// Whether a round is given an `every` that is no string literal, which a naive `Datetime` or
    /// one in UTC is not rounded by: Polars parses it at execution, and divides by it in the time
    /// unit of the `Datetime`, which a zero `every` makes it panic on.
    #[must_use]
    pub const fn with_non_literal_every(mut self, non_literal: bool) -> Self {
        self.non_literal_every = non_literal;
        self
    }

    /// The components of the `Datetime` that `polars.datetime` is given.
    #[must_use]
    pub const fn with_datetime(mut self, datetime: Option<DatetimeParts>) -> Self {
        self.datetime = datetime;
        self
    }

    /// What a call of `str.zfill` asks for where it is given a `length` literal that Polars cannot
    /// write, which the rule `zfill-width-fits` refuses.
    #[must_use]
    pub const fn with_zfill_too_wide(mut self, asked: Option<LimitExceeded>) -> Self {
        self.zfill_too_wide = asked;
        self
    }

    /// The refusal of the week mask a call is given, which the rules `week-mask-is-seven-flags` and
    /// `week-mask-has-a-business-day` hold.
    #[must_use]
    pub const fn with_week_mask(mut self, refused: Option<&'a (Rule, String)>) -> Self {
        self.week_mask = refused;
        self
    }

    /// The refusal of the two lists of strings `replace_many` is given, which the rules
    /// `replacement-lists-hold-no-null` and `replacement-list-meets-the-patterns` hold.
    #[must_use]
    pub const fn with_replacement_lists(mut self, refused: Option<&'a (Rule, String)>) -> Self {
        self.replacement_lists = refused;
        self
    }

    /// What the walk says of the bins of a binning method.
    #[must_use]
    pub const fn with_bins(mut self, bins: Option<&'a Bins>) -> Self {
        self.bins = bins;
        self
    }

    /// The time zones given to parameters that take one, each by the parameter's name and the
    /// string as entered, or `None` for a call given no time zone. A string Polars does not read
    /// as a time zone is refused in Polars' words, whatever follows it, and a call gives a
    /// `Datetime` in the time zone, or a naive one where it is given none.
    #[must_use]
    pub const fn with_time_zones(mut self, time_zones: &'a [(&'a str, Option<&'a str>)]) -> Self {
        self.time_zones = time_zones;
        self
    }

    /// The two time zones of the `Datetime` values a method is given, where they differ: the one
    /// it follows and the one of an operand it is compared with, subtracted by, filled with or
    /// bound by. Polars finds no supertype of them, which is refused whatever follows.
    #[must_use]
    pub const fn with_zone_clash(mut self, clash: Option<(&'a str, &'a str)>) -> Self {
        self.zone_clash = clash;
        self
    }

    /// The dtype that a call that gives the values another shape gives, where the walk works it
    /// out: the tables, measured with one dimension, do not say it. What may end the expression
    /// there is asked of it.
    #[must_use]
    pub(crate) const fn shaped(mut self, result: Option<&'a ResultDtype>) -> Self {
        self.shaped = result;
        self
    }

    /// The same, where `gives_the_value` says that the call gives the value of its body and not a
    /// `List`, as `list.agg` does of a scalar one: what the tables record of how the call ends,
    /// measured after a body of each element, does not hold of it.
    pub(crate) const fn giving_the_value_of_a_body(mut self, gives_the_value: bool) -> Self {
        self.value_of_a_body = gives_the_value;
        self
    }

    /// What the walk says `Expr.rolling` gives of the expression it follows.
    #[must_use]
    pub(crate) const fn rolled(mut self, rolled: Option<RolledResult<'a>>) -> Self {
        self.rolled = rolled;
        self
    }

    /// The time unit of the `Datetime` or the `Duration` the method follows, where the expression
    /// knows it. The tables were measured on microseconds, so a method that keeps the time unit
    /// gives the one it follows, and a duration is asked of Polars on a `Datetime` in it.
    #[must_use]
    pub const fn following(mut self, unit: Option<TimeUnit>) -> Self {
        self.unit = unit;
        self
    }

    /// The width of the `Array` the method follows, where the expression knows it. The tables
    /// measured arrays at one width, so an array the call gives is written at this one.
    #[must_use]
    pub const fn following_width(mut self, width: Option<usize>) -> Self {
        self.width = width;
        self
    }

    /// The expression is a null literal.
    #[must_use]
    pub const fn of_a_null_literal(mut self, null: bool) -> Self {
        self.null_literal = null;
        self
    }

    /// How many other expressions stand beside this one in the list of items it is one of.
    #[must_use]
    pub const fn among_others(mut self, others: usize) -> Self {
        self.among_others = others;
        self
    }

    /// The arguments that are a numeric literal without an explicit dtype, by the parameter that
    /// holds each.
    #[must_use]
    pub const fn with_literals_without_dtype(mut self, literals: &'a [&'a str]) -> Self {
        self.literals_without_dtype = literals;
        self
    }

    /// That the call follows a numeric literal without an explicit dtype, as a method does after
    /// such a literal root.
    #[must_use]
    pub(crate) const fn following_a_literal_without_dtype(mut self, open: bool) -> Self {
        self.follows_a_literal_without_dtype = open;
        self
    }

    /// The fields of each argument that is a struct whose fields the expression knows, by the
    /// parameter that holds it.
    #[must_use]
    pub const fn with_argument_fields(mut self, fields: &'a [(&'a str, &'a Fields)]) -> Self {
        self.argument_fields = fields;
        self
    }

    /// The `Categorical` or `Enum` of the value the method follows, or inside its lists and
    /// arrays, where the expression knows it: what `to_physical` and the bounds of the dtype give
    /// is the unsigned integer of its codes.
    #[must_use]
    pub const fn following_categories(mut self, categories: Option<&'a Dtype>) -> Self {
        self.categories = categories;
        self
    }

    /// The dtype in full of the value the method follows, where the expression follows it
    /// exactly, which a field made of that value is written with.
    #[must_use]
    pub(crate) const fn following_dtype(mut self, followed: Option<&'a Dtype>) -> Self {
        self.followed = followed;
        self
    }

    /// The fields of the struct the call follows, where the expression knows them.
    #[must_use]
    pub const fn following_fields(mut self, fields: Option<&'a Fields>) -> Self {
        self.fields = fields;
        self
    }

    /// The names the call is given, each as `(parameter, name)`, in order: the fields it reads or
    /// drops, the names it gives the fields, the name it gives a count.
    #[must_use]
    pub const fn with_names(mut self, names: &'a [(&'a str, &'a str)]) -> Self {
        self.names = names;
        self
    }

    /// The integers the call is given, each as `(parameter, integer)`: how many parts a string is
    /// split into.
    #[must_use]
    pub const fn with_integers(mut self, integers: &'a [(&'a str, i64)]) -> Self {
        self.integers = integers;
        self
    }

    /// The floats a call of a document is given, each as `(parameter, float)`: the decay of an
    /// exponentially weighted method.
    #[must_use]
    pub const fn with_floats(mut self, floats: &'a [(&'a str, f64)]) -> Self {
        self.floats = Some(floats);
        self
    }

    /// The dtype a call that parses a string as a temporal value makes, as the call decides it: the
    /// tables were measured with no format, no time unit and no time zone, and give the class of
    /// what it makes alone.
    #[must_use]
    pub const fn with_strptime_dtype(mut self, dtype: Option<&'a Dtype>) -> Self {
        self.strptime_dtype = dtype;
        self
    }

    /// What Polars reads of each expression the call is given as a constant integer, each by
    /// the parameter that holds it.
    #[must_use]
    pub const fn with_constants(mut self, constants: &'a [(&'a str, Constant)]) -> Self {
        self.constants = constants;
        self
    }

    /// The name the value the call follows is written under, where the expression knows it: the
    /// column a `value_counts` names its values by.
    #[must_use]
    pub const fn named(mut self, name: Option<&'a str>) -> Self {
        self.output_name = name;
        self
    }

    /// What a function that makes a struct is given, one for each field it makes: the name that
    /// each is written under and the dtype it has, as far as they are known.
    #[must_use]
    pub const fn with_struct_arguments(
        mut self,
        struct_arguments: &'a [StructArgument<'a>],
    ) -> Self {
        self.struct_arguments = struct_arguments;
        self
    }

    /// The time zone of the `Datetime` the method follows, where the expression knows it by name: a
    /// duration given to the method is read in it, and Polars reads days and hours together only
    /// in UTC, where a day is always 24 hours.
    #[must_use]
    pub const fn in_zone(mut self, zone: Option<&'a str>) -> Self {
        self.zone = zone;
        self
    }

    /// The dtype the entry gives, where the call decides it and the tables
    /// cannot: the column `polars.col` reads, the literal `polars.lit` makes
    /// when it is given a dtype, the values of a condition that `otherwise`
    /// ends. The tables give what a method gives, so a method ignores it.
    #[must_use]
    pub const fn giving(mut self, dtype: Representative) -> Self {
        self.gives = Some(dtype);
        self
    }

    /// That the entry gives many values, as a connected list does, and not a scalar as a literal
    /// does. An entry that makes a value gives a scalar unless told so; a method's result length is
    /// the table's.
    #[must_use]
    pub const fn giving_many(self) -> Self {
        self.giving_result_length(ResultLength::FrameLength)
    }

    /// That the values the call gives have the `result_length`. This is for a length that the
    /// arguments decide. The tables measured one receiver with arguments of columns, so they do not
    /// say it. A method that is given an operand of many values gives many values of a scalar. One
    /// that takes the values of its argument gives as many as it does. It decides whether the
    /// expression may end where it does.
    #[must_use]
    pub const fn giving_result_length(mut self, result_length: ResultLength) -> Self {
        self.result_length = Some(result_length);
        self
    }

    /// That the entry gives a scalar, as a function of scalars does: a function that makes a
    /// `Datetime` of literals. A function that is the root of an expression and takes expressions
    /// gives as many values as its widest argument. The tables, measured with columns, do not say
    /// this.
    #[must_use]
    pub const fn giving_one(self) -> Self {
        self.giving_result_length(ResultLength::Scalar)
    }
}
