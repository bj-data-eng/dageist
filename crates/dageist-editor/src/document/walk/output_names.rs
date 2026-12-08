//! The output names an expression is written under, and the checks that a join's keys
//! or a select's items do not write the same name twice.

use super::literals::is_a_number_of_a_dtype;
use super::structs::struct_inputs;
use super::time::{PARTS_OF_A_LENGTH, PARTS_OF_A_MOMENT, all_parts_fold};
use super::{Standing, WalkRefusal, Walker};
use crate::allowed::{Ending, Fields};
use dageist_catalog::allowed::{
    Context, Outer, rule_forbids_a_name_written_twice, rule_forbids_a_repeated_pair_of_key_names,
};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{Call, EngineError, Expression, Place, Segment, Start, Value};

/// Whether the parameter `parameter` of `step` holds a list of keys, whose items
/// are each a place.
fn left_is_many(step: &Call, parameter: &str) -> bool {
    matches!(step.argument(parameter), Some(Value::Many(_)))
}

/// The output name Polars gives a join's key: the column the expression reads
/// first, whatever methods follow it, `literal` for a literal, and for a
/// condition the name of the first value it gives. `None` where it is not known:
/// a start that expands to several columns or names them by a pattern, an input,
/// a hole. A key is never given a name by an alias, which Polars refuses in a
/// join's key and the catalogue does not hold.
fn key_name(
    key: &Expression,
    questions: QuestionContext<'_>,
) -> Result<Option<String>, EngineError> {
    // What a field read or an unnest of fields not known here names it by, as the walk does.
    let name = start_name(key.start(), key.links(), questions)?;
    Ok(key
        .links()
        .iter()
        .fold(name, |name, link| name_after(link, name, None)))
}

/// The name an expression is written under after `link`, which `before` is the name it was written
/// under before it: reading a field names the value by the field, an unnest of a struct of one
/// field by that field and of several by none, for it writes a column for each, and any other call
/// keeps the name. `followed` is the fields of the struct the call follows, where they are known.
pub(super) fn name_after(
    link: &Call,
    before: Option<String>,
    followed: Option<&Fields>,
) -> Option<String> {
    match link.entry_id() {
        "Expr.struct.field" => {
            let several = matches!(
                link.argument("more_names"),
                Some(Value::Many(more)) if !more.is_empty()
            );
            match link.argument("name") {
                Some(Value::Field(field)) if !several => Some(field.clone()),
                _ => None,
            }
        }
        "Expr.struct.unnest" => {
            let mut names = followed?.names();
            match (names.next(), names.next()) {
                (Some(only), None) => Some(only.to_owned()),
                _ => None,
            }
        }
        _ => before,
    }
}

/// The first expression a call is given as `exprs`, a list of them or one.
fn first_expression(start: &Call) -> Option<&Expression> {
    match start.argument("exprs")? {
        Value::Expression(first) => Some(first),
        Value::Many(items) => items.iter().find_map(|item| match item {
            Value::Expression(first) => Some(first),
            _ => None,
        }),
        _ => None,
    }
}

/// The name that the start of an expression gives it, which `links` tell where a condition's
/// first value is one of them.
pub(super) fn start_name(
    start: &Start,
    links: &[Call],
    questions: QuestionContext<'_>,
) -> Result<Option<String>, EngineError> {
    let Start::Call(start) = start else {
        return Ok(None);
    };
    Ok(match start.entry_id() {
        "polars.col" => {
            if Walker::names_several(start) {
                return Ok(None);
            }
            let Some(Value::Columns(names)) = start.argument("name") else {
                return Ok(None);
            };
            let Some(name) = names.first() else {
                return Ok(None);
            };
            (!(name.starts_with('^') && name.ends_with('$'))).then(|| name.clone())
        }
        "polars.lit" => Some("literal".to_owned()),
        // Python names what these make by an alias.
        "polars.date" => Some("date".to_owned()),
        "polars.time" => Some("time".to_owned()),
        // A count since 1970 is named as the column it counts is.
        "polars.from_epoch" => match start.argument("column") {
            Some(Value::Expression(column)) => key_name(column, questions)?,
            _ => None,
        },
        // A moment and a length of time are named as the first of the parts they are made of,
        // which is `literal` for one that is a number typed in, unless every part is one: Polars
        // then folds the call into a literal where it can, and names it `datetime` or `duration`,
        // or leaves it as a call where it cannot, which depends on the values.
        "polars.datetime" => {
            let zoned = matches!(start.argument("time_zone"), Some(Value::TimeZone(Some(_))));
            first_part_name(start, "year", &PARTS_OF_A_MOMENT, !zoned, questions)?
        }
        "polars.duration" => first_part_name(start, "weeks", &PARTS_OF_A_LENGTH, true, questions)?,
        // A range is named as the first of the expressions it is given, which Python makes of
        // 0 where `int_range` is given one bound and where a bound is left to its default: `literal`.
        "polars.int_range" if start.argument("end").is_none() => Some("literal".to_owned()),
        "polars.int_range"
        | "polars.date_range"
        | "polars.datetime_range"
        | "polars.time_range"
        | "polars.linear_space" => match start.argument("start") {
            Some(Value::Expression(first)) => key_name(first, questions)?,
            _ => Some("literal".to_owned()),
        },
        "polars.repeat" => match start.argument("value") {
            Some(Value::Expression(value)) => key_name(value, questions)?,
            _ => None,
        },
        // A struct is named as the first of the values it is made of, which a name given to a value
        // is where the value is one of the named ones.
        "polars.struct" => match struct_inputs(start).into_iter().next() {
            Some((None, value)) => key_name(value, questions)?,
            Some((name, _)) => name,
            None => None,
        },
        // The running sums are one struct of the values, named so by Python.
        "polars.cum_sum_horizontal" => Some("cum_sum".to_owned()),
        // What meets several expressions is named as the first of them.
        "polars.all_horizontal"
        | "polars.any_horizontal"
        | "polars.min_horizontal"
        | "polars.max_horizontal"
        | "polars.sum_horizontal"
        | "polars.mean_horizontal"
        | "polars.coalesce"
        | "polars.concat_str"
        | "polars.concat_list"
        | "polars.concat_arr"
        | "polars.arg_sort_by" => match first_expression(start) {
            Some(first) => key_name(first, questions)?,
            None => None,
        },
        // The count of the rows is named for what it is.
        "polars.len" => Some("len".to_owned()),
        // A text written from values is named as the first of them, `literal` where it is given none.
        "polars.format" => match start.argument("args") {
            // The list holds expressions only, as the check of the call's arguments says, so what
            // is not the first of them is no item at all.
            Some(Value::Many(items)) => match items.first() {
                Some(Value::Expression(first)) => key_name(first, questions)?,
                _ => Some("literal".to_owned()),
            },
            _ => Some("literal".to_owned()),
        },
        // The places where a condition holds are named as the condition is.
        "polars.arg_where" => match start.argument("condition") {
            Some(Value::Expression(condition)) => key_name(condition, questions)?,
            _ => None,
        },
        // What reads two expressions together is named as the first of them, which Python's
        // function takes as `a`, or as `y` for an angle.
        "polars.corr" | "polars.cov" | "polars.rolling_corr" | "polars.rolling_cov" => {
            match start.argument("a") {
                Some(Value::Expression(first)) => key_name(first, questions)?,
                _ => None,
            }
        }
        "polars.arctan2" => match start.argument("y") {
            Some(Value::Expression(first)) => key_name(first, questions)?,
            _ => None,
        },
        // The days between two dates are named as the start is.
        "polars.business_day_count" => match start.argument("start") {
            Some(Value::Expression(first)) => key_name(first, questions)?,
            _ => None,
        },
        "polars.when" => match links
            .iter()
            .find(|link| link.entry_id() == "When.then")
            .and_then(|link| link.argument("statement"))
        {
            Some(Value::Expression(value)) => key_name(value, questions)?,
            _ => None,
        },
        _ => None,
    })
}

/// The output name of a function that makes a moment or a length of time of `parts`, which is the
/// name of the first part it is given, `literal` for one that is a number typed in or is not given.
/// Where `may_fold` and every part is a number typed in and nothing more, Polars makes a literal
/// of the call where the values fit, which it names otherwise, so the name is not known.
fn first_part_name(
    start: &Call,
    first: &str,
    parts: &[&str],
    may_fold: bool,
    questions: QuestionContext<'_>,
) -> Result<Option<String>, EngineError> {
    // A flag is taken for foldable here and not by the join-key check. An unknown name only
    // leaves the duplicate-name check silent, where assuming a fold there can refuse a key.
    if may_fold
        && all_parts_fold(start, parts, |call| {
            Ok(matches!(
                call.argument("value"),
                Some(Value::Integer(_) | Value::Float(_) | Value::Flag(Some(_)))
            ) || is_a_number_of_a_dtype(call, questions)?)
        })?
    {
        return Ok(None);
    }
    match start.argument(first) {
        Some(Value::Expression(part)) => key_name(part, questions),
        _ => Ok(Some("literal".to_owned())),
    }
}

impl Walker<'_> {
    /// The expressions that the items of the starred parameter `parameter` of the call at `path`
    /// hold, each with where it is and the name it is written under, where the walk knows it.
    pub(super) fn items_named(
        &self,
        call: &Call,
        path: &[Segment],
        parameter: &str,
    ) -> Vec<(Place, Option<String>)> {
        let Some(Value::Many(items)) = call.argument(parameter) else {
            return Vec::new();
        };
        items
            .iter()
            .enumerate()
            .filter(|(_, item)| matches!(item, Value::Expression(_)))
            .map(|(at, _)| {
                let place = path
                    .iter()
                    .cloned()
                    .chain([Segment::Parameter(parameter.to_owned()), Segment::Item(at)])
                    .fold(self.base.clone(), Place::then);
                let name = self
                    .walked
                    .iter()
                    .find(|walked| walked.place == place)
                    .and_then(|walked| walked.output_name.clone());
                (place, name)
            })
            .collect()
    }

    /// The names the entries of the double-starred parameter `parameter` of the call at `path` are
    /// given, each with where its expression is.
    pub(super) fn pairs_named(
        &self,
        call: &Call,
        path: &[Segment],
        parameter: &str,
    ) -> Vec<(Place, Option<String>)> {
        let Some(Value::Pairs(pairs)) = call.argument(parameter) else {
            return Vec::new();
        };
        pairs
            .iter()
            .enumerate()
            .map(|(at, (key, _))| {
                let place = path
                    .iter()
                    .cloned()
                    .chain([Segment::Parameter(parameter.to_owned()), Segment::Value(at)])
                    .fold(self.base.clone(), Place::then);
                let name = match key {
                    Value::Columns(names) => match names.as_slice() {
                        [name] => Some(name.clone()),
                        _ => None,
                    },
                    _ => None,
                };
                (place, name)
            })
            .collect()
    }

    /// Whether the step groups by no key: the table is one group, and Polars evaluates what the
    /// calls after the group by are given as it evaluates the items of a select, which it does
    /// not for the groups of a key, as the grid of the kernels of a group shows.
    pub(super) fn has_no_key(&self) -> bool {
        !self.links.is_empty()
            && !matches!(self.step.argument("by"), Some(Value::Many(items)) if !items.is_empty())
            && !matches!(self.step.argument("named_by"), Some(Value::Pairs(pairs)) if !pairs.is_empty())
    }

    /// The output names of the keys the parameter `parameter` of the join holds, before the first
    /// whose name is not known, in order, as the walk found them: Polars expands each side's keys
    /// before it pairs them, so a key that may expand, or is not picked yet, shifts every pair after it.
    fn known_key_names(&self, parameter: &str, value: &Value, side: Outer) -> Vec<String> {
        let items = match value {
            Value::Many(items) => items.len(),
            _ => 1,
        };
        (0..items)
            .map_while(|at| {
                let mut path = vec![Segment::Parameter(parameter.to_owned())];
                if matches!(value, Value::Many(_)) {
                    path.push(Segment::Item(at));
                }
                let place = path.into_iter().fold(self.base.clone(), Place::then);
                self.walked
                    .iter()
                    .find(|walked| {
                        walked.place == place && walked.context == Some(Context::step(side))
                    })
                    .and_then(|walked| walked.output_name.clone())
            })
            .collect()
    }

    /// Asks whether a join's keys pair the same two output names twice, which
    /// Polars refuses, at the later key that makes the pair again. Only the pairs
    /// before the first key on either side whose name is not known are judged:
    /// Polars pairs the keys after expanding each side, and a key that may expand
    /// or is not picked yet shifts every pair after it.
    pub(super) fn key_names(&mut self) {
        if self.step.entry_id() != "LazyFrame.join" {
            return;
        }
        let on = self.step.argument("on");
        let left = self.step.argument("left_on").or(on);
        let right = self.step.argument("right_on").or(on);
        let (Some(left), Some(right)) = (left, right) else {
            return;
        };
        let left_parameter = if self.step.argument("left_on").is_some() {
            "left_on"
        } else {
            "on"
        };
        let right_parameter = if self.step.argument("right_on").is_some() {
            "right_on"
        } else {
            "on"
        };
        let (left, right) = (
            self.known_key_names(left_parameter, left, Outer::JoinLeft),
            self.known_key_names(right_parameter, right, Outer::JoinRight),
        );
        let mut paired: Vec<(&String, &String)> = Vec::new();
        for (at, pair) in left.iter().zip(&right).enumerate() {
            if !paired.contains(&pair) {
                paired.push(pair);
                continue;
            }
            let context = Context::step(Outer::JoinLeft);
            let Err(refusal) = rule_forbids_a_repeated_pair_of_key_names(context) else {
                return;
            };
            let mut path = vec![Segment::Parameter(left_parameter.to_owned())];
            if left_is_many(self.step, left_parameter) {
                path.push(Segment::Item(at));
            }
            let place = path.into_iter().fold(self.base.clone(), Place::then);
            // A key already refused keeps its refusal: this one is the later reason.
            if let Some(walked) = self
                .walked
                .iter_mut()
                .find(|walked| walked.place == place && walked.context == Some(context))
                && !matches!(walked.ending, Some(Ending::Refused(_)))
            {
                walked.ending = Some(Ending::Refused(refusal.clone()));
            }
            if self.refusal.is_none() {
                self.refusal = Some(WalkRefusal {
                    place,
                    refusal,
                    at_end: true,
                    argument_unknown: false,
                });
            }
            return;
        }
    }

    /// The names the item `expression` of a select writes, where they are known: the name it is
    /// given by a pair, or the one its start and the fields it reads give it, or the names of the
    /// fields an unnest ends it with.
    pub(super) fn names_written(
        &self,
        expression: &Expression,
        calls: &[Standing],
        name: Option<&String>,
    ) -> Option<Vec<String>> {
        let several = |link: &Call| match link.entry_id() {
            "Expr.struct.unnest" => true,
            "Expr.struct.field" => matches!(
                link.argument("more_names"),
                Some(Value::Many(more)) if !more.is_empty()
            ),
            _ => false,
        };
        if expression.links().iter().any(several) {
            // Only what ends in the several columns says their names.
            if !expression.links().last().is_some_and(several) {
                return None;
            }
            let columns = calls.last()?.verdict()?.allowance()?.columns()?;
            return Some(columns.names().map(str::to_owned).collect());
        }
        let name = self.pair_key.clone().or_else(|| name.cloned())?;
        Some(vec![name])
    }

    /// Asks whether the items of a select, or of the columns a step adds, write the columns they do
    /// under names that differ, as Polars needs: it refuses two items that write one name. Names
    /// that no field of a struct writes are not asked, which waits for the outputs of one name that
    /// every step gives ([#161](https://github.com/bj-data-eng/dageist/issues/161)).
    pub(super) fn written_names_are_distinct(&mut self) {
        let written = std::mem::take(&mut self.written);
        for (at, (place, names, by_a_field)) in written.iter().enumerate() {
            let Some(names) = names else { continue };
            for (_, before, before_by_a_field) in &written[..at] {
                let Some(before) = before else { continue };
                if !(*by_a_field || *before_by_a_field) {
                    continue;
                }
                let Some(clash) = names.iter().find(|name| before.contains(name)) else {
                    continue;
                };
                if let Err(refusal) = rule_forbids_a_name_written_twice(clash) {
                    self.refusal.get_or_insert(WalkRefusal {
                        place: place.clone(),
                        refusal,
                        at_end: true,
                        argument_unknown: false,
                    });
                }
                return;
            }
        }
    }

    /// Whether a `col` names more than one column, which expands it to an
    /// expression for each, whatever the first one is.
    pub(super) fn names_several(call: &Call) -> bool {
        let several = |value: Option<&Value>| match value {
            Some(Value::Columns(names)) => names.len() > 1,
            _ => false,
        };
        let more = match call.argument("more_names") {
            Some(Value::Many(items)) => !items.is_empty(),
            Some(_) => true,
            None => false,
        };
        call.entry_id() == "polars.col" && (several(call.argument("name")) || more)
    }
}
