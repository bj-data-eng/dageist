//! The refusals that need no table: where the call may stand at all, what a rule forbids of it,
//! and what Polars says of the texts it is given.

use dageist_catalog::Applies;
use dageist_catalog::Entry;
use dageist_catalog::allowed::{
    Representative, forbids, forbids_an_array_cut_of, forbids_argument, forbids_constants,
    forbids_conversion, forbids_decay, forbids_match_flags, forbids_numbers, forbids_receiver,
    rule_refusal, rule_refusal_because,
};
use dageist_engine_contract::polars::{MomentDtype, QueryError, QuestionContext};
use dageist_engine_contract::{
    EngineError, Refusal, ResolvedTimeZone, Rule, TimeUnit, TimeZoneError,
};

use super::{After, Chosen, ConditionState, OfferPlace};

/// The refusal of a call that cannot follow what the expression has, where it is one.
pub(super) fn by_structure(entry: &'static Entry, place: &OfferPlace) -> Option<Refusal> {
    let id = entry.id().as_str();
    // Whether the entry can follow what the expression has.
    match (entry.applies(), place.after) {
        (Applies::Frame, _) => {
            return Some(Refusal::structure(format!(
                "`{id}` is a step, not a method of an expression"
            )));
        }
        (Applies::Grouped, _) => {
            return Some(Refusal::structure(format!(
                "`{id}` follows `group_by`, not an expression"
            )));
        }
        (Applies::Expression, After::Value { .. }) => {}
        (Applies::Expression, After::Start) => {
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
                    "continue with `when`, or finish the condition with `otherwise`, first"
                }
            };
            return Some(Refusal::structure(format!(
                "`{id}` cannot follow {}: {next}",
                state.name()
            )));
        }
        (Applies::Function, After::Start) => {}
        (Applies::Function, _) => {
            return Some(Refusal::structure(format!(
                "`{id}` starts an expression and cannot follow one"
            )));
        }
        (Applies::Condition, after) => match (ConditionState::needed_by(id), after) {
            (None, After::Start) => {}
            (None, _) => {
                return Some(Refusal::structure(format!(
                    "`{id}` starts an expression and cannot follow one"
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
    place: &OfferPlace,
    chosen: &Chosen<'_>,
) -> Option<Refusal> {
    let id = entry.id().as_str();
    // A rule that forbids the entry here says so in words of its own, where
    // Polars' reason may be a panic.
    if let Some(rule) = forbids(id, place.context) {
        return Some(rule_refusal(rule));
    }
    // A width Polars cannot write the zeros of is refused before it is asked: it panics on it.
    if let Some(asked) = chosen.zfill_too_wide {
        return Some(rule_refusal_because(
            Rule::ZfillWidthFits,
            &format!("`length={}`", asked.requested()),
        ));
    }
    // A week mask that is not seven flags, or has no day on, is refused whatever the dates are.
    if let Some((rule, said)) = chosen.week_mask {
        return Some(rule_refusal_because(*rule, said));
    }
    // The lists of texts `replace_many` is given are checked as they are typed in, before Polars.
    if let Some((rule, said)) = chosen.replacement_lists {
        return Some(rule_refusal_because(*rule, said));
    }
    // Matches that overlap are not asked for with the match that starts first: Python refuses it.
    if let Some((rule, said)) = forbids_match_flags(id, chosen.options) {
        return Some(rule_refusal_because(rule, &said));
    }
    // An array cut as an array needs constants, which Polars refuses when it builds the cut, and a
    // place typed in is within the array's width, which it refuses where it reads the schema.
    if let Some((rule, said)) =
        forbids_constants(id, chosen.constants, chosen.options, chosen.width)
    {
        return Some(rule_refusal_because(rule, &said));
    }
    // Python refuses a decay that is none, more than one or out of its range before it asks Polars.
    if let Some((rule, said)) = forbids_decay(id, chosen.floats) {
        return Some(rule_refusal_because(rule, &said));
    }
    // A format Polars cannot compile, a dtype `strptime` does not make, a scale or a base out of
    // range, are refused whatever the text is, in the words of the rule.
    if let Some((rule, said)) = forbids_conversion(
        id,
        chosen.names,
        chosen.numbers,
        chosen.constants,
        chosen.options,
        chosen.time_zones,
        chosen.read_as,
    ) {
        return Some(rule_refusal_because(rule, &said));
    }
    // A window that needs more samples than it holds is refused by Polars, whatever the values.
    if let Some((rule, said)) = forbids_numbers(id, chosen.numbers) {
        return Some(rule_refusal_because(rule, &said));
    }
    // An array of an element stored as another dtype is not cut as an array.
    if let After::Value { dtype, .. } = place.after
        && let Some((rule, _)) = forbids_an_array_cut_of(id, chosen.options, &dtype.example_dtype())
    {
        // The inner dtype at fault is the receiver's, which the case shows.
        return Some(rule_refusal(rule));
    }
    // What Polars panics on is refused before it is asked, in words that say what the element lacks.
    if let After::Value { dtype, .. } = place.after
        && let Some((rule, _)) = forbids_receiver(id, &dtype.example_dtype())
    {
        // The dtype at fault is the receiver's, which the case shows.
        return Some(rule_refusal(rule));
    }
    // What Polars deprecates in an argument is refused before it is asked, in the words of its rule:
    // a collection nested as deeply as the value `is_in` follows.
    // A number typed in without a dtype is a scalar of the dtype it adapts to, so it is nested as a
    // value that is no list is.
    if let After::Value { dtype, .. } = place.after {
        let numbers = chosen
            .open_numbers
            .iter()
            .map(|name| (*name, Representative::Int64));
        for (name, argument) in chosen.arguments.iter().copied().chain(numbers) {
            if let Some((rule, said)) =
                forbids_argument(id, name, &dtype.example_dtype(), &argument.example_dtype())
            {
                return Some(rule_refusal_because(rule, &said));
            }
        }
    }
    None
}

/// What the key a window follows is, by the class of the argument `by`, or none where no length of
/// time is asked of it: the tables refuse every key that is no whole number of 32 or 64 bits, no
/// date and no moment, whatever the length. A key that is not known is read by any of them.
fn key_of_a_window(chosen: &Chosen<'_>) -> Option<MomentDtype> {
    let key = chosen
        .arguments
        .iter()
        .find(|(name, _)| *name == "by")
        .map(|(_, class)| class.example_dtype());
    MomentDtype::of_a_window_key(key.as_ref())
}

/// The refusal of a call that is given a pattern, a length of time or a time zone that Polars does
/// not read, in Polars' words, or of moments in two zones, where it is one.
pub(super) fn in_polars_words(
    place: &OfferPlace,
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
    if !chosen.durations.is_empty() || chosen.unread_rounds {
        let unit = chosen.unit.unwrap_or(TimeUnit::Microseconds);
        let moment = match place.after {
            After::Value {
                dtype: Representative::Date,
                ..
            } => MomentDtype::Date,
            After::Value {
                dtype: Representative::DatetimeZoned,
                ..
            } => {
                let zone = chosen
                    .zone
                    .and_then(|name| resolve_zone(name).ok().flatten())
                    .map_or_else(|| "UTC".to_owned(), |zone| zone.to_string());
                MomentDtype::Datetime(unit, Some(zone))
            }
            After::Value { .. } => MomentDtype::Datetime(unit, None),
            _ => MomentDtype::Unknown,
        };
        // A round of a moment with no zone, or in UTC, divides by its length in the unit of the
        // moment and panics where it is none, which a length read from the rows may be.
        let no_zone_or_utc = matches!(&moment, MomentDtype::Datetime(_, None))
            || matches!(&moment, MomentDtype::Datetime(_, Some(zone)) if zone == "UTC");
        if chosen.unread_rounds && no_zone_or_utc {
            return Ok(Some(rule_refusal_because(
                Rule::DurationIsValid,
                &"`every` is not a literal",
            )));
        }
        for (_, text, using) in chosen.durations {
            // The length of a window follows the key it is given, not the value the call follows.
            let on = if using.follows_a_key() {
                match key_of_a_window(chosen) {
                    Some(key) => key,
                    None => continue,
                }
            } else {
                moment.clone()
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
    // Moments in two zones are no operands of one another, whatever follows.
    if let Some((first, second)) = chosen.zone_clash {
        return Ok(Some(rule_refusal_because(
            Rule::MomentsShareAZone,
            &format!("{first} and {second}"),
        )));
    }
    Ok(None)
}
