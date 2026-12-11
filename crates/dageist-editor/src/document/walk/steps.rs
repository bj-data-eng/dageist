//! The checks of a step as a whole: its grouping, its shortcuts and its NaN tests.

use super::arguments::option_words;
use super::counts::given_other_than_one_value;
use super::{Operand, WalkRefusal, Walker};
use crate::allowed;
use crate::allowed::{After, Chosen, OfferPlace, Verdict};
use crate::document::model::{Step, admitted_entry};
use dageist_catalog::allowed::{
    Context, Count, Outer, Representative, Shape, rule_forbids_a_grouped_name_given_twice,
    rule_forbids_a_parameter_given_more_than_one_value, rule_refusal,
};
use dageist_catalog::fill;
use dageist_engine_contract::{
    Call, EngineError, Expression, Given, Place, Rule, Segment, Start, StepId, Value,
};

impl Walker<'_> {
    /// The checks of a step that groups: the columns it gives are named differently, and a
    /// shortcut that finishes it is asked of the tables for each column it aggregates.
    pub(super) fn grouping(&mut self, step: &Step) -> Result<(), EngineError> {
        let Some(finish) = step.links().last() else {
            return Ok(());
        };
        let finish_at = step.links().len() - 1;
        let mut keys = self.items_named(step.call(), &[], "by");
        keys.extend(self.pairs_named(step.call(), &[], "named_by"));
        let mut given = keys.clone();
        for (at, link) in step.links().iter().enumerate() {
            if link.entry_id() == "LazyGroupBy.agg" {
                let path = [Segment::Link(at)];
                given.extend(self.items_named(link, &path, "aggs"));
                given.extend(self.pairs_named(link, &path, "named_aggs"));
            }
        }
        // `len` gives its count the name it is given, or `len`.
        if finish.entry_id() == "LazyGroupBy.len" {
            let name = match finish.argument("name") {
                Some(Value::String(name)) => name.clone(),
                _ => "len".to_owned(),
            };
            let place = self
                .base
                .clone()
                .then(Segment::Link(finish_at))
                .then(Segment::Parameter("name".to_owned()));
            given.push((place, Some(name)));
        }
        // Where the order of the groups is kept a key is one value or as many as the rows, and a key
        // that takes some of the values is not either, but by chance of the data.
        if matches!(
            step.call().argument("maintain_order"),
            Some(Value::Flag(Some(true)))
        ) {
            let some = self
                .selected
                .iter()
                .find(|(_, shape, count)| {
                    *shape == Shape::Counted
                        && !matches!(count, Count::Exactly(1) | Count::AtMost(1))
                })
                .map(|(place, _, _)| place.clone());
            if let Some(place) = some {
                let refusal = rule_refusal(Rule::KeptOrderNeedsKeysOfTheRows);
                self.refusal.get_or_insert(WalkRefusal {
                    place,
                    refusal,
                    at_end: true,
                    argument_unknown: false,
                });
            }
        }
        let mut seen: Vec<&String> = Vec::new();
        for (place, name) in &given {
            let Some(name) = name else { continue };
            if seen.contains(&name) {
                if let Err(refusal) = rule_forbids_a_grouped_name_given_twice(name) {
                    self.refusal.get_or_insert(WalkRefusal {
                        place: place.clone(),
                        refusal,
                        at_end: true,
                        argument_unknown: false,
                    });
                }
                break;
            }
            seen.push(name);
        }
        self.shortcut_columns(finish, finish_at, &keys)?;
        Ok(())
    }

    /// Asks the tables whether the method a shortcut aggregates every column with may stand in an
    /// aggregate of each column that is not a key, as Polars expands it: it refuses the shortcut
    /// where it refuses the method for one of them, with the method's words.
    fn shortcut_columns(
        &mut self,
        finish: &Call,
        finish_at: usize,
        keys: &[(Place, Option<String>)],
    ) -> Result<(), EngineError> {
        let method = match finish.entry_id() {
            "LazyGroupBy.sum" => "Expr.sum",
            "LazyGroupBy.mean" => "Expr.mean",
            "LazyGroupBy.median" => "Expr.median",
            "LazyGroupBy.min" => "Expr.min",
            "LazyGroupBy.max" => "Expr.max",
            "LazyGroupBy.n_unique" => "Expr.n_unique",
            "LazyGroupBy.first" => "Expr.first",
            "LazyGroupBy.last" => "Expr.last",
            "LazyGroupBy.quantile" => "Expr.quantile",
            "LazyGroupBy.head" => "Expr.head",
            "LazyGroupBy.tail" => "Expr.tail",
            // The values of each group in a list, and a count, are what any dtype has.
            _ => return Ok(()),
        };
        let Some(entry) = dageist_catalog::entry(method) else {
            return Ok(());
        };
        let names: Option<Vec<&str>> = keys.iter().map(|(_, name)| name.as_deref()).collect();
        let Some(names) = names else {
            self.path = vec![Segment::Link(finish_at)];
            self.blind("the names of the keys are not known, so the columns it aggregates are not");
            self.path.clear();
            return Ok(());
        };
        let (words, _) = option_words(finish, admitted_entry(finish));
        let options: Vec<(&str, &str)> = words
            .iter()
            .map(|(name, word)| (name.as_str(), word.as_str()))
            .collect();
        let shares = [("quantile", Representative::Float64)];
        let chosen = Chosen::default().with_options(&options);
        let chosen = if method == "Expr.quantile" {
            chosen.with_arguments(&shares)
        } else {
            chosen
        };
        for field in self.source.iter() {
            let name = field.name();
            if names.contains(&name) {
                continue;
            }
            let Some(class) = Representative::of(field.dtype()) else {
                self.path = vec![Segment::Link(finish_at)];
                self.blind(format!(
                    "the dtype of the column {name:?} is none the tables have a class of"
                ));
                self.path.clear();
                continue;
            };
            let place = OfferPlace::new(
                Context::step(Outer::Aggregate),
                After::Value {
                    dtype: class,
                    shape: Shape::Many,
                },
            );
            if let Verdict::Refused(refusal) =
                allowed::offer(entry, &place, &chosen, self.questions)?
            {
                self.path = vec![Segment::Link(finish_at)];
                self.refuse(&refusal, false);
                self.path.clear();
                return Ok(());
            }
        }
        Ok(())
    }

    /// Asks whether the share a frame's `quantile` is given may stand: one value, and a number, as
    /// the table of `Expr.quantile` says for each column Polars computes a quantile of. Polars
    /// reads the share once for each such column and refuses it with that method's words, and
    /// reads it for none where every column is text, a flag or of a dtype it plans as a null.
    pub(super) fn quantile_share(
        &mut self,
        found: &[(String, Operand)],
    ) -> Result<(), EngineError> {
        if self.step.entry_id() != "LazyFrame.quantile" {
            return Ok(());
        }
        let Some(method) = dageist_catalog::entry("Expr.quantile") else {
            return Ok(());
        };
        let Some(share) = found
            .iter()
            .find(|(name, _)| name == "quantile")
            .and_then(|(_, operand)| operand.dtype)
        else {
            return Ok(());
        };
        let (words, _) = option_words(self.step, admitted_entry(self.step));
        let options: Vec<(&str, &str)> = words
            .iter()
            .map(|(name, word)| (name.as_str(), word.as_str()))
            .collect();
        let shares = [("quantile", share)];
        let float = [("quantile", Representative::Float64)];
        // The columns Polars computes a quantile of: those the method of an expression takes,
        // but a flag, which the step leaves a null, and a column of the dtype Null, which it
        // plans as one.
        let mut places = Vec::new();
        for field in self.source.iter() {
            let Some(class) = Representative::of(field.dtype()) else {
                continue;
            };
            if matches!(class, Representative::Boolean | Representative::Null) {
                continue;
            }
            let place = OfferPlace::new(
                Context::step(Outer::Select),
                After::Value {
                    dtype: class,
                    shape: Shape::Many,
                },
            );
            let computes = matches!(
                allowed::offer(
                    method,
                    &place,
                    &Chosen::default().with_arguments(&float),
                    self.questions,
                )?,
                Verdict::Allowed(_)
            );
            if computes {
                places.push(place);
            }
        }
        if places.is_empty() {
            return Ok(());
        }
        // The share is one value, which Polars checks as it reads it for the first of them.
        if let Some((parameter, given)) =
            given_other_than_one_value(admitted_entry(self.step), found)
            && let Err(refusal) =
                rule_forbids_a_parameter_given_more_than_one_value(parameter, given)
        {
            self.path = vec![Segment::Parameter(parameter.to_owned())];
            self.refuse(&refusal, false);
            self.path.clear();
            return Ok(());
        }
        let chosen = Chosen::default()
            .with_options(&options)
            .with_arguments(&shares);
        for place in &places {
            if let Verdict::Refused(refusal) =
                allowed::offer(method, place, &chosen, self.questions)?
            {
                self.path = vec![Segment::Parameter("quantile".to_owned())];
                self.refuse(&refusal, false);
                self.path.clear();
                return Ok(());
            }
        }
        Ok(())
    }

    /// Walks the method of an expression that Python runs over the columns of the table for `shift` and
    /// `fill_null`: a select of `col(name).method(...)` of each column it picks, with the arguments the
    /// step is given. Python's `shift` takes every column, and its `fill_null` the columns of the dtypes
    /// that the Python type of its value lists where that is a number or a flag written alone, and every
    /// column where it is any other expression or a strategy. What the tables say of the method for the
    /// dtype of each column, and what the walk of a chain says of the arguments it meets there, is
    /// said of the step, at the argument that is refused.
    pub(super) fn run_over_columns(&mut self) -> Result<(), EngineError> {
        let (method, parameters): (&str, &[&str]) = match self.step.entry_id() {
            "LazyFrame.shift" => ("Expr.shift", &["n", "fill_value"]),
            "LazyFrame.fill_null" => ("Expr.fill_null", &["value", "strategy", "limit"]),
            _ => return Ok(()),
        };
        let scalar = (self.step.entry_id() == "LazyFrame.fill_null")
            .then(|| fill::scalar_of(self.step))
            .flatten();
        let supertype = !matches!(
            self.step.argument("matches_supertype"),
            Some(Value::Flag(Some(false)))
        );
        let mut names = Vec::new();
        for field in self.source.iter() {
            // A dtype that has no class is none of the numbers, the flag and the dtype Null that
            // Python lists, so a number or a flag written bare does not fill it.
            let picked = match (scalar, Representative::of(field.dtype())) {
                (None, _) => true,
                (Some(scalar), Some(class)) => fill::fills(class, Some(scalar), supertype),
                (Some(_), None) => false,
            };
            if picked {
                names.push(field.name().to_owned());
            }
        }
        if names.is_empty() {
            return Ok(());
        }
        let given: Vec<Given> = self
            .step
            .arguments()
            .iter()
            .filter(|given| parameters.contains(&given.parameter()))
            .cloned()
            .collect();
        let items = names
            .into_iter()
            .map(|name| {
                let column = Call::from_parts(
                    "polars.col",
                    vec![Given::new("name", Value::Columns(vec![name]))],
                );
                Value::Expression(Expression::from_parts(
                    Start::Call(column),
                    vec![Call::from_parts(method, given.clone())],
                ))
            })
            .collect();
        let select = Call::from_parts(
            "LazyFrame.select",
            vec![Given::new("exprs", Value::Many(items))],
        );
        let id = self
            .base
            .step_id()
            .cloned()
            .unwrap_or_else(|| StepId::new("step").expect("nonempty step ID"));
        // `Step::new` refuses a call that is no catalogued method of a lazy frame and a group by that
        // is not finished. A select is neither, so the select of the columns picked is always a step.
        let step = Step::new(id, select).expect("a select of columns is a step");
        let index = self.base.step_index().unwrap_or(0);
        let walk = step.walk(index, self.source, self.inputs, self.questions)?;
        if let Some(found) = walk.refusal() {
            // The way to the argument of the method, which is the argument of the step.
            let way = found.place().path();
            let at = way
                .iter()
                .position(|segment| matches!(segment, Segment::Link(_)))
                .map_or(way.len(), |at| at + 1);
            let place = way[at..]
                .iter()
                .cloned()
                .fold(self.base.clone(), Place::then);
            self.refusal.get_or_insert(WalkRefusal {
                place,
                refusal: found.refusal().clone(),
                at_end: found.at_end(),
                argument_unknown: found.argument_unknown(),
            });
        }
        if let Some(words) = walk.not_known()
            && self.not_known.is_none()
        {
            self.not_known = Some(words.to_owned());
        }
        Ok(())
    }

    /// Asks whether the columns that `drop_nans` is told to look at may each be tested for a NaN,
    /// which is what Polars makes of them: it refuses a column that `is_nan` refuses, such as text,
    /// when the rows run, with that method's words. The tables say which dtypes those are. The
    /// columns it looks at when it is told none are the floating-point ones, which it accepts.
    pub(super) fn nan_test_columns(&mut self) -> Result<(), EngineError> {
        if self.step.entry_id() != "LazyFrame.drop_nans" {
            return Ok(());
        }
        let Some(Value::Columns(names)) = self.step.argument("subset") else {
            return Ok(());
        };
        let Some(test) = dageist_catalog::entry("Expr.is_nan") else {
            return Ok(());
        };
        for name in names {
            let Some(class) = self.source.get(name).and_then(Representative::of) else {
                continue;
            };
            let place = OfferPlace::new(
                Context::step(Outer::Select),
                After::Value {
                    dtype: class,
                    shape: Shape::Many,
                },
            );
            if let Verdict::Refused(refusal) =
                allowed::offer(test, &place, &Chosen::default(), self.questions)?
            {
                self.path = vec![Segment::Parameter("subset".to_owned())];
                self.refuse(&refusal, false);
                self.path.clear();
                return Ok(());
            }
        }
        Ok(())
    }
}
