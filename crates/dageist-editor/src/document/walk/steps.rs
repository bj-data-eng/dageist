//! The checks of a step as a whole: its grouping, its shortcuts and its NaN tests.

use super::arguments::option_words;
use super::{WalkRefusal, Walker};
use crate::allowed;
use crate::allowed::{After, Chosen, OfferPlace, Verdict};
use crate::document::model::{Step, admitted_entry};
use dageist_catalog::allowed::{
    Context, Count, Outer, Representative, Shape, rule_forbids_a_grouped_name_given_twice,
    rule_refusal,
};
use dageist_engine_contract::{Call, EngineError, Place, Rule, Segment, Value};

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
