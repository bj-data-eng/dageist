//! Edits of the calls that follow the call that groups, in a step that groups: filtering the
//! groups with `having`, and which call finishes the grouping.
//!
//! The `Location` of a call is the `Location` of its step and one more segment, the call's: a
//! [`Segment::Method`], counted from the first call after the call that groups. The calls are held
//! as the methods of an expression are, so the arguments of a call are edited at the `Location` of
//! the call and the way down into them, by the edits of arguments.

use super::super::error::{Location, Segment};
use super::super::model::{Document, Step};
use super::error::{EditError, EditProblem, Thing, Wanted};
use super::path::Fault;
use super::starting::group_call;
use super::steps::entry_named;

impl Document {
    /// The document with a call of the group by, `entry`, put into the step at `step`, so that it
    /// is the `at`th call after the call that groups, counted from zero, and the calls from there
    /// on follow it. `at` is the number of calls to add it at the end.
    ///
    /// The call is added as the catalogue says a new call of a group by is: see
    /// [`start_method`](crate::catalog::start_method). `having` is added before the call that
    /// finishes the grouping, and no other call is added to a grouping that is finished.
    ///
    /// # Errors
    ///
    /// When the `Location` names no step, `entry` is not in the catalogue or is no call of a group
    /// by, `at` is out of bounds, or the model refuses the result: the step does not group, has
    /// its `having` already, or would hold two calls that finish it.
    pub fn insert_group_call(
        &self,
        step: &Location,
        at: usize,
        entry: &str,
    ) -> Result<Self, EditError> {
        let (index, held) = self.step_named(step)?;
        let entry = entry_named(entry, step)?;
        let call = group_call(entry, None).map_err(|fault| fault.at(step))?;
        let mut methods = held.methods().to_vec();
        if at > methods.len() {
            return Err(EditError::new(
                step.clone(),
                EditProblem::OutOfBounds {
                    index: at,
                    length: methods.len(),
                },
            ));
        }
        methods.insert(at, call);
        self.with_step_methods(index, held, methods)
    }

    /// The document with the call at `call` made a call of the entry `entry` instead, in the same
    /// position of the step.
    ///
    /// What the call had is kept where the new call takes it: the arguments of the parameters of
    /// the same name, `Kind` and shape, such as `ignore_nulls` of `first` and `last`. Every other
    /// parameter of the new call is set as a new call's is.
    ///
    /// # Errors
    ///
    /// When the `Location` names no call of a step, `entry` is not in the catalogue or is no call
    /// of a group by, or the model refuses the result: `having` for the call that finishes the
    /// grouping, or a call that finishes it for `having`, which leaves the grouping unfinished.
    pub fn swap_group_call(&self, call: &Location, entry: &str) -> Result<Self, EditError> {
        let (index, held, at) = self.group_call_named(call)?;
        let entry = entry_named(entry, call)?;
        let old = held
            .methods()
            .get(at)
            .ok_or_else(|| Fault::beyond(1, EditProblem::Absent).at(call))?;
        let made = group_call(entry, Some(old)).map_err(|fault| fault.shifted(1).at(call))?;
        let mut methods = held.methods().to_vec();
        if let Some(slot) = methods.get_mut(at) {
            *slot = made;
        }
        self.with_step_methods(index, held, methods)
    }

    /// The document without the call at `call`.
    ///
    /// # Errors
    ///
    /// When the `Location` names no call of a step, or the model refuses what is left: a grouping
    /// that no call finishes.
    pub fn remove_group_call(&self, call: &Location) -> Result<Self, EditError> {
        let (index, held, at) = self.group_call_named(call)?;
        let mut methods = held.methods().to_vec();
        if at >= methods.len() {
            return Err(Fault::beyond(1, EditProblem::Absent).at(call));
        }
        methods.remove(at);
        self.with_step_methods(index, held, methods)
    }

    /// The step `call` is a call of, where it is, and the call's position among the calls after
    /// the call that groups.
    fn group_call_named(&self, call: &Location) -> Result<(usize, &Step, usize), EditError> {
        let wrong = |found| {
            EditError::new(
                call.clone(),
                EditProblem::WrongLocation {
                    needs: Wanted::GroupCall,
                    found,
                },
            )
        };
        let (index, held) = self.step_named(call)?;
        match call.path() {
            [] => Err(wrong(Thing::Step)),
            [Segment::Method(at)] => Ok((index, held, *at)),
            [.., last] => Err(wrong(Thing::of_segment(last))),
        }
    }

    /// The document with the step at `index` made again with `methods` after its own call.
    fn with_step_methods(
        &self,
        index: usize,
        step: &Step,
        methods: Vec<dageist_engine_contract::Call>,
    ) -> Result<Self, EditError> {
        let made = Step::with_methods(step.id().clone(), step.call().clone(), methods).map_err(
            |refusal| EditError::of_refusal(refusal.in_step(index, Some(step.id().clone()))),
        )?;
        self.with_step(index, made)
    }
}
