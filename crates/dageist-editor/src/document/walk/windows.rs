//! The checks of a step that groups a table by windows over an index column: `rolling` and
//! `group_by_dynamic`.
//!
//! The keys of `group_by` beside the index are walked as the keys of a `group_by` are, in the same
//! context, and the calls after the step are walked as after a `group_by` with keys, whatever the
//! keys are: Polars evaluates them on the rows of each window. The checks here are of the index
//! column, of the durations, which the engine is asked on the dtype of the index, and of the keys.

use dageist_catalog::allowed::{
    Context, Outer, Representative, forbids_weekday_start, forbids_window_index, forbids_window_key,
};
use dageist_catalog::interval::negated_duration;
use dageist_engine_contract::polars::{DurationUse, QueryError, TemporalDtype};
use dageist_engine_contract::{Call, EngineError, Location, Rule, Segment, Value};

use super::{Operand, Walker};
use crate::document::model::admitted_entry;

impl Walker<'_> {
    /// The name of the index column of the windows the step groups by, if it groups by windows and
    /// names one.
    pub(super) fn index_name(&self) -> Option<String> {
        let parameter = admitted_entry(self.step).index_parameter()?;
        match self.step.argument(parameter.name()) {
            Some(Value::Columns(names)) => match names.as_slice() {
                [name] => Some(name.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// Refuses the index column, the durations and the `start_by` of a window grouping: a pattern
    /// or a name the table lacks, then a dtype that Polars does not take, then each duration in the
    /// order Python reads them, as the engine says of it on the dtype of the index, and then a
    /// weekday `start_by` beside an integer index.
    pub(super) fn window_index_and_durations(&mut self) -> Result<(), EngineError> {
        let entry = admitted_entry(self.step);
        let Some(index_parameter) = entry.index_parameter() else {
            return Ok(());
        };
        let Some(index) = self.index_name() else {
            return Ok(());
        };
        let dtype = self.source.get(&index).cloned();
        if let Some(refused) = forbids_window_index(self.step.entry_id(), &index, dtype.as_ref()) {
            let at = Segment::Parameter(index_parameter.name().to_owned());
            self.refuse_rule(vec![at], refused);
            return Ok(());
        }
        let Some(on) = TemporalDtype::of_a_window_key(dtype.as_ref()) else {
            return Ok(());
        };
        let start_by = match self.step.argument("start_by") {
            Some(Value::Choice(word)) => word.as_str(),
            _ => "window",
        };
        for parameter in entry.parameters() {
            let using = match parameter.duration_string() {
                Some(DurationUse::DynamicEvery { .. }) => DurationUse::DynamicEvery {
                    aligned: start_by == "window",
                },
                Some(using) => using,
                None => continue,
            };
            // Where `rolling` is given no `offset`, Python gives it the negated `period`, which
            // Polars refuses at the `period` it is made of.
            let (at, text) = match self.step.argument(parameter.name()) {
                Some(Value::Duration(text)) => (parameter.name(), text.clone()),
                None if using == DurationUse::RollingOffset => match self.step.argument("period") {
                    Some(Value::Duration(period)) => ("period", negated_duration(period)),
                    _ => continue,
                },
                _ => continue,
            };
            match self
                .questions
                .engine
                .check_duration(self.questions.request, &text, using, &on)
            {
                Ok(()) => {}
                Err(QueryError::Rejected(said)) => {
                    let at = Segment::Parameter(at.to_owned());
                    self.refuse_rule(vec![at], (Rule::DurationIsValid, said.to_string()));
                    return Ok(());
                }
                Err(QueryError::Engine(error)) => return Err(error),
            }
        }
        if let Some(refused) = dtype
            .as_ref()
            .and_then(|dtype| forbids_weekday_start(start_by, dtype))
        {
            self.refuse_rule(vec![Segment::Parameter("start_by".to_owned())], refused);
        }
        Ok(())
    }

    /// Whether a condition whose predicates and values are each a scalar gives a scalar in
    /// `context`: where a group evaluates it, and in a key of a window grouping, which Polars does
    /// not broadcast. Elsewhere it is broadcast to the rows.
    pub(super) fn a_scalar_condition_stays_scalar(&self, context: Context) -> bool {
        matches!(context.outer(), Outer::Aggregate | Outer::Having)
            || self.is_a_key_of_a_window_grouping(context)
    }

    /// Whether `call` holds a constraint in a key of a window grouping. A constraint compares a
    /// column with its value, so the predicate gives one value for each row.
    pub(super) fn constrains_a_window_key(&self, call: &Call, context: Context) -> bool {
        self.is_a_key_of_a_window_grouping(context)
            && matches!(call.argument("constraints"), Some(Value::Pairs(pairs)) if !pairs.is_empty())
    }

    pub(super) fn is_a_key_of_a_window_grouping(&self, context: Context) -> bool {
        context.outer() == Outer::GroupKey && admitted_entry(self.step).groups_by_windows()
    }

    /// Where each key of a window grouping stands.
    fn window_key_places(&self) -> Vec<(Vec<Segment>, Location)> {
        let entry = admitted_entry(self.step);
        if !entry.groups_by_windows() {
            return Vec::new();
        }
        let mut places = Vec::new();
        for parameter in entry.key_parameters() {
            let Some(Value::List(items)) = self.step.argument(parameter.name()) else {
                continue;
            };
            for at in 0..items.len() {
                let path = vec![
                    Segment::Parameter(parameter.name().to_owned()),
                    Segment::Item(at),
                ];
                let location = path.iter().cloned().fold(self.base.clone(), Location::then);
                places.push((path, location));
            }
        }
        places
    }

    /// Finds the keys of a window grouping that hold a call on, or with, a value of no known
    /// dtype, or a condition whose values are structs of other fields. A walk of the step's own
    /// call finds them before the walk proper, so that no length in such a key refuses, whatever
    /// stands first in it. No length refuses in that walk either, so that it reaches every
    /// call.
    pub(super) fn find_untold_keys(&mut self) -> Result<(), EngineError> {
        let places = self.window_key_places();
        if places.is_empty() {
            return Ok(());
        }
        let mut before = self.clone();
        before.no_length_refuses = true;
        before.arguments(self.step, false)?;
        self.untold_keys = places
            .into_iter()
            .map(|(_, key)| key)
            .filter(|key| {
                before
                    .without_dtype
                    .iter()
                    .any(|held| held.path().starts_with(key.path()))
            })
            .collect();
        Ok(())
    }

    /// Records the call here where it is given a value of no known dtype.
    pub(super) fn record_a_value_without_dtype(&mut self, arguments: &[(String, Operand)]) {
        if arguments.iter().any(|(_, operand)| operand.dtype.is_none()) {
            self.without_dtype.push(self.here());
        }
    }

    /// Records the call here where a constraint of it names a column of no known dtype, which the
    /// constraint compares with its value.
    pub(super) fn record_a_constraint_without_dtype(&mut self, call: &Call) {
        let Some(Value::Pairs(pairs)) = call.argument("constraints") else {
            return;
        };
        let has_no_dtype = |name: &String| {
            self.read_against()
                .and_then(|schema| schema.get(name))
                .is_some_and(|dtype| Representative::of(dtype).is_none())
        };
        if pairs.iter().any(
            |(column, _)| matches!(column, Value::Columns(names) if names.iter().any(has_no_dtype)),
        ) {
            self.without_dtype.push(self.here());
        }
    }

    /// Whether the lengths and the counts at `location` are told. In a key of a window grouping
    /// that holds a call on, or with, a value of no known dtype, or a condition whose values are
    /// structs of other fields, they are not.
    pub(super) fn lengths_are_told_at(&self, location: &Location) -> bool {
        !self.no_length_refuses
            && !self
                .untold_keys
                .iter()
                .any(|key| location.path().starts_with(key.path()))
    }

    /// Whether a length or a count may refuse here. Where they are not told, the walk says that it
    /// cannot tell.
    pub(super) fn a_length_may_refuse(&mut self) -> bool {
        let told = self.lengths_are_told_at(&self.here());
        if !told {
            self.blind(
                "how many values a call gives is not known, as the key holds a value of no known \
                 dtype",
            );
        }
        told
    }

    /// Refuses a key of a window grouping that gives another number of values than one for each
    /// row, which Polars does not broadcast. A key that holds a call on, or with, a value of no
    /// known dtype, or a condition whose values are structs of other fields, is left to Polars.
    pub(super) fn window_keys(&mut self) {
        for (path, location) in self.window_key_places() {
            let refused = self
                .key_lengths
                .iter()
                .find(|(held, _)| *held == location)
                .and_then(|(_, result_length)| forbids_window_key(*result_length));
            let Some(refused) = refused else {
                continue;
            };
            if !self.lengths_are_told_at(&location) {
                self.path = path;
                self.blind(
                    "whether the key gives one value for each row is not known, as it holds a \
                     value of no known dtype",
                );
                self.path.clear();
                continue;
            }
            self.refuse_rule(path, refused);
            return;
        }
    }
}
