//! What may be given where an expression, or the argument of a method, is
//! picked: a column of a table, a connected input, a numeric or string literal.
//!
//! The editor picks such a value from a list and needs to know which of them
//! the tables allow there. The dtype of each is the engine's to decide, not the
//! caller's: a column and an input have the class of their dtype, and a
//! literal has the dtype Polars gives it when it is built, which is not always
//! the widest: an integer literal is the narrowest integer dtype it fits, a
//! float literal is a float.

use crate::catalog::starts_left_out;
use dageist_catalog::{DefaultValue, Entry, Kind, ListItems, ParameterDefault, Shape};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{Dtype, EngineError};

use super::literal::Literal;
use super::offers::chosen::Chosen;
use super::offers::insertion_point::{After, InsertionPoint};
use super::offers::literals_without_dtype::same_for_any_literal_without_dtype;
use super::offers::outcome::Verdict;
use super::offers::{offer, offer_input};
use dageist_catalog::allowed::Representative;
use dageist_catalog::allowed::table::ResultLength;
use dageist_catalog::allowed::{Context, default_word, options};
use dageist_catalog::allowed::{
    LiteralWithoutDtype, adapted_dtype, is_count, is_left_unresolved, is_refused_as_a_count,
    is_required, operand_adapts,
};
use dageist_engine_contract::Refusal;

/// A value that may be given where an expression, or an argument, is picked.
#[derive(Debug, Clone, PartialEq)]
pub enum Candidate {
    /// A column of the table the expression is read against, by the class of
    /// its dtype.
    Column(Representative),
    /// A connected value or list, by the class of its dtype.
    Input {
        /// The class of the dtype of the value, or of each value of the list.
        dtype: Representative,
        /// How many values it gives: one for a value, many for a list.
        result_length: ResultLength,
    },
    /// A numeric or string literal.
    Literal(Literal),
}

impl Candidate {
    /// The class of the dtype the candidate has, which is the engine's to say
    /// for a literal. `None` where it has none.
    ///
    /// # Errors
    ///
    /// When the engine could not classify a literal.
    pub fn class(
        &self,
        questions: QuestionContext<'_>,
    ) -> Result<Option<Representative>, EngineError> {
        match self {
            Self::Column(dtype) | Self::Input { dtype, .. } => Ok(Some(*dtype)),
            Self::Literal(literal) => literal.class(questions),
        }
    }
}

/// The argument a candidate would be given: a parameter of a method that
/// follows what the [`InsertionPoint`] says.
#[derive(Debug, Clone, Copy)]
pub struct ArgumentSlot<'a> {
    entry: &'static Entry,
    parameter: &'a str,
    method_insertion_point: InsertionPoint,
}

impl<'a> ArgumentSlot<'a> {
    /// The parameter `parameter` of the method `entry`, where the method stands
    /// at `method_insertion_point`.
    #[must_use]
    pub const fn new(
        entry: &'static Entry,
        parameter: &'a str,
        method_insertion_point: InsertionPoint,
    ) -> Self {
        Self {
            entry,
            parameter,
            method_insertion_point,
        }
    }
}

/// Where a candidate would be given: as an expression in a context, as the
/// argument of a method, or as both, as `over`'s key is.
#[derive(Debug, Clone, Copy)]
pub struct Slot<'a> {
    context: Option<Context>,
    argument: Option<ArgumentSlot<'a>>,
}

impl<'a> Slot<'a> {
    /// The `Slot` for an expression in `context`, which is the argument
    /// `argument` of a method when it is given. `None` when neither is given:
    /// no `InsertionPoint` is then asked about.
    #[must_use]
    pub const fn new(context: Option<Context>, argument: Option<ArgumentSlot<'a>>) -> Option<Self> {
        if context.is_none() && argument.is_none() {
            return None;
        }
        Some(Self { context, argument })
    }
}

/// What the tables say of a candidate in a `Slot`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fit {
    dtype: Representative,
    verdict: Verdict,
}

impl Fit {
    /// The class of the dtype the candidate has.
    #[must_use]
    pub const fn dtype(&self) -> Representative {
        self.dtype
    }

    /// Whether the candidate may be given there, or why not. A candidate given as an expression is
    /// judged as the root of one. A column is judged as `polars.col` of its dtype, and a literal or
    /// a connected input as a literal. The verdict says whether the expression may end there. Where
    /// the `Slot` is only an argument, the verdict is the method's. Where it is both, the candidate
    /// is refused where either refuses it. Otherwise the verdict has the dtype and the result
    /// length of the method's. Its ending says whether the expression with the candidate as its
    /// root may end there.
    #[must_use]
    pub const fn verdict(&self) -> &Verdict {
        &self.verdict
    }
}

/// Whether `candidate` may be given in `slot`: first as the argument of the
/// method, when it is one, and then as the root of an expression in the
/// context, when it is in one. `None` where the candidate has no class, so
/// that the tables cannot judge it.
///
/// # Errors
///
/// When the engine could not answer a question needed to judge the candidate.
pub fn fit(
    candidate: &Candidate,
    slot: &Slot<'_>,
    questions: QuestionContext<'_>,
) -> Result<Option<Fit>, EngineError> {
    let Some(dtype) = candidate.class(questions)? else {
        return Ok(None);
    };
    let mut verdict = None;
    if let Some(argument) = slot.argument {
        let literal_without_dtype = match candidate {
            Candidate::Literal(Literal::Integer(value)) => {
                Some(LiteralWithoutDtype::integer(*value))
            }
            Candidate::Literal(Literal::Float(_)) => Some(LiteralWithoutDtype::float()),
            _ => None,
        };
        let insertion_point = argument.method_insertion_point;
        // A numeric literal without an explicit dtype adapts to what the method follows where it
        // fits it, so the tables are asked of it as that dtype.
        let adapted = match (literal_without_dtype, insertion_point.after()) {
            (Some(literal), After::Value { dtype, .. })
                if operand_adapts(argument.entry, argument.parameter)
                    && !is_left_unresolved(argument.entry, argument.parameter, literal, dtype) =>
            {
                adapted_dtype(argument.entry, argument.parameter, literal, dtype)
            }
            _ => None,
        };
        // A list literal of integers, or of integers and floats, that a parameter takes as its own
        // list is held as that list, so the tables are asked of it as the values it holds.
        let own_list = argument
            .entry
            .parameters()
            .iter()
            .find(|known| known.name() == argument.parameter)
            .and_then(dageist_catalog::Parameter::list_items)
            .and_then(|held| own_list_of(candidate, held));
        let asked = own_list.unwrap_or_else(|| adapted.unwrap_or(dtype));
        let given = [(argument.parameter, asked)];
        let found = offer(
            argument.entry,
            &insertion_point,
            &Chosen::default().with_arguments(&given),
            questions,
        )?;
        let Verdict::Allowed(allowance) = found else {
            return Ok(Some(Fit {
                dtype,
                verdict: found,
            }));
        };
        let counts = literal_without_dtype.is_some_and(|literal| {
            literal.is_integer()
                && !is_refused_as_a_count(argument.entry, argument.parameter, literal)
        }) && is_count(argument.entry, argument.parameter);
        verdict = Some(Verdict::Allowed(
            if literal_without_dtype.is_none() || adapted.is_some() || counts {
                allowance
            } else if operand_adapts(argument.entry, argument.parameter)
                && is_required(argument.entry, argument.parameter)
                && let Some((result, result_length)) = same_for_any_literal_without_dtype(
                    argument.entry,
                    &insertion_point,
                    &Chosen::default(),
                    argument.parameter,
                    questions,
                )?
            {
                // A numeric literal that does not adapt takes a dtype the tables cannot say, so the
                // call gives what it gives for every dtype it could take, where that is one: a
                // comparison is a `Boolean`.
                allowance.with_result(result, result_length)
            } else {
                allowance.without_result()
            },
        ));
    }
    if let Some(context) = slot.context {
        let insertion_point = InsertionPoint::new(context, After::Root);
        let found = match candidate {
            Candidate::Column(_) => match dageist_catalog::entry("polars.col") {
                Some(column) => offer(
                    column,
                    &insertion_point,
                    &Chosen::default().giving(dtype),
                    questions,
                )?,
                None => Verdict::Refused(Refusal::structure(
                    "the catalogue has no entry `polars.col`",
                )),
            },
            Candidate::Input { result_length, .. } => {
                offer_input(&insertion_point, dtype, *result_length, questions)?
            }
            Candidate::Literal(_) => {
                offer_input(&insertion_point, dtype, ResultLength::Scalar, questions)?
            }
        };
        // Either side may refuse it. Where both allow it, the dtype and result length of the call
        // are the argument's. Whether the candidate's own expression may end there is that
        // expression's to say. The argument's ending says whether the result of the call may end
        // the expression the call is in, which is not the candidate's expression.
        verdict = match (verdict, found) {
            (_, refused @ Verdict::Refused(_)) => Some(refused),
            (Some(Verdict::Allowed(argument)), Verdict::Allowed(root)) => {
                Some(Verdict::Allowed(argument.ending_as(root.can_end().clone())))
            }
            (_, allowed @ Verdict::Allowed(_)) => Some(allowed),
        };
    }
    Ok(verdict.map(|verdict| Fit { dtype, verdict }))
}

/// What an argument is given when a method is added, if its first parameter
/// takes an expression: Polars' default for it, when that is a numeric or
/// string literal that the tables allow there.
#[derive(Debug, Clone, PartialEq)]
pub struct DefaultArgument {
    parameter: &'static str,
    literal: Literal,
}

impl DefaultArgument {
    /// The parameter that is given it.
    #[must_use]
    pub const fn parameter(&self) -> &'static str {
        self.parameter
    }

    /// The numeric or string literal it is given.
    #[must_use]
    pub const fn literal(&self) -> &Literal {
        &self.literal
    }
}

/// The first parameter of the method `entry` that it is added without, because a step need not
/// give it and Polars leaves it to its default, when the first parameter is one: the `characters`
/// of `str.strip_chars`, which then default to whitespace. `None` where the method takes no
/// expression first or a list of them, such as the keys of `over`, or where its first parameter
/// must be given or has a value of its own by default.
#[must_use]
pub fn left_out_at_start(entry: &'static Entry) -> Option<&'static str> {
    let parameter = entry.parameters().first()?;
    starts_left_out(parameter).then(|| parameter.name())
}

/// The parameters of the method `entry` that it is added with as arguments to give: those Python
/// requires and gives no default, so that a step always gives them, besides the first parameter
/// when that is an expression, which is the argument and is drawn where the method is. A pattern,
/// the replacement of a match, and the dtype of a cast are such. A parameter that has a default,
/// or that Python leaves to `None`, is an option to add, and is not among them. Empty for what is
/// no method.
#[must_use]
pub fn unset_parameters_at_root(entry: &'static Entry) -> Vec<&'static str> {
    if entry.applies() != dageist_catalog::Applies::Expression {
        return Vec::new();
    }
    entry
        .parameters()
        .iter()
        .enumerate()
        .filter(|(at, parameter)| {
            parameter.default() == ParameterDefault::Required
                && !(*at == 0 && matches!(parameter.kind(), Kind::Expression(_)))
        })
        .map(|(_, parameter)| parameter.name())
        .collect()
}

/// The argument the method `entry` is added with where it stands at `insertion_point`:
/// Polars' default for its first parameter, when that takes an expression and
/// the default is a numeric or string literal that the tables allow as its argument there.
/// `None` where the first parameter has no such default, which is then left to be
/// picked.
///
/// # Errors
///
/// When the engine could not answer a question about the default.
pub fn default_argument(
    entry: &'static Entry,
    insertion_point: &InsertionPoint,
    questions: QuestionContext<'_>,
) -> Result<Option<DefaultArgument>, EngineError> {
    let Some(parameter) = entry.parameters().first() else {
        return Ok(None);
    };
    if !matches!(parameter.kind(), Kind::Expression(_)) {
        return Ok(None);
    }
    let ParameterDefault::Python(_) = parameter.default() else {
        return Ok(None);
    };
    let literal = match parameter.default().value() {
        DefaultValue::Integer(value) => Literal::Integer(value),
        DefaultValue::Float(value) => Literal::Float(value),
        DefaultValue::String(value) => Literal::String(value),
        _ => return Ok(None),
    };
    let Some(slot) = Slot::new(
        None,
        Some(ArgumentSlot::new(entry, parameter.name(), *insertion_point)),
    ) else {
        return Ok(None);
    };
    Ok(fit(&Candidate::Literal(literal.clone()), &slot, questions)?
        .filter(|fit| fit.verdict.is_allowed())
        .map(|_| DefaultArgument {
            parameter: parameter.name(),
            literal,
        }))
}

/// One word an option may be set to, and why Polars refuses it, if it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionWord {
    word: String,
    refusal: Option<Refusal>,
}

impl OptionWord {
    /// The word as the option table writes it: `true`, `false`, or the word of
    /// a choice.
    #[must_use]
    pub fn word(&self) -> &str {
        &self.word
    }

    /// Why Polars refuses the option set to this word, with the others at their
    /// defaults. `None` when it does not.
    #[must_use]
    pub const fn refusal(&self) -> Option<&Refusal> {
        self.refusal.as_ref()
    }
}

/// An option of an entry, a Boolean or a choice, with its default and the words it
/// may be set to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionOffer {
    parameter: &'static str,
    default: Option<String>,
    words: Vec<OptionWord>,
}

impl OptionOffer {
    /// The parameter, by Python's name.
    #[must_use]
    pub const fn parameter(&self) -> &'static str {
        self.parameter
    }

    /// The word the option has when it is not set, as the option table writes
    /// it; `unset` for a Boolean Polars leaves to decide.
    #[must_use]
    pub fn default_word(&self) -> Option<&str> {
        self.default.as_deref()
    }

    /// The words it may be set to, in the order of the choice, `true` before
    /// `false` for a Boolean.
    #[must_use]
    pub fn words(&self) -> &[OptionWord] {
        &self.words
    }

    /// The word the option is set to when it is added: the first word, in the
    /// order of [`words`](Self::words), that is not its default and that Polars
    /// allows beside the options it was asked with. `None` where Polars refuses
    /// every word but the default, so that adding the option would change nothing
    /// it can be given.
    #[must_use]
    pub fn starter(&self) -> Option<&str> {
        self.words
            .iter()
            .find(|word| {
                self.default.as_deref() != Some(word.word.as_str()) && word.refusal.is_none()
            })
            .map(|word| word.word.as_str())
    }

    /// Why the option cannot be added, where it has no [`starter`](Self::starter):
    /// the refusal Polars gives the first word that is not its default, which
    /// is then refused beside the options it was asked with like every other, or
    /// a refusal that there is no other word. `None` where the option can be
    /// added.
    #[must_use]
    pub fn stuck(&self) -> Option<Refusal> {
        if self.starter().is_some() {
            return None;
        }
        let other = self
            .words
            .iter()
            .find(|word| self.default.as_deref() != Some(word.word.as_str()));
        Some(
            other
                .and_then(|word| word.refusal.clone())
                .unwrap_or_else(|| Refusal::structure("the parameter has no other value to set")),
        )
    }
}

/// The options of `entry`, its Booleans and its choices, each with its default
/// and, for each word it may be set to, what the option table says of it set
/// beside the options `chosen`, each by the parameter's name and its word as
/// the table writes it. The option being judged is not held to its own chosen
/// word, so that every word of it is judged against the others. A list of
/// Booleans, as `week_mask` is, has no one word and is not among them.
#[must_use]
pub fn option_offers(entry: &Entry, chosen: &[(&str, &str)]) -> Vec<OptionOffer> {
    entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.offered() && parameter.shape() != Shape::Many)
        .filter_map(|parameter| {
            let words: Vec<String> = match parameter.kind() {
                Kind::Boolean => vec!["true".to_owned(), "false".to_owned()],
                Kind::Choice(choices) => choices.iter().map(|word| (*word).to_owned()).collect(),
                _ => return None,
            };
            let others: Vec<(&str, &str)> = chosen
                .iter()
                .copied()
                .filter(|(name, _)| *name != parameter.name())
                .collect();
            Some(OptionOffer {
                parameter: parameter.name(),
                default: default_word(parameter),
                words: words
                    .into_iter()
                    .map(|word| {
                        let mut together = others.clone();
                        together.push((parameter.name(), word.as_str()));
                        OptionWord {
                            refusal: options(entry, &together).err(),
                            word,
                        }
                    })
                    .collect(),
            })
        })
        .collect()
}

/// The class of the values of `candidate` where it is a list literal that a parameter which holds
/// `held` takes as its own: of integers, or, for a numeric list, of the integers or floats that
/// Python types it as. An empty numeric list is of floats, which Polars casts such a list to.
fn own_list_of(candidate: &Candidate, held: ListItems) -> Option<Representative> {
    let Candidate::Literal(literal @ Literal::List(items)) = candidate else {
        return None;
    };
    let numeric = held == ListItems::Numeric;
    if !items.iter().all(|item| {
        matches!(item, Literal::Integer(_)) || (numeric && matches!(item, Literal::Float(_)))
    }) {
        return None;
    }
    if items.is_empty() {
        return numeric.then_some(Representative::Float64);
    }
    match literal.list_dtype()? {
        Ok(Dtype::List(element)) => Representative::of(&element),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dageist_engine_contract::RefusalSource;

    #[test]
    fn a_choice_with_no_word_but_its_default_cannot_be_added_and_says_there_is_none() {
        let offer = OptionOffer {
            parameter: "only",
            default: Some("a".to_owned()),
            words: vec![OptionWord {
                word: "a".to_owned(),
                refusal: None,
            }],
        };

        let stuck = offer.stuck().expect("nothing else to set it to");

        assert_eq!(offer.starter(), None);
        assert_eq!(stuck.source(), RefusalSource::Structure);
    }
}
