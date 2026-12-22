//! What the tables say of a numeric literal without an explicit dtype for every dtype it may take.

use super::chosen::Chosen;
use super::insertion_point::{After, InsertionPoint};
use super::offer;
use super::outcome::Verdict;
use dageist_catalog::Entry;
use dageist_catalog::allowed::table::ResultLength;
use dageist_catalog::allowed::{
    Context, LiteralWithoutDtype, ReasonParts, Representative, ResultDtype, is_numeric,
    reason_parts,
};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{EngineError, Refusal, RefusalSource, Stage};

/// The dtype and result length that a method gives for a numeric literal without an explicit dtype.
/// The literal is the argument `parameter`, and the tables cannot type it. The arguments and
/// options `chosen` are given too. The answer is what the method gives for every dtype the literal
/// could take that the tables allow, if these agree. A comparison is a `Boolean` whatever the
/// literal is. `None` where the dtypes give different results or none allows the call.
///
/// The literal could take any integer or float dtype, or a `Decimal` that it adapts to, and no
/// other. Thus, that a `Time` is subtracted from a `Time` says nothing about a numeric literal.
pub(crate) fn same_for_any_literal_without_dtype(
    entry: &'static Entry,
    insertion_point: &InsertionPoint,
    chosen: &Chosen<'_>,
    parameter: &str,
    questions: QuestionContext<'_>,
) -> Result<Option<(ResultDtype, ResultLength)>, EngineError> {
    let mut found: Option<(ResultDtype, ResultLength)> = None;
    for class in Representative::ALL
        .into_iter()
        .filter(|class| is_numeric(*class))
    {
        let mut arguments = chosen.arguments.to_vec();
        arguments.push((parameter, class));
        let Verdict::Allowed(allowance) = offer(
            entry,
            insertion_point,
            &chosen.with_arguments(&arguments),
            questions,
        )?
        else {
            continue;
        };
        let Some(result) = allowance.result else {
            return Ok(None);
        };
        let result_length = allowance.result_length;
        match &found {
            None => found = Some((result, result_length)),
            Some((first, first_result_length))
                if *first == result && *first_result_length == result_length => {}
            Some(_) => return Ok(None),
        }
    }
    Ok(found)
}

/// Why Polars refuses a call whose argument `parameter` is a numeric literal without an explicit
/// dtype. It is for a call that no dtype of the literal lets stand. Such a literal adapts to a
/// numeric value that the call is combined with, and to no other dtype. Beside a `Date`, a
/// `Datetime`, a `Duration`, a `Time` or a `String` it has no dtype, so the call is refused
/// whatever the literal is. The words are the tables' for the dtype the literal has alone: `Int64`
/// for an integer and `Float64` for a float. Where the tables say nothing of that dtype, they are
/// for the first dtype that fits. `None` where some dtype lets the call stand or one is refused
/// only at execution, or none fits.
pub(crate) fn refused_for_every_literal_without_dtype(
    entry: &'static Entry,
    insertion_point: &InsertionPoint,
    chosen: &Chosen<'_>,
    parameter: &str,
    literal: LiteralWithoutDtype,
    questions: QuestionContext<'_>,
) -> Result<Option<Refusal>, EngineError> {
    if !follows_a_temporal_dtype(insertion_point) {
        return Ok(None);
    }
    refused_for_every_dtype(literal, |class| {
        let mut arguments = chosen.arguments.to_vec();
        arguments.push((parameter, class));
        offer(
            entry,
            insertion_point,
            &chosen.with_arguments(&arguments),
            questions,
        )
    })
}

/// Why Polars refuses a call that follows a numeric literal without an explicit dtype and takes a
/// temporal `argument`. A temporal argument is a `Date`, a `Datetime`, a `Duration` or a `Time`.
/// This is for a call that no dtype of the literal lets stand. The literal is the other operand of
/// temporal arithmetic and has no dtype beside it. This is so whichever of the two is given to the
/// other. [`refused_for_every_literal_without_dtype`] says this for a literal that is given, and
/// this function says it for a literal that is followed. `None` where some dtype lets the call
/// stand, as a `Duration` multiplied by a numeric value does.
pub(crate) fn refused_for_every_receiver_without_dtype(
    entry: &'static Entry,
    context: Context,
    result_length: ResultLength,
    argument: (&str, Representative),
    literal: LiteralWithoutDtype,
    questions: QuestionContext<'_>,
) -> Result<Option<Refusal>, EngineError> {
    if !is_temporal(argument.1) {
        return Ok(None);
    }
    refused_for_every_dtype(literal, |class| {
        let insertion_point = InsertionPoint::new(
            context,
            After::Value {
                dtype: class,
                result_length,
            },
        );
        offer(
            entry,
            &insertion_point,
            &Chosen::default().with_arguments(&[argument]),
            questions,
        )
    })
}

/// The refusal for the dtype a numeric literal without an explicit dtype has alone. It applies
/// where the tables refuse the call for every dtype the literal could take. This is only for what
/// Polars refuses at schema resolution. The table of rows says what Polars refuses at execution, as
/// it does for a numeric value with a dtype. `None` where some dtype lets the call stand.
fn refused_for_every_dtype(
    literal: LiteralWithoutDtype,
    mut offered: impl FnMut(Representative) -> Result<Verdict, EngineError>,
) -> Result<Option<Refusal>, EngineError> {
    let alone = if literal.is_integer() {
        Representative::Int64
    } else {
        Representative::Float64
    };
    let mut refusals: Vec<(Representative, Refusal)> = Vec::new();
    for class in Representative::ALL
        .into_iter()
        .filter(|class| is_numeric(*class) && literal.fits(*class))
    {
        match offered(class)? {
            Verdict::Allowed(_) => return Ok(None),
            Verdict::Refused(refusal) => refusals.push((class, refusal)),
        }
    }
    if refusals
        .iter()
        .any(|(_, refusal)| refusal.source() != RefusalSource::Polars(Stage::SchemaResolution))
    {
        return Ok(None);
    }
    let at = refusals
        .iter()
        .position(|(class, _)| *class == alone)
        .unwrap_or(0);
    Ok(refusals.into_iter().nth(at).map(|(_, refusal)| refusal))
}

/// Whether the dtype is a `Date`, a `Datetime`, a `Duration` or a `Time`.
pub(super) const fn is_temporal(dtype: Representative) -> bool {
    matches!(
        dtype,
        Representative::Date
            | Representative::Time
            | Representative::Datetime
            | Representative::DatetimeZoned
            | Representative::Duration
    )
}

/// Whether the call follows a `Date`, a `Datetime`, a `Duration` or a `Time`. A numeric literal
/// without an explicit dtype has no dtype beside these, but has one beside every numeric value.
fn follows_a_temporal_dtype(insertion_point: &InsertionPoint) -> bool {
    matches!(insertion_point.after(), After::Value { dtype, .. } if is_temporal(dtype))
}

/// Why Polars refuses a numeric literal without an explicit dtype as the value that `fill_null`
/// fills with, after a temporal dtype. The temporal dtypes here are `Date`, `Datetime`, `Duration`
/// and `Time`. The literal has the dtype of a numeric value it follows, and none beside these.
/// Thus, Polars finds the dtypes ambiguous, but it takes a numeric value that has a dtype. `None`
/// where the call follows another dtype. It is also `None` for the other methods that fill: `shift`
/// takes such a literal as it takes any other.
pub(crate) fn refused_as_ambiguous(
    entry: &'static Entry,
    insertion_point: &InsertionPoint,
    parameter: &str,
) -> Option<Refusal> {
    let After::Value { dtype, .. } = insertion_point.after() else {
        return None;
    };
    (entry.id().as_str() == "Expr.fill_null" && follows_a_temporal_dtype(insertion_point)).then(
        || {
            Refusal::backend(
                Stage::SchemaResolution,
                format!(
                    "`{parameter}` of `{}`{AMBIGUOUS_LITERAL}`{}`{AMBIGUOUS_DTYPES}",
                    entry.id().as_str(),
                    dtype.name()
                ),
            )
        },
    )
}

/// What [`refused_as_ambiguous`] says of the literal, between the method it is given to and the
/// dtype it follows.
const AMBIGUOUS_LITERAL: &str = " is an integer or float literal without an explicit dtype, \
                                which has no supertype with ";

/// How the words of [`refused_as_ambiguous`] end.
const AMBIGUOUS_DTYPES: &str = ", so the dtypes are ambiguous. Give the literal an explicit dtype";

/// The parts of the reason of `refusal`, as the step editor draws them. The reason of
/// `refused_as_ambiguous` is dageist's own words entirely, so it is a statement alone.
/// [`reason_parts`] splits any other reason.
#[must_use]
pub fn refusal_parts(refusal: &Refusal) -> ReasonParts {
    let reason = refusal.reason();
    let ambiguous = matches!(refusal.source(), RefusalSource::Polars(_))
        && reason
            .strip_suffix(AMBIGUOUS_DTYPES)
            .is_some_and(|before| before.contains(AMBIGUOUS_LITERAL));
    if ambiguous {
        ReasonParts::own_words(reason)
    } else {
        reason_parts(refusal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill_null() -> &'static Entry {
        dageist_catalog::entry("Expr.fill_null").expect("the catalogue has fill_null")
    }

    fn after(dtype: Representative) -> InsertionPoint {
        InsertionPoint::new(
            Context::step(dageist_catalog::allowed::Outer::Select),
            After::Value {
                dtype,
                result_length: ResultLength::FrameLength,
            },
        )
    }

    #[test]
    fn the_refusal_of_an_ambiguous_literal_is_a_statement_alone() {
        let refusal = refused_as_ambiguous(fill_null(), &after(Representative::Date), "value")
            .expect("a literal after a date is ambiguous");
        let words = "`value` of `Expr.fill_null` is an integer or float literal without an \
                     explicit dtype, which has no supertype with `Date`, so the dtypes are \
                     ambiguous. Give the literal an explicit dtype";
        assert_eq!(refusal.reason(), words);
        let parts = refusal_parts(&refusal);
        assert_eq!(parts.statement(), Some(words));
        assert_eq!(parts.detail(), None);
        assert_eq!(parts.polars(), None);
    }

    #[test]
    fn a_refusal_of_polars_other_than_an_ambiguous_literal_is_polars_error() {
        let said = "`sum` operation not supported for dtype `str`";
        let parts = refusal_parts(&Refusal::backend(Stage::SchemaResolution, said.to_owned()));
        assert_eq!(parts.statement(), None);
        assert_eq!(parts.polars(), Some(said));
    }
}
