//! What the tables and the named rules say of a case, without running Polars.
//!
//! The engine's own walk ([`Step::walk`]) does it: it follows the document as executing it does,
//! asks [`allowed::offer`] of every call at the location the expression has come to, asks whether
//! every expression a position holds may end there, and asks [`dageist_catalog::allowed::options`]
//! of the options a step is given. This reads its answer as a verdict on the case: allowed when
//! nothing is refused.
//!
//! The tables are measured, so what they cannot say is not guessed: an expression whose dtype is
//! not known where a method follows it is *undetermined* from there on, and a case that is only
//! undetermined is compared for what was predicted before that.

use dageist_catalog::allowed::Representative;
use dageist_editor::document::{Walk, WalkRefusal, WalkedExpression};
use dageist_engine_contract::Location;
use dageist_engine_contract::RefusalSource;
use dageist_polars::polars_types::from_polars_schema;
use dageist_polars_fuzz::with_engine;

use super::ask_polars;
use super::case::{Case, STEP};
use super::frames::Frames;

/// Who refused a case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// Polars, as the tables recorded it.
    Polars,
    /// A named rule, which Polars does not hold.
    Rule(&'static str),
    /// The tables hold nothing for what was asked: a gap in them, or a case
    /// they cannot be asked about.
    Silent,
}

/// A refusal the tables and the rules give, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub source: Source,
    /// Where, in words.
    pub at: String,
    /// Where, in the document.
    pub location: Location,
    /// The stage at which Polars refused it, as the tables recorded it, when
    /// Polars did.
    pub stage: Option<dageist_engine_contract::Stage>,
    pub reason: String,
    /// Whether the call was refused without the dtype of an argument being known:
    /// it is refused for every dtype that argument might have, and the reason is
    /// Polars' for one of them.
    pub argument_unknown: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Every call may stand where it does, and every expression may end where it ends.
    Allows,
    /// Something is refused.
    Refuses(Refused),
    /// Nothing is refused, but the tables could not be asked past a point.
    Undetermined(String),
}

/// What the tables say an expression has after its first call and after each method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Traced {
    pub location: Location,
    pub start: Option<Representative>,
    pub methods: Vec<Option<Representative>>,
}

#[derive(Debug, Clone)]
pub struct Prediction {
    pub verdict: Verdict,
    pub expressions: Vec<Traced>,
}

/// What the walk found the expression to have after its first call and each method: what the next
/// call follows, which is not what a call offered without an argument's dtype says it gives.
fn traced(case: &Case, expression: &WalkedExpression) -> Traced {
    let (start, methods) = ask_polars::claimed_classes(&case.document.steps()[0], expression);
    Traced {
        location: expression.location().clone(),
        start,
        methods,
    }
}

fn refused(found: &WalkRefusal) -> Refused {
    let refusal = found.refusal();
    let (source, stage) = match refusal.source() {
        RefusalSource::Polars(stage) => (Source::Polars, Some(stage)),
        RefusalSource::Rule(rule) => (Source::Rule(rule.name()), None),
        RefusalSource::Structure => (Source::Silent, None),
    };
    Refused {
        source,
        at: found.location().to_string(),
        location: found.location().clone(),
        stage,
        reason: if found.at_end() {
            format!("it cannot end here: {}", refusal.reason())
        } else {
            refusal.reason().to_owned()
        },
        argument_unknown: found.argument_unknown(),
    }
}

/// The engine's walk of the case's step: what the tables and the rules say of
/// it, and what Polars evaluates of it.
fn walk_of(case: &Case) -> Walk {
    let step = &case.document.steps()[0];
    debug_assert_eq!(step.id().as_str(), STEP);
    let frames = Frames::with_key(case.receiver, case.argument, &case.structs, None);
    with_engine(|context| {
        step.walk(
            0,
            &from_polars_schema(frames.rows.schema()),
            &frames.inputs(false).facts(context.engine, context.request),
            context.questions(),
        )
    })
    .expect("the in-process walk")
}

pub fn predict(case: &Case) -> Prediction {
    let walk = walk_of(case);
    let verdict = match (walk.refusal(), walk.not_known()) {
        (Some(found), _) => Verdict::Refuses(refused(found)),
        (None, Some(reason)) => Verdict::Undetermined(reason.to_owned()),
        (None, None) => Verdict::Allows,
    };
    Prediction {
        verdict,
        expressions: walk
            .expressions()
            .iter()
            .map(|expression| traced(case, expression))
            .collect(),
    }
}
