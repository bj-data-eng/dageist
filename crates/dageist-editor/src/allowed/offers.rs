//! Which entries may stand at an [`InsertionPoint`], answered from the committed
//! tables and the named rules.

pub(super) mod chosen;
pub(super) mod insertion_point;
mod judge;
pub(crate) use judge::keeps_the_width;
pub(super) mod literals_without_dtype;
pub(super) mod outcome;

use dageist_catalog::call::CallPosition;
use dageist_catalog::{Entry, Kind, Parameter};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{EngineError, Refusal};

use chosen::Chosen;
use dageist_catalog::allowed::table::ResultLength;
use dageist_catalog::allowed::{Context, ContextPosition, Representative};
use insertion_point::{After, InsertionPoint};
use judge::{JudgeError, judge};
use outcome::{Offer, Verdict};

/// Whether the entry `entry` may stand at `insertion_point`, given what has been
/// [chosen](Chosen) for it, the dtypes of the arguments for its expression
/// parameters.
///
/// A rule that forbids the entry where it stands is applied first, so that its words explain the
/// refusal. A method is then judged by the dtype table for the receiver it follows and for each
/// argument given, one parameter at a time, and by the context table for where it stands: the entry
/// may stand where the expression may continue after it, which the table measured with the neutral
/// continuation the context needs. When it takes an expression it needs and none is given, it may
/// stand if some dtype fits, and gives a dtype when every dtype that fits gives the same. Last,
/// whether the expression may end at the entry is worked out: the rules of how an expression ends
/// are applied to what it gives, and what the table says of an entry that ends there. An expression
/// that may not end does not refuse the entry, which may be continued; that is what
/// [`Allowance::can_end`](outcome::Allowance::can_end) reports. Where what decides it is not known,
/// it says so: a root function whose arguments decide, and was not told the dtype it gives (see
/// [`Chosen::giving`]), or a method whose result an argument decides in a context that needs a
/// `Boolean`.
///
/// The context table was measured at the receiver that best fits each entry,
/// so where the context cares about the receiver, as a predicate cares that it
/// is `Boolean`, the rules of how an expression ends carry what the table cannot. A
/// result whose dtype is not known, which the argument will decide, does not
/// break a rule that is about a dtype: it is not refused for what is not known.
///
/// # Errors
///
/// When the engine could not answer a question about the call's chosen arguments.
pub fn offer(
    entry: &'static Entry,
    insertion_point: &InsertionPoint,
    chosen: &Chosen<'_>,
    questions: QuestionContext<'_>,
) -> Result<Verdict, EngineError> {
    match judge(entry, insertion_point, chosen, questions) {
        Ok(allowance) => Ok(Verdict::Allowed(allowance)),
        Err(JudgeError::Refused(refusal)) => Ok(Verdict::Refused(refusal)),
        Err(JudgeError::Engine(error)) => Err(error),
    }
}

/// Whether a connected value, or a connected list of values, of the dtype
/// class `dtype` may be the root of an expression at `insertion_point`.
///
/// Execution makes a connected input a literal of its dtype, so the tables' lines of `polars.lit`
/// judge it, as they judge a literal given a dtype: where a literal may stand and may end, so may
/// the input. A value gives a scalar, and a list gives a count of values of its own,
/// [`ResultLength::Counted`]. These are the values of another table, as many as it has, which are
/// not the rows of the table the expression is read against. `result_length` says which;
/// [`ResultLength::FrameLength`] makes it one value per row. An `insertion_point` other than the
/// root of an expression refuses it.
///
/// # Errors
///
/// When the engine could not complete a question needed to judge the input.
pub fn offer_input(
    insertion_point: &InsertionPoint,
    dtype: Representative,
    result_length: ResultLength,
    questions: QuestionContext<'_>,
) -> Result<Verdict, EngineError> {
    let Some(literal) = dageist_catalog::entry("polars.lit") else {
        return Ok(Verdict::Refused(Refusal::structure(
            "the catalogue has no entry `polars.lit`",
        )));
    };
    let chosen = Chosen::default().giving(dtype);
    offer(
        literal,
        insertion_point,
        &match result_length {
            ResultLength::FrameLength => chosen.giving_many(),
            ResultLength::Counted => chosen.giving_result_length(ResultLength::Counted),
            ResultLength::Scalar => chosen,
        },
        questions,
    )
}

/// Every entry that stands in an expression, offered or refused at `insertion_point`.
/// A step is not offered, since steps stand in a list, and neither is a reader entry, which a
/// reader calls at the start of a query.
///
/// Where an entry takes an expression it needs, it is offered when some dtype
/// of argument fits; [`offer`] answers for the arguments chosen.
///
/// # Errors
///
/// When the engine could not complete a question needed to judge an entry.
pub fn offers(
    insertion_point: &InsertionPoint,
    questions: QuestionContext<'_>,
) -> Result<Vec<Offer>, EngineError> {
    dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies().stands_in_an_expression())
        .map(|entry| {
            Ok(Offer {
                entry,
                verdict: offer(entry, insertion_point, &Chosen::default(), questions)?,
            })
        })
        .collect()
}

/// The parameter of the function `entry` that holds an expression wrapped in it: the first, in
/// the catalogue's order, that the editor offers and that takes an expression, a list of them
/// included. `None` where the function has none, so that no expression can be its first argument.
#[must_use]
pub fn wrapped_parameter(entry: &'static Entry) -> Option<&'static Parameter> {
    entry
        .parameters()
        .iter()
        .find(|parameter| parameter.offered() && matches!(parameter.kind(), Kind::Expression(_)))
}

/// Whether the function `entry` may be the root of an expression that holds, as its first argument,
/// the expression so far, `expression`: the function stands in the place of `expression` and is
/// given a value of what `expression` gives so far, for the parameter [`wrapped_parameter`] names.
/// Where the function holds that parameter in a position of its own, as `polars.when` holds its
/// predicate, the expression is also judged as an expression that ends there.
///
/// # Errors
///
/// When the engine could not complete a question needed to judge the function.
pub fn wrap(
    entry: &'static Entry,
    expression: &InsertionPoint,
    questions: QuestionContext<'_>,
) -> Result<Verdict, EngineError> {
    let After::Value {
        dtype,
        result_length,
    } = expression.after()
    else {
        return Ok(Verdict::Refused(Refusal::structure(
            "no expression to pass to a function: write an expression first",
        )));
    };
    let Some(parameter) = wrapped_parameter(entry) else {
        return Ok(Verdict::Refused(Refusal::structure(format!(
            "`{}` takes no expression to pass the expression to",
            entry.id().as_str()
        ))));
    };
    let insertion_point = InsertionPoint::new(expression.context(), After::Root);
    let given = [(parameter.name(), dtype)];
    let verdict = offer(
        entry,
        &insertion_point,
        &Chosen::default().with_arguments(&given),
        questions,
    )?;
    let Some(ContextPosition::Nested(nested)) =
        ContextPosition::of_parameter(entry.id().as_str(), parameter.name())
    else {
        return Ok(verdict);
    };
    if !verdict.is_allowed() {
        return Ok(verdict);
    }
    // The expression is all the parameter holds, so it ends there: a condition's predicate must
    // give a `Boolean`, which the tables say of a value of its dtype in that position.
    let inside = InsertionPoint::new(
        Context::inside(expression.context().outer(), nested),
        After::Root,
    );
    let held = match result_length {
        ResultLength::FrameLength => match dageist_catalog::entry("polars.col") {
            Some(column) => offer(column, &inside, &Chosen::default().giving(dtype), questions)?,
            None => Verdict::Refused(Refusal::structure(
                "the catalogue has no entry `polars.col`",
            )),
        },
        other => offer_input(&inside, dtype, other, questions)?,
    };
    Ok(match held {
        Verdict::Allowed(allowance) => match allowance.can_end().refusal() {
            Some(refusal) => Verdict::Refused(refusal.clone()),
            None => verdict,
        },
        refused @ Verdict::Refused(_) => refused,
    })
}

/// Every root function, offered or refused as the one that holds the
/// expression so far, `expression`, as its first argument. A step and a method are not offered:
/// they stand elsewhere.
///
/// # Errors
///
/// When the engine could not complete a question needed to judge a function.
pub fn wraps(
    expression: &InsertionPoint,
    questions: QuestionContext<'_>,
) -> Result<Vec<Offer>, EngineError> {
    dageist_catalog::entries()
        .iter()
        .filter(|entry| CallPosition::Root.accepts(entry))
        .map(|entry| {
            Ok(Offer {
                entry,
                verdict: wrap(entry, expression, questions)?,
            })
        })
        .collect()
}
