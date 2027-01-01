//! The refusals that need no table: where the call may stand at all, what a rule forbids of it,
//! and what Polars says of the strings it is given.

use dageist_catalog::Applies;
use dageist_catalog::Entry;
use dageist_catalog::allowed::table::ResultLength;
use dageist_catalog::allowed::{
    Representative, forbids, forbids_argument, forbids_argument_of_classes, forbids_constants,
    forbids_conversion, forbids_decay, forbids_integers, forbids_overlapping_with_leftmost,
    forbids_receiver, forbids_receiver_with_options, rule_refusal, rule_refusal_because,
};
use dageist_engine_contract::polars::{QueryError, QuestionContext, TemporalDtype};
use dageist_engine_contract::{
    Dtype, EngineError, Refusal, ResolvedTimeZone, Rule, TimeUnit, TimeZoneError,
};

use super::{After, Chosen, ConditionState, InsertionPoint};

/// The refusal of a call that cannot follow what the expression has, where it is one.
pub(super) fn by_structure(
    entry: &'static Entry,
    insertion_point: &InsertionPoint,
) -> Option<Refusal> {
    let id = entry.id().as_str();
    // Whether the entry can follow what the expression has.
    match (entry.applies(), insertion_point.after) {
        (Applies::Frame, _) => {
            return Some(Refusal::structure(format!(
                "`{id}` is a step, not a method of an expression"
            )));
        }
        (Applies::Grouped, _) => {
            return Some(Refusal::structure(format!(
                "`{id}` follows a call that groups a table, not an expression"
            )));
        }
        (Applies::Reader, _) => {
            return Some(Refusal::structure(format!(
                "`{id}` reads the file of the start of a query, and stands in no expression"
            )));
        }
        (Applies::Writer, _) => {
            return Some(Refusal::structure(format!(
                "`{id}` writes the file at the end of a query, and stands in no expression"
            )));
        }
        (Applies::Expression, After::Value { .. }) => {}
        (Applies::Expression, After::Root) => {
            return Some(Refusal::structure(format!(
                "`{id}` is a method: write an expression before it"
            )));
        }
        (Applies::Expression, After::Condition(state)) => {
            // After `when` only `then` may come next; after `then`, a further `when` or the
            // `otherwise` that finishes the condition.
            let next = match state {
                ConditionState::When | ConditionState::ChainedWhen => "write `then` first",
                ConditionState::Then | ConditionState::ChainedThen => {
                    "continue with `when`, or finish the condition with `otherwise`"
                }
            };
            return Some(Refusal::structure(format!(
                "`{id}` cannot follow {}: {next}",
                state.name()
            )));
        }
        (Applies::Function, After::Root) => {}
        (Applies::Function, _) => {
            return Some(Refusal::structure(format!(
                "`{id}` can only be the root of an expression and cannot follow one"
            )));
        }
        (Applies::Condition, after) => match (ConditionState::needed_by(id), after) {
            (None, After::Root) => {}
            (None, _) => {
                return Some(Refusal::structure(format!(
                    "`{id}` can only be the root of an expression and cannot follow one"
                )));
            }
            (Some(needed), After::Condition(state)) if needed == state => {}
            (Some(needed), _) => {
                return Some(Refusal::structure(format!(
                    "`{id}` can only follow {}",
                    needed.name()
                )));
            }
        },
    }
    None
}

/// The refusal of a call that a rule forbids where it stands, or that Polars panics on or has
/// deprecated, in the words of the rule, where it is one.
pub(super) fn by_rules(
    entry: &'static Entry,
    insertion_point: &InsertionPoint,
    chosen: &Chosen<'_>,
) -> Option<Refusal> {
    let id = entry.id().as_str();
    // A rule that forbids the entry here says so in words of its own, where
    // Polars' reason may be a panic.
    if let Some(rule) = forbids(id, insertion_point.context) {
        return Some(rule_refusal(rule));
    }
    // A selection gives one value per row, so `exclude` after a scalar or a counted number of
    // values follows none.
    if id == "Expr.exclude"
        && matches!(
            insertion_point.after,
            After::Value {
                result_length: ResultLength::Scalar | ResultLength::Counted,
                ..
            }
        )
    {
        return Some(rule_refusal(Rule::ExcludeFollowsASelection));
    }
    // A width Polars cannot write the zeros of is refused before it is asked: it panics on it.
    if let Some(asked) = chosen.zfill_too_wide {
        return Some(rule_refusal_because(
            Rule::ZfillWidthFits,
            &format!("`length={}`", asked.requested()),
        ));
    }
    // A week mask that is not seven Booleans, or has no day `True`, is refused whatever the dates
    // are.
    if let Some((rule, said)) = chosen.week_mask {
        return Some(rule_refusal_because(*rule, said));
    }
    // The lists of strings `replace_many` is given are checked as list literals, before Polars.
    if let Some((rule, said)) = chosen.replacement_lists {
        return Some(rule_refusal_because(*rule, said));
    }
    // Matches that overlap are not asked for with the match that starts first: Python refuses it.
    if let Some((rule, said)) = forbids_overlapping_with_leftmost(id, chosen.options) {
        return Some(rule_refusal_because(rule, &said));
    }
    // An `Array` sliced as an `Array` needs constants, which Polars refuses when it builds the
    // slice, and an index literal is within the `Array`'s width, which it refuses at schema
    // resolution.
    if let Some((rule, said)) =
        forbids_constants(id, chosen.constants, chosen.options, chosen.width)
    {
        return Some(rule_refusal_because(rule, &said));
    }
    // Python refuses a decay that is not given, more than one or out of its range before it asks
    // Polars.
    if let Some((rule, said)) = forbids_decay(id, chosen.floats) {
        return Some(rule_refusal_because(rule, &said));
    }
    // A format Polars cannot compile, a dtype `strptime` does not make, a scale or a base out of
    // range, are refused whatever the string is, in the words of the rule.
    if let Some((rule, said)) = forbids_conversion(
        id,
        chosen.names,
        chosen.integers,
        chosen.constants,
        chosen.options,
        chosen.time_zones,
        chosen.strptime_dtype,
    ) {
        return Some(rule_refusal_because(rule, &said));
    }
    // A window that needs more samples than it holds is refused by Polars, whatever the values.
    if let Some((rule, said)) = forbids_integers(id, chosen.integers) {
        return Some(rule_refusal_because(rule, &said));
    }
    // An `Array` of an inner dtype stored as another dtype is not sliced as an `Array`.
    if let After::Value { dtype, .. } = insertion_point.after
        && let Some(rule) =
            forbids_receiver_with_options(id, chosen.options, &followed_dtype(dtype, chosen))
    {
        // The inner dtype at fault is the receiver's, which the case shows.
        return Some(rule_refusal(rule));
    }
    // What Polars panics on is refused before it is asked, by the rule alone: the method and the
    // dtype of the receiver at fault are the case, which the case line shows. The fields of a
    // `Struct`, and of one that a `List` or an `Array` holds, are those of the expression, where
    // the walk knows them.
    if let After::Value { dtype, .. } = insertion_point.after
        && let Some(rule) = forbids_receiver(id, &followed_dtype(dtype, chosen))
    {
        return Some(rule_refusal(rule));
    }
    // What Polars deprecates in an argument is refused before it is asked, in the words of its
    // rule: a collection nested as deeply as the value `is_in` follows.
    // A numeric literal without an explicit dtype is a scalar of the dtype it adapts to, so it is
    // nested as a value that is no list is.
    if let After::Value { dtype, .. } = insertion_point.after {
        let literals = chosen
            .literals_without_dtype
            .iter()
            .map(|name| (*name, Representative::Int64));
        for (name, argument) in chosen.arguments.iter().copied().chain(literals) {
            // Where a `List` or an `Array` of `Struct` stands on either side, the fields decide
            // what Polars does, and they are the expression's where the walk knows them.
            let given = chosen
                .argument_fields
                .iter()
                .find(|(held, _)| *held == name)
                .and_then(|(_, fields)| argument.dtype_of_fields(fields.dtype(), Some(2)));
            let refused = if dtype.is_of_structs() || argument.is_of_structs() {
                forbids_argument(
                    id,
                    name,
                    &followed_dtype(dtype, chosen),
                    &given.unwrap_or_else(|| argument.example_dtype()),
                )
            } else {
                forbids_argument_of_classes(id, name, dtype, argument)
            };
            if let Some((rule, said)) = refused {
                return Some(rule_refusal_because(rule, &said));
            }
        }
    }
    None
}

/// The dtype of the value of the class `class` that a call follows, as the rules read it: of the
/// fields that the expression carries where the value holds a `Struct` and the walk knows them,
/// and otherwise the dtype that the tables measured the class on. The width of an `Array` is not
/// read by a rule, and stands as the width that the tables measured where the walk does not know
/// it.
fn followed_dtype(class: Representative, chosen: &Chosen<'_>) -> Dtype {
    chosen
        .fields
        .and_then(|fields| class.dtype_of_fields(fields.dtype(), chosen.width.or(Some(2))))
        .unwrap_or_else(|| class.example_dtype())
}

/// What the key a window follows is, by the class of the argument `by`, or `None` where no
/// duration is asked of it: the tables refuse every key that is no `Int32` or `Int64`, no `Date`
/// and no `Datetime`, whatever the duration. A key that is not known is read by any of them.
fn key_of_a_window(chosen: &Chosen<'_>) -> Option<TemporalDtype> {
    let key = chosen
        .arguments
        .iter()
        .find(|(name, _)| *name == "by")
        .map(|(_, class)| class.example_dtype());
    TemporalDtype::of_a_window_key(key.as_ref())
}

/// The refusal of a call that is given a pattern, a duration or a time zone that Polars does not
/// read, in Polars' words, or of `Datetime` values in two time zones, where it is one.
pub(super) fn in_polars_words(
    insertion_point: &InsertionPoint,
    chosen: &Chosen<'_>,
    questions: QuestionContext<'_>,
    resolve_zone: impl Fn(&str) -> Result<Option<ResolvedTimeZone>, TimeZoneError>,
) -> Result<Option<Refusal>, EngineError> {
    // A pattern Polars cannot compile is refused in Polars' words, whatever follows it.
    for (_, text) in chosen.patterns {
        match questions.engine.check_pattern(questions.request, text) {
            Ok(()) => {}
            Err(QueryError::Rejected(said)) => {
                return Ok(Some(rule_refusal_because(Rule::PatternIsValid, &said)));
            }
            Err(QueryError::Engine(error)) => return Err(error),
        }
    }
    // A JSON path Polars cannot compile is refused in Polars' words, whatever follows it.
    for (_, text) in chosen.json_paths {
        match questions.engine.check_json_path(questions.request, text) {
            Ok(()) => {}
            Err(QueryError::Rejected(said)) => {
                return Ok(Some(rule_refusal_because(Rule::JsonPathIsValid, &said)));
            }
            Err(QueryError::Engine(error)) => return Err(error),
        }
    }
    // A duration Polars does not read is refused in Polars' words, whatever follows it.
    if !chosen.durations.is_empty() || chosen.non_literal_every {
        let unit = chosen.unit.unwrap_or(TimeUnit::Microseconds);
        let temporal = match insertion_point.after {
            After::Value {
                dtype: Representative::Date,
                ..
            } => TemporalDtype::Date,
            After::Value {
                dtype: Representative::DatetimeZoned,
                ..
            } => {
                let zone = chosen
                    .zone
                    .and_then(|name| resolve_zone(name).ok().flatten())
                    .map_or_else(|| "UTC".to_owned(), |zone| zone.to_string());
                TemporalDtype::Datetime(unit, Some(zone))
            }
            After::Value { .. } => TemporalDtype::Datetime(unit, None),
            _ => TemporalDtype::Unknown,
        };
        // A round of a naive `Datetime`, or one in UTC, divides by its `every` in the time unit
        // of the `Datetime` and panics where it is zero, which an `every` read from the data may
        // be.
        let no_zone_or_utc = matches!(&temporal, TemporalDtype::Datetime(_, None))
            || matches!(&temporal, TemporalDtype::Datetime(_, Some(zone)) if zone == "UTC");
        if chosen.non_literal_every && no_zone_or_utc {
            return Ok(Some(rule_refusal_because(
                Rule::DurationIsValid,
                &"`every` is not a literal",
            )));
        }
        for (_, text, using) in chosen.durations {
            // The walk asks the durations of `Expr.rolling` on the dtype of the index column.
            if using.follows_an_index() {
                continue;
            }
            // The duration of a window follows the key it is given, not the value the call follows.
            let on = if using.follows_a_key() {
                match key_of_a_window(chosen) {
                    Some(key) => key,
                    None => continue,
                }
            } else {
                temporal.clone()
            };
            match questions
                .engine
                .check_duration(questions.request, text, *using, &on)
            {
                Ok(()) => {}
                Err(QueryError::Rejected(said)) => {
                    return Ok(Some(rule_refusal_because(Rule::DurationIsValid, &said)));
                }
                Err(QueryError::Engine(error)) => return Err(error),
            }
        }
    }
    // A time zone Polars does not read is refused in Polars' words, whatever follows it.
    for (_, zone) in chosen.time_zones {
        if let Some(text) = zone
            && let Err(said) = resolve_zone(text)
        {
            return Ok(Some(rule_refusal_because(Rule::TimeZoneIsValid, &said)));
        }
    }
    // `Datetime` values in two time zones are no operands of one another, whatever follows.
    if let Some((first, second)) = chosen.zone_clash {
        return Ok(Some(rule_refusal_because(
            Rule::MomentsShareAZone,
            &format!("{first} and {second}"),
        )));
    }
    Ok(None)
}
