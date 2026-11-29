//! Shared eligibility rules and measured restrictions on arguments and options.

use std::fmt;

use dageist_engine_contract::Dtype;

use crate::{self as catalog, DefaultValue, Entry};

use super::context::Context;
use super::dtype::{Representative, dtype_name};
use super::rules::Rule;
use super::table::{
    Looked, OptionValue, Outcome, Reason, SENSITIVE, Shape, Stage, Tables, has_a_subject,
    is_of_nested_dtypes, read_as,
};

/// Who refused an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalSource {
    /// Polars, as the tables recorded it, at this stage.
    Polars(Stage),
    /// A rule Polars does not hold.
    Rule(Rule),
    /// The shape of an expression: a step is not part of one, a method needs
    /// a value before it, a link needs its condition.
    Structure,
}

/// How the words of the refusal of a count of values begin, before the context it may not end.
const COUNT_WORDS: &str = "a count of values that the data or the arguments decide, which is \
     neither one value nor the table's rows, may not end an expression in";

/// Why an entry may not stand at a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    source: RefusalSource,
    reason: String,
}

impl Refusal {
    /// Creates a refusal due to expression structure.
    #[must_use]
    pub fn structure(reason: impl Into<String>) -> Self {
        Self {
            source: RefusalSource::Structure,
            reason: reason.into(),
        }
    }

    /// Reads a recorded refusal, recovering the rule identity where a rule wrote it.
    #[must_use]
    pub fn polars(reason: &Reason) -> Self {
        // A line of the tables that a rule wrote, because the tables never run what it refuses,
        // is the rule's refusal: its name begins the text, and what follows says what is the matter.
        if let Some((name, said)) = reason.text.split_once(": ")
            && let Some(rule) = Rule::from_name(name)
        {
            return Self::rule_because(rule, &said);
        }
        Self::backend(reason.stage, reason.text.clone())
    }

    /// Creates a backend refusal from its stage and reason.
    #[must_use]
    pub const fn backend(stage: Stage, reason: String) -> Self {
        Self {
            source: RefusalSource::Polars(stage),
            reason,
        }
    }

    /// Creates a refusal carrying the statement of a rule.
    #[must_use]
    pub fn rule(rule: Rule) -> Self {
        Self {
            source: RefusalSource::Rule(rule),
            reason: rule.statement().to_owned(),
        }
    }

    /// A refusal by `rule` that adds what Polars says of the case, in its words.
    pub fn rule_because(rule: Rule, said: &impl fmt::Display) -> Self {
        Self {
            source: RefusalSource::Rule(rule),
            reason: format!("{}: {said}", rule.statement()),
        }
    }

    /// The refusal of a chain that gives a count of values other than one or the table's rows
    /// where `context` takes only those, in the words of the table of counts: what Polars says of
    /// such a chain there, after the count it is.
    pub fn count(context: Context, shape: Shape) -> Option<Self> {
        if shape != Shape::Counted {
            return None;
        }
        let Some(Outcome::Refused(reason)) = Tables::committed().counts.get(&(context, shape))
        else {
            return None;
        };
        Some(Self {
            source: RefusalSource::Polars(reason.stage),
            reason: format!("{COUNT_WORDS} {context}: {}", reason.text),
        })
    }

    /// Who refused it.
    #[must_use]
    pub const fn source(&self) -> RefusalSource {
        self.source
    }

    /// The reason: Polars' message when Polars refused, the rule's statement
    /// when a rule did.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.reason)
    }
}

impl std::error::Error for Refusal {}

/// The class whose lines of the tables are read for `class` in the entry `id`: none for a call
/// that follows no value, and the outer none where the tables do not judge the class.
pub fn read_as_of(id: &str, class: Option<Representative>) -> Option<Option<Representative>> {
    match class {
        None => Some(None),
        Some(class) => read_as(id, class).map(Some),
    }
}

/// The word the option table writes for the default of `parameter`, when it is
/// a flag or a choice that has one.
pub fn default_word(parameter: &catalog::Parameter) -> Option<String> {
    match parameter.default().value() {
        DefaultValue::Flag(flag) => Some(flag.to_string()),
        DefaultValue::Unset => Some("unset".to_owned()),
        DefaultValue::Text(word) => Some(word),
        _ => None,
    }
}

/// The refusal of the rule that arrays that meet and give an array, or that one is looked up in,
/// are of one width, which is known, where they are not.
///
/// # Errors
/// Always: the caller asks it where it found arrays of other widths or of a width it does not know.
pub fn rule_forbids_arrays_of_other_widths() -> Result<(), Refusal> {
    Err(Refusal::rule(Rule::ArraysMeetAtOneWidth))
}

/// The refusal of a rule that forbids the method `entry` to follow a value of the dtype
/// `receiver`, if one does, without the tables: Polars panics on it where the rows run, so a
/// document that holds it is refused before Polars is asked.
///
/// # Errors
/// The rule that forbids it, with what the element lacks.
pub fn rule_forbids_a_receiver(entry: &Entry, receiver: &Dtype) -> Result<(), Refusal> {
    match Rule::forbids_receiver(entry.id().as_str(), receiver) {
        Some((rule, said)) => Err(Refusal::rule_because(rule, &said)),
        None => Ok(()),
    }
}

/// The refusal of a call that follows a value of the dtype `receiver`, where the tables are not
/// asked of the call another way: the dtype of the value was not known before Polars built it, as
/// where it follows a value of lists of lists, and the call is one that Polars panics on or that
/// the tables do not measure. A method that depends on the element dtype is refused after a
/// list, an array or a value of a dtype with no class that it is not measured on, and a method of
/// lists or arrays, or one that follows a list or an array, is refused after one where the tables
/// record that its schema and its rows differ or that Polars panicked, whatever the call is given.
///
/// # Errors
/// The rule or the recorded refusal, said as the tables would say it of the call.
pub fn refuse_a_receiver_not_judged(
    entry: &'static Entry,
    receiver: &Dtype,
) -> Result<(), Refusal> {
    let id = entry.id().as_str();
    let depends_on_the_element = SENSITIVE.contains(&id) || is_of_nested_dtypes(id);
    let not_measured = || {
        Refusal::rule_because(
            Rule::ElementDtypeIsMeasured,
            &format!("{id} is not measured on {}", dtype_name(receiver)),
        )
    };
    let Some(class) = Representative::of(receiver) else {
        // A list or an array of what has no class: of lists, of arrays, of structs.
        return if depends_on_the_element && matches!(receiver, Dtype::List(_) | Dtype::Array(..)) {
            Err(not_measured())
        } else {
            Ok(())
        };
    };
    if read_as(id, class).is_none() {
        return Err(not_measured());
    }
    Ok(())
}

/// The refusal of a method that depends on the element dtype of a list or an array, given an
/// expression of the dtype `argument` that the tables do not judge: a list or an array of a list,
/// an array or a struct has no class, and a class the method is not measured on is not judged.
/// Polars panics on some of what it is given, as it does of a receiver of such a dtype. It does not
/// matter whether the tables could follow the chain before the call: they say nothing of an
/// argument of no class either way.
///
/// # Errors
/// The rule `element-dtype-is-measured`, with the dtype the method is not measured on.
pub fn refuse_an_argument_not_judged(
    entry: &'static Entry,
    argument: &Dtype,
) -> Result<(), Refusal> {
    let id = entry.id().as_str();
    if !SENSITIVE.contains(&id) {
        return Ok(());
    }
    let unjudged = match Representative::of(argument) {
        None => matches!(argument, Dtype::List(_) | Dtype::Array(..)),
        Some(class) => read_as(id, class).is_none(),
    };
    if unjudged {
        Err(Refusal::rule_because(
            Rule::ElementDtypeIsMeasured,
            &format!("{id} is not measured on {}", dtype_name(argument)),
        ))
    } else {
        Ok(())
    }
}

/// The refusal of a rule that forbids `entry` to start or continue a chain in
/// `context`, if one does, without the tables: the rules alone. Polars is left
/// to decide the rest, as it builds.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words.
pub fn rule_forbids(entry: &Entry, context: Context) -> Result<(), Refusal> {
    Rule::forbids(entry.id().as_str(), context).map_or(Ok(()), |rule| Err(Refusal::rule(rule)))
}

/// The refusal of a key that the caller has already found is not elementwise, as
/// it holds an aggregate beside a column, or a column compared with a null,
/// where `context` holds one of a join's own keys, or the key of a window in what a group by
/// evaluates in `agg` or `having`, if the rule refuses it there. Polars accepts such a key in a
/// window of a select, a filter or a sort key, so the rule is silent there. What a
/// key holds is a matter of the whole expression, not of one entry, so the
/// caller finds it, and this does not.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words.
pub fn rule_forbids_a_key_known_not_elementwise(context: Context) -> Result<(), Refusal> {
    Rule::forbids_non_elementwise_key(context).map_or(Ok(()), |rule| Err(Refusal::rule(rule)))
}

/// The refusal of a replacement that the caller has found is given values in other numbers than
/// the rule allows: `new` of many values beside an `old` of one, or a strict one's `default` of
/// many beside a value of one. How many values an expression gives is the walk's to say, so the
/// caller finds it, and this does not.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words.
pub fn rule_forbids_replacement_values_of_other_numbers() -> Result<(), Refusal> {
    Err(Refusal::rule(Rule::ReplacementValuesMatchInNumber))
}

/// The refusal of a literal that a method of a group maps or replaces the values of, given values
/// beside it, which the caller has found: `given` says what the parameter was given, as `the values
/// of the group` or `one value that an aggregate gave`.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words and what the parameter was given.
pub fn rule_forbids_a_literal_beside_values_in_a_group(
    parameter: &str,
    given: &str,
) -> Result<(), Refusal> {
    Err(Refusal::rule_because(
        Rule::LiteralBesideValuesInAGroup,
        &format!("{parameter} was given {given}"),
    ))
}

/// The refusal of a moment or a length of time made of numbers typed in, which the caller has found,
/// where `context` is a join's key or inside one, if the rule refuses it there. Polars makes a
/// literal of such a call and names it by an alias, which a key may not hold anywhere.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words.
pub fn rule_forbids_a_folded_function_in_a_join_key(context: Context) -> Result<(), Refusal> {
    Rule::forbids_a_folded_function_in_a_key(context)
        .map_or(Ok(()), |rule| Err(Refusal::rule(rule)))
}

/// The refusal of a window given a value of one row that a part widens, which the caller has found.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words.
pub fn rule_forbids_a_window_over_a_widened_value() -> Result<(), Refusal> {
    Err(Refusal::rule(Rule::WindowInputIsNotWidened))
}

/// The refusal of a parameter that Polars reads as one value and is given another, which the caller
/// has found: `given` says what it was given, as `the rows`, `a count of values` or `one value that
/// a method took of one value`.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words and what the parameter was given.
pub fn rule_forbids_a_parameter_given_more_than_one_value(
    parameter: &str,
    given: &str,
) -> Result<(), Refusal> {
    Err(Refusal::rule_because(
        Rule::ParameterTakesOneValue,
        &format!("{parameter} was given {given}"),
    ))
}

/// The refusal of a range or a repeat that no arguments typed in make, which the caller has found:
/// `said` is why, in Polars' words where Polars says it.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words and what the range is refused for.
pub fn rule_forbids_a_range_that_cannot_be_made(said: &str) -> Result<(), Refusal> {
    Err(Refusal::rule_because(Rule::RangeIsValid, &said))
}

/// The refusal of a window given a count of values that the data or the arguments decide, which the
/// caller has found: the window gives each row of its group the value it gives the group, so it
/// takes a value as long as the group, unless it joins the values of a group or explodes them.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words.
pub fn rule_forbids_a_window_over_a_count() -> Result<(), Refusal> {
    Err(Refusal::rule(Rule::WindowInputIsNotCounted))
}

/// Whether a key of a group by that gives some of the values of a column may stand where the order
/// of the groups is kept.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words.
pub fn rule_forbids_a_key_that_takes_some_values_in_order() -> Result<(), Refusal> {
    Err(Refusal::rule(Rule::KeptOrderNeedsKeysOfTheRows))
}

/// The refusal of a call that meets values of other counts than it takes, which the caller has
/// found: one value meets each of the others, and others are as many as one another.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words.
pub fn rule_forbids_values_of_other_counts() -> Result<(), Refusal> {
    Err(Refusal::rule(Rule::ValuesMeetInCount))
}

impl Refusal {
    /// Whether the refusal is about how many values a chain gives: the table of counts refused it,
    /// or a rule of counts did.
    fn is_about_counts(&self) -> bool {
        match self.source {
            RefusalSource::Rule(rule) => matches!(
                rule,
                Rule::ValuesMeetInCount
                    | Rule::PivotAggregateGivesOneValue
                    | Rule::WindowInputIsNotCounted
            ),
            RefusalSource::Polars(_) => self.reason.starts_with(COUNT_WORDS),
            RefusalSource::Structure => false,
        }
    }
}

/// `refusal` of a chain that is or meets a connected list, as it is said of such a chain: where it
/// is about how many values the chain gives, the list is the values of another table, a count of
/// its own and not the rows of this one. A refusal of anything else, a dtype for one, is as it was.
#[must_use]
pub fn refusal_of_a_connected_list(refusal: &Refusal) -> Refusal {
    if !refusal.is_about_counts() {
        return refusal.clone();
    }
    Refusal {
        source: refusal.source,
        reason: format!(
            "a connected list is the values of another table, a count of its own and not this table's rows: {}",
            refusal.reason
        ),
    }
}

/// The refusal of a chain that gives a count of values that the data or the arguments decide, which
/// the caller has found, where `context` takes only one value or the table's rows: a chain of
/// another count may not end an expression there. Polars' own words follow the count's.
///
/// # Errors
///
/// The refusal, in the words of the table of counts.
pub fn refuse_a_count_that_may_not_end(context: Context) -> Result<(), Refusal> {
    Refusal::count(context, Shape::Counted).map_or(Ok(()), Err)
}

/// The refusal of a key that the caller has already found repeats a pair of
/// output names, where `context` holds one of a join's own keys, if the rule
/// refuses it there. Polars refuses a join that pairs the same two names twice:
/// a name repeated on one side only is allowed. What the keys of the two sides
/// are named, and whether a pair comes twice, is a matter of the whole join, not
/// of one entry, so the caller finds it, and this does not.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words.
pub fn rule_forbids_a_repeated_pair_of_key_names(context: Context) -> Result<(), Refusal> {
    Rule::forbids_repeated_key_names(context).map_or(Ok(()), |rule| Err(Refusal::rule(rule)))
}

/// The refusal of the rule that the columns that the items of a select, or of the columns a step
/// adds, write are named differently, where two of them write the name `name`. What each item
/// writes, an unnest and a field read writing the names of fields, is a matter of the whole step,
/// which the caller finds.
///
/// # Errors
///
/// Always: the caller asks it where it found a name written twice.
pub fn rule_forbids_a_name_written_twice(name: &str) -> Result<(), Refusal> {
    Err(Refusal::rule_because(
        Rule::WrittenNamesAreDistinct,
        &format!("two items write the name {name:?}"),
    ))
}

/// Whether a group by gives two columns of one name, which the caller found: its keys and its
/// aggregates are named differently.
///
/// # Errors
///
/// Always: the caller asks it where it found a name given twice.
pub fn rule_forbids_a_grouped_name_given_twice(name: &str) -> Result<(), Refusal> {
    Err(Refusal::rule_because(
        Rule::GroupedNamesAreDistinct,
        &format!("two columns are named {name:?}"),
    ))
}

/// The dtypes an argument for `parameter` of the method `entry` may have, when
/// the method follows a value of dtype `receiver`, and what the table says of
/// each.
#[must_use]
pub fn argument_dtypes(
    entry: &Entry,
    parameter: &str,
    receiver: Representative,
) -> Vec<(Representative, Outcome)> {
    let tables = Tables::committed();
    let id = entry.id().as_str();
    let Some(parameter) = entry
        .parameters()
        .iter()
        .map(catalog::Parameter::name)
        .find(|name| *name == parameter)
    else {
        return Vec::new();
    };
    Representative::ALL
        .into_iter()
        .filter_map(|argument| {
            match tables.dtype(id, Some(parameter), Some(receiver), Some(argument)) {
                Looked::Line(outcome) => Some((argument, outcome)),
                Looked::NotJudged | Looked::Missing => None,
            }
        })
        .collect()
}

/// Whether the options `chosen` of the entry `entry`, each by the parameter's
/// name and the value as the tables write it (`true`, `false`, `unset`, or the
/// word of a choice), may be set together: the table is read for every pair
/// of them, or for the one when only one is chosen. A method is measured on
/// each dtype of the value it follows, which this does not know: the options
/// are refused when Polars refuses them on every one of them, and allowed
/// when it allows them on any. A call at a place is asked on its own dtype.
///
/// # Errors
///
/// The first pair, or single option, Polars refused, with its reason.
pub fn options(entry: &Entry, chosen: &[(&str, &str)]) -> Result<(), Refusal> {
    if !has_a_subject(entry) {
        return check_options(entry, None, chosen);
    }
    let mut refusal = None;
    for receiver in Representative::ALL {
        match check_options(entry, Some(receiver), chosen) {
            Ok(()) => return Ok(()),
            Err(error) => {
                refusal.get_or_insert(error);
            }
        }
    }
    refusal.map_or(Ok(()), Err)
}

/// Whether the values that a method converts to the dtype it was given may be, as a cast of each
/// of them: the dtype table says what a cast does to each dtype, and the arguments chosen say what
/// dtype each value has.
///
/// # Errors
///
/// When the measured cast for the selected conversion refuses.
pub fn check_conversions(
    entry: &Entry,
    arguments: &[(&str, Representative)],
    unclassed: &[&str],
    options: &[(&str, &str)],
) -> Result<(), Refusal> {
    let tables = Tables::committed();
    for parameter in entry.parameters() {
        let Some((_, word)) = options
            .iter()
            .find(|(name, _)| !parameter.converts().is_empty() && *name == parameter.name())
        else {
            continue;
        };
        // Values of two dtypes meet in a supertype before they are converted, which the tables
        // do not give, so what is converted is judged only where they have one dtype.
        let classes: Vec<Representative> = parameter
            .converts()
            .iter()
            .filter_map(|converted| {
                arguments
                    .iter()
                    .find(|(name, _)| name == converted)
                    .map(|(_, class)| *class)
            })
            .collect();
        if classes.windows(2).any(|pair| pair[0] != pair[1]) {
            continue;
        }
        // Beside the parameter that makes the conversion lenient, a value that does not convert
        // is a null, as a cast that is not strict gives one.
        let lenient = parameter.lenient_beside().is_some_and(|other| {
            arguments.iter().any(|(name, _)| *name == other) || unclassed.contains(&other)
        });
        for class in &classes {
            let mut options = vec![("dtype", (*word).to_owned())];
            if lenient {
                options.push(("strict", "false".to_owned()));
            }
            let Some(read_class) = read_as("Expr.cast", *class) else {
                continue;
            };
            let key = ("Expr.cast", Some(read_class), options);
            if let Some(Outcome::Refused(reason)) = tables.options.get(&key) {
                return Err(Refusal::polars(reason));
            }
        }
    }
    Ok(())
}

/// Whether the option `name` of `entry` may be set to `word`, where the other options are at their
/// defaults, as the lines of the option table that pair it with an option at its default say.
/// `Ok` where no line does.
fn alone_in_a_pair(
    entry: &Entry,
    receiver: Option<Representative>,
    name: &str,
    word: &str,
) -> Result<(), Refusal> {
    let tables = Tables::committed();
    let id = entry.id().as_str();
    let Some(receiver) = read_as_of(id, receiver) else {
        return Ok(());
    };
    let at_default = |(other, set): &(&str, String)| {
        entry
            .parameters()
            .iter()
            .find(|parameter| parameter.name() == *other)
            .is_some_and(|parameter| default_word(parameter).as_deref() == Some(set.as_str()))
    };
    let mut lines: Vec<(&Vec<OptionValue>, &Outcome)> = Vec::new();
    for (line, outcome) in tables.options.of(id, receiver) {
        if line.len() != 2
            || !line
                .iter()
                .any(|(set, value)| *set == name && value == word)
        {
            continue;
        }
        let others: Vec<&(&str, String)> = line
            .iter()
            .filter(|(set, value)| !(*set == name && value == word))
            .collect();
        if others.iter().all(|other| at_default(other)) {
            lines.push((line, outcome));
        }
    }
    first_refusal(lines)
}

/// The refusal of the first of `lines`, in the order of what they set, if any is refused: the
/// lines come from a map that has no order, so the reason is chosen by the options, and a refusal
/// is preferred where the lines disagree, for Polars refusing the option beside one of its pairs
/// is refusing it.
fn first_refusal(mut lines: Vec<(&Vec<OptionValue>, &Outcome)>) -> Result<(), Refusal> {
    lines.sort_by_key(|(first, _)| *first);
    lines
        .into_iter()
        .find_map(|(_, outcome)| match outcome {
            Outcome::Refused(reason) => Some(Refusal::polars(reason)),
            Outcome::Allowed(_) => None,
        })
        .map_or(Ok(()), Err)
}

/// Whether the options `chosen` of `entry` may be set together where a method follows a value
/// of the dtype `receiver`, or for a step, which follows none.
///
/// # Errors
///
/// When a measured option or pair refuses.
pub fn check_options(
    entry: &Entry,
    receiver: Option<Representative>,
    chosen: &[(&str, &str)],
) -> Result<(), Refusal> {
    let tables = Tables::committed();
    let id = entry.id().as_str();
    let Some(receiver) = read_as_of(id, receiver) else {
        return Ok(());
    };
    let named: Vec<(&'static str, String)> = {
        let mut named = Vec::with_capacity(chosen.len());
        for (name, value) in chosen {
            let name = entry
                .parameters()
                .iter()
                .map(catalog::Parameter::name)
                .find(|parameter| parameter == name)
                .ok_or_else(|| Refusal::structure(format!("{id} has no option {name}")))?;
            named.push((name, (*value).to_owned()));
        }
        // The tables list the options of an entry in the order of its parameters.
        let position = |name: &str| {
            entry
                .parameters()
                .iter()
                .position(|parameter| parameter.name() == name)
        };
        named.sort_by_key(|(name, _)| position(name));
        named
    };
    let check =
        |key: Vec<(&'static str, String)>| match tables.options.get(&(id, receiver, key.clone())) {
            Some(Outcome::Refused(reason)) => {
                let refusal = Refusal::polars(reason);
                // A line a rule wrote says the call the option was measured with is refused by the
                // rule, as the call of a list looked up in nothing it fits is, and not the option:
                // it was not measured.
                if matches!(refusal.source(), RefusalSource::Rule(_)) {
                    Ok(())
                } else {
                    Err(refusal)
                }
            }
            Some(Outcome::Allowed(_)) => Ok(()),
            // A method with several options has no line for one of them alone. It is set to its
            // word beside every other option at its default, so the lines that say that are
            // asked: Polars refusing the pair is refusing the option. A step is measured with the
            // arguments the harness gives it, which a pair of its options is refused for as well,
            // as a cross join is given keys, so its lines say nothing of one option alone.
            None => match key.as_slice() {
                [(name, word)] if has_a_subject(entry) => {
                    alone_in_a_pair(entry, receiver, name, word)
                }
                _ => Ok(()),
            },
        };
    match named.as_slice() {
        [] => Ok(()),
        [one] => check(vec![one.clone()]),
        many => {
            // An option that a call needs, as a cast needs its dtype, has a line of its own, which
            // options at their defaults beside it do not leave unasked. Another option that is not
            // at its default changes what it means, and its pair is asked.
            let changed: Vec<&(&'static str, String)> = many
                .iter()
                .filter(|(name, word)| {
                    entry
                        .parameters()
                        .iter()
                        .find(|parameter| parameter.name() == *name)
                        .is_some_and(|parameter| {
                            default_word(parameter).as_deref() != Some(word.as_str())
                        })
                })
                .collect();
            if let [one] = changed.as_slice() {
                check(vec![(*one).clone()])?;
            }
            for (at, first) in many.iter().enumerate() {
                for second in &many[at + 1..] {
                    check(vec![first.clone(), second.clone()])?;
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(text: &str) -> Outcome {
        Outcome::Refused(Reason {
            stage: Stage::Schema,
            text: text.to_owned(),
        })
    }

    #[test]
    fn a_refusal_is_preferred_where_the_lines_that_pair_an_option_disagree() {
        let (first, second) = (
            vec![("a", "false".to_owned()), ("z", "true".to_owned())],
            vec![("b", "false".to_owned()), ("z", "true".to_owned())],
        );
        let allowed = Outcome::Allowed(None);
        let no = refused("no");
        // However the lines come, the refusal is found, and it is the same.
        for lines in [
            vec![(&first, &allowed), (&second, &no)],
            vec![(&second, &no), (&first, &allowed)],
        ] {
            let found = first_refusal(lines).expect_err("a refusal");
            assert_eq!(found.reason(), "no");
        }
        assert!(first_refusal(vec![(&first, &allowed), (&second, &allowed)]).is_ok());
        assert!(first_refusal(Vec::new()).is_ok());
    }

    #[test]
    fn the_refusal_of_two_lines_is_the_one_whose_options_come_first_whatever_the_order_given() {
        let (first, second) = (
            vec![("a", "false".to_owned()), ("z", "true".to_owned())],
            vec![("b", "false".to_owned()), ("z", "true".to_owned())],
        );
        let (one, other) = (refused("one"), refused("other"));
        for lines in [
            vec![(&first, &one), (&second, &other)],
            vec![(&second, &other), (&first, &one)],
        ] {
            assert_eq!(first_refusal(lines).expect_err("a refusal").reason(), "one");
        }
    }

    fn entry(id: &str) -> &'static Entry {
        catalog::entry(id).unwrap_or_else(|| panic!("no entry {id}"))
    }

    #[test]
    fn a_method_with_one_option_other_than_a_split_is_judged_by_its_own_lines() {
        // `dt.total_days(fractional)` has the one option, so the table has a line for each word.
        for word in ["true", "false"] {
            assert!(options(entry("Expr.dt.total_days"), &[("fractional", word)]).is_ok());
        }
    }

    #[test]
    fn a_method_with_several_options_is_judged_the_same_every_time_by_the_pairs_of_each() {
        // `over` has several options and no line for one alone, and Polars refuses none of its
        // words: each is allowed, as often as it is asked. What the pairs of a word say is
        // chosen by the options, not by the order of a map: see the tests of `first_refusal`.
        for word in ["group_to_rows", "join", "explode"] {
            for _ in 0..3 {
                assert!(options(entry("Expr.over"), &[("mapping_strategy", word)]).is_ok());
            }
        }
        // A split has several options too, and Polars refuses neither word of `literal`.
        for word in ["true", "false"] {
            for _ in 0..3 {
                assert!(options(entry("Expr.str.split"), &[("literal", word)]).is_ok());
            }
        }
    }

    #[test]
    fn a_refusal_read_from_a_line_a_rule_wrote_is_the_rules_and_one_of_polars_is_polars() {
        // The tables never run what a rule refuses, and write its name and what is the matter.
        let written = Reason {
            stage: Stage::Rows,
            text:
                "is-in-takes-a-list: Int64 is looked up in Int64, which is nested as the value is"
                    .to_owned(),
        };
        let refusal = Refusal::polars(&written);
        assert_eq!(refusal.source(), RefusalSource::Rule(Rule::IsInTakesAList));
        assert!(
            refusal.reason().contains("Int64 is looked up in Int64"),
            "{}",
            refusal.reason()
        );
        assert!(refusal.reason().contains("implode"), "{}", refusal.reason());
        // What Polars said keeps its stage, even where its words hold a colon.
        for text in [
            "'is_in' cannot check for Int64 values in Int64 data",
            "not-a-rule: Int64 is looked up in Int64",
        ] {
            let said = Refusal::polars(&Reason {
                stage: Stage::Schema,
                text: text.to_owned(),
            });
            assert_eq!(
                said.source(),
                RefusalSource::Polars(Stage::Schema),
                "{text}"
            );
            assert_eq!(said.reason(), text);
        }
    }
}
