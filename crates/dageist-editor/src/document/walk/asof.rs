//! The checks of `join_asof`, the step that matches each row to the nearest row of a second table
//! by a sorted key.
//!
//! The walk of the arguments judges the key expressions in the contexts of the keys of `join`,
//! `on` against both tables. The checks here read the dtype each key gives, of each table apart,
//! beside `strategy` and `tolerance`, and the dtypes of the `by` columns of both tables. They do
//! not judge whether the dtypes of the two keys may meet, which Polars refuses at schema
//! resolution, as for `join`.

use dageist_catalog::allowed::{
    AsofKey, AsofNames, AsofTolerance, forbids_asof_by_dtypes, forbids_asof_by_names,
    forbids_asof_key, forbids_asof_keys, forbids_asof_nested_by, forbids_asof_tolerance,
};
use dageist_engine_contract::polars::{DurationUse, QueryError, TemporalDtype};
use dageist_engine_contract::{Dtype, EngineError, Rule, Segment, Value};

use super::{Operand, Walker};
use crate::document::model::holds_a_hole;

impl Walker<'_> {
    /// The checks of `join_asof`, in the order Python and Polars meet them: the parameters its
    /// keys are given in, the value of `tolerance`, the keys beside `tolerance` and `strategy`,
    /// and the `by` columns. `found` is what each expression argument of the step gives.
    pub(super) fn asof_join(&mut self, found: &[(String, Operand)]) -> Result<(), EngineError> {
        if self.step.entry_id() != "LazyFrame.join_asof" {
            return Ok(());
        }
        let step = self.step;
        let by = self.written_names("by");
        let by_left = self.written_names("by_left");
        let by_right = self.written_names("by_right");
        let on = step.argument("on").is_some();
        if let Some((parameter, rule, said)) = forbids_asof_keys(AsofNames {
            on,
            left_on: step.argument("left_on").is_some(),
            right_on: step.argument("right_on").is_some(),
            by: by.as_deref(),
            by_left: by_left.as_deref(),
            by_right: by_right.as_deref(),
        }) {
            let path = parameter
                .map(|parameter| vec![Segment::Parameter(parameter.to_owned())])
                .unwrap_or_default();
            self.refuse_rule(path, (rule, said));
            return Ok(());
        }
        let tolerance = match step.argument("tolerance") {
            Some(Value::Integer(amount)) => Some(AsofTolerance::Integer(*amount)),
            Some(Value::Float(amount)) => Some(AsofTolerance::Float(*amount)),
            Some(Value::String(text)) => Some(AsofTolerance::Duration(text)),
            Some(Value::Boolean(Some(_))) => Some(AsofTolerance::Boolean),
            _ => None,
        };
        let tolerance_at = || vec![Segment::Parameter("tolerance".to_owned())];
        if let Some(refused) = tolerance.and_then(forbids_asof_tolerance) {
            self.refuse_rule(tolerance_at(), refused);
            return Ok(());
        }
        if let Some(AsofTolerance::Duration(text)) = tolerance {
            match self.questions.engine.check_duration(
                self.questions.request,
                text,
                DurationUse::Tolerance,
                &TemporalDtype::Unknown,
            ) {
                Ok(()) => {}
                Err(QueryError::Rejected(said)) => {
                    self.refuse_rule(tolerance_at(), (Rule::DurationIsValid, said.to_string()));
                    return Ok(());
                }
                Err(QueryError::Engine(error)) => return Err(error),
            }
        }
        let nearest = matches!(
            step.argument("strategy"),
            Some(Value::Choice(word)) if word == "nearest"
        );
        let by_given = by.is_some() || by_left.is_some();
        let operand = |name: &str| {
            found
                .iter()
                .find(|(parameter, _)| parameter == name)
                .map(|(_, operand)| *operand)
        };
        // Each key, and whether it is read from the other table.
        let keys = if on {
            [("on", operand("on"), false), ("on", self.on_of_other, true)]
        } else {
            [
                ("left_on", operand("left_on"), false),
                ("right_on", operand("right_on"), true),
            ]
        };
        for (parameter, held, of_other) in keys {
            // A key that is still to be picked is judged once it is.
            if step.argument(parameter).is_some_and(holds_a_hole) {
                continue;
            }
            let Some(key) = held.map(|held| self.asof_key(held)) else {
                continue;
            };
            let at = vec![Segment::Parameter(parameter.to_owned())];
            // A key whose dtype is not known because the schema of its table is not known is
            // judged by no rule. A dtype the key has beside each table, as a literal's, is.
            if of_other && self.other.is_none() && !key.is_known() {
                self.path = at;
                self.blind("the schema of the other table is not known");
                self.path.clear();
                continue;
            }
            if let Some(refused) = forbids_asof_key(key, tolerance, nearest, by_given) {
                self.refuse_rule(at, refused);
                return Ok(());
            }
            if !key.is_known() {
                self.path = at;
                self.blind("the dtype of the key is not known");
                self.path.clear();
            }
        }
        self.asof_by(by, by_left, by_right);
        Ok(())
    }

    /// What `join_asof` reads of the key `held` gives. The scale of a `Decimal` is that of a
    /// column or a typed value, which the walk holds in full, and is not known after a call.
    fn asof_key(&self, held: Operand) -> AsofKey {
        let full = held.full.map(|at| &self.fulls[at.0]);
        let scale = match full {
            Some(Dtype::Decimal(_, scale)) => Some(*scale),
            _ => held.decimal.map(|(_, scale)| scale),
        };
        AsofKey {
            class: held.dtype,
            opaque: held.opaque,
            nested: matches!(
                full,
                Some(Dtype::List(_) | Dtype::Array(..) | Dtype::Struct(_))
            ),
            scale,
        }
    }

    /// The checks of the `by` columns, given as `by`, or as `by_left` and `by_right` of one
    /// length. A name that its table lacks is left to Polars, which refuses it at schema
    /// resolution, and the dtypes of two `Enum`s of other categories, which the walk does not
    /// read, are the builder's to refuse.
    fn asof_by(
        &mut self,
        by: Option<Vec<String>>,
        by_left: Option<Vec<String>>,
        by_right: Option<Vec<String>>,
    ) {
        let given = if by.is_some() { "by" } else { "by_left" };
        let (left, right) = match (by, by_left, by_right) {
            (Some(by), ..) => (by.clone(), by),
            (None, Some(left), Some(right)) => (left, right),
            _ => return,
        };
        let at = |parameter: &str| vec![Segment::Parameter(parameter.to_owned())];
        if left.is_empty() {
            self.refuse_rule(
                at(given),
                (Rule::AsofByIsNotEmpty, format!("`{given}` names no column")),
            );
            return;
        }
        if let Some(refused) = forbids_asof_by_names(&left, &right) {
            self.refuse_rule(at(given), refused);
            return;
        }
        let Some(other) = self.other.clone() else {
            self.blind("the schema of the other table is not known");
            return;
        };
        // Polars reads a pair of columns that is written twice as one, so a `by` column is alone
        // where every pair is one pair.
        let alone = left.windows(2).all(|pair| pair[0] == pair[1])
            && right.windows(2).all(|pair| pair[0] == pair[1]);
        for (left_name, right_name) in left.iter().zip(&right) {
            let Some(mine) = self.source.get(left_name).cloned() else {
                continue;
            };
            if alone && let Some(refused) = forbids_asof_nested_by(&mine) {
                self.refuse_rule(at(given), refused);
                return;
            }
            if let Some(theirs) = other.get(right_name)
                && let Some(refused) = forbids_asof_by_dtypes(&mine, theirs)
            {
                self.refuse_rule_of_a_column(at(given), refused, left_name);
                return;
            }
        }
    }
}
