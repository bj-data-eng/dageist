//! What is chosen for the call that is offered: the dtypes of its arguments, its options and
//! what the chain knows of the value it follows.

use super::super::fields::{Fields, Input};
use dageist_catalog::allowed::Representative;
use dageist_catalog::allowed::table::Shape;
use dageist_catalog::call::Constant;
use dageist_catalog::moment::Parts as MomentParts;
use dageist_engine_contract::limits::LimitExceeded;
use dageist_engine_contract::polars::DurationUse;
use dageist_engine_contract::{Dtype, Rule, TimeUnit};

/// What has been chosen for a call of an entry, so far as it decides what the
/// entry gives: the dtypes of the arguments given to its expression
/// parameters, the options set, and the dtype of the value an entry makes that
/// the tables cannot give.
///
/// Nothing chosen is the [`Default`]: an entry that takes an expression it needs is
/// then judged for any dtype of argument that fits.
#[derive(Debug, Clone, Copy, Default)]
pub struct Chosen<'a> {
    pub(in crate::allowed) arguments: &'a [(&'a str, Representative)],
    pub(in crate::allowed) options: &'a [(&'a str, &'a str)],
    pub(super) unclassed: &'a [&'a str],
    pub(in crate::allowed) patterns: &'a [(&'a str, &'a str)],
    /// The JSON paths given to the parameters that hold one, each by the parameter's name and the text
    /// as typed.
    pub(in crate::allowed) json_paths: &'a [(&'a str, &'a str)],
    pub(super) durations: &'a [(&'a str, &'a str, DurationUse)],
    /// A round is given a length that is no text typed in, which Polars reads when it runs the rows.
    pub(super) unread_rounds: bool,
    /// The parts of the moment that `polars.datetime` is given.
    pub(super) moment: Option<MomentParts>,
    /// What a call of `str.zfill` asks for, where it is given a width typed in that Polars cannot
    /// write.
    pub(super) zfill_too_wide: Option<LimitExceeded>,
    /// The rule and the words that refuse the week mask the call is given, where it is one.
    pub(super) week_mask: Option<&'a (Rule, String)>,
    /// The rule and the words that refuse the lists of texts `replace_many` is given, where they are
    /// typed in.
    pub(super) replacement_lists: Option<&'a (Rule, String)>,
    pub(super) time_zones: &'a [(&'a str, Option<&'a str>)],
    pub(in crate::allowed) unit: Option<TimeUnit>,
    pub(in crate::allowed) width: Option<usize>,
    pub(in crate::allowed) zone: Option<&'a str>,
    pub(super) zone_clash: Option<(&'a str, &'a str)>,
    pub(super) gives: Option<Representative>,
    pub(super) shape: Option<Shape>,
    /// The fields of the struct the call follows, where the chain knows them.
    pub(in crate::allowed) fields: Option<&'a Fields>,
    /// The fields of each argument that is a struct whose fields the chain knows, by the parameter
    /// that holds it.
    pub(in crate::allowed) argument_fields: &'a [(&'a str, &'a Fields)],
    /// The arguments that are a number typed without a dtype, which adapts to what it meets.
    pub(in crate::allowed) open_numbers: &'a [&'a str],
    /// The call follows a number typed without a dtype, which it keeps open in what it makes.
    pub(in crate::allowed) follows_an_open_number: bool,
    /// How many other expressions stand beside this one in the list it is an item of: the other
    /// predicates of a filter.
    pub(in crate::allowed) among_others: usize,
    /// The chain is a null literal, which a `having` casts to a `Boolean` whatever its dtype, as
    /// every value of it is null.
    pub(in crate::allowed) null_literal: bool,
    /// The names the call is given, each by the parameter that holds it: the name of a field to read
    /// or drop, the new names of the fields, the name of a count.
    pub(in crate::allowed) names: &'a [(&'a str, &'a str)],
    /// The whole numbers the call is given, each by the parameter that holds it.
    pub(in crate::allowed) numbers: &'a [(&'a str, i64)],
    /// The numbers with a fraction the call is given, each by the parameter that holds it, where the
    /// call is a call of a document; none where the call is an offer, which is given none yet.
    pub(in crate::allowed) floats: Option<&'a [(&'a str, f64)]>,
    /// What Polars reads of each expression the call is given, each by the parameter that holds it:
    /// the places and the counts, as constant whole numbers or as what is none.
    pub(in crate::allowed) constants: &'a [(&'a str, Constant)],
    /// The dtype a call that reads text as a time makes, where the call decides it: a date, a time of
    /// day, or a moment in the unit and the zone the call or its format gives.
    pub(super) read_as: Option<&'a Dtype>,
    /// The name the value the call follows is written under, where the chain knows it.
    pub(in crate::allowed) output_name: Option<&'a str>,
    /// What a call that makes a struct of what it is given is given, one for each.
    pub(in crate::allowed) inputs: &'a [Input<'a>],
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
    /// converts what replaces leniently where it is given a default.
    #[must_use]
    pub const fn with_unclassed(mut self, unclassed: &'a [&'a str]) -> Self {
        self.unclassed = unclassed;
        self
    }

    /// The options set, each by the parameter's name and the value as the
    /// option table writes it (`true`, `false`, `unset`, or the word of a
    /// choice), as [`options`] takes them. A method is refused for the options
    /// that Polars refuses.
    #[must_use]
    pub const fn with_options(mut self, options: &'a [(&'a str, &'a str)]) -> Self {
        self.options = options;
        self
    }

    /// The patterns given to pattern parameters, each by the parameter's name and the text as
    /// typed, where the text is a regular expression: a pattern that a flag such as `literal`
    /// makes plain text is not one. A text Polars cannot compile is refused, and the groups of one
    /// given to a parameter that names the fields of what the method gives are what it gives.
    #[must_use]
    pub const fn with_patterns(mut self, patterns: &'a [(&'a str, &'a str)]) -> Self {
        self.patterns = patterns;
        self
    }

    /// The JSON paths given to the parameters that hold one, each by the parameter's name and the text
    /// as typed. A path Polars cannot compile is refused in Polars' words.
    #[must_use]
    pub const fn with_json_paths(mut self, json_paths: &'a [(&'a str, &'a str)]) -> Self {
        self.json_paths = json_paths;
        self
    }

    /// The durations given to parameters that hold a duration string, each by the parameter's name
    /// and the text as typed. A text Polars does not read as a duration is refused in Polars' words,
    /// whatever follows it.
    #[must_use]
    pub const fn with_durations(
        mut self,
        durations: &'a [(&'a str, &'a str, DurationUse)],
    ) -> Self {
        self.durations = durations;
        self
    }

    /// Whether a round is given a length that is no text typed in, which a moment with no zone or in
    /// UTC is not rounded by: Polars reads it when it runs the rows, and divides by it in the unit of
    /// the moment, which a length of nothing makes it panic on.
    #[must_use]
    pub const fn with_unread_rounds(mut self, unread: bool) -> Self {
        self.unread_rounds = unread;
        self
    }

    /// The parts of the moment that `polars.datetime` is given.
    #[must_use]
    pub const fn with_moment(mut self, moment: Option<MomentParts>) -> Self {
        self.moment = moment;
        self
    }

    /// What a call of `str.zfill` asks for where it is given a width typed in that Polars cannot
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

    /// The refusal of the two lists of texts `replace_many` is given, which the rules
    /// `replacement-lists-hold-no-null` and `replacement-list-meets-the-patterns` hold.
    #[must_use]
    pub const fn with_replacement_lists(mut self, refused: Option<&'a (Rule, String)>) -> Self {
        self.replacement_lists = refused;
        self
    }

    /// The time zones given to parameters that take one, each by the parameter's name and the text
    /// as typed, or none for a call given no zone. A text Polars does not read as a time zone is
    /// refused in Polars' words, whatever follows it, and a call gives a moment in the zone, or in
    /// none where it is given none.
    #[must_use]
    pub const fn with_time_zones(mut self, time_zones: &'a [(&'a str, Option<&'a str>)]) -> Self {
        self.time_zones = time_zones;
        self
    }

    /// The two zones of the moments a method is given, where they differ: the one it follows and the
    /// one of an operand it is compared with, subtracted by, filled with or bound by. Polars finds
    /// no dtype that they have in common, which is refused whatever follows.
    #[must_use]
    pub const fn with_zone_clash(mut self, clash: Option<(&'a str, &'a str)>) -> Self {
        self.zone_clash = clash;
        self
    }

    /// The unit the moment or the length of time the method follows is counted in, where the chain
    /// knows it. The tables were measured on microseconds, so a method that keeps the unit gives
    /// the one it follows, and a duration is asked of Polars on a moment counted in it.
    #[must_use]
    pub const fn following(mut self, unit: Option<TimeUnit>) -> Self {
        self.unit = unit;
        self
    }

    /// The width of the array the method follows, where the chain knows it. The tables measured
    /// arrays at one width, so an array the call gives is written at this one.
    #[must_use]
    pub const fn following_width(mut self, width: Option<usize>) -> Self {
        self.width = width;
        self
    }

    /// The chain is a null literal.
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

    /// The arguments that are a number typed without a dtype, by the parameter that holds each.
    #[must_use]
    pub const fn with_open_numbers(mut self, numbers: &'a [&'a str]) -> Self {
        self.open_numbers = numbers;
        self
    }

    /// That the call follows a number typed without a dtype, as the first call of an expression
    /// that starts with one does.
    #[must_use]
    pub(crate) const fn following_an_open_number(mut self, open: bool) -> Self {
        self.follows_an_open_number = open;
        self
    }

    /// The fields of each argument that is a struct whose fields the chain knows, by the parameter
    /// that holds it.
    #[must_use]
    pub const fn with_argument_fields(mut self, fields: &'a [(&'a str, &'a Fields)]) -> Self {
        self.argument_fields = fields;
        self
    }

    /// The fields of the struct the call follows, where the chain knows them.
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

    /// The whole numbers the call is given, each as `(parameter, number)`: how many pieces a text
    /// is split into.
    #[must_use]
    pub const fn with_numbers(mut self, numbers: &'a [(&'a str, i64)]) -> Self {
        self.numbers = numbers;
        self
    }

    /// The numbers with a fraction a call of a document is given, each as `(parameter, number)`: the
    /// decay of an exponentially weighted method.
    #[must_use]
    pub const fn with_floats(mut self, floats: &'a [(&'a str, f64)]) -> Self {
        self.floats = Some(floats);
        self
    }

    /// The dtype a call that reads text as a time makes, as the call decides it: the tables were
    /// measured with no format, no unit and no zone, and give the class of what it makes alone.
    #[must_use]
    pub const fn reading_as(mut self, dtype: Option<&'a Dtype>) -> Self {
        self.read_as = dtype;
        self
    }

    /// What Polars reads of each expression the call is given as a constant whole number, each by
    /// the parameter that holds it.
    #[must_use]
    pub const fn with_constants(mut self, constants: &'a [(&'a str, Constant)]) -> Self {
        self.constants = constants;
        self
    }

    /// The name the value the call follows is written under, where the chain knows it: the column a
    /// count of values names its values by.
    #[must_use]
    pub const fn named(mut self, name: Option<&'a str>) -> Self {
        self.output_name = name;
        self
    }

    /// What a function that makes a struct is given, one for each field it makes: the name that
    /// each is written under and the dtype it has, as far as they are known.
    #[must_use]
    pub const fn with_inputs(mut self, inputs: &'a [Input<'a>]) -> Self {
        self.inputs = inputs;
        self
    }

    /// The time zone of the moment the method follows, where the chain knows it by name: a length
    /// of time given to the method is read in it, and Polars reads days and hours together only in
    /// UTC, where a day is always 24 hours.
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

    /// That the values the entry gives are many, as those of a connected list
    /// are, and not one as a literal's is. An entry that makes a value gives
    /// one unless told so; a method's shape is the table's.
    #[must_use]
    pub const fn giving_many(self) -> Self {
        self.giving_shape(Shape::Many)
    }

    /// That the values the call gives are of `shape`, where the arguments it is given decide it
    /// and the tables, which measured one receiver and arguments of columns, do not: a method that
    /// is given an operand of many values gives many of one, and one that takes the values of its
    /// argument gives as many as it does. It decides whether the chain may end where it does.
    #[must_use]
    pub const fn giving_shape(mut self, shape: Shape) -> Self {
        self.shape = Some(shape);
        self
    }

    /// That the values the entry gives are one, as those of a function are that is given nothing
    /// but one value each: a function that makes a moment of literals. A start that takes
    /// expressions gives as many values as its widest argument, which the tables, measured with
    /// columns, do not say.
    #[must_use]
    pub const fn giving_one(self) -> Self {
        self.giving_shape(Shape::One)
    }
}
