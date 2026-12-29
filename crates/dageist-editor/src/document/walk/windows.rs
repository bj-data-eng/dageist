//! Windows over an index column: those of a step that groups a table by them, `rolling` and
//! `group_by_dynamic`, and those of `Expr.rolling`.
//!
//! The keys of `group_by` beside the index are walked as the keys of a `group_by` are, in the same
//! context, and the calls after the step are walked as after a `group_by` with keys, whatever the
//! keys are: Polars evaluates them on the rows of each window. The receiver of `Expr.rolling`,
//! which is the expression before it, is walked in that context too, and its call and what
//! follows it where the expression stands. The checks here are of the index column, of the
//! durations, which the engine is asked on the dtype of the index, of the keys and of what
//! `Expr.rolling` gives.

use dageist_catalog::allowed::{
    Context, ContextPosition, Inner, Outer, Representative, ResultDtype, forbids_weekday_start,
    forbids_window_index, forbids_window_key, unknown_dtype,
};
use dageist_catalog::interval::negated_duration;
use dageist_catalog::{EXPR_ROLLING, Entry};
use dageist_engine_contract::polars::{DurationUse, QueryError, TemporalDtype};
use dageist_engine_contract::{
    Call, Dtype, EngineError, Expression, Location, Root, Rule, Segment, Value,
};

use super::counts::is_an_aggregation;
use super::selection::{is_a_selection, is_a_value_of_named_columns, leading_excludes};
use super::{Operand, Walker};
use crate::document::model::admitted_entry;

/// What the receiver of `Expr.rolling` is, as far as the walk tells whether Polars plans it as a
/// scalar, which decides what the call gives: the dtype of the receiver where it does, and a
/// `List` of it where it does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rolled {
    /// A column of the table, which `exclude` may follow.
    Column,
    /// A literal or a connected value, or an expression that ends in an aggregation and gives a
    /// scalar.
    Scalar,
    /// Another expression, of which the walk does not tell.
    NotKnown,
}

/// What the calls of `expression` before its method at `at` are to `Expr.rolling`, where `scalar`
/// says whether the walk takes them to give a scalar, and `value_input` whether a connected input
/// at the root is a value and not a list.
pub(super) fn receiver_of_a_rolling(
    expression: &Expression,
    at: usize,
    scalar: bool,
    value_input: bool,
) -> Rolled {
    let methods = &expression.methods()[..at.min(expression.methods().len())];
    if let Root::Call(root) = expression.root()
        && is_a_selection(root)
        && !is_a_value_of_named_columns(root)
        && methods.len() == leading_excludes(methods).len()
    {
        return Rolled::Column;
    }
    let ends_as_a_scalar = match (methods.last(), expression.root()) {
        (Some(last), _) => is_an_aggregation(last),
        (None, Root::Call(root)) => {
            is_an_aggregation(root)
                || root.entry_id() == "polars.lit"
                    && !matches!(root.argument("value"), Some(Value::List(_)))
        }
        (None, Root::Input(_)) => value_input,
        (None, Root::Hole) => false,
    };
    if ends_as_a_scalar && scalar {
        Rolled::Scalar
    } else {
        Rolled::NotKnown
    }
}

/// What `Expr.rolling` gives of a receiver of the class `class` that is `rolled`, whose dtype in
/// full is `full` where the walk knows it: a `List` of it for a column, itself for a scalar, and
/// `None` where the walk does not tell.
pub(super) fn rolled_dtype(
    rolled: Rolled,
    class: Representative,
    full: Option<Dtype>,
) -> Option<ResultDtype> {
    match rolled {
        Rolled::Column => Some(match full {
            Some(dtype) => ResultDtype::of_dtype(Dtype::List(Box::new(dtype))),
            None => Inner::of_class(class).map_or_else(
                || ResultDtype::of_dtype(Dtype::List(Box::new(unknown_dtype()))),
                |inner| ResultDtype::of_class_alone(Representative::List(inner)),
            ),
        }),
        Rolled::Scalar => {
            Some(full.map_or_else(|| ResultDtype::of_class_alone(class), ResultDtype::of_dtype))
        }
        Rolled::NotKnown => None,
    }
}

/// Whether `call` is `Expr.rolling`.
pub(super) fn is_rolling(call: &Call) -> bool {
    call.entry_id() == EXPR_ROLLING
}

/// The name of the index column that `call`, of an entry that makes windows, is given, where it
/// names one.
fn index_of<'a>(call: &'a Call, entry: &Entry) -> Option<(&'static str, &'a str)> {
    let parameter = entry
        .index_parameter()
        .map_or("index_column", |parameter| parameter.name());
    match call.argument(parameter) {
        Some(Value::Columns(names)) => match names.as_slice() {
            [name] => Some((parameter, name.as_str())),
            _ => None,
        },
        _ => None,
    }
}

impl Walker<'_> {
    /// The name of the index column of the windows the step groups by, if it groups by windows and
    /// names one.
    pub(super) fn index_name(&self) -> Option<String> {
        let entry = admitted_entry(self.step);
        entry.index_parameter()?;
        index_of(self.step, entry).map(|(_, name)| name.to_owned())
    }

    /// The context the walk is in: that of the named positions, but inside the receiver of an
    /// `Expr.rolling` that of the aggregation of a grouping with keys, as Polars evaluates the
    /// receiver for each window, with the nested positions that the receiver holds.
    pub(super) fn context_here(&self) -> Option<Context> {
        let Some(depth) = self.receiver_of_rolling else {
            return Context::from_context_positions(&self.context_positions);
        };
        let mut positions = vec![ContextPosition::Outer(Outer::Aggregate)];
        positions.extend(self.context_positions.get(depth..).unwrap_or_default());
        Context::from_context_positions(&positions)
    }

    /// Refuses the index column, the durations and the `start_by` of a window grouping, as
    /// [`index_refused`](Self::index_refused) says.
    pub(super) fn window_index_and_durations(&mut self) -> Result<(), EngineError> {
        let entry = admitted_entry(self.step);
        if entry.index_parameter().is_none() {
            return Ok(());
        }
        let Some((_, index)) = index_of(self.step, entry) else {
            return Ok(());
        };
        let dtype = self.source.get(index).cloned();
        if let Some((parameter, rule, said)) =
            self.index_refused(self.step, entry, dtype.as_ref())?
        {
            let at = Segment::Parameter(parameter.to_owned());
            self.refuse_rule(vec![at], (rule, said));
        }
        Ok(())
    }

    /// The index column and the durations of the `Expr.rolling` call `call` that are refused, by
    /// the parameter that holds what is refused, judged on the table that the expression reads.
    /// Where that table is not known, the walk says that it cannot tell.
    pub(super) fn rolling_refused(
        &mut self,
        call: &Call,
    ) -> Result<Option<(&'static str, Rule, String)>, EngineError> {
        let entry = admitted_entry(call);
        let Some((_, index)) = index_of(call, entry) else {
            return Ok(None);
        };
        let Some(dtype) = self.read_against().map(|schema| schema.get(index).cloned()) else {
            self.blind("the table that the index column is in is not known");
            return Ok(None);
        };
        self.index_refused(call, entry, dtype.as_ref())
    }

    /// What is refused of the index column, the durations and the `start_by` that `call`, of an
    /// entry that makes windows, is given, where `dtype` is the dtype of the index column in the
    /// table it reads, and `None` where the table has none of the name: a pattern or a name the
    /// table lacks, then a dtype that Polars does not take, then each duration in the order Python
    /// reads them, as the engine says of it on the dtype of the index, and then a weekday
    /// `start_by` beside an integer index.
    fn index_refused(
        &self,
        call: &Call,
        entry: &'static Entry,
        dtype: Option<&Dtype>,
    ) -> Result<Option<(&'static str, Rule, String)>, EngineError> {
        let Some((index_parameter, index)) = index_of(call, entry) else {
            return Ok(None);
        };
        if let Some((rule, said)) = forbids_window_index(call.entry_id(), index, dtype) {
            return Ok(Some((index_parameter, rule, said)));
        }
        let Some(on) = TemporalDtype::of_a_window_key(dtype) else {
            return Ok(None);
        };
        let start_by = match call.argument("start_by") {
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
            let (at, text) = match call.argument(parameter.name()) {
                Some(Value::Duration(text)) => (parameter.name(), text.clone()),
                None if using == DurationUse::RollingOffset => match call.argument("period") {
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
                    return Ok(Some((at, Rule::DurationIsValid, said.to_string())));
                }
                Err(QueryError::Engine(error)) => return Err(error),
            }
        }
        Ok(dtype
            .and_then(|dtype| forbids_weekday_start(start_by, dtype))
            .map(|(rule, said)| ("start_by", rule, said)))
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
