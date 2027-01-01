//! The judgment of a call at an `InsertionPoint`: the rules first, then the tables, then how it may
//! end.

mod refusals;

use super::super::fields;
use super::super::fields::{Fields, Gives, StructArgument};
use super::chosen::Chosen;
use super::insertion_point::{After, ConditionState, InsertionPoint};
use super::outcome::{Allowance, Ending, Unknown};
use dageist_catalog::allowed::table::{
    Outcome, Produces, ResultLength, Tables, coerces, is_method, is_read_apart_from_structs,
    measured_classes, restored, stands_as, subject_of,
};
use dageist_catalog::allowed::{
    Inner, Outer, ReceiverFit, Representative, ResultDtype, boolean_needed, check_casts,
    check_options, count_refusal, default_word, forbids_end, inner_struct, measured_as_of,
    on_receiver, options, recorded_refusal, rule_refusal, rule_refusal_because,
    width_of_an_array_slice,
};
use dageist_catalog::datetime::nanosecond_refusal;
use dageist_catalog::{Applies, EXPR_ROLLING, Entry, Kind, Role};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{Dtype, EngineError, Refusal, Rule, TimeUnit, resolve_time_zone};

/// Whether the `Array` that the call of `id` gives of an `Array` is as wide as the one it follows,
/// among the calls that give one: a `reshape` makes the widths of its dimensions, and a document
/// names no width of an `Array` for a cast. Every other call gives the values of the `Array` that
/// it follows, or refuses an operand of another width.
pub(crate) fn keeps_the_width(id: &str) -> bool {
    !matches!(id, "Expr.cast" | "Expr.reshape")
}

/// The result that is a `Datetime` in the time unit `unit`, in the time zone `zone` or naive.
pub(super) fn datetime(unit: TimeUnit, zone: Option<&str>) -> ResultDtype {
    ResultDtype::of_dtype(Dtype::Datetime(unit, zone.map(str::to_owned)))
}

/// The options chosen that are given in place of another parameter, which a method with them stands
/// in a context in the form of.
fn form_of(entry: &Entry, chosen: &Chosen<'_>) -> Vec<(&'static str, String)> {
    entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.in_place_of().is_some())
        .filter_map(|parameter| {
            let word = chosen
                .options
                .iter()
                .find(|(name, _)| *name == parameter.name())?
                .1;
            (default_word(parameter).as_deref() != Some(word))
                .then(|| (parameter.name(), word.to_owned()))
        })
        .collect()
}

/// What the option table says the options chosen give.
enum OptionsGive {
    /// They change no result the table records: no option is set to other than
    /// its default.
    AllDefaults,
    /// The lines that bear on them agree on this.
    Gives(Produces),
    /// The lines that bear on them give different results.
    Unknown,
}

/// What a function that combines its expressions in their supertype and fills their nulls gives
/// where it is told not to: the tables measured each pair of dtypes with the fill, which Polars
/// refuses for a `List`, an `Array` and a `Struct`, so that a refusal by the fill says nothing of
/// a call that does not make it. Polars then adds the values as they are, which it does for a
/// `List` or an `Array` of numeric or `Boolean` values and refuses for one of any other inner
/// dtype, so that a refusal stands where one of the expressions is such a `List` or `Array`. What
/// the option table says of the one dtype that the expressions share is what they give then; of
/// expressions of more than one class, the walk does not know the dtype.
fn skipped_fill(
    entry: &Entry,
    lines: &[(&str, Representative)],
    options: &[(&str, &str)],
    refusal: &Refusal,
) -> Option<ReceiverFit> {
    if !options.contains(&("ignore_nulls", "false"))
        || !refusal
            .reason()
            .contains("fill null strategy not yet supported")
        || lines.iter().any(|(_, class)| !is_added_as_it_is(*class))
    {
        return None;
    }
    let first = lines.first()?.1;
    let alike = lines.iter().all(|(_, class)| *class == first);
    match read_options(entry, Some(first), options) {
        OptionsGive::Gives(produces) => Some(ReceiverFit {
            result: alike.then_some(produces.result),
            result_length: produces.result_length,
        }),
        _ => None,
    }
}

/// Whether Polars adds a value of `class` as it is, where it does not fill its nulls first: all but
/// a `List` or an `Array` whose inner dtype is not numeric or `Boolean`.
const fn is_added_as_it_is(class: Representative) -> bool {
    match class {
        Representative::List(element) | Representative::Array(element) => matches!(
            element,
            Inner::Int8
                | Inner::Int16
                | Inner::Int32
                | Inner::Int64
                | Inner::Int128
                | Inner::UInt8
                | Inner::UInt16
                | Inner::UInt32
                | Inner::UInt64
                | Inner::UInt128
                | Inner::Float16
                | Inner::Float32
                | Inner::Float64
                | Inner::Boolean
        ),
        _ => true,
    }
}

/// What the option table says the options `chosen` of `entry` give. An option
/// set to its default is not a choice. One option chosen is read from the lines
/// that set it with every other option at its default, and more from the line
/// of each pair of them; where those lines give different results, the result
/// is not known.
fn read_options(
    entry: &Entry,
    receiver: Option<Representative>,
    chosen: &[(&str, &str)],
) -> OptionsGive {
    let tables = Tables::committed();
    let id = entry.id().as_str();
    let parameter = |name: &str| entry.parameters().iter().find(|found| found.name() == name);
    let changed: Vec<(&str, &str)> = chosen
        .iter()
        .copied()
        .filter(|(name, word)| {
            parameter(name).is_some_and(|found| default_word(found).as_deref() != Some(word))
        })
        .collect();
    let at_default = |(name, word): &(&str, String)| {
        parameter(name).is_some_and(|found| default_word(found).as_deref() == Some(word.as_str()))
    };
    let is_chosen = |(name, word): &(&str, String)| {
        changed
            .iter()
            .any(|(chosen_name, chosen_word)| chosen_name == name && chosen_word == word)
    };
    let Some(read_receiver) = measured_as_of(id, receiver) else {
        return OptionsGive::AllDefaults;
    };
    // A call given the dtype it gives, as a cast is, gives that dtype whatever it follows, so what
    // it gives is not the class the line was read for that it merely equals.
    let by_a_word = changed
        .iter()
        .any(|(name, _)| parameter(name).is_some_and(|found| found.kind() == Kind::Dtype));
    let mut gives: Vec<Produces> = Vec::new();
    for (line, outcome) in tables.options.of(id, read_receiver) {
        let bears = match changed.as_slice() {
            [] => false,
            [_] => {
                line.iter().any(is_chosen)
                    && line
                        .iter()
                        .all(|option| is_chosen(option) || at_default(option))
            }
            _ => line.len() > 1 && line.iter().all(is_chosen),
        };
        if bears
            && let Outcome::Allowed(Some(produces)) = if by_a_word {
                outcome.clone()
            } else {
                restored(outcome, &[receiver], &[read_receiver])
            }
        {
            gives.push(produces);
        }
    }
    let Some(first) = gives.first().cloned() else {
        return OptionsGive::AllDefaults;
    };
    if gives.iter().all(|produces| *produces == first) {
        OptionsGive::Gives(first)
    } else {
        OptionsGive::Unknown
    }
}

/// The expression parameters of which a call has to be given one for Polars to
/// execute it, and for the option table to be read: a window is grouped by
/// `partition_by` or ordered by `order_by`, and Polars refuses one given
/// neither, whatever its options. The table was measured with both, and Polars
/// gives a window the same result with either alone.
fn measured_with(entry: &Entry) -> &'static [&'static str] {
    match entry.id().as_str() {
        "Expr.over" => &["partition_by", "order_by"],
        _ => &[],
    }
}

pub(super) enum JudgeError {
    Refused(Refusal),
    Engine(EngineError),
}

impl From<Refusal> for JudgeError {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

impl From<EngineError> for JudgeError {
    fn from(error: EngineError) -> Self {
        Self::Engine(error)
    }
}

pub(super) fn judge(
    entry: &'static Entry,
    insertion_point: &InsertionPoint,
    chosen: &Chosen<'_>,
    questions: QuestionContext<'_>,
) -> Result<Allowance, JudgeError> {
    let refuse = |refusal| Err(JudgeError::Refused(refusal));
    let id = entry.id().as_str();
    let tables = Tables::committed();
    if let Some(refusal) = refusals::by_structure(entry, insertion_point) {
        return refuse(refusal);
    }
    if let Some(refusal) = refusals::by_rules(entry, insertion_point, chosen) {
        return refuse(refusal);
    }
    // What the call says of a struct: a field that does not exist, names that do not fit, or
    // fields made.
    let receiver_class = match insertion_point.after {
        After::Value { dtype, .. } => Some(dtype),
        _ => None,
    };
    let struct_gives = if id == "Expr.str.extract_groups" {
        fields::pattern_gives(chosen, questions)?
    } else {
        fields::gives(entry, receiver_class, chosen)
            .map_err(|(rule, said)| rule_refusal_because(rule, &said))?
    };
    // A filter's predicate is one column. The tables measured an unnest on a struct of two fields,
    // so a struct of one, which is one column, is judged as the field it is, and one of no field,
    // which Polars expands to no expression, is refused.
    if struct_gives
        .columns()
        .is_some_and(|columns| columns.len() != 1)
        && insertion_point.context.outer() == Outer::Filter
        && insertion_point.context.nested().is_none()
        && chosen.among_others == 0
    {
        return refuse(rule_refusal(Rule::OneColumnIsNeeded));
    }
    // Arithmetic on a struct is done field by field, each by its own dtype and that of the other
    // operand. It differs for each call: a struct of numeric fields is added to a numeric value. A
    // `String` field refuses that value, and a `List` field is added as a list. The tables measured
    // one struct, of an integer and a string, so they say nothing of the others.
    let struct_arithmetic = is_method(entry)
        && entry.family() == dageist_catalog::Family::Arithmetic
        && (receiver_class == Some(Representative::Struct)
            || chosen
                .arguments
                .iter()
                .any(|(_, class)| *class == Representative::Struct));
    // A struct combined with a struct whose fields differ is cast field by field, and Polars
    // refuses or not by what the fields are, which the tables, measured on one struct, do not say.
    // It does the same for the `Struct` that a `List` or an `Array` holds, and there the walk
    // tells the two alike only where it knows the fields of both.
    let follows_a_struct = receiver_class.is_some_and(Representative::holds_a_struct);
    let of_a_list_of_structs = receiver_class.is_some_and(Representative::is_of_structs)
        || chosen
            .arguments
            .iter()
            .any(|(_, class)| class.is_of_structs());
    let fields_of_argument = |name: &str| {
        chosen
            .argument_fields
            .iter()
            .find(|(held, _)| *held == name)
            .map(|(_, fields)| *fields)
    };
    let supertype_of_other_fields = is_method(entry)
        && follows_a_struct
        && (chosen.fields.is_some_and(|receiver| {
            chosen
                .argument_fields
                .iter()
                .any(|(_, argument)| *argument != receiver)
        }) || of_a_list_of_structs
            && chosen.arguments.iter().any(|(name, class)| {
                class.holds_a_struct()
                    && (chosen.fields.is_none() || fields_of_argument(name).is_none())
            }));
    // The line of the class that stands for the receiver says nothing of two forms, which are not
    // judged. A null given as a count or a share after a list or an array of structs: the tables
    // measured a method that does not tell the inner dtypes apart on a list of numbers, with a
    // number cast to the dtype of the argument. And a list or an array of structs beside a list
    // of nulls or strings that the method is not measured on, on either side.
    let sibling_says_nothing = receiver_class.is_some_and(|receiver| {
        chosen.arguments.iter().any(|(name, argument)| {
            (receiver.is_of_structs()
                && !measured_classes(id).contains(&receiver)
                && *argument == Representative::Null
                && entry.parameter(name).is_some_and(|parameter| {
                    matches!(parameter.role(), Role::Count | Role::Length | Role::Share)
                }))
                || is_read_apart_from_structs(id, receiver, *argument)
        })
    });
    // What Polars always refuses of it is refused, in its words.
    if struct_arithmetic
        && let Some(refusal) = fields::arithmetic_refused(entry, receiver_class, chosen)
    {
        return refuse(refusal);
    }
    let policy = questions.time_zone_policy();
    let resolve_zone = |text: &str| resolve_time_zone(text, policy);
    if let Some(refusal) =
        refusals::in_polars_words(insertion_point, chosen, questions, resolve_zone)?
    {
        return refuse(refusal);
    }
    // What the options set are refused for, on the dtype of the value the method follows.
    if is_method(entry) && !struct_arithmetic && !supertype_of_other_fields && !sibling_says_nothing
    {
        let receiver = match insertion_point.after {
            After::Value { dtype, .. } => Some(dtype),
            _ => None,
        };
        // An argument given is refused before an option is: the line of the call that has it says
        // what Polars does of the call, where the option is measured with none.
        if let Some(dtype) = receiver
            && !chosen.arguments.is_empty()
        {
            on_receiver(
                entry,
                Some(dtype),
                chosen.arguments,
                chosen.unclassed,
                chosen.options,
            )?;
        }
        check_options(entry, receiver, chosen.options)?;
        check_casts(entry, chosen.arguments, chosen.unclassed, chosen.options)?;
    }
    // What the tables say of a root function that takes expressions: it has no
    // receiver, so each argument is judged by its own line, and its options by the lines of the
    // dtype of its first expression. An option decides what the first accepts where one is set, as
    // a count of days is read of a `Date` that a count of seconds refuses, so the line of the dtype
    // table, measured with the options at their defaults, is not asked of that argument then.
    let mut function_gives: Option<(Option<ResultDtype>, ResultLength)> = None;
    if let Some(subject) = subject_of(entry) {
        let subject_class = chosen
            .arguments
            .iter()
            .find(|(name, _)| *name == subject)
            .map(|(_, class)| *class);
        let lines_of: Vec<(&str, Representative)> = chosen
            .arguments
            .iter()
            .filter(|(name, _)| chosen.options.is_empty() || *name != subject || coerces(id))
            .copied()
            .collect();
        let fit = match on_receiver(entry, None, &lines_of, chosen.unclassed, chosen.options) {
            Ok(fit) => fit,
            Err(refusal) => match skipped_fill(entry, &lines_of, chosen.options, &refusal) {
                Some(fit) => fit,
                None => return Err(refusal.into()),
            },
        };
        if id == "polars.datetime" && chosen.options.contains(&("time_unit", "ns")) {
            // The table measured the constructor in nanoseconds with a `Datetime` they do not hold,
            // which Polars panics on for every class and every choice of its options, so that it
            // says no word of one they hold. A `Datetime` is judged by its components: of
            // constants, it is held where Polars makes it; of anything the data decide, it is
            // refused, for they may hold a `Datetime` Polars panics on.
            let refusal = chosen
                .datetime
                .as_ref()
                .and_then(nanosecond_refusal)
                .or_else(|| {
                    chosen.datetime.is_none().then(|| {
                        "a part is not an integer or float literal without an explicit dtype"
                            .to_owned()
                    })
                });
            if let Some(words) = refusal {
                return refuse(rule_refusal_because(Rule::NanosecondMomentIsHeld, &words));
            }
        } else {
            match subject_class {
                Some(class) => check_options(entry, Some(class), chosen.options)?,
                None => options(entry, chosen.options)?,
            }
        }
        let (mut result, mut result_length) = (fit.result.clone(), fit.result_length);
        // What a function that combines its expressions gives is their supertype: its Boolean
        // options were measured beside one expression of one dtype, which say nothing of the
        // supertype of two of them.
        match read_options(entry, subject_class, chosen.options) {
            _ if coerces(id) => {}
            OptionsGive::AllDefaults => {}
            OptionsGive::Unknown => result = None,
            OptionsGive::Gives(produces) => {
                result = Some(produces.result.clone());
                result_length = produces.result_length;
            }
        }
        // A `Datetime` is in the time zone it is given, and naive where it is given none.
        if entry
            .parameters()
            .iter()
            .any(|parameter| parameter.kind() == Kind::TimeZone)
            && result.as_ref().is_some_and(ResultDtype::is_datetime)
        {
            let unit = chosen.unit.unwrap_or(TimeUnit::Microseconds);
            let zone = chosen
                .time_zones
                .iter()
                .find_map(|(_, zone)| *zone)
                .and_then(|text| resolve_zone(text).ok().flatten());
            result = Some(datetime(unit, zone.as_ref().map(|zone| zone.as_str())));
        }
        function_gives = Some((result, result_length));
    }
    // What the dtype table says of a method on the value it follows.
    let (mut result, mut result_length) =
        function_gives.unwrap_or((None, ResultLength::FrameLength));
    if let (
        After::Value {
            dtype,
            result_length: receiver_result_length,
        },
        true,
    ) = (
        insertion_point.after,
        is_method(entry)
            && !struct_arithmetic
            && !supertype_of_other_fields
            && !sibling_says_nothing,
    ) {
        let fit = on_receiver(
            entry,
            Some(dtype),
            chosen.arguments,
            chosen.unclassed,
            chosen.options,
        )?;
        (result, result_length) = (fit.result.clone(), fit.result_length);
        // And of the options chosen, which the option table says what they give
        // on the dtype of the value the method follows.
        match read_options(entry, Some(dtype), chosen.options) {
            OptionsGive::AllDefaults => {}
            OptionsGive::Unknown => result = None,
            OptionsGive::Gives(produces) => {
                result = Some(produces.result.clone());
                // The option table was measured on a column. What follows a scalar is another
                // matter: a window that joins gives that value again, not a list of it. Where the
                // option changes what the method gives, it is not known after a scalar.
                if receiver_result_length == ResultLength::Scalar && result != fit.result {
                    result = None;
                }
                result_length = produces.result_length;
            }
        }
        // Polars gives a column that is no `List` or `Array` as it is by `explode` and
        // `list.explode`, whatever the Boolean options. The tables measured these methods as the
        // elements they give of a list. Such a column keeps its values and the result length of
        // what it follows. The elements of a `List` or an `Array` are a count.
        if dageist_catalog::Counting::of(entry, chosen.options)
            == Some(dageist_catalog::Counting::TheElements)
            && !dtype.is_nested()
        {
            result_length = receiver_result_length;
        }
        // The dtype that values are cast to is what the call gives. The option table says what a
        // cast gives, and holds no line of a `List` or an `Array` of `Struct`.
        for parameter in entry.parameters() {
            let casts_the_structs =
                id == "Expr.cast" && dtype.is_of_structs() && parameter.kind() == Kind::Dtype;
            if let Some((_, word)) = chosen.options.iter().find(|(name, _)| {
                (!parameter.casts().is_empty() || casts_the_structs) && *name == parameter.name()
            }) {
                result = Representative::from_name(word).map(ResultDtype::of_class);
            }
        }
        // A call that is given the dtype it gives, as a cast is, gives no dtype until it is told
        // one: the dtype table measured it casting to the dtype it follows.
        let needs_a_dtype = entry.parameters().iter().any(|parameter| {
            parameter.kind() == Kind::Dtype
                && parameter.default() == dageist_catalog::ParameterDefault::Required
                && !chosen
                    .options
                    .iter()
                    .any(|(name, _)| *name == parameter.name())
        });
        if needs_a_dtype {
            result = None;
        }
        // A call that is given a time zone gives a `Datetime` in it, and one given none a naive
        // `Datetime`, where the tables, measured with the time zone UTC, say only that a
        // `Datetime` is given: it gives no dtype until it is told the time zone, where a call may
        // be given none.
        if let Some(parameter) = entry
            .parameters()
            .iter()
            .find(|parameter| parameter.kind() == Kind::TimeZone)
            && result.as_ref().is_some_and(ResultDtype::is_datetime)
        {
            let unit = chosen.unit.unwrap_or(TimeUnit::Microseconds);
            // Polars reads the empty string as no time zone: a `Datetime` given it is naive where
            // the call removes a time zone, and in UTC where the call converts, which takes none.
            let zoned = |zone: &str| datetime(unit, Some(zone));
            let unzoned = || datetime(unit, None);
            result = match chosen
                .time_zones
                .iter()
                .find(|(name, _)| *name == parameter.name())
            {
                Some((_, Some(text))) => match resolve_zone(text).ok() {
                    Some(Some(zone)) => Some(zoned(zone.as_str())),
                    Some(None) if parameter.takes_no_time_zone() => Some(unzoned()),
                    Some(None) => Some(zoned("UTC")),
                    None => Some(unzoned()),
                },
                Some((_, None)) => Some(unzoned()),
                None if parameter.takes_no_time_zone() => None,
                None => result,
            };
        } else if let Some(known) = chosen.unit
            && known != TimeUnit::Microseconds
            && entry.family() == dageist_catalog::Family::Temporal
            && !entry
                .parameters()
                .iter()
                .any(|parameter| parameter.name() == "time_unit")
            && let Some(Dtype::Datetime(TimeUnit::Microseconds, zone)) = result
                .as_ref()
                .filter(|result| {
                    matches!(
                        result.class(),
                        Some(Representative::Datetime | Representative::DatetimeZoned)
                    )
                })
                .and_then(ResultDtype::dtype)
        {
            // A method of the `dt` namespace keeps the time unit of the `Datetime` it follows,
            // which the tables, measured on microseconds, give as they were measured.
            result = Some(ResultDtype::of_dtype(Dtype::Datetime(known, zone.clone())));
        }
        // A ranking that follows a column gives the dtype of the column. The tables measured it on
        // one time unit, time zone and precision, so the walk claims an exact dtype only where it
        // knows both the time unit and the time zone of the column, and the class alone where the
        // column may hold a parameter of its dtype that the expression does not follow: another
        // time zone, a precision, or one of its inner dtype.
        if matches!(entry.id().as_str(), "Expr.top_k_by" | "Expr.bottom_k_by")
            && let Some(class) = result.as_ref().and_then(ResultDtype::class)
            && class.holds_a_part_the_class_does_not_say()
        {
            result = Some(match (class, chosen.unit, chosen.zone) {
                (Representative::Datetime, Some(unit), _) => datetime(unit, None),
                (Representative::DatetimeZoned, Some(unit), Some(zone)) => {
                    datetime(unit, Some(zone))
                }
                _ => ResultDtype::of_class_alone(class),
            });
        }
        // A call that parses a string as a temporal value gives the `Date`, the `Time` or the
        // `Datetime` it is told, in the time unit and the time zone it is given or its format
        // sets, and one that parses it as an integer gives the dtype it is given, which no table
        // was measured for.
        if let Some(made) = chosen.strptime_dtype {
            result = Some(ResultDtype::of_dtype(made.clone()));
        }
        // A call that was not given what Polars needs to execute it gives no
        // dtype whatever its options: Polars refuses a window given neither key.
        let measured = measured_with(entry);
        if !measured.is_empty()
            && !measured
                .iter()
                .any(|parameter| chosen.arguments.iter().any(|(name, _)| name == parameter))
        {
            result = None;
        }
    }
    // What follows a struct by arithmetic keeps its result length and has no dtype the tables say.
    if (struct_arithmetic || supertype_of_other_fields || sibling_says_nothing)
        && let After::Value {
            result_length: kept,
            ..
        } = insertion_point.after
    {
        result_length = kept;
    }
    // A `Categorical` and an `Enum` are stored as the unsigned integer of their codes, which
    // `to_physical` gives and the bounds of the dtype are, and which the categories decide: a
    // `Categorical` by those it names, and an `Enum` by how many there are. The tables measured
    // one of each, so the walk says no dtype where it knows no categories.
    if matches!(
        id,
        "Expr.cat.physical" | "Expr.to_physical" | "Expr.lower_bound" | "Expr.upper_bound"
    ) && let Some(class) = receiver_class.filter(|class| class.holds_categories())
    {
        result = chosen
            .categories
            .and_then(fields::physical_dtype)
            .and_then(|physical| match class {
                Representative::List(_) => Some(Dtype::List(Box::new(physical))),
                Representative::Array(_) => Some(Dtype::Array(Box::new(physical), chosen.width?)),
                _ => Some(physical),
            })
            .map(ResultDtype::of_dtype);
    }
    // The tables measured a call with a body with `element()` as the body, so what it gives is
    // not known until the body is: the walk tells it.
    if entry.body_parameter().is_some() {
        result = None;
    }
    // The tables measured a `Categorical` and an `Enum` on one set of categories each, which are
    // those of no value: what they give holds none, and the walk puts in those of the values.
    result = result.map(ResultDtype::with_unknown_categories);
    // What the walk works out a call gives the values in another shape.
    if let Some(shaped) = chosen.shaped {
        result = Some(shaped.clone());
    }
    // The tables measured `Expr.rolling` on a column, where it gives a `List`. What the walk says
    // of the expression it follows comes first. An offer is told whether that expression is a
    // scalar at schema resolution, and gives the dtype of its class then.
    let of_a_column = id == EXPR_ROLLING
        && match chosen.rolled {
            Some(rolled) => {
                result = Some(rolled.result.clone());
                rolled.of_a_column
            }
            None => match insertion_point.after {
                After::Value { dtype, .. } if insertion_point.scalar_at_schema_resolution => {
                    result = Some(ResultDtype::of_class(dtype).with_unknown_categories());
                    false
                }
                After::Value { result_length, .. } => result_length == ResultLength::FrameLength,
                _ => true,
            },
        };
    // A bin is of the dtype that the labels of the call decide, and with `include_intervals` the
    // call gives a struct of bins and breakpoints, neither of which the tables, measured with no
    // labels and no intervals, say. The fields of the struct are given below.
    if let Some(bins) = chosen.bins {
        result = if bins.with_intervals {
            Some(ResultDtype::struct_of_unknown_fields())
        } else {
            bins.dtype.clone().map(ResultDtype::of_dtype)
        };
    }
    // What the call says of what it gives, where the tables do not.
    if result.is_none() && !is_method(entry) {
        result = chosen
            .gives
            .map(|class| ResultDtype::of_class(class).with_unknown_categories());
    }
    // What the context table says of the entry where it stands.
    // The entry stands there when the expression may continue after it: what
    // Polars refuses of an entry that is continued is refused whatever follows.
    let mut ends = Outcome::Allowed(None);
    // An option given in place of a parameter makes the method another form, which the table
    // measured apart where it differs: a fill by a strategy is not a fill by a value.
    let form = form_of(entry, chosen);
    // A struct of one field that is unnested is the field read, where the tables measured an unnest
    // of a struct of two.
    let measured_as = if id == "Expr.struct.unnest" && matches!(struct_gives, Gives::Field(_)) {
        "Expr.struct.field"
    } else {
        stands_as(id)
    };
    // The columns an unnest writes are the keys of a join as many as the other side's keys are,
    // which the tables measured as one, and are named by the fields, which the keys' names are
    // asked of by what the document says: where it is a join's key, they do not say.
    let unnested_in_key = id == "Expr.struct.unnest"
        && matches!(
            insertion_point.context.outer(),
            Outer::JoinLeft | Outer::JoinRight
        );
    // Inside a value of the key, as of a condition, the tables are asked what they say of the
    // context, and what they allow is not told, for the key's names are no better known there.
    let unnested_key = unnested_in_key && insertion_point.context.nested().is_none();
    // An unnest of a struct that has no field gives no expression, which the tables, measured on a
    // struct of two fields, do not say of any context.
    let unnested_nothing = id == "Expr.struct.unnest"
        && struct_gives
            .columns()
            .is_some_and(|columns| columns.is_empty());
    // Beside another predicate of a filter an unnest is taken, which the tables, measured with it
    // as the only one, refuse.
    let unnested_among_predicates = id == "Expr.struct.unnest"
        && insertion_point.context.outer() == Outer::Filter
        && insertion_point.context.nested().is_none()
        && chosen.among_others > 0;
    // Each field is a predicate then, which must be a `Boolean`.
    if unnested_among_predicates
        && matches!(
            insertion_point.after,
            After::Value {
                result_length: ResultLength::FrameLength,
                ..
            }
        )
        && let Some(field) = struct_gives.columns().and_then(|columns| {
            columns.iter().find(|field| {
                field
                    .class()
                    .is_some_and(|class| class != Representative::Boolean)
            })
        })
    {
        return refuse(rule_refusal_because(
            Rule::FilterPredicateIsBoolean,
            &format!("field `{}` is `{}`", field.name(), field.shown()),
        ));
    }
    let skipped = unnested_key || unnested_nothing || unnested_among_predicates;
    let cell = tables
        .contexts
        .get(&(measured_as, form, insertion_point.context))
        .filter(|_| !skipped)
        .or_else(|| {
            tables
                .contexts
                .get(&(measured_as, Vec::new(), insertion_point.context))
                .filter(|_| !skipped)
        });
    if let Some(cell) = cell {
        match &cell.continues {
            Outcome::Refused(reason) => return refuse(recorded_refusal(reason)),
            Outcome::Allowed(produces) => {
                if !is_method(entry)
                    && let Some(produces) = produces
                {
                    result_length = produces.result_length;
                }
            }
        }
        ends = cell.ends.clone();
        // The ends that the tables record are those of a `List`, which a body of each element
        // gives. The rules say how a value that the body gives may end.
        if chosen.value_of_a_body {
            ends = Outcome::Allowed(None);
        }
        // A `having` needs one value per group. Thus, the table measured as refused an entry that
        // gives one value per row of a group, whatever the receiver is. Where what the entry
        // follows is a scalar, the entry gives a scalar. The rules of how the expression ends then
        // say what a predicate may be. What the entry may stand after is the line of the expression
        // that continues.
        if insertion_point.context.outer() == Outer::Having {
            ends = Outcome::Allowed(None);
        }
    }
    // A method that follows a scalar gives a scalar. The aggregate of a scalar is that value, and a
    // method that takes some of its values keeps it. One that follows a count that the data or the
    // arguments decide, and gives a value for each of them, gives that count.
    match insertion_point.after {
        After::Value {
            result_length: ResultLength::Scalar,
            ..
        } => result_length = ResultLength::Scalar,
        After::Value {
            result_length: ResultLength::Counted,
            ..
        } if result_length == ResultLength::FrameLength && is_method(entry) => {
            result_length = ResultLength::Counted
        }
        _ => {}
    }
    // What the arguments given decide, which the tables, measured with columns, do not say.
    if let Some(given) = chosen.result_length {
        result_length = given;
    }
    // `Expr.rolling` gives one value for each row, after every receiver. How an expression ends
    // there is measured after a column, so the rules alone judge it after another expression.
    if id == EXPR_ROLLING {
        result_length = ResultLength::FrameLength;
        if !of_a_column {
            ends = Outcome::Allowed(None);
        }
    }
    // This is for values that are evaluated on the rows of each group. There, `drop_nulls`,
    // `unique`, `head`, `mode` and the like take some of the values of a scalar. Each gives a list
    // of them for each group, which is many values and not that scalar. Polars keeps a scalar that
    // a method keeps whole, as `sort` and `abs` do. It gathers what is taken into a list.
    if matches!(
        insertion_point.context.outer(),
        Outer::Aggregate | Outer::Having
    ) && is_method(entry)
        && matches!(
            insertion_point.after,
            After::Value {
                result_length: ResultLength::Scalar,
                ..
            }
        )
        && (dageist_catalog::Counting::of(entry, chosen.options).is_some()
            || matches!(id, "Expr.drop_nulls" | "Expr.drop_nans"))
    {
        result_length = ResultLength::FrameLength;
    }
    // For a method that takes some of the values, the table of counts says how its count may end.
    // That does not apply after a scalar: the first value of a scalar is that scalar, which ends
    // where a scalar does.
    if result_length != ResultLength::Counted
        && matches!(
            dageist_catalog::Counting::of(entry, chosen.options),
            Some(counting) if !matches!(counting, dageist_catalog::Counting::TheArgument(_))
        )
    {
        ends = Outcome::Allowed(None);
    }
    // Whether it may also end the expression there: a rule first, so that its
    // words explain the refusal, then what Polars said of an entry that ends.
    let boolean_needed = boolean_needed(insertion_point.context);
    // A field that is read is a value of its own dtype, which the tables measured as numeric. It
    // ends where a value of that dtype does, as an expression with a root of that dtype does, which
    // the rules judge.
    let read = matches!(struct_gives, Gives::Field(Some(_)))
        .then(|| struct_gives.result())
        .flatten()
        .and_then(|(read, _)| read);
    let judged = read.as_ref().or(result.as_ref());
    let mut ending = if let Some(rule) = forbids_end(
        insertion_point.context,
        judged,
        result_length,
        chosen.among_others,
    )
    .filter(|rule| {
        // A null literal alone is cast to a `Boolean` by a `having`, as it is a null of
        // every dtype; beside another predicate it is combined with it as a filter's are.
        !(chosen.null_literal && chosen.among_others == 0 && *rule == Rule::HavingCastsToBoolean)
    }) {
        // The dtype judged is the case's; what the case does not show is how many predicates
        // stand beside a `having` predicate, which the rule reads.
        Ending::Refused(
            if rule == Rule::HavingCastsToBoolean && chosen.among_others > 0 {
                rule_refusal_because(
                    rule,
                    &format!(
                        "beside {} other predicate{}",
                        chosen.among_others,
                        if chosen.among_others == 1 { "" } else { "s" }
                    ),
                )
            } else {
                rule_refusal(rule)
            },
        )
    } else if let Some(refusal) = count_refusal(insertion_point.context, result_length) {
        Ending::Refused(refusal)
    } else if let Some(read) = &read {
        if read.class().is_none() && boolean_needed {
            Ending::NotKnown(Unknown::TheResultsDtype)
        } else {
            Ending::Allowed
        }
    } else if entry.applies() == Applies::Function {
        // The table measured a root function with one
        // argument, and what its arguments decide is the dtype of the value: a
        // column's own, a literal's. Told it, the rules above have judged it; not
        // told, the table speaks only where the dtype does not matter, and a
        // refusal it recorded may be one that another argument does not meet.
        // What a function that combines its expressions gives is what the tables say of them, a
        // class of its own that the rules have judged.
        if chosen.gives.is_some()
            || (coerces(id) && result.as_ref().is_some_and(|given| given.class().is_some()))
        {
            Ending::Allowed
        } else if boolean_needed || matches!(ends, Outcome::Refused(_)) {
            Ending::NotKnown(Unknown::TheFunctionsDtype)
        } else {
            Ending::Allowed
        }
    } else if result.is_none() && boolean_needed {
        Ending::NotKnown(Unknown::TheResultsDtype)
    } else {
        match &ends {
            Outcome::Refused(reason) => Ending::Refused(recorded_refusal(reason)),
            Outcome::Allowed(_) => Ending::Allowed,
        }
    };
    // A struct is written with the fields the expression carries, and the call that reads, names or
    // makes fields gives what it says of them: not what the tables measured on a struct of two.
    let mut fields = None;
    match &struct_gives {
        Gives::FromTables => {
            // The fields that the call gives, where it gives the `Struct` that it follows, or
            // that the value it follows holds: `to_physical` gives each as it is stored.
            let element = chosen
                .fields
                .filter(|_| follows_a_struct)
                .and_then(|held| match id {
                    "Expr.to_physical" => held.physical(),
                    _ => Some(held.clone()),
                });
            // What the walk says of the value of a body holds its fields.
            if chosen.value_of_a_body {
            } else if result.as_ref().and_then(ResultDtype::class) == Some(Representative::Struct) {
                let (written, held) = fields::kept(element.as_ref());
                result = Some(written);
                fields = held;
            } else if chosen.shaped.is_none() && chosen.bins.is_none() && chosen.rolled.is_none() {
                // The tables give a `List` or an `Array` of the `Struct` that they measured, in
                // whose place stand the fields of the value that the call follows, or none.
                let dtype = element.as_ref().map(Fields::dtype);
                result =
                    result.map(|result| result.with_element_struct(dtype.as_ref(), chosen.width));
                fields = element.filter(|_| {
                    result
                        .as_ref()
                        .and_then(ResultDtype::dtype)
                        .is_some_and(|dtype| inner_struct(dtype).is_some())
                });
            }
        }
        decided => {
            (result, fields) = decided.result().unwrap_or((None, None));
        }
    }
    // Names read, dropped or given to a struct whose fields the expression does not know are
    // refused or not by what the fields are, which Polars says and the walk cannot: where the
    // struct is the values of a pivot's group, or comes of a call that did not say its fields.
    if struct_gives.is_undecided() {
        ending = Ending::NotKnown(Unknown::TheFieldsOfAStruct);
    }
    if unnested_in_key {
        ending = Ending::NotKnown(Unknown::AnUnnestAsAKey);
    }
    if unnested_nothing {
        ending = Ending::NotKnown(Unknown::AnUnnestOfNoField);
    }
    if id == "Expr.struct.unnest"
        && insertion_point.context.outer() == Outer::Filter
        && insertion_point.context.nested().is_none()
        && chosen.among_others > 0
        && !unnested_nothing
        && struct_gives
            .columns()
            .is_some_and(|columns| columns.len() >= 2)
    {
        ending = Ending::NotKnown(Unknown::AnUnnestAmongPredicates);
    }
    // Polars keeps a numeric literal without an explicit dtype open in a struct that is a join's
    // key, as `dyn float` in its dtype. Thus, the key does not match the other table's key that the
    // literal resolves to, though both are one dtype. A key made of such a struct, or of a field
    // read from one, is not told. What follows such a struct and is no struct, as the string it is
    // encoded as, is settled. The walk tells the same of a dynamic literal outside a struct.
    let in_a_key = matches!(
        insertion_point.context.outer(),
        Outer::JoinLeft | Outer::JoinRight
    ) && insertion_point.context.nested().is_none();
    if in_a_key
        && ((id == "polars.struct"
            && chosen
                .struct_arguments
                .iter()
                .any(StructArgument::holds_a_literal_without_dtype))
            || (chosen
                .fields
                .is_some_and(Fields::has_a_literal_without_dtype_field)
                && result
                    .as_ref()
                    .and_then(ResultDtype::class)
                    .is_some_and(Representative::holds_a_struct))
            || struct_gives.reads_a_literal_without_dtype_field())
    {
        ending = Ending::NotKnown(Unknown::ALiteralWithoutDtypeInAKey);
    }
    // Several columns of a field read with several names have no single dtype. The tables measured
    // one name. Thus, where the context is no item of a select or a sort key, they do not say.
    let columns = struct_gives.columns().cloned();
    if id == "Expr.struct.field"
        && columns.as_ref().is_some_and(|columns| columns.len() >= 2)
        && !matches!(insertion_point.context.outer(), Outer::Select | Outer::Sort)
    {
        ending = Ending::NotKnown(Unknown::SeveralColumnsOfAFieldRead);
    }
    // An `Array` is written at the width it has, where the expression knows it. A `reshape` that
    // the walk shapes is written at the width of its own dimensions, and what a cast gives of an
    // `Array` is of no width that the walk knows.
    if let Some(found) = &result
        && let Some(class @ Representative::Array(_)) = found.class()
    {
        if !keeps_the_width(id) {
            if id != "Expr.reshape" {
                result = Some(ResultDtype::of_class_alone(class));
            }
        } else if let Some(width) = chosen.width {
            result = Some(found.of_width(width));
        }
    }
    // `list.to_array` makes an `Array` of the width it is given, as no list has one: it is written
    // at that width, and an expression that continues after it holds that width.
    let made_width = (id == "Expr.list.to_array")
        .then(|| {
            chosen
                .integers
                .iter()
                .find(|(name, _)| *name == "width")
                .and_then(|(_, width)| usize::try_from(*width).ok())
        })
        .flatten();
    if let (Some(width), Some(found)) = (made_width, &result)
        && matches!(found.class(), Some(Representative::Array(_)))
    {
        result = Some(found.of_width(width));
    }
    // A slice of an `Array` that makes an `Array` is written at the width Polars gives it, from the
    // constants it is sliced by and the width of the `Array`; where the expression does not know
    // them, the `Array` it makes is of no dtype the walk can write.
    let sliced_as_an_array = chosen
        .options
        .iter()
        .any(|(name, word)| *name == "as_array" && *word == "true");
    let sliced_width = sliced_as_an_array
        .then_some(chosen.width)
        .flatten()
        .and_then(|width| width_of_an_array_slice(id, chosen.constants, width));
    if sliced_as_an_array {
        result = sliced_width
            .zip(result.as_ref())
            .and_then(|(width, found)| found.made_an_array_of_width(width));
    }
    let width = struct_gives.width().or(made_width).or(sliced_width);
    if struct_arithmetic {
        result = None;
        ending = Ending::NotKnown(Unknown::ArithmeticOnAStruct);
    } else if supertype_of_other_fields {
        result = None;
        ending = Ending::NotKnown(Unknown::SupertypeOfStructsWithOtherFields);
    } else if sibling_says_nothing {
        result = None;
        ending = Ending::NotKnown(Unknown::TheResultsDtype);
    }
    Ok(Allowance {
        result,
        result_length,
        ending,
        fields,
        columns,
        width,
    })
}
