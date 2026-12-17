//! The editing of a document: see the documentation of [`Document`](super::Document) for what
//! each edit is and how a `Location` names where it is made.

mod arguments;
mod conditions;
mod error;
mod expressions;
mod groups;
mod path;
mod starting;
mod steps;

pub use error::{EditError, EditProblem, Thing, ValueKind, Wanted};

use super::error::{Location, Segment};
use super::model::{Document, Step};
use path::{Fault, Leaf, rebuild_call};

impl Document {
    /// The step `location` names, and where it is. The `Location` names a step by its
    /// number, and by its identifier too when it has one, which must be the
    /// identifier of the step there.
    fn step_named(&self, location: &Location) -> Result<(usize, &Step), EditError> {
        let missing = || {
            EditError::new(
                location.clone(),
                EditProblem::NoStep {
                    steps: self.steps().len(),
                },
            )
        };
        let index = location.step_index().ok_or_else(missing)?;
        let step = self.steps().get(index).ok_or_else(missing)?;
        match location.step_id() {
            Some(id) if id != step.id() => Err(EditError::new(
                location.clone(),
                EditProblem::StepChanged {
                    found: step.id().clone(),
                },
            )),
            _ => Ok((index, step)),
        }
    }

    /// The document with `step` in place of the step at `index`.
    fn with_step(&self, index: usize, step: Step) -> Result<Self, EditError> {
        let mut steps = self.steps().to_vec();
        if let Some(slot) = steps.get_mut(index) {
            *slot = step;
        }
        Self::new(steps).map_err(EditError::of_refusal)
    }

    /// The document with the step `location` names made again with `leaf`
    /// applied where the first `walk` segments of its way end. An error is for
    /// `location`.
    ///
    /// A way that begins with a `Segment::Link` goes into that call of a step that groups, and any
    /// other way into the step's own call.
    fn edited_at(
        &self,
        location: &Location,
        walk: usize,
        leaf: &Leaf<'_>,
    ) -> Result<Self, EditError> {
        let (index, step) = self.step_named(location)?;
        let way = location.path().get(..walk).unwrap_or_default();
        let made = match way.split_first() {
            Some((Segment::Link(at), rest)) => {
                let link = step
                    .links()
                    .get(*at)
                    .ok_or_else(|| Fault::beyond(1, EditProblem::Nothing).at(location))?;
                let link = rebuild_call(link, rest, 1, leaf).map_err(|fault| fault.at(location))?;
                let mut links = step.links().to_vec();
                if let Some(slot) = links.get_mut(*at) {
                    *slot = link;
                }
                Step::with_methods(step.id().clone(), step.call().clone(), links)
            }
            _ => {
                let call =
                    rebuild_call(step.call(), way, 0, leaf).map_err(|fault| fault.at(location))?;
                Step::with_methods(step.id().clone(), call, step.links().to_vec())
            }
        }
        .map_err(|refusal| {
            EditError::of_refusal(refusal.in_step(index, Some(step.id().clone())))
        })?;
        self.with_step(index, made)
    }
}
