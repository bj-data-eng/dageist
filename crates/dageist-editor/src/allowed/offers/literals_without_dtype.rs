//! What the tables say of a numeric literal without an explicit dtype for every dtype it may take.

use super::chosen::Chosen;
use super::insertion_point::{After, InsertionPoint};
use super::offer;
use super::outcome::Verdict;
use dageist_catalog::Entry;
use dageist_catalog::allowed::table::ResultLength;
use dageist_catalog::allowed::{
    Context, LiteralWithoutDtype, ReasonParts, Representative, ResultDtype,
    could_be_taken_by_a_number, reason_parts,
};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{EngineError, Refusal, RefusalSource, Stage};

/// What a method gives, and whether one value, when its argument `parameter` is a numeric literal
/// without an explicit dtype that the tables cannot give a dtype, and the arguments and options
/// `chosen` are given besides: what it gives for every dtype the number could take that the
/// tables allow, where that is the same for them all. A comparison is a `Boolean` whatever the
/// number is. `None` where the dtypes give different results or none allows the call.
///
/// The number could take any integer or float dtype, or a `Decimal` that it adapts to, and
/// no other: that a `Time` is subtracted from a `Time` is no word on a number.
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
        .filter(|class| could_be_taken_by_a_number(*class))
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
/// dtype, where no dtype the number could take lets the call stand: the number adapts to a number
/// the call is combined with and to no other dtype, so beside a `Date`, a `Datetime`, a
/// `Duration`, a `Time` or a `String` it has no dtype, and the call is refused whatever the number
/// is. The words are the tables' for the dtype the number has alone, an integer literal's `Int64`
/// and a float literal's `Float64`, or for the first dtype that fits where the tables say nothing
/// of them. `None` where some dtype lets the call stand or one is refused only at execution, or
/// none fits.
pub(crate) fn refused_for_every_literal_without_dtype(
    entry: &'static Entry,
    insertion_point: &InsertionPoint,
    chosen: &Chosen<'_>,
    parameter: &str,
    number: LiteralWithoutDtype,
    questions: QuestionContext<'_>,
) -> Result<Option<Refusal>, EngineError> {
    if !follows_a_temporal_dtype(insertion_point) {
        return Ok(None);
    }
    refused_for_every_dtype(number, |class| {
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

/// Why Polars refuses a call that follows a numeric literal without an explicit dtype and is given
/// a `Date`, a `Datetime`, a `Duration` or a `Time` as `argument`, where no dtype the number could
/// take lets the call stand: the number is the other operand of temporal arithmetic, and has no
/// dtype beside it, whichever of the two the other is given to. As [`refused_for_every_literal_without_dtype`]
/// says it for the number that is given, this says it for the number that is followed. `None`
/// where some dtype lets the call stand, as a `Duration` multiplied by a number does.
pub(crate) fn refused_for_every_receiver_without_dtype(
    entry: &'static Entry,
    context: Context,
    result_length: ResultLength,
    argument: (&str, Representative),
    number: LiteralWithoutDtype,
    questions: QuestionContext<'_>,
) -> Result<Option<Refusal>, EngineError> {
    if !is_temporal(argument.1) {
        return Ok(None);
    }
    refused_for_every_dtype(number, |class| {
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

/// The refusal for the dtype a numeric literal without an explicit dtype has alone, where the
/// tables refuse the call for every dtype it could take, and only for what Polars refuses at
/// schema resolution: what it refuses at execution is the table of rows' to say, as it is for a
/// number of a dtype. `None` where some dtype lets the call stand.
fn refused_for_every_dtype(
    number: LiteralWithoutDtype,
    mut offered: impl FnMut(Representative) -> Result<Verdict, EngineError>,
) -> Result<Option<Refusal>, EngineError> {
    let alone = if number.is_integer() {
        Representative::Int64
    } else {
        Representative::Float64
    };
    let mut refusals: Vec<(Representative, Refusal)> = Vec::new();
    for class in Representative::ALL
        .into_iter()
        .filter(|class| could_be_taken_by_a_number(*class) && number.fits(*class))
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

/// Whether the call follows a `Date`, a `Datetime`, a `Duration` or a `Time`, which a numeric
/// literal without an explicit dtype has no dtype beside, where it has one beside every other
/// number.
fn follows_a_temporal_dtype(insertion_point: &InsertionPoint) -> bool {
    matches!(insertion_point.after(), After::Value { dtype, .. } if is_temporal(dtype))
}

/// Why Polars refuses the value `fill_null` fills with, where it is a numeric literal without an
/// explicit dtype and the call follows a `Date`, a `Datetime`, a `Duration` or a `Time`: the
/// number has the dtype of a number it follows and none beside these, so Polars finds the dtypes
/// ambiguous where a number of a dtype is taken. `None` where the call follows another dtype, and
/// for the other methods that fill, of which `shift` takes such a number as it takes any other.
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
                    "`{parameter}` of `{}`{AMBIGUOUS_NUMBER}`{}`{AMBIGUOUS_DTYPES}",
                    entry.id().as_str(),
                    dtype.name()
                ),
            )
        },
    )
}

/// What [`refused_as_ambiguous`] says of the number, between the method it is given to and the
/// dtype it follows.
const AMBIGUOUS_NUMBER: &str = " is an integer or float literal without an explicit dtype, \
                                which has no supertype with ";

/// How the words of [`refused_as_ambiguous`] end.
const AMBIGUOUS_DTYPES: &str = ", so the dtypes are ambiguous. Give the literal an explicit dtype";

/// The parts of the reason of `refusal`, as the step editor draws them: the reason of
/// [`refused_as_ambiguous`], which is dageist's own words entirely, is a statement alone, and any
/// other is split by [`reason_parts`].
#[must_use]
pub fn refusal_parts(refusal: &Refusal) -> ReasonParts {
    let reason = refusal.reason();
    let ambiguous = matches!(refusal.source(), RefusalSource::Polars(_))
        && reason
            .strip_suffix(AMBIGUOUS_DTYPES)
            .is_some_and(|before| before.contains(AMBIGUOUS_NUMBER));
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
    fn the_refusal_of_an_ambiguous_number_is_a_statement_alone() {
        let refusal = refused_as_ambiguous(fill_null(), &after(Representative::Date), "value")
            .expect("a number after a date is ambiguous");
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
    fn a_refusal_of_polars_other_than_an_ambiguous_number_is_polars_error() {
        let said = "`sum` operation not supported for dtype `str`";
        let parts = refusal_parts(&Refusal::backend(Stage::SchemaResolution, said.to_owned()));
        assert_eq!(parts.statement(), None);
        assert_eq!(parts.polars(), Some(said));
    }
}
