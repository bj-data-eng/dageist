//! Shared eligibility rules and measured restrictions on arguments and options.

use std::fmt;

use dageist_engine_contract::{
    Call, Dtype, Expression, Refusal, RefusalSource, Root, Rule, Stage, Value,
};

use crate::{self as catalog, DefaultValue, Entry, Kind};

use super::context::Context;
use super::count::Count;
use super::dtype::{Representative, ResultDtype, inner_struct};
use super::measuring_frame::without_the_measuring_frame;
use super::rules;
use super::table::{
    Looked, NOT_MEASURED, OptionValue, Outcome, Produces, Reason, ResultLength, SENSITIVE,
    TABLE_NAME_BEFORE_CLAUSE, Tables, coerces, dtype_name, has_a_subject, is_of_nested_dtypes,
    measured_as, measured_classes,
};

/// How the statement of the refusal of a count of values begins; [`count_statement`] adds the
/// context the expression may not end in.
const COUNT_WORDS: &str = "An expression whose length the data or the arguments decide, neither 1 \
     nor the height of the table, cannot end in";

/// The statement of the refusal of a count of values where `context` takes only a scalar or one
/// value per row: [`COUNT_WORDS`] and the context, in code font.
fn count_statement(context: impl fmt::Display) -> String {
    format!("{COUNT_WORDS} `{context}`")
}

/// Reads a recorded refusal, recovering the rule identity where a rule wrote it. Polars' error
/// loses what names the frame the tables were measured on: the names of its columns and series,
/// the counts of its values and its sample values.
#[must_use]
pub fn recorded_refusal(reason: &Reason) -> Refusal {
    // A line of the tables that a rule wrote, because the tables never run what it refuses,
    // is the rule's refusal: its name is the text where the rule is raised alone, and begins it
    // where what follows says what is the matter.
    if let Some(rule) = Rule::from_name(&reason.text) {
        return rule_refusal(rule);
    }
    if let Some((name, said)) = reason.text.split_once(TABLE_NAME_BEFORE_CLAUSE)
        && let Some(rule) = Rule::from_name(name)
    {
        return rule_refusal_because(rule, &said);
    }
    Refusal::backend(
        reason.stage,
        without_the_measuring_frame(&reason.text).into_owned(),
    )
}

/// Creates a refusal carrying the statement of a rule.
#[must_use]
pub fn rule_refusal(rule: Rule) -> Refusal {
    Refusal::new(
        RefusalSource::Rule(rule),
        rules::rule_statement(rule).to_owned(),
    )
}

/// A refusal by `rule` that adds a clause to its statement, in dageist's words or Polars' own
/// error.
///
/// The clause says what the case line leaves out: a parameter, a value or the dtype of an argument.
/// The case line has the receiver and the entry already. Where the case line says all of it,
/// [`rule_refusal`] raises the rule with its statement alone.
pub fn rule_refusal_because(rule: Rule, said: &impl fmt::Display) -> Refusal {
    Refusal::new(
        RefusalSource::Rule(rule),
        format!(
            "{}{STATEMENT_BEFORE_CLAUSE}{said}",
            rules::rule_statement(rule)
        ),
    )
}

/// What stands between a rule's statement and its clause in a reason. A statement ends in a full
/// stop, so the clause follows it as the next words, with no punctuation of its own.
const STATEMENT_BEFORE_CLAUSE: &str = " ";

/// What stands after dageist's own words that end in no full stop, the count of a refusal and the
/// list of a connected list, before the refusal or the error of Polars that they introduce.
const AFTER_WORDS: &str = ": ";

/// How the reason begins that the tables record where the schema Polars works out for a call is
/// not the dtype its rows give: dageist's own words, which name the two dtypes, as the `tables`
/// target of `dageist-polars-fuzz` writes them in the dtype and option tables of
/// `api/catalogue/`.
const SCHEMA_SAYS: &str = "the schema says ";

/// What stands between the two dtypes of a reason that begins with [`SCHEMA_SAYS`].
const ROWS_GIVE: &str = " and the rows give ";

/// The words [`refusal_of_a_connected_list`] puts before the refusal of a count it is given.
const CONNECTED_LIST_WORDS: &str = "A connected list is a column of another table, of a length of \
     its own and not the height of the step's table";

/// A refusal's reason in its parts, as the step editor draws them: the statement, dageist's own
/// words of the case, and Polars' or Python's own error.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReasonParts {
    statement: Option<String>,
    detail: Option<String>,
    polars: Option<String>,
}

impl ReasonParts {
    /// The parts of a reason that is dageist's own words entirely: a statement alone.
    #[must_use]
    pub fn own_words(statement: impl Into<String>) -> Self {
        Self {
            statement: Some(statement.into()),
            detail: None,
            polars: None,
        }
    }

    /// The rule's statement, or the words of dageist's own that begin a reason of Polars; `None`
    /// for a refusal of the shape of an expression, and for Polars' error alone.
    #[must_use]
    pub fn statement(&self) -> Option<&str> {
        self.statement.as_deref()
    }

    /// dageist's own words of the case that follow the statement: a rule's clause, and what a
    /// connected list's refusal says of the list.
    #[must_use]
    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }

    /// Polars' or Python's own error, as it said it.
    #[must_use]
    pub fn polars(&self) -> Option<&str> {
        self.polars.as_deref()
    }
}

/// The parts of the reason of `refusal`, read from the constants and formats that compose it:
/// [`rule_refusal`], [`rule_refusal_because`], [`recorded_refusal`], [`count_refusal`] and
/// [`refusal_of_a_connected_list`], and the reason the tables record where a schema and the rows
/// disagree. A reason of Polars that none of these composes is Polars' error alone; a reason of
/// the shape of an expression has no parts, and is drawn as it is.
#[must_use]
pub fn reason_parts(refusal: &Refusal) -> ReasonParts {
    let reason = refusal.reason();
    let (listed, rest) = match reason
        .strip_prefix(CONNECTED_LIST_WORDS)
        .and_then(|rest| rest.strip_prefix(AFTER_WORDS))
    {
        Some(rest) => (Some(CONNECTED_LIST_WORDS), rest),
        None => (None, reason),
    };
    match refusal.source() {
        RefusalSource::Rule(rule) => rule_reason_parts(rule, listed, rest),
        RefusalSource::Polars(_) => polars_reason_parts(listed, rest),
        RefusalSource::Structure => ReasonParts::default(),
    }
}

/// The parts of a rule's reason `rest`, after the words of a connected list where `listed`: its
/// statement, then its clause where it has one. A reason that does not begin with the statement
/// was not composed by a rule, and has no parts.
fn rule_reason_parts(rule: Rule, listed: Option<&str>, rest: &str) -> ReasonParts {
    let statement = rules::rule_statement(rule);
    let Some(after) = rest.strip_prefix(statement) else {
        return ReasonParts::default();
    };
    let clause = if after.is_empty() {
        None
    } else if let Some(clause) = after.strip_prefix(STATEMENT_BEFORE_CLAUSE) {
        Some(clause)
    } else {
        return ReasonParts::default();
    };
    let (own, quoted) = match clause {
        Some(clause) if rules::clause_quotes_polars(rule) => (None, Some(clause)),
        clause => (clause, None),
    };
    let detail = match (listed, own) {
        (Some(listed), Some(own)) => Some(format!("{listed}{AFTER_WORDS}{own}")),
        (listed, own) => listed.or(own).map(str::to_owned),
    };
    ReasonParts {
        statement: Some(statement.to_owned()),
        detail,
        polars: quoted.map(str::to_owned),
    }
}

/// The parts of a reason of Polars `rest`, after the words of a connected list where `listed`:
/// the words of a count and its context before Polars' error, the whole of a reason that compares
/// a schema with the rows, and otherwise Polars' error alone.
fn polars_reason_parts(listed: Option<&str>, rest: &str) -> ReasonParts {
    let detail = listed.map(str::to_owned);
    if rest.starts_with(COUNT_WORDS) {
        for context in Tables::committed()
            .counts
            .keys()
            .map(|(context, _)| *context)
        {
            let words = count_statement(context);
            if let Some(error) = rest
                .strip_prefix(words.as_str())
                .and_then(|after| after.strip_prefix(AFTER_WORDS))
            {
                return ReasonParts {
                    statement: Some(words),
                    detail,
                    polars: Some(error.to_owned()),
                };
            }
        }
    }
    if rest
        .strip_prefix(SCHEMA_SAYS)
        .is_some_and(|after| after.contains(ROWS_GIVE))
    {
        return ReasonParts {
            statement: Some(rest.to_owned()),
            detail,
            polars: None,
        };
    }
    ReasonParts {
        statement: None,
        detail,
        polars: Some(rest.to_owned()),
    }
}

/// The refusal of an expression that gives a counted number of values where `context` takes only a
/// scalar or one value per row, in the words of the table of counts: what Polars says of such an
/// expression there, after the count it is.
pub fn count_refusal(context: Context, result_length: ResultLength) -> Option<Refusal> {
    if result_length != ResultLength::Counted {
        return None;
    }
    let Some(Outcome::Refused(reason)) = Tables::committed().counts.get(&(context, result_length))
    else {
        return None;
    };
    Some(Refusal::backend(
        reason.stage,
        format!(
            "{}{AFTER_WORDS}{}",
            count_statement(context),
            without_the_measuring_frame(&reason.text)
        ),
    ))
}

/// The class whose lines of the tables are read for `class` in the entry `id`: `None` for a call
/// that follows no value, and the outer `None` where the tables do not judge the class.
pub fn measured_as_of(id: &str, class: Option<Representative>) -> Option<Option<Representative>> {
    match class {
        None => Some(None),
        Some(class) => measured_as(id, class).map(Some),
    }
}

/// The word the option table writes for the default of `parameter`, when it is
/// a Boolean or a choice that has one.
pub fn default_word(parameter: &catalog::Parameter) -> Option<String> {
    match parameter.default().value() {
        DefaultValue::Boolean(boolean) => Some(boolean.to_string()),
        DefaultValue::Unset => Some("unset".to_owned()),
        DefaultValue::String(word) => Some(word),
        _ => None,
    }
}

/// The refusal of a rule that forbids the method `entry` to follow a value of the dtype
/// `receiver`, if one does, without the tables: Polars panics on it at execution, so a
/// document that holds it is refused before Polars is asked.
///
/// # Errors
/// The rule that forbids it, alone: the dtype at fault is the receiver's, which the case shows.
pub fn rule_forbids_a_receiver(entry: &Entry, receiver: &Dtype) -> Result<(), Refusal> {
    match rules::forbids_receiver(entry.id().as_str(), receiver) {
        Some(rule) => Err(rule_refusal(rule)),
        None => Ok(()),
    }
}

/// The refusal of a rule that forbids the call `method`, by the options it sets, to follow a
/// value of the dtype `receiver`, if one does, without the tables, as
/// [`forbids_receiver_with_options`](rules::forbids_receiver_with_options) does of a call that the
/// tables are asked of.
///
/// # Errors
/// The rule that forbids it, alone: the dtype at fault is the receiver's, which the case shows.
pub fn rule_forbids_a_receiver_as_called(method: &Call, receiver: &Dtype) -> Result<(), Refusal> {
    let options: Vec<(&str, &str)> = method
        .arguments()
        .iter()
        .filter_map(|given| {
            let word = match given.value() {
                Value::Boolean(Some(true)) => "true",
                Value::Boolean(Some(false)) => "false",
                Value::Choice(word) => word.as_str(),
                _ => return None,
            };
            Some((given.parameter(), word))
        })
        .collect();
    match rules::forbids_receiver_with_options(method.entry_id(), &options, receiver) {
        Some(rule) => Err(rule_refusal(rule)),
        None => rule_forbids_a_cast(method, None, receiver),
    }
}

/// Whether the value that the first `calls` methods of `expression` give holds only nulls of a
/// null literal: its root is `polars.lit` of a null, and each of those methods takes values of
/// what it follows, or casts them.
#[must_use]
pub fn holds_a_null_literal(expression: &Expression, calls: usize) -> bool {
    let of_a_null = matches!(expression.root(), Root::Call(root)
        if root.entry_id() == "polars.lit"
            && matches!(root.argument("value"), Some(Value::Boolean(None))));
    of_a_null
        && expression.methods().iter().take(calls).all(|method| {
            matches!(
                method.entry_id(),
                "Expr.alias"
                    | "Expr.cast"
                    | "Expr.first"
                    | "Expr.last"
                    | "Expr.reverse"
                    | "Expr.sort"
            )
        })
}

/// The dtype that a rule of a cast reads of a value of the dtype `dtype`. Of a value that holds
/// only nulls of a null literal it is `Null`, for Polars gives nulls of the dtype that the cast
/// names; but a `List` or an `Array` keeps its inner dtype in a cast to a `List` of `Null`, nulls
/// or not, so it is read as it is.
#[must_use]
pub fn dtype_a_cast_reads(dtype: Dtype, holds_a_null_literal: bool) -> Dtype {
    if holds_a_null_literal && !matches!(dtype, Dtype::List(_) | Dtype::Array(..)) {
        Dtype::Null
    } else {
        dtype
    }
}

/// The refusal of a rule that forbids `call` to cast a value of the dtype `value`, if one does, as
/// [`forbids_cast`](rules::forbids_cast) does: the value that the call follows where `parameter`
/// is `None`, and otherwise the one given for `parameter`. A call that casts no such value is not
/// refused.
///
/// # Errors
/// The rule, with the parameter that holds the value where it is not the one followed: the dtype
/// of the value followed is the case's, which the case line shows.
pub fn rule_forbids_a_cast(
    call: &Call,
    parameter: Option<&str>,
    value: &Dtype,
) -> Result<(), Refusal> {
    let named = match (call.entry_id(), parameter) {
        ("Expr.cast", None) => "dtype",
        ("Expr.replace_strict", Some("new" | "default")) => "return_dtype",
        ("polars.repeat", Some("value")) => "dtype",
        _ => return Ok(()),
    };
    let Some(Value::Dtype(target)) = call.argument(named) else {
        return Ok(());
    };
    match rules::forbids_cast(target.as_dtype(), value) {
        None => Ok(()),
        Some(rule) => Err(match parameter {
            None => rule_refusal(rule),
            Some(parameter) => rule_refusal_because(rule, &format!("`{parameter}`")),
        }),
    }
}

/// The refusal of a call that puts a `List` or an `Array` of `Struct` beside values that the
/// tables did not measure it beside, as [`Rule::NestedStructsShareFields`] says. A run asks it of
/// each call of a step with a part that the walk did not judge, of the calls that the walk judged
/// in that step too. It refuses a call of the [sensitive](SENSITIVE)
/// methods, of the methods of `list` and `arr`, of `is_in` and of the functions that
/// [coerce](coerces) their expressions, and no other call, such as `shift` (#889). `values` are
/// the dtypes of the value that the call follows, where it follows one, and of the expressions
/// that it is given, each by the name of its parameter.
///
/// # Errors
/// The rule `nested-structs-share-fields`.
pub fn refuse_struct_values_not_measured(
    entry: &'static Entry,
    receiver: Option<&Dtype>,
    arguments: &[(&str, &Dtype)],
) -> Result<(), Refusal> {
    let id = entry.id().as_str();
    if !(SENSITIVE.contains(&id) || is_of_nested_dtypes(id) || id == "Expr.is_in" || coerces(id)) {
        return Ok(());
    }
    let is_a_count = |name: &str| {
        entry.parameter(name).is_some_and(|parameter| {
            matches!(
                parameter.role(),
                catalog::Role::Count | catalog::Role::Length | catalog::Role::Share
            )
        })
    };
    let values: Vec<&Dtype> = receiver
        .into_iter()
        .chain(
            arguments
                .iter()
                .filter(|(name, _)| !is_a_count(name))
                .map(|(_, dtype)| *dtype),
        )
        .collect();
    if values.iter().all(|value| inner_struct(value).is_none()) {
        return Ok(());
    }
    let mut structs = values.iter().filter_map(|value| match value {
        Dtype::Struct(_) => Some(*value),
        value => inner_struct(value),
    });
    let Some(first) = structs.next() else {
        return Ok(());
    };
    let of_other_fields = structs.any(|other| other != first);
    let beside_others = (coerces(id) || id == "Expr.list.concat")
        && values.iter().any(|value| {
            let held = matches!(value, Dtype::Struct(_)) || inner_struct(value).is_some();
            let joined = *value == &Dtype::Null || values.len() <= 2 && *value == &Dtype::String;
            !held && !joined
        });
    if of_other_fields {
        return Err(rule_refusal_because(
            Rule::NestedStructsShareFields,
            &"`Struct` values of other fields",
        ));
    }
    if beside_others {
        return Err(rule_refusal_because(
            Rule::NestedStructsShareFields,
            &"a value that holds no `Struct`",
        ));
    }
    Ok(())
}

/// The refusal of a call that follows a value of the dtype `receiver`, where the tables are not
/// asked of the call another way: the dtype of the value was not known before Polars built it, as
/// where it follows a value of lists of lists, and the call is one that Polars panics on or that
/// the tables do not measure. A method that depends on the inner dtype is refused after a
/// list, an array or a value of a dtype with no class that it is not measured on, and a method of
/// lists or arrays, or one that follows a list or an array, is refused after one where the tables
/// record that its schema and its rows differ or that Polars panicked, whatever the call is given.
/// A method with a body is left to Polars: it takes a list of every inner dtype, and its body is
/// judged on the element.
///
/// # Errors
/// The rule or the recorded refusal, said as the tables would say it of the call.
pub fn refuse_a_receiver_not_judged(
    entry: &'static Entry,
    receiver: &Dtype,
) -> Result<(), Refusal> {
    if entry.body_parameter().is_some() {
        return Ok(());
    }
    let id = entry.id().as_str();
    let depends_on_the_element = SENSITIVE.contains(&id) || is_of_nested_dtypes(id);
    // The method and the receiver's dtype are the case, so the rule is raised alone.
    let not_measured = || rule_refusal(Rule::ElementDtypeIsMeasured);
    let Some(class) = Representative::of(receiver) else {
        // A list or an array of what has no class: of lists or of arrays.
        return if depends_on_the_element && matches!(receiver, Dtype::List(_) | Dtype::Array(..)) {
            Err(not_measured())
        } else {
            Ok(())
        };
    };
    if measured_as(id, class).is_none() {
        return Err(not_measured());
    }
    Ok(())
}

/// The refusal of a method that depends on the inner dtype of a list or an array, given an
/// expression of the dtype `argument` for `parameter` that the tables do not judge: a list or an
/// array of a list or an array has no class, and a class the method is not measured on is not
/// judged. Polars panics on some of what it is given, as it does of a receiver of such a dtype.
/// It does not matter whether the tables could follow the expression before the call: they say
/// nothing of an argument of no class either way.
///
/// # Errors
/// The rule `element-dtype-is-measured`, with the parameter and the dtype it is given, which the
/// method is not measured on.
pub fn refuse_an_argument_not_judged(
    entry: &'static Entry,
    parameter: &str,
    argument: &Dtype,
) -> Result<(), Refusal> {
    let id = entry.id().as_str();
    if !SENSITIVE.contains(&id) {
        return Ok(());
    }
    let unjudged = match Representative::of(argument) {
        None => matches!(argument, Dtype::List(_) | Dtype::Array(..)),
        Some(class) => measured_as(id, class).is_none(),
    };
    if unjudged {
        Err(rule_refusal_because(
            Rule::ElementDtypeIsMeasured,
            &format!("`{parameter}` `{}`", dtype_name(argument)),
        ))
    } else {
        Ok(())
    }
}

/// The refusal of a rule that forbids `entry` as the root of an expression in `context`, or as a
/// method that follows it, if one does, without the tables: the rules alone. Polars is left to
/// decide the rest, as it builds.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words.
pub fn rule_forbids(entry: &Entry, context: Context) -> Result<(), Refusal> {
    rules::forbids(entry.id().as_str(), context).map_or(Ok(()), |rule| Err(rule_refusal(rule)))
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
    rules::forbids_non_elementwise_key(context).map_or(Ok(()), |rule| Err(rule_refusal(rule)))
}

/// The refusal of a literal that a method of a group maps or replaces the values of, given values
/// beside it, which the caller has found: `given` says what the parameter was given, as `the values
/// of the group` or `an aggregation`.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words and what the parameter was given.
pub fn rule_forbids_a_literal_beside_values_in_a_group(
    parameter: &str,
    given: &str,
) -> Result<(), Refusal> {
    Err(rule_refusal_because(
        Rule::LiteralBesideValuesInAGroup,
        &format!("`{parameter}` is given {given}"),
    ))
}

/// The refusal of a `Datetime` or a `Duration` made of numeric literals, which the caller has
/// found, where `context` is a join's key or inside one, if the rule refuses it there. Polars
/// makes a literal of such a call and names it by an alias, which a key may not hold anywhere.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words.
pub fn rule_forbids_a_folded_function_in_a_join_key(context: Context) -> Result<(), Refusal> {
    rules::forbids_a_folded_function_in_a_key(context)
        .map_or(Ok(()), |rule| Err(rule_refusal(rule)))
}

/// The refusal of a parameter that Polars takes as a scalar and is given anything else, which the
/// caller has found: `given` says what it was given, as "an expression as long as the table", "an
/// expression whose length depends on the data" or "a value selected by a method such as `head`
/// or `filter`".
///
/// # Errors
///
/// The rule, as a refusal that says it in its words and what the parameter was given.
pub fn rule_forbids_a_parameter_given_more_than_one_value(
    parameter: &str,
    given: &str,
) -> Result<(), Refusal> {
    Err(rule_refusal_because(
        Rule::ParameterTakesOneValue,
        &format!("`{parameter}` is given {given}"),
    ))
}

/// The refusal of `item` after an expression whose count of values is known not to be one, or,
/// with `allow_empty`, none or one: a count that the arguments fix, or one that is at most none.
/// A scalar, a value for each row and a count that the data decide are Polars' to judge.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words and the count.
pub fn rule_forbids_an_item_of_another_count(
    result_length: ResultLength,
    count: Count,
    allow_empty: bool,
) -> Result<(), Refusal> {
    if result_length != ResultLength::Counted {
        return Ok(());
    }
    let refused = match count {
        Count::Exactly(values) => values > 1 || (values == 0 && !allow_empty),
        Count::AtMost(most) => most == 0 && !allow_empty,
        Count::NotKnown => false,
    };
    if !refused {
        return Ok(());
    }
    Err(rule_refusal_because(
        Rule::ItemTakesOneValue,
        &format!("the expression gives {count} values"),
    ))
}

/// The refusal of a range or a repeat that no literal arguments make, which the caller has found:
/// `said` is why, in Polars' words where Polars says it.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words and what the range is refused for.
pub fn rule_forbids_a_range_that_cannot_be_made(said: &str) -> Result<(), Refusal> {
    Err(rule_refusal_because(Rule::RangeIsValid, &said))
}

/// The refusal of the dtype that `ones` or `zeros` is given, where Python has no one or zero of it,
/// which Python refuses whatever the rows. `entry` is the function that is given it, and `dtype`
/// the dtype given.
///
/// Python makes the value of an integer, a float, `Boolean`, `String` or `Decimal` dtype as that
/// one or zero, and of a `List` or an `Array` as a list of the value of its inner dtype, which is a
/// null where the inner dtype has none, so a list of `Date` is the list of a null. It refuses every
/// other dtype, at the top level, with a `TypeError` before it asks Polars: `Date`, `Time`,
/// `Datetime`, `Duration`, `Null`, `Binary`, `Struct`, and the dtypes the tables have no class of.
///
/// # Errors
///
/// The rule, as a refusal that says what Python says of the dtype.
pub fn rule_forbids_a_dtype_with_no_one_or_zero(entry: &str, dtype: &Dtype) -> Result<(), Refusal> {
    let has_one = matches!(
        dtype,
        Dtype::Int8
            | Dtype::Int16
            | Dtype::Int32
            | Dtype::Int64
            | Dtype::Int128
            | Dtype::UInt8
            | Dtype::UInt16
            | Dtype::UInt32
            | Dtype::UInt64
            | Dtype::UInt128
            | Dtype::Float16
            | Dtype::Float32
            | Dtype::Float64
            | Dtype::Boolean
            | Dtype::String
            | Dtype::Decimal(..)
            | Dtype::List(_)
            | Dtype::Array(..)
    );
    if has_one {
        return Ok(());
    }
    let name = if entry == "polars.ones" {
        "ones"
    } else {
        "zeros"
    };
    Err(rule_refusal_because(
        Rule::OneOrZeroFitsTheDtype,
        &format!("invalid dtype for `{name}`; found {dtype}"),
    ))
}

/// The refusal of a column selected by its index that the table does not hold, which the caller
/// has found: `said` is why, in Polars' words.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words and which index is refused.
pub fn rule_forbids_a_column_index_the_table_lacks(said: &str) -> Result<(), Refusal> {
    Err(rule_refusal_because(Rule::ColumnPlaceIsInTheTable, &said))
}

/// The refusal of a column selected by its index or by its name in the aggregate of a pivot, which
/// the caller has found: Polars takes `first()` and `nth(0)`, `strict` set or not, there as it
/// takes `element()`, and refuses every other form of `first`, `last` and `nth`.
///
/// # Errors
///
/// Always: the caller asks it where it found such a read.
pub fn rule_forbids_a_column_read_in_a_pivot() -> Result<(), Refusal> {
    Err(rule_refusal(Rule::PivotAggregateReadsNoColumn))
}

/// The refusal of a `Datetime` made in nanoseconds that the nanosecond range does not hold, or of
/// a component that the data decide, which Polars panics on, in the words of what it is refused
/// for.
///
/// # Errors
///
/// The rule, as a refusal that says it in its words and what the `Datetime` is refused for.
pub fn rule_forbids_a_datetime_nanoseconds_do_not_hold(said: &str) -> Result<(), Refusal> {
    Err(rule_refusal_because(Rule::NanosecondMomentIsHeld, &said))
}

/// Whether the refusal is about how many values an expression gives: the table of counts refused
/// it, or a rule of counts did.
#[must_use]
pub fn is_about_counts(refusal: &Refusal) -> bool {
    match refusal.source() {
        RefusalSource::Rule(rule) => matches!(
            rule,
            Rule::ValuesMeetInCount
                | Rule::RollingKeyMatchesTheValues
                | Rule::KeyMatchesTheValues
                | Rule::PivotAggregateGivesOneValue
                | Rule::WindowInputIsNotCounted
                | Rule::ItemTakesOneValue
        ),
        RefusalSource::Polars(_) => refusal.reason().starts_with(COUNT_WORDS),
        RefusalSource::Structure => false,
    }
}

/// `refusal` of an expression that is or coerces a connected list, as it is said of such an
/// expression: where it is about how many values the expression gives, the list is the values of
/// another table, a count of its own and not the rows of this one. A refusal of anything else, a
/// dtype for one, is as it was.
#[must_use]
pub fn refusal_of_a_connected_list(refusal: &Refusal) -> Refusal {
    if !is_about_counts(refusal) {
        return refusal.clone();
    }
    Refusal::new(
        refusal.source(),
        format!("{CONNECTED_LIST_WORDS}{AFTER_WORDS}{}", refusal.reason()),
    )
}

/// The refusal of an expression that gives a count of values that the data or the arguments decide,
/// which the caller has found, where `context` takes only a scalar or one value per row: a method
/// of another count may not end an expression there. Polars' own words follow the count's.
///
/// # Errors
///
/// The refusal, in the words of the table of counts.
pub fn refuse_a_count_that_may_not_end(context: Context) -> Result<(), Refusal> {
    count_refusal(context, ResultLength::Counted).map_or(Ok(()), Err)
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
    rules::forbids_repeated_key_names(context).map_or(Ok(()), |rule| Err(rule_refusal(rule)))
}

/// The refusal of a `name.keep` that the caller has found follows an expression that reads no
/// column: Polars keeps the name of the first column it reads, and refuses an expression made of
/// numeric or string literals, the count of the rows or a range of integer literals.
///
/// # Errors
///
/// Always: the caller asks it where it found an expression that reads no column.
pub fn rule_forbids_a_name_kept_of_no_column() -> Result<(), Refusal> {
    Err(rule_refusal(Rule::NameKeepNeedsAColumn))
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
    Err(rule_refusal_because(
        Rule::WrittenNamesAreDistinct,
        &format!("column `{name}`"),
    ))
}

/// Whether a group by gives two columns of one name, which the caller found: its keys and its
/// aggregates are named differently.
///
/// # Errors
///
/// Always: the caller asks it where it found a name given twice.
pub fn rule_forbids_a_grouped_name_given_twice(name: &str) -> Result<(), Refusal> {
    Err(rule_refusal_because(
        Rule::GroupedNamesAreDistinct,
        &format!("column `{name}`"),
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
/// when it allows them on any. A call in an expression, whose receiver dtype is known, is asked
/// on its own dtype.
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

/// Whether the values that a method casts to the dtype it was given may be, as a cast of each
/// of them: the dtype table says what a cast does to each dtype, and the arguments chosen say what
/// dtype each value has.
///
/// # Errors
///
/// When the measured cast for the selected dtype refuses.
pub fn check_casts(
    entry: &Entry,
    arguments: &[(&str, Representative)],
    unclassed: &[&str],
    options: &[(&str, &str)],
) -> Result<(), Refusal> {
    let tables = Tables::committed();
    for parameter in entry.parameters() {
        let Some((_, word)) = options
            .iter()
            .find(|(name, _)| !parameter.casts().is_empty() && *name == parameter.name())
        else {
            continue;
        };
        // Values of two dtypes are first cast to their supertype, which the tables do not
        // give, so what is cast is judged only where they have one dtype.
        let classes: Vec<Representative> = parameter
            .casts()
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
        // Beside the parameter that makes the cast non-strict, a value that does not cast
        // is a null, as a cast that is not strict gives one.
        let lenient = parameter.non_strict_beside().is_some_and(|other| {
            arguments.iter().any(|(name, _)| *name == other) || unclassed.contains(&other)
        });
        for class in &classes {
            let mut options = vec![("dtype", (*word).to_owned())];
            if lenient {
                options.push(("strict", "false".to_owned()));
            }
            let Some(read_class) = measured_as("Expr.cast", *class) else {
                continue;
            };
            let key = ("Expr.cast", Some(read_class), options);
            if let Some(Outcome::Refused(reason)) = tables.options.get(&key) {
                return Err(recorded_refusal(reason));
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
    let Some(receiver) = measured_as_of(id, receiver) else {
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
            Outcome::Refused(reason) => Some(recorded_refusal(reason)),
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
    let Some(receiver) = measured_as_of(id, receiver) else {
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
                .ok_or_else(|| Refusal::structure(format!("`{id}` has no parameter `{name}`")))?;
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
                let refusal = recorded_refusal(reason);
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
            // at its default changes what it means, and its pair is asked; one that was not
            // measured, as `strict` of a cast of a string, which the data decide, is no
            // other option, for the lines were measured with it set.
            let changed: Vec<&(&'static str, String)> = many
                .iter()
                .filter(|(name, _)| !NOT_MEASURED.contains(&(id, *name)))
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

/// The expression parameters of an entry that must be given.
fn required_expressions(entry: &Entry) -> impl Iterator<Item = &'static str> {
    entry
        .parameters()
        .iter()
        // A body is no operand: no line of a table is measured with one of each class.
        .filter(|parameter| {
            parameter.is_needed()
                && parameter.body().is_none()
                && matches!(parameter.kind(), Kind::Expression(_))
        })
        .map(catalog::Parameter::name)
}

/// What a method gives on the receiver it follows.
pub struct ReceiverFit {
    /// The output dtype, where the measured arguments agree.
    pub result: Option<ResultDtype>,
    /// How many values the call gives.
    pub result_length: ResultLength,
}

impl ReceiverFit {
    fn of(produces: Option<&Produces>) -> Self {
        Self {
            result: produces.map(|produces| produces.result.clone()),
            result_length: produces
                .map_or(ResultLength::FrameLength, |produces| produces.result_length),
        }
    }
}

/// What the dtype table says of a method on a receiver, with the arguments
/// given: what it gives, or the first refusal. What the arguments given decide
/// is what it gives, as a string `fill_value` makes a shift give a string; where
/// two of them give different results, it is not known. A parameter that must
/// be given and is not needs only some dtype of argument that fits.
///
/// # Errors
///
/// The first refusal of the receiver or given arguments.
pub fn on_receiver(
    entry: &'static Entry,
    receiver: Option<Representative>,
    arguments: &[(&str, Representative)],
    unclassed: &[&str],
    options: &[(&str, &str)],
) -> Result<ReceiverFit, Refusal> {
    let tables = Tables::committed();
    let id = entry.id().as_str();
    // A method that depends on the inner dtype is refused after a class it is not measured on,
    // whether it is given an expression or an option in place of one, which no line of the dtype
    // table says.
    if let Some(class) = receiver
        && measured_as(id, class).is_none()
    {
        return Err(rule_refusal(Rule::ElementDtypeIsMeasured));
    }
    // The supertype of two expressions is what the pair says: the lines of one alone say nothing of
    // a pair, which Polars may refuse where each runs alone.
    if receiver.is_none() && coerces(id) && (arguments.len() > 1 || !unclassed.is_empty()) {
        return coerce_pairs(entry, arguments, unclassed, options);
    }
    let stood_in_for = stood_in_for(entry, options);
    // The refusal where the tables hold no line for the call: it names the dtype the method
    // follows and the argument the line is of, where there are ones.
    let missing = |parameter: Option<&str>, argument: Option<Representative>| {
        let mut said = format!("`{id}` is not supported");
        if let Some(receiver) = receiver {
            said.push_str(&format!(" on `{receiver}`"));
        }
        if let (Some(parameter), Some(argument)) = (parameter, argument) {
            said.push_str(&format!(" with `{parameter}` of `{argument}`"));
        }
        Refusal::structure(said)
    };
    let line = |parameter: Option<&'static str>, argument: Option<Representative>| {
        // What Polars deprecates is refused before it is asked, in the words of its rule.
        if let (Some(receiver), Some(parameter), Some(argument)) = (receiver, parameter, argument)
            && let Some((rule, said)) =
                rules::forbids_argument_of_classes(id, parameter, receiver, argument)
        {
            return Err(rule_refusal_because(rule, &said));
        }
        // The line of the class that stands for one the tables hold none for. A method whose
        // answer depends on the inner dtype is refused after a class it is not measured on: Polars
        // is not asked of it, and may panic.
        match tables.dtype(id, parameter, receiver, argument) {
            // The argument's dtype is not the case's, so it is named; the receiver's is the
            // case's, so the rule is raised alone.
            Looked::NotJudged => match (parameter, argument) {
                (Some(parameter), Some(argument))
                    if receiver.is_none_or(|receiver| measured_as(id, receiver).is_some())
                        && measured_as(id, argument).is_none() =>
                {
                    Err(rule_refusal_because(
                        Rule::ElementDtypeIsMeasured,
                        &format!("`{parameter}` `{}`", argument.class_name()),
                    ))
                }
                _ => Err(rule_refusal(Rule::ElementDtypeIsMeasured)),
            },
            Looked::Missing => Err(missing(parameter, argument)),
            Looked::Line(Outcome::Refused(reason)) => Err(recorded_refusal(&reason)),
            Looked::Line(Outcome::Allowed(produces)) => Ok(ReceiverFit::of(produces.as_ref())),
        }
    };
    let mut fit = None;
    // What a chosen option is given in place of is not given, so the lines of the dtype table
    // that give it say nothing of the call: the option table does.
    let required: Vec<&'static str> = required_expressions(entry)
        .filter(|parameter| !stood_in_for.contains(parameter))
        // What `is_in` is given and has no class is not judged by the tables, which say nothing of
        // it: Polars judges it as it builds.
        .filter(|parameter| !(id == "Expr.is_in" && unclassed.contains(parameter)))
        // The expression after the first of a function that coerces them is measured beside the
        // first, as a pair, and not alone: the first alone is judged beside one of its own dtype.
        .filter(|parameter| !is_coerced_after_the_first(entry, receiver, parameter))
        .collect();
    // What the method is refused for with none of its arguments, which it is measured with where
    // it needs none. Where arguments are given, the lines of the calls that have them say what
    // Polars does of the call, and which of two failures it coerces first, as it casts an argument
    // it is given before it coerces the value it follows, so the refusal of an argument is the one
    // told.
    // What `is_in` is given and the tables say nothing of is left to Polars, which no line of the
    // call with none of its arguments says.
    let left_to_polars = id == "Expr.is_in" && !unclassed.is_empty();
    let alone = (required.is_empty() && stood_in_for.is_empty() && !left_to_polars)
        .then(|| line(None, None));
    // What the arguments given decide: each is measured on its own, so what
    // the method gives is what they agree on, and not known where they do not.
    let mut given_fits: Vec<ReceiverFit> = Vec::new();
    for (name, dtype) in arguments {
        let parameter = entry
            .parameters()
            .iter()
            .map(catalog::Parameter::name)
            .find(|parameter| parameter == name)
            .ok_or_else(|| Refusal::structure(format!("`{id}` has no parameter `{name}`")))?;
        // What stands after the first of a function that coerces its expressions is judged with the
        // first, as a pair, where both are given.
        if is_coerced_after_the_first(entry, receiver, parameter) {
            continue;
        }
        given_fits.push(line(Some(parameter), Some(*dtype))?);
    }
    if let Some(alone) = alone {
        fit = Some(alone?);
    }
    if let Some(first) = given_fits.first() {
        let same_result = given_fits.iter().all(|found| found.result == first.result);
        let same_result_length = given_fits
            .iter()
            .all(|found| found.result_length == first.result_length);
        fit = Some(ReceiverFit {
            result: if same_result {
                first.result.clone()
            } else {
                None
            },
            result_length: if same_result_length {
                first.result_length
            } else {
                ResultLength::FrameLength
            },
        });
    }
    for parameter in required {
        if arguments.iter().any(|(name, _)| *name == parameter) {
            continue;
        }
        let mut refusal: Option<Refusal> = None;
        let mut fitting: Vec<ReceiverFit> = Vec::new();
        // `is_in` looks a value up in a list of its own dtype, whose class is one of the core lists
        // that it is measured on, besides the lists the other methods are given.
        let tried: &[Representative] = if id == "Expr.is_in" {
            measured_classes(id)
        } else {
            &Representative::MEASURED
        };
        for argument in tried.iter().copied() {
            match line(Some(parameter), Some(argument)) {
                Ok(found) => fitting.push(found),
                // The first refusal is the one told, but not the rule that asks for a list, which
                // refuses every argument nested as the value is and says nothing of the others.
                Err(error) => {
                    let held_is_the_rule = refusal.as_ref().is_some_and(|held| {
                        held.source() == RefusalSource::Rule(Rule::IsInTakesAList)
                    });
                    if refusal.is_none() || held_is_the_rule {
                        refusal = Some(error);
                    }
                }
            }
        }
        let Some(first) = fitting.first() else {
            // A list or an array is looked up in a list of lists, which no class of the tables is,
            // so no class fits and the call is still one Polars accepts.
            if id == "Expr.is_in" && receiver.is_some_and(Representative::is_nested) {
                fit.get_or_insert(is_in_gives());
                continue;
            }
            return Err(refusal.unwrap_or_else(|| missing(None, None)));
        };
        // What the argument decides is known when every dtype that fits
        // gives the same.
        let same_result = fitting.iter().all(|found| found.result == first.result);
        let same_result_length = fitting
            .iter()
            .all(|found| found.result_length == first.result_length);
        fit.get_or_insert(ReceiverFit {
            result: if same_result {
                first.result.clone()
            } else {
                None
            },
            result_length: if same_result_length {
                first.result_length
            } else {
                ResultLength::FrameLength
            },
        });
    }
    match fit {
        Some(fit) => Ok(fit),
        // The option table says what the call gives.
        None if !stood_in_for.is_empty() => Ok(ReceiverFit::of(None)),
        // What it is looked up in has no class, which Polars judges as it builds.
        None if id == "Expr.is_in" && !unclassed.is_empty() => Ok(is_in_gives()),
        None => Err(missing(None, None)),
    }
}

/// Whether `parameter` holds the expression after the first of a function that
/// [coerces](super::table::COERCING) its expressions and gives the first a parameter of its own,
/// which has no line of its own where the first is not given beside it.
fn is_coerced_after_the_first(
    entry: &Entry,
    receiver: Option<Representative>,
    parameter: &str,
) -> bool {
    receiver.is_none()
        && super::table::later_expressions_of(entry) == Some(parameter)
        && super::table::subject_of(entry) != Some(parameter)
}

/// What a function that [coerces](super::table::COERCING) the expressions it is given says of them,
/// the dtypes of two or more by the names of the parameters that hold them, in the order they are
/// written: the supertype of the first and the second, as the pairs of the dtype table say. Of more
/// than two, only those of one class are judged, as a pair of it; of more classes, their supertype
/// is not said. Where an expression's dtype is not known, no pair is judged and what the call gives
/// is not known.
///
/// # Errors
///
/// The first refusal of a pair, in the order they are written.
fn coerce_pairs(
    entry: &'static Entry,
    arguments: &[(&str, Representative)],
    unclassed: &[&str],
    options: &[(&str, &str)],
) -> Result<ReceiverFit, Refusal> {
    let tables = Tables::committed();
    let id = entry.id().as_str();
    let alike = arguments.iter().all(|(_, class)| *class == arguments[0].1);
    // For three expressions or more, Polars finds the supertype one expression after another and
    // casts each to it, which is not the pairs folded: of one class they are what a pair of it is,
    // of more they are not said.
    if !unclassed.is_empty() || (arguments.len() > 2 && !alike) {
        return Ok(ReceiverFit::of(None));
    }
    let first_class = arguments[0].1;
    let (name, class) = arguments[1];
    let parameter = entry
        .parameters()
        .iter()
        .map(catalog::Parameter::name)
        .find(|parameter| *parameter == name)
        .ok_or_else(|| Refusal::structure(format!("`{id}` has no parameter `{name}`")))?;
    match tables.dtype(id, Some(parameter), Some(first_class), Some(class)) {
        Looked::NotJudged => {
            let unmeasured = [(arguments[0].0, first_class), (name, class)]
                .into_iter()
                .find(|(_, class)| measured_as(id, *class).is_none());
            Err(match unmeasured {
                Some((name, class)) => rule_refusal_because(
                    Rule::ElementDtypeIsMeasured,
                    &format!("`{name}` `{}`", class.class_name()),
                ),
                None => rule_refusal(Rule::ElementDtypeIsMeasured),
            })
        }
        Looked::Missing => Err(Refusal::structure(format!(
            "`{id}` is not supported on `{first_class}` with `{class}`"
        ))),
        // The correlation of ranks, which `spearman` takes of each expression, is of any dtype that
        // ranks: the dtype `pearson` does not take is not refused, and what it gives of it is not
        // known, where a cast of one to the other that fails is still refused. A list, an array, a
        // struct and a duration rank, and Polars 2.2.0 takes them on every set of rows tried: no
        // rows, one, nulls, ties, lists of other lengths, and the edges of their values.
        Looked::Line(Outcome::Refused(reason))
            if id == "polars.corr"
                && reason.stage == Stage::Execution
                && reason
                    .text
                    .starts_with("`corr` operation not supported for dtype")
                && !the_ranks_are_of_a_cast_that_fails(first_class, class)
                && options.contains(&("method", "spearman")) =>
        {
            Ok(ReceiverFit::of(None))
        }
        Looked::Line(Outcome::Refused(reason)) => Err(recorded_refusal(&reason)),
        Looked::Line(Outcome::Allowed(produces)) => Ok(ReceiverFit::of(produces.as_ref())),
    }
}

/// Whether the correlation of ranks of two expressions of the classes `first_class` and `class`
/// casts one to the supertype of both, which Polars 2.2.0 cannot: a list, an array, a struct or a
/// `Duration` to `String`, a `Duration` to `Date` or `Datetime`, and a numeric value to `Struct`. A
/// numeric value is cast to a struct of one field alone, which the class does not tell, so a struct
/// beside one is refused.
fn the_ranks_are_of_a_cast_that_fails(first_class: Representative, class: Representative) -> bool {
    let a_cast_to_string_fails = |held: Representative| {
        held.is_nested() || matches!(held, Representative::Struct | Representative::Duration)
    };
    let a_date_or_datetime = |held: Representative| {
        matches!(
            held,
            Representative::Date | Representative::Datetime | Representative::DatetimeZoned
        )
    };
    [(first_class, class), (class, first_class)]
        .into_iter()
        .any(|(held, beside)| {
            (held == Representative::String && a_cast_to_string_fails(beside))
                || (held == Representative::Duration && a_date_or_datetime(beside))
                || (held == Representative::Struct
                    && !matches!(beside, Representative::Struct | Representative::Null))
        })
}

/// What `is_in` gives where the tables do not judge what it looks up in: a `Boolean` for each
/// value.
fn is_in_gives() -> ReceiverFit {
    ReceiverFit {
        result: Some(ResultDtype::of_class(Representative::Boolean)),
        result_length: ResultLength::FrameLength,
    }
}

/// The parameters of `entry` that a chosen option is given in place of: they are not given.
fn stood_in_for(entry: &Entry, options: &[(&str, &str)]) -> Vec<&'static str> {
    entry
        .parameters()
        .iter()
        .filter_map(|parameter| {
            let instead = parameter.in_place_of()?;
            let set = options.iter().any(|(name, word)| {
                *name == parameter.name() && default_word(parameter).as_deref() != Some(*word)
            });
            set.then_some(instead)
        })
        .collect()
}

/// The refusal of a call that a rule or the tables refuse of the dtype `receiver` given
/// `arguments`, the dtypes of the expressions it is given by the names of its parameters, where the
/// walk lost the dtypes. A rule refuses an argument for the dtypes it is given, as `is_in` is
/// refused a collection nested as the value it follows is, whether or not the dtypes have a class.
/// The tables refuse a call after a list or an array, or a method of lists or arrays: Polars plans
/// such a call nevertheless where it does not work it out, as where both branches of a condition
/// share it, and panics on the plan. The walk refuses the same call where it knows the dtypes,
/// whatever it is given; this is asked where it lost them. An argument of no class is left to
/// [`refuse_an_argument_not_judged`], and the options the call is given are not asked.
///
/// # Errors
/// The refusal of the rule or of the tables, as the walk would have given it.
pub fn refuse_a_call_the_tables_refuse_after_lists(
    entry: &'static Entry,
    receiver: &Dtype,
    arguments: &[(&str, Dtype)],
) -> Result<(), Refusal> {
    // What Polars deprecates, whatever the dtypes are: the nesting of a dtype with no class is
    // known.
    for (name, argument) in arguments {
        if let Some((rule, said)) =
            rules::forbids_argument(entry.id().as_str(), name, receiver, argument)
        {
            return Err(rule_refusal_because(rule, &said));
        }
    }
    let Some(class) = Representative::of(receiver) else {
        return Ok(());
    };
    if entry.body_parameter().is_some()
        || !(is_of_nested_dtypes(entry.id().as_str()) || class.is_nested())
    {
        return Ok(());
    }
    let classes: Vec<(&str, Representative)> = arguments
        .iter()
        .filter_map(|(name, dtype)| Some((*name, Representative::of(dtype)?)))
        .collect();
    let unclassed: Vec<&str> = arguments
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !classes.iter().any(|(classed, _)| classed == name))
        .collect();
    match on_receiver(entry, Some(class), &classes, &unclassed, &[]) {
        Err(refusal)
            if matches!(
                refusal.source(),
                RefusalSource::Polars(_) | RefusalSource::Rule(_)
            ) =>
        {
            Err(refusal)
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use dageist_engine_contract::Stage;

    use super::super::measuring_frame_tests::assert_read_without_the_frame;
    use super::*;

    fn refused(text: &str) -> Outcome {
        Outcome::Refused(Reason {
            stage: Stage::SchemaResolution,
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

    /// The parts a reason of `rule` is expected to split into: its statement, and the clause it
    /// was given in `detail`, or in `polars` where the rule's clause quotes Polars.
    fn rule_parts(
        rule: Rule,
        clause: Option<&str>,
    ) -> (Option<String>, Option<String>, Option<String>) {
        let statement = Some(rules::rule_statement(rule).to_owned());
        let clause = clause.map(str::to_owned);
        if rules::clause_quotes_polars(rule) {
            (statement, None, clause)
        } else {
            (statement, clause, None)
        }
    }

    fn parts_of(refusal: &Refusal) -> (Option<String>, Option<String>, Option<String>) {
        let parts = reason_parts(refusal);
        (
            parts.statement().map(str::to_owned),
            parts.detail().map(str::to_owned),
            parts.polars().map(str::to_owned),
        )
    }

    #[test]
    fn a_rules_reason_splits_into_its_statement_and_the_clause_it_was_given() {
        for rule in Rule::ALL {
            assert_eq!(
                parts_of(&rule_refusal(rule)),
                rule_parts(rule, None),
                "{rule:?}"
            );
            // A clause may hold `: ` itself, as many statements do.
            let clause = "Int64 is looked up in Int64: it is nested";
            assert_eq!(
                parts_of(&rule_refusal_because(rule, &clause)),
                rule_parts(rule, Some(clause)),
                "{rule:?}"
            );
        }
    }

    #[test]
    fn every_refusal_the_committed_tables_record_splits_into_its_parts() {
        let tables = Tables::committed();
        let recorded = tables
            .dtypes
            .values()
            .chain(
                tables
                    .contexts
                    .values()
                    .flat_map(|cell| [&cell.continues, &cell.ends]),
            )
            .chain(tables.options.outcomes())
            .chain(tables.counts.values());
        let mut seen = (0, 0, 0, 0);
        for outcome in recorded {
            let Outcome::Refused(reason) = outcome else {
                continue;
            };
            let refusal = recorded_refusal(reason);
            let expected = match reason.text.split_once(": ") {
                // A rule raised alone is its name and nothing else.
                _ if Rule::from_name(&reason.text).is_some() => {
                    seen.3 += 1;
                    let rule = Rule::from_name(&reason.text).expect("a rule");
                    assert_eq!(refusal.source(), RefusalSource::Rule(rule));
                    rule_parts(rule, None)
                }
                Some((name, clause)) if Rule::from_name(name).is_some() => {
                    seen.0 += 1;
                    let rule = Rule::from_name(name).expect("a rule");
                    assert_eq!(refusal.source(), RefusalSource::Rule(rule));
                    rule_parts(rule, Some(clause))
                }
                _ if reason.text.starts_with("the schema says ") => {
                    seen.1 += 1;
                    (Some(reason.text.clone()), None, None)
                }
                _ => {
                    seen.2 += 1;
                    // Polars' error alone, as it was recorded where it names nothing of the frame
                    // the tables were measured on, and without what names it where it does.
                    let (statement, detail, polars) = parts_of(&refusal);
                    assert_eq!((&statement, &detail), (&None, &None), "{}", reason.text);
                    let polars = polars.expect("Polars' error");
                    assert_read_without_the_frame(&reason.text, &polars);
                    (None, None, Some(polars))
                }
            };
            assert_eq!(parts_of(&refusal), expected, "{}", reason.text);
        }
        assert!(
            seen.0 > 0 && seen.1 > 0 && seen.2 > 0 && seen.3 > 0,
            "{seen:?}"
        );
    }

    #[test]
    fn a_count_refusal_splits_into_the_count_and_its_context_and_polars_line_of_the_counts() {
        let mut seen = 0;
        for ((context, result_length), outcome) in &Tables::committed().counts {
            let (ResultLength::Counted, Outcome::Refused(reason)) = (result_length, outcome) else {
                continue;
            };
            seen += 1;
            let refusal = count_refusal(*context, ResultLength::Counted).expect("a refusal");
            let statement = format!(
                "An expression whose length the data or the arguments decide, neither 1 nor the \
                 height of the table, cannot end in `{context}`"
            );
            let (said, detail, polars) = parts_of(&refusal);
            assert_eq!((&said, &detail), (&Some(statement.clone()), &None));
            let polars = polars.expect("Polars' error");
            assert_read_without_the_frame(&reason.text, &polars);
            // Of a connected list, the words of the list come apart from the count's.
            assert_eq!(
                parts_of(&refusal_of_a_connected_list(&refusal)),
                (
                    Some(statement),
                    Some(
                        "A connected list is a column of another table, of a length of its own and \
                         not the height of the step's table"
                            .to_owned()
                    ),
                    Some(polars),
                ),
            );
        }
        assert!(seen > 0);
    }

    #[test]
    fn a_rule_refusal_of_a_connected_list_keeps_its_statement_and_says_the_list_in_the_detail() {
        let refusal = refusal_of_a_connected_list(&rule_refusal(Rule::ValuesMeetInCount));
        assert_eq!(
            parts_of(&refusal),
            (
                Some(rules::rule_statement(Rule::ValuesMeetInCount).to_owned()),
                Some(
                    "A connected list is a column of another table, of a length of its own and not \
                     the height of the step's table"
                        .to_owned()
                ),
                None,
            ),
        );
    }

    #[test]
    fn a_refusal_of_the_result_length_of_an_expression_has_no_parts() {
        assert_eq!(
            parts_of(&Refusal::structure("a method needs a value before it")),
            (None, None, None)
        );
    }

    #[test]
    fn a_refusal_read_from_a_line_a_rule_wrote_is_the_rules_and_one_of_polars_is_polars() {
        // The tables never run what a rule refuses, and write its name and what is the matter.
        let written = Reason {
            stage: Stage::Execution,
            text: "is-in-takes-a-list: `other` `Int64`".to_owned(),
        };
        let refusal = recorded_refusal(&written);
        assert_eq!(refusal.source(), RefusalSource::Rule(Rule::IsInTakesAList));
        assert!(
            refusal.reason().contains("`other` `Int64`"),
            "{}",
            refusal.reason()
        );
        assert!(refusal.reason().contains("Implode"), "{}", refusal.reason());
        // What Polars said keeps its stage, even where its words hold a colon.
        for text in [
            "'is_in' cannot check for Int64 values in Int64 data",
            "not-a-rule: Int64 is looked up in Int64",
        ] {
            let said = recorded_refusal(&Reason {
                stage: Stage::SchemaResolution,
                text: text.to_owned(),
            });
            assert_eq!(
                said.source(),
                RefusalSource::Polars(Stage::SchemaResolution),
                "{text}"
            );
            assert_eq!(said.reason(), text);
        }
    }

    #[test]
    fn a_rule_statement_ends_in_a_full_stop_so_that_a_clause_follows_it_with_no_doubled_punctuation()
     {
        for rule in Rule::ALL {
            assert!(
                rules::rule_statement(rule).ends_with('.'),
                "{rule:?}: {}",
                rules::rule_statement(rule)
            );
        }
        assert!(
            !rule_refusal_because(Rule::PlaceIsNotAStruct, &"`index` `Struct`")
                .reason()
                .contains(".:")
        );
    }

    #[test]
    fn a_reason_is_the_statement_then_the_clause_and_splits_back_into_them() {
        let refusal = rule_refusal_because(Rule::PlaceIsNotAStruct, &"`index` `Struct`");
        assert_eq!(
            refusal.reason(),
            "`list.get` and `arr.get` do not take a `Struct` as `index`. Give a field as `index`, as `struct.field(\"i\")` does, or an integer column. `index` `Struct`"
        );
        assert_eq!(
            parts_of(&refusal),
            (
                Some(
                    "`list.get` and `arr.get` do not take a `Struct` as `index`. Give a field as `index`, as `struct.field(\"i\")` does, or an integer column."
                        .to_owned()
                ),
                Some("`index` `Struct`".to_owned()),
                None,
            )
        );
        // The words of a connected list and of a count, which end in no full stop, keep the colon.
        let listed = refusal_of_a_connected_list(&rule_refusal_because(
            Rule::ValuesMeetInCount,
            &"`statement`",
        ));
        assert!(
            listed.reason().starts_with(
                "A connected list is a column of another table, of a length of its own and not the height of the step's table: "
            ),
            "{}",
            listed.reason()
        );
        assert_eq!(
            parts_of(&listed).1.as_deref(),
            Some(
                "A connected list is a column of another table, of a length of its own and not the height of the step's table: `statement`"
            )
        );
    }

    #[test]
    fn a_line_of_the_tables_that_is_a_rules_name_alone_is_the_rule_raised_alone() {
        let refusal = recorded_refusal(&Reason {
            stage: Stage::Execution,
            text: "place-is-not-a-struct".to_owned(),
        });
        assert_eq!(refusal, rule_refusal(Rule::PlaceIsNotAStruct));
        // A rule's name and its clause are a rule's reason with that clause, and a name that is
        // no rule's is Polars'.
        let refusal = recorded_refusal(&Reason {
            stage: Stage::Execution,
            text: "place-is-not-a-struct: `index` `Struct`".to_owned(),
        });
        assert_eq!(
            refusal,
            rule_refusal_because(Rule::PlaceIsNotAStruct, &"`index` `Struct`")
        );
    }

    #[test]
    fn an_argument_the_tables_do_not_judge_is_refused_with_the_parameter_and_the_dtype_given() {
        let list_of_lists = Dtype::List(Box::new(Dtype::List(Box::new(Dtype::Int64))));
        let refusal = refuse_an_argument_not_judged(entry("Expr.add"), "other", &list_of_lists)
            .expect_err("a list of lists is not judged");
        assert_eq!(
            refusal.source(),
            RefusalSource::Rule(Rule::ElementDtypeIsMeasured)
        );
        assert_eq!(
            reason_parts(&refusal).detail(),
            Some("`other` `List(List(Int64))`")
        );
        // A list of a dtype the method is not measured on is named as it is given.
        let durations = Dtype::Array(
            Box::new(Dtype::Duration(
                dageist_engine_contract::TimeUnit::Nanoseconds,
            )),
            3,
        );
        let refusal = refuse_an_argument_not_judged(entry("Expr.add"), "other", &durations)
            .expect_err("an array of durations is not judged");
        assert_eq!(
            reason_parts(&refusal).detail(),
            Some("`other` `Array(Duration(ns), 3)`")
        );
        // A dtype the method is measured on is not refused, nor is any dtype of a method that does
        // not depend on the inner dtype.
        assert!(refuse_an_argument_not_judged(entry("Expr.add"), "other", &Dtype::Int64).is_ok());
        assert!(refuse_an_argument_not_judged(entry("Expr.abs"), "other", &list_of_lists).is_ok());
    }

    #[test]
    fn the_clause_of_a_class_the_tables_do_not_judge_names_the_parameter_and_the_class() {
        // `Expr.add` is measured on the lists of the core inner dtypes, and a list of `Duration`
        // is none of them.
        let refusal = on_receiver(
            entry("Expr.add"),
            Some(Representative::Int64),
            &[(
                "other",
                Representative::List(crate::allowed::Inner::Duration),
            )],
            &[],
            &[],
        )
        .err()
        .expect("a list of durations is not judged");
        assert_eq!(
            reason_parts(&refusal).detail(),
            Some("`other` `List(Duration)`")
        );
    }

    #[test]
    fn a_class_given_to_a_function_of_several_expressions_that_the_tables_do_not_judge_is_named_by_the_class()
     {
        let refusal = on_receiver(
            entry("polars.coalesce"),
            None,
            &[
                ("exprs", Representative::DatetimeZoned),
                (
                    "more_exprs",
                    Representative::Array(crate::allowed::Inner::Decimal),
                ),
            ],
            &[],
            &[],
        )
        .err()
        .expect("an array of decimals is not judged");
        assert_eq!(
            reason_parts(&refusal).detail(),
            Some("`more_exprs` `Array(Decimal)`")
        );
    }

    #[test]
    fn the_clause_of_a_dtype_given_to_a_rule_by_its_dtype_names_the_dtype_in_full() {
        // The real dtypes of a call whose dtypes the walk lost, as the adapter holds them.
        let refusal = refuse_a_call_the_tables_refuse_after_lists(
            entry("Expr.list.set_union"),
            &Dtype::List(Box::new(Dtype::Int64)),
            &[(
                "other",
                Dtype::List(Box::new(Dtype::Struct(vec![
                    dageist_engine_contract::Field::new("x", Dtype::Int64),
                ]))),
            )],
        )
        .expect_err("an integer beside a struct of one field panics");
        assert_eq!(
            refusal.source(),
            RefusalSource::Rule(Rule::ElementDtypeIsImplemented)
        );
        assert_eq!(
            reason_parts(&refusal).detail(),
            Some("`other` `List(Struct(x: Int64))`")
        );
    }
}
