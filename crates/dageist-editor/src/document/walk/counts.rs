//! The result lengths that a call takes and gives: counts, broadcast, and the parameters that
//! Polars reads as a scalar.
//!
//! # Counts
//!
//! A count is a counted result length: neither a scalar nor one value per row.
//! `ResultLength::Counted` defines it. `Counting` names each method that gives a count and what
//! decides it. `counted_by` works the count out of the arguments. `Count` says what is known of it.
//!
//! A method that gives a value for each value it follows keeps the count. An aggregation of a count
//! is a scalar. A method that takes some of the values it follows gives, of a scalar, that value
//! again or no value. `sum().head(2)`, `tail(5)`, `slice(0)`, `unique` and `mode` give a scalar.
//! `head(0)`, `slice(1)`, `top_k(0)`, `gather_every(1, 1)` and a `diff` that drops the first value
//! give no value.
//!
//! A count of 0 values differs from a scalar, so a select refuses it beside a column. `rle` of a
//! scalar gives one run, `reshape` of a scalar to one value gives one value, and `hist` of one bin
//! one count. Polars takes each as a column of one row, so the walk counts exactly 1.
//!
//! # A taken value
//!
//! A method that takes some of the values it follows, applied to a scalar, gives a taken value. A
//! window function refuses a taken value, because no row of the group gives it. Polars checks the
//! result length of such a value at execution, so a parameter that must be a scalar refuses it too.
//! `Taken` marks the value, and `taken_after` carries the mark through each call that reads the
//! value:
//!
//! - an operand, a bound, a fill or a power,
//! - a part of a `Datetime` or of a `Duration`,
//! - the share of a quantile,
//! - the default of `replace_strict`,
//! - the value or the predicate of a condition.
//!
//! An aggregation of the value ends the mark, but keeps the mark of what it reads, as a statistic
//! does of its share. A call of a method that takes some of the values has the mark, whatever it
//! is given. `carries_to_a_window` and `carries_to_a_scalar` decide for each parameter whether the
//! mark passes. Their doc comments list the exceptions. These are the parameters that only look up
//! in the value or pick by it. A window function also ignores the keys of a sort.
//!
//! A call that ranks the rows of a group by a taken value, as `sort_by` and `arg_sort_by` do,
//! carries the mark `ranked`. A window function refuses it whatever it gives after.
//!
//! # Broadcast
//!
//! The values that a call broadcasts together must be scalars or as many as one another. Polars
//! broadcasts a scalar to each of the others. The rows are not a count, and two counts that are
//! fixed and differ are not the same. The rule `values-meet-in-count` says so. The walk applies it
//! to the operands of a method, to the predicates and values of a condition, and to the items of a
//! select. In a step that adds columns, `with_columns`, each item must also broadcast to the rows.
//!
//! A window function gives each row the value of its group, so a count that differs in length from
//! the group is refused. `window-input-is-not-counted` refuses a count, unless the window function
//! joins the values of a group or explodes them.
//!
//! A key of a join, or of `over` in `agg` or `having`, must be elementwise. `key-is-elementwise`
//! refuses a key that holds a method that takes some of the values, or `explode` or `list.explode`,
//! unless an aggregation follows. A key that goes on to an aggregation is a scalar, as
//! `a.head(2).sum()` is.
//!
//! # A connected list
//!
//! A connected list is the values of another table, or a list that the graph holds. Its length
//! differs from the number of rows in the table of the step. The walk gives it the result length
//! `counted`, and its count is `NotKnown`. An expression built on it that gives a value for each of
//! its values stays counted. A method that takes an aggregation of it, such as `len` or `sum`,
//! gives a scalar.
//!
//! The rules of a count apply to a connected list. `values-meet-in-count` refuses a step that adds
//! it as a column, as `with_columns(day = holidays)` does. The table of counts refuses it as a sort
//! key and as the Boolean predicate of a filter. The same table refuses it as the key of a window
//! function or of a join. The refusal comes before Polars is asked. A select takes it beside no
//! column, as it takes any count.
//!
//! A use that takes a count stays allowed. `is_in(holidays)` gives one value per row, and
//! `holidays.len()` is a scalar. A column beside a connected list is refused, even where both have
//! as many values by chance. The walk accepts two connected lists that are broadcast together,
//! because it cannot tell whether they have as many values.
//!
//! `refusal_of_a_connected_list` begins a refusal about counts with a sentence that says the list
//! is a column of another table. `is_about_counts` lists the refusals about counts, and a refusal
//! about another matter keeps its words.
//!
//! `api/catalogue/counts.txt` records which contexts take a count, and `count_refusal` says each
//! refusal in the words of that table. The table cannot tell a count that equals the rows by
//! chance, as a filter that passes every row gives. The walk takes each count for a number other
//! than the rows, as a step of a table of many rows runs. The tests of this module are in
//! `crates/dageist-editor/tests/document/counted.rs` and `walk.rs`.

use super::arguments::option_words;
use super::bodies::{body_of, reads_a_column_of_the_table};
use super::integers::{integer_value, is_a_replacement};
use super::literals::cast_literal;
use super::nulls::is_a_null_literal_without_dtype;
use super::selection::is_a_value_of_named_columns;
use super::windows::is_rolling;
use super::{Operand, Taken, WalkRefusal, Walker};
use crate::allowed;
use crate::document::model::admitted_entry;
use dageist_catalog::allowed::{
    Count, Inner, Outer, Representative, ResultLength, broadcasts, refusal_of_a_connected_list,
    rule_forbids_a_range_that_cannot_be_made, rule_forbids_an_item_of_another_count, rule_refusal,
    rule_refusal_because,
};
use dageist_catalog::call::{reshape_dimensions, reshape_keeps_the_count};
use dageist_catalog::{Applies, AsManyAs, Body, Counting, Entry, Kind};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{
    Call, Dtype, EngineError, Expression, Refusal, Root, Rule, ScalarValue, Segment, Value,
};

impl Walker<'_> {
    /// Asks whether the table is sliced by integers that Polars cannot slice it by. Polars refuses
    /// to take every 0th row. It also refuses a slice whose `offset` plus `length` exceeds the last
    /// row index it counts, an integer of 63 bits. A slice given no length runs to the end.
    pub(super) fn sliced_by_an_integer(&mut self) {
        let (parameter, said) = match self.step.entry_id() {
            "LazyFrame.gather_every" => match self.step.argument("n") {
                Some(Value::Integer(0)) => (
                    "n",
                    "`gather_every` takes `n >= 1`: Polars refuses to take every 0th row",
                ),
                _ => return,
            },
            "LazyFrame.slice" => {
                let Some(Value::Integer(offset)) = self.step.argument("offset") else {
                    return;
                };
                // A slice given no length runs to the end of the table, whatever its offset is.
                let Some(Value::Integer(length)) = self.step.argument("length") else {
                    return;
                };
                if i128::from(*offset) + i128::from(*length) <= i128::from(i64::MAX) {
                    return;
                }
                (
                    "offset",
                    "a slice is out of bounds where `offset` plus `length` exceeds 9223372036854775807, the last row Polars counts",
                )
            }
            _ => return,
        };
        if let Err(refusal) = rule_forbids_a_range_that_cannot_be_made(said) {
            self.path = vec![Segment::Parameter(parameter.to_owned())];
            self.refuse(&refusal, false);
            self.path.clear();
        }
    }

    /// Broadcasts together what parts give. Where they are not as many as one another, it refuses
    /// them. It then gives what the parts before the first such part give. `of_a_list` says a part
    /// is a connected list's values, which the words of the refusal then say.
    pub(super) fn broadcast_all(
        &mut self,
        parts: impl Iterator<Item = (ResultLength, Count)>,
        of_a_list: bool,
    ) -> (ResultLength, Count) {
        let mut broadcast = (ResultLength::Scalar, Count::NotKnown);
        for part in parts {
            match broadcast_pair(broadcast, part) {
                Some(next) => broadcast = next,
                None if !self.a_length_may_refuse() => return broadcast,
                None => {
                    let refusal = rule_refusal(Rule::ValuesMeetInCount);
                    let refusal = if of_a_list {
                        refusal_of_a_connected_list(&refusal)
                    } else {
                        refusal
                    };
                    self.refuse(&refusal, false);
                    return broadcast;
                }
            }
        }
        broadcast
    }

    /// Asks whether the items of a select, or of the columns a step adds, are as many as one
    /// another. Polars broadcasts a scalar to each of the other items, and those items must be as
    /// many as one another. A step that adds columns to a table gives them one value per row. Thus,
    /// no item there is a count that the data or the arguments decide, such as the first values of
    /// a column.
    pub(super) fn selected_items_broadcast(&mut self) {
        let adds = matches!(
            self.step.entry_id(),
            "LazyFrame.with_columns" | "LazyFrame.with_columns_seq"
        );
        let mut broadcast = (ResultLength::Scalar, Count::NotKnown);
        for at in 0..self.selected.len() {
            let (location, result_length, count) = self.selected[at].clone();
            if result_length == ResultLength::Scalar || !self.lengths_are_told_at(&location) {
                continue;
            }
            // Each item of a step that adds columns is broadcast to the table's rows.
            let next = if adds {
                broadcast_pair(
                    (ResultLength::FrameLength, Count::NotKnown),
                    (result_length, count),
                )
            } else {
                broadcast_pair(broadcast, (result_length, count))
            };
            match next {
                Some(next) => broadcast = next,
                None => {
                    // A list among the items so far, or this one, is what the others are broadcast
                    // with.
                    let listed = self.selected[..=at]
                        .iter()
                        .any(|(held, _, _)| self.of_lists.contains(held));
                    let refusal = rule_refusal(Rule::ValuesMeetInCount);
                    let refusal = if listed {
                        refusal_of_a_connected_list(&refusal)
                    } else {
                        refusal
                    };
                    self.refusal.get_or_insert(WalkRefusal {
                        location,
                        refusal,
                        at_end: true,
                        argument_unknown: false,
                        column: None,
                    });
                    return;
                }
            }
        }
    }

    /// How many values the call of a method gives, from the count of the value it follows, what it
    /// is given and what the tables offered of it. `receiver` is the result length and the count of
    /// what it follows, and `receiver_dtype` the class of its dtype. The call is refused where the
    /// values it broadcasts together are not as many as one another. It is also refused where it is
    /// a window that cannot be given what it follows.
    pub(super) fn counted_after(
        &self,
        method: &Call,
        receiver: (ResultLength, Count),
        receiver_dtype: Representative,
        arguments: &[(String, Operand)],
        offered: &allowed::Allowance,
        in_group: bool,
    ) -> Result<(ResultLength, Count), Refusal> {
        // `Expr.rolling` gives one value for each row, after every receiver.
        if is_rolling(method) {
            return Ok((ResultLength::FrameLength, Count::NotKnown));
        }
        let entry = admitted_entry(method);
        let (words, _) = option_words(method, entry);
        let words: Vec<(&str, &str)> = words
            .iter()
            .map(|(name, word)| (name.as_str(), word.as_str()))
            .collect();
        let operand = |name: &str| {
            arguments
                .iter()
                .find(|(given, _)| given == name)
                .map(|(_, operand)| operand)
                .filter(|operand| operand.known && operand.reliable)
        };
        // Broadcasts what the method follows with each operand that `broadcasts_with_receiver`
        // names, such as a test of which values hold. Such an operand must be a scalar or have as
        // many values as the receiver.
        let broadcast_with_receiver =
            |receiver: (ResultLength, Count)| -> Result<(ResultLength, Count), Refusal> {
                let mut broadcast = receiver;
                for (name, given) in arguments {
                    if !(given.known
                        && given.reliable
                        && broadcasts_with_receiver(entry, name, given))
                    {
                        continue;
                    }
                    broadcast = broadcast_pair(broadcast, (given.result_length, given.count))
                        .ok_or_else(|| {
                            rule_refusal_because(Rule::ValuesMeetInCount, &format!("`{name}`"))
                        })?;
                }
                Ok(broadcast)
            };
        if let Some(counting) = Counting::of(entry, &words) {
            // Polars gives a column that is no list or array as it is, whatever the Boolean
            // options. Thus, `explode` and `list.explode` give the values they follow, with the
            // same result length. One value per row stays one value per row, and a scalar stays a
            // scalar. After a list or an array they are the elements, which no count says. The walk
            // asks this of a receiver whose class it knows. After a receiver of no class (#237), it
            // goes blind before the call and keeps the receiver's own result length and count.
            if counting == Counting::TheElements && !receiver_dtype.is_nested() {
                return Ok(receiver);
            }
            // A column that is no list or array, reshaped to one value or one array of one value
            // for each of its values, gives as many as it has, the one of a scalar a count of
            // exactly one. A list or an array gives its elements, which no count says.
            if let Counting::Reshaped(_) = counting
                && !receiver_dtype.is_nested()
                && reshape_dimensions(method)
                    .is_some_and(|dimensions| reshape_keeps_the_count(&dimensions))
            {
                return Ok(match receiver.0 {
                    ResultLength::Scalar => (ResultLength::Counted, Count::Exactly(1)),
                    _ => receiver,
                });
            }
            // The values it follows and then what it is given to put after them: one column of
            // as many values as both hold, which neither is broadcast with the other.
            if let Counting::Followed(parameter) | Counting::Extended(parameter) = counting {
                let after = if matches!(counting, Counting::Followed(_)) {
                    operand(parameter).map_or(Count::NotKnown, |given| {
                        values_held((given.result_length, given.count))
                    })
                } else {
                    match integer_literal(method, parameter) {
                        // No value is added: what it follows is what it gives.
                        Some(0) => return Ok(receiver),
                        Some(times) => u64::try_from(times).map_or(Count::NotKnown, Count::Exactly),
                        None => Count::NotKnown,
                    }
                };
                return Ok((ResultLength::Counted, values_held(receiver).plus(after)));
            }
            if let Counting::TheArgument(parameter) = counting {
                return Ok(operand(parameter)
                    .map_or((ResultLength::FrameLength, Count::NotKnown), |given| {
                        (given.result_length, given.count)
                    }));
            }
            if counting == Counting::TheCondition {
                // The values it follows and the tests of them are as many as one another. What
                // holds is a count, however few values the receiver has, because a scalar is
                // broadcast to each test.
                let (result_length, _) = broadcast_with_receiver(receiver)?;
                let most = match (receiver.0, result_length) {
                    (ResultLength::Scalar, ResultLength::Scalar) => Some(1),
                    (ResultLength::Counted, _) => receiver.1.most(),
                    _ => None,
                };
                return Ok((
                    ResultLength::Counted,
                    most.map_or(Count::NotKnown, Count::AtMost),
                ));
            }
            // What it follows is broadcast by what it ranks by, as the keys of a sort are. Thus, a
            // scalar receiver ranked by many values is as many as they. Counts that differ are
            // refused.
            let receiver = broadcast_with_receiver(receiver)?;
            let held = match receiver.0 {
                ResultLength::Scalar => Some(Count::Exactly(1)),
                ResultLength::Counted => Some(receiver.1),
                ResultLength::FrameLength => None,
            };
            let count = counted_by(method, counting, held);
            // What is taken of a scalar is a scalar where it leaves it. It is a count where it
            // leaves no value or does not say. The runs of a scalar are one run, a count of exactly
            // one, and so are a reshape of a scalar to one value and a histogram of one bin. Polars
            // takes each for a column of one row, which it does not take for a scalar.
            return Ok(
                if receiver.0 == ResultLength::Scalar
                    && count == Count::Exactly(1)
                    && !matches!(
                        counting,
                        Counting::TheRuns | Counting::Reshaped(_) | Counting::Binned
                    )
                {
                    (ResultLength::Scalar, Count::NotKnown)
                } else {
                    (ResultLength::Counted, count)
                },
            );
        }
        // `item` gives the one value it follows, and Polars refuses another number of values, or
        // none unless `allow_empty` is set.
        if entry.id().as_str() == "Expr.item" {
            let allow_empty = matches!(
                method.argument("allow_empty"),
                Some(Value::Boolean(Some(true)))
            );
            rule_forbids_an_item_of_another_count(receiver.0, receiver.1, allow_empty)?;
        }
        // A window gives each row of its group the value it gives the group: a count is not as
        // long as the group, unless the window joins the values of a group or explodes them.
        if entry.id().as_str() == "Expr.over" && receiver.0 == ResultLength::Counted {
            return match method.argument("mapping_strategy") {
                Some(Value::Choice(word)) if word == "join" => {
                    Ok((ResultLength::FrameLength, Count::NotKnown))
                }
                Some(Value::Choice(word)) if word == "explode" => {
                    Ok((ResultLength::Counted, Count::NotKnown))
                }
                Some(Value::Choice(word)) => Err(rule_refusal_because(
                    Rule::WindowInputIsNotCounted,
                    &format!("`mapping_strategy=\"{word}\"`"),
                )),
                _ => Err(rule_refusal(Rule::WindowInputIsNotCounted)),
            };
        }
        // The offer of a method that follows a count says the count where the tables say a value
        // for each of the values it follows; a count that the tables themselves say is not
        // that.
        let table = match (offered.result_length(), receiver.0) {
            (ResultLength::Counted, ResultLength::Counted) => ResultLength::FrameLength,
            (ResultLength::Counted, _) => return Ok((ResultLength::Counted, Count::NotKnown)),
            (result_length, _) => result_length,
        };
        let widened = broadcast(method, arguments, table, in_group);
        // An aggregate reduces what it follows, wherever the tables measured it, and a method that
        // gives a value for each value it follows keeps them. A scalar widens where it is broadcast
        // to many values or to a count. What an aggregate follows is broadcast by what it is given
        // beside it, and the values are as many as one another where they are many.
        if is_an_aggregation(method) {
            broadcast_with_receiver(receiver)?;
            return Ok((widened, Count::NotKnown));
        }
        if offered.result_length() == ResultLength::Scalar && receiver.0 != ResultLength::Scalar {
            return Ok((widened, Count::NotKnown));
        }
        let receiver_result_length =
            if receiver.0 == ResultLength::Scalar && widened == ResultLength::FrameLength {
                (ResultLength::FrameLength, Count::NotKnown)
            } else {
                receiver
            };
        broadcast_with_receiver(receiver_result_length)
    }
}

/// How many values a column holds of the result length and the count it is known to have. A scalar
/// holds one, a count holds what it is, and the table's rows are not a count the walk knows.
fn values_held(held: (ResultLength, Count)) -> Count {
    match held {
        (ResultLength::Scalar, _) => Count::Exactly(1),
        (ResultLength::Counted, count) => count,
        (ResultLength::FrameLength, _) => Count::NotKnown,
    }
}

/// Whether the scalar a call gives is a taken value, or one broadcast with a taken value. A method
/// that takes some of the values gives a taken value, and an aggregate gives a value that is not
/// one. A method that gives a value for each value it follows keeps the mark of that value and of
/// its operands. No row of a group takes a taken value as the value of the group, so a window
/// refuses it.
pub(super) fn taken_after(
    method: &Call,
    receiver_taken: Taken,
    arguments: &[(String, Operand)],
    result_length: ResultLength,
) -> Taken {
    // `Expr.rolling` gives a value for each row of its own, which no call before takes from.
    if is_rolling(method) {
        return Taken::default();
    }
    // A ranking of the rows by a taken value is read by whatever follows it. `sort_by` makes one
    // where its key is a taken value.
    let sorts_by_a_taken_key = result_length == ResultLength::FrameLength
        && method.entry_id() == "Expr.sort_by"
        && arguments.iter().any(|(name, operand)| {
            matches!(name.as_str(), "by" | "more_by") && operand.taken.window
        });
    let ranked = Taken {
        ranked: receiver_taken.ranked
            || arguments.iter().any(|(_, operand)| operand.taken.ranked)
            || sorts_by_a_taken_key,
        ..Taken::default()
    };
    if result_length != ResultLength::Scalar {
        return ranked;
    }
    let entry = admitted_entry(method);
    let read = arguments
        .iter()
        .fold(Taken::default(), |all, (name, operand)| {
            all.or(Taken {
                window: operand.taken.window && carries_to_a_window(entry, name, operand),
                scalar: operand.taken.scalar && carries_to_a_scalar(entry, name),
                ranked: false,
            })
        });
    if is_counting(method) {
        return Taken::ALL.or(ranked);
    }
    // An aggregate reduces what it follows, and keeps what it is given to read, as a statistic its
    // share.
    if is_an_aggregation(method) {
        return read.or(ranked);
    }
    receiver_taken.or(read).or(ranked)
}

/// Whether a taken value, given to the parameter `name` of `entry`, makes what the call gives one
/// that a window refuses. It does wherever the call reads the value, as a part of a `Datetime`, a
/// bound, a fill, a statistic's share or a strict replacement's default, and whether or not Polars
/// broadcasts it to the values the call follows. It does not where the call only looks up in it or
/// by it: the keys of a sort order the values and are no part of them, and what a replacement lists
/// is a table of values it looks up. The lists `is_in` looks up in are broadcast row by row with
/// the values it follows, so they are carried where they are known to be lists.
fn carries_to_a_window(entry: &Entry, name: &str, operand: &Operand) -> bool {
    match (entry.id().as_str(), name) {
        // The keys of a sort order the values. Like the key of `min_by` or `max_by` and the
        // operands of `dot`, they are no part of the scalar that the call gives.
        ("Expr.sort_by", "by" | "more_by")
        | ("Expr.min_by" | "Expr.max_by", "by")
        | ("Expr.dot", "other")
        | ("Expr.replace" | "Expr.replace_strict", "old" | "new") => false,
        ("Expr.is_in", "other") => is_broadcast_by_its_dtype(entry, name, operand),
        _ => true,
    }
}

/// Whether a taken value given to the parameter `name` of `entry` makes Polars learn only at
/// execution that the call gives a scalar. It does for every parameter, the keys of a sort
/// included, with these exceptions. Polars looks up in what a replacement lists and in the lists of
/// `is_in`, and does not ask whether these are a scalar. The key of `min_by` and `max_by` and the
/// values `dot` multiplies are no part of the scalar the call gives.
fn carries_to_a_scalar(entry: &Entry, name: &str) -> bool {
    !matches!(
        (entry.id().as_str(), name),
        ("Expr.replace" | "Expr.replace_strict", "old" | "new")
            | ("Expr.is_in", "other")
            | ("Expr.min_by" | "Expr.max_by", "by")
            | ("Expr.dot", "other")
    )
}

/// What two values that a call broadcasts give together. A scalar is broadcast to the other value.
/// Otherwise, the two are as many as one another. `None` where they are not: the table's rows are
/// not a count, and two counts that are fixed and differ are not the same.
pub(super) fn broadcast_pair(
    first: (ResultLength, Count),
    second: (ResultLength, Count),
) -> Option<(ResultLength, Count)> {
    match (first.0, second.0) {
        (ResultLength::Scalar, _) => Some(second),
        (_, ResultLength::Scalar) | (ResultLength::FrameLength, ResultLength::FrameLength) => {
            Some(first)
        }
        (ResultLength::Counted, ResultLength::Counted) => first
            .1
            .intersect(second.1)
            .map(|count| (ResultLength::Counted, count)),
        _ => None,
    }
}

/// Whether the parameter `name` of the method `entry` is broadcast with the value the method
/// follows, as the other side of an operation is, and so must give as many values as it, or one.
/// What the method takes the values of, and what a window keys by, are not.
fn broadcasts_with_receiver(entry: &Entry, name: &str, operand: &Operand) -> bool {
    let id = entry.id().as_str();
    if id == "Expr.over" {
        return false;
    }
    if let Some(Counting::TheArgument(parameter)) = Counting::of(entry, &[]) {
        return parameter != name;
    }
    is_broadcast_by_its_dtype(entry, name, operand)
        && entry
            .parameters()
            .iter()
            .any(|parameter| parameter.name() == name)
}

/// Whether the operand `name` of `entry` is broadcast with each value that the method follows. The
/// catalogue says this of the parameter, except where the dtype of the operand decides it. `is_in`
/// broadcasts a list or an array row by row with the values it follows. Its rule refuses each other
/// operand. Thus, an operand that is not known to be a list or an array is not broadcast.
fn is_broadcast_by_its_dtype(entry: &Entry, name: &str, operand: &Operand) -> bool {
    if entry.id().as_str() == "Expr.is_in" && name == "other" {
        return operand.dtype.is_some_and(Representative::is_nested);
    }
    broadcasts(entry, name)
}

/// Why a method that slices the values it follows may not slice them by what it is given, where it
/// is a numeric literal that Polars cannot slice by: negative for how many values the first, the
/// last and `limit` keep and for the length of a slice, and for every offset and count a float with
/// a non-zero fractional part, which Polars refuses as no integer, whatever its value is. The
/// literal is cast as the step engine casts it. Thus, a float or a string given the dtype of
/// integers is the integer it casts to. `bin.slice` takes a float, which it truncates, and is
/// refused a negative length alone, as [`negative_byte_length`] says.
pub(super) fn negative_or_float_slice_length(
    method: &Call,
    questions: QuestionContext<'_>,
) -> Result<Option<String>, EngineError> {
    let parameters: &[&str] = match method.entry_id() {
        "Expr.head" | "Expr.limit" | "Expr.tail" => &["n"],
        "Expr.slice" => &["offset", "length"],
        "Expr.bin.slice" => return negative_byte_length(method, questions),
        "Expr.gather_every" => {
            return Ok(
                matches!(method.argument("n"), Some(Value::Integer(0))).then(|| {
                    "`gather_every` takes `n >= 1`: Polars refuses to take every 0th value"
                        .to_owned()
                }),
            );
        }
        _ => return Ok(None),
    };
    for parameter in parameters {
        let Some(literal) = slice_literal(method, parameter, questions)? else {
            continue;
        };
        match literal {
            SliceLiteral::Integer(integer) if integer < 0 && *parameter != "offset" => {
                return Ok(Some(format!(
                    "values cannot be sliced by `{parameter}` {integer}: Polars cannot extract a negative length from them"
                )));
            }
            SliceLiteral::Float => {
                return Ok(Some(format!(
                    "values cannot be sliced by `{parameter}` given as a float with a non-zero fractional part: Polars needs an integer"
                )));
            }
            SliceLiteral::Integer(_) => {}
        }
    }
    Ok(None)
}

/// Why `bin.slice` may not take the `length` it is given, where it is a negative literal. Polars
/// casts the length to a `UInt64`, truncating a float toward zero, and refuses a negative one on a
/// table with rows and on one with none, so that a float above -1 is the length 0. An offset may be
/// negative.
fn negative_byte_length(
    method: &Call,
    questions: QuestionContext<'_>,
) -> Result<Option<String>, EngineError> {
    let said = |length: &dyn std::fmt::Display| {
        format!(
            "values cannot be sliced by `length` {length}: Polars cannot extract a negative length from them"
        )
    };
    let literal = match method.argument("length") {
        Some(Value::Integer(length)) => return Ok((*length < 0).then(|| said(length))),
        Some(Value::Expression(expression)) if expression.methods().is_empty() => {
            match expression.root() {
                Root::Call(root) if root.entry_id() == "polars.lit" => root,
                _ => return Ok(None),
            }
        }
        _ => return Ok(None),
    };
    let Some(value) = literal.argument("value") else {
        return Ok(None);
    };
    Ok(match (literal.argument("dtype"), value) {
        (None, Value::Integer(length)) => (*length < 0).then(|| said(length)),
        (None, Value::Float(length)) => (*length <= -1.0).then(|| said(length)),
        (Some(Value::Dtype(dtype)), value) => {
            let Some(scalar) = cast_literal(value, dtype, questions)? else {
                return Ok(None);
            };
            match *scalar.value() {
                ScalarValue::Integer(length) => (length < 0).then(|| said(&length)),
                // A temporal value is cast as the integer that holds it.
                ScalarValue::Date(length) => (length < 0).then(|| said(&length)),
                ScalarValue::Datetime(length) | ScalarValue::Duration(length) => {
                    (length < 0).then(|| said(&length))
                }
                ScalarValue::Float16(bits) => {
                    let length = half_value(bits);
                    (length <= -1.0).then(|| said(&length))
                }
                ScalarValue::Float32(bits) => {
                    let length = f32::from_bits(bits);
                    (length <= -1.0).then(|| said(&length))
                }
                ScalarValue::Float64(bits) => {
                    let length = f64::from_bits(bits);
                    (length <= -1.0).then(|| said(&length))
                }
                _ => None,
            }
        }
        _ => None,
    })
}

/// Why `extend_constant` may not be told to add the values it is told to, where the number of them
/// is a literal. Polars reads that literal as a non-negative integer, as it casts it to an unsigned
/// integer of 64 bits. Whatever the column holds, Polars refuses a literal that is null, negative,
/// NaN or a string that is no such integer. A float is truncated toward zero, so that a negative
/// float above -1 is cast to `0`, and one from 2^64 up is cast to null. Its streaming engine panics
/// where its in-memory engine refuses.
pub(super) fn extension_count_unreadable(
    method: &Call,
    questions: QuestionContext<'_>,
) -> Result<Option<String>, EngineError> {
    if method.entry_id() != "Expr.extend_constant" {
        return Ok(None);
    }
    let literal = match method.argument("n") {
        Some(Value::Integer(integer)) => {
            return Ok((*integer < 0).then(|| negative_count(i128::from(*integer))));
        }
        Some(Value::Expression(expression)) if expression.methods().is_empty() => {
            match expression.root() {
                Root::Call(root) if root.entry_id() == "polars.lit" => root,
                _ => return Ok(None),
            }
        }
        _ => return Ok(None),
    };
    let Some(value) = literal.argument("value") else {
        return Ok(None);
    };
    Ok(match (literal.argument("dtype"), value) {
        (None, Value::Integer(integer)) => {
            (*integer < 0).then(|| negative_count(i128::from(*integer)))
        }
        (None, Value::Float(float)) => float_unreadable(*float),
        (None, Value::String(string)) => string_unreadable(string),
        (None, Value::Boolean(None)) => Some(NULL_COUNT.to_owned()),
        (Some(Value::Dtype(dtype)), value) => match cast_literal(value, dtype, questions)? {
            Some(scalar) => scalar_unreadable(scalar.value()),
            None => None,
        },
        _ => None,
    })
}

/// Why `repeat_by` may not be told to repeat as `by` says, where `by` is a literal that no `UInt32`
/// holds. Polars casts `by` strictly to a `UInt32` and refuses the call whatever the rows: a
/// negative integer, a float of -1 or less, of 2^32 or more, or a NaN, and a string that is no
/// such integer. A float above -1 is truncated toward zero, and a null gives a null list.
pub(super) fn repeat_count_unreadable(
    method: &Call,
    questions: QuestionContext<'_>,
) -> Result<Option<String>, EngineError> {
    if method.entry_id() != "Expr.repeat_by" {
        return Ok(None);
    }
    let literal = match method.argument("by") {
        Some(Value::Expression(expression)) if expression.methods().is_empty() => {
            match expression.root() {
                Root::Call(root) if root.entry_id() == "polars.lit" => root,
                _ => return Ok(None),
            }
        }
        _ => return Ok(None),
    };
    let Some(value) = literal.argument("value") else {
        return Ok(None);
    };
    Ok(match (literal.argument("dtype"), value) {
        (None, Value::Integer(integer)) => repeats_unreadable(i128::from(*integer)),
        (None, Value::Float(float)) => repeats_of_a_float(*float),
        (None, Value::String(string)) => repeats_of_a_string(string),
        (Some(Value::Dtype(dtype)), value) => match cast_literal(value, dtype, questions)? {
            Some(scalar) => match scalar.value() {
                ScalarValue::Integer(value) => repeats_unreadable(*value),
                ScalarValue::Unsigned(value) => {
                    (*value > u128::from(u32::MAX)).then(|| no_repeats(value))
                }
                ScalarValue::Float32(bits) => repeats_of_a_float(f64::from(f32::from_bits(*bits))),
                ScalarValue::Float64(bits) => repeats_of_a_float(f64::from_bits(*bits)),
                ScalarValue::Float16(bits) => repeats_of_a_float(half_value(*bits)),
                ScalarValue::String(string) => repeats_of_a_string(string),
                ScalarValue::Date(value) => repeats_unreadable(i128::from(*value)),
                ScalarValue::Datetime(value)
                | ScalarValue::Duration(value)
                | ScalarValue::Time(value) => repeats_unreadable(i128::from(*value)),
                ScalarValue::Null | ScalarValue::Boolean(_) | ScalarValue::List(_) => None,
            },
            None => None,
        },
        _ => None,
    })
}

fn no_repeats(value: impl std::fmt::Display) -> String {
    format!("`by` {value} is no `UInt32`: Polars casts the counts of `repeat_by` to a `UInt32`")
}

fn repeats_unreadable(value: i128) -> Option<String> {
    u32::try_from(value).is_err().then(|| no_repeats(value))
}

fn repeats_of_a_float(float: f64) -> Option<String> {
    // The cast truncates toward zero, so that the floats above -1 and below 2^32 are counts.
    (!(float > -1.0 && float < 4_294_967_296.0)).then(|| no_repeats(float))
}

fn repeats_of_a_string(string: &str) -> Option<String> {
    string
        .parse::<u32>()
        .err()
        .map(|_| no_repeats(format_args!("\"{string}\"")))
}

/// The integer that Polars casts to the `UInt32` `base` of `str.to_integer`, where `base` is a
/// `lit` with no method after it: of its value as written where it has no dtype, and of the value
/// the step engine casts to the dtype it is given. A temporal value is the integer that holds it, a
/// float is truncated toward zero, a string is the integer it parses as and a Boolean is 0 or 1.
/// `None` for a null, a float or a string with no such `i64`, a value that does not cast to its
/// dtype and any other argument. An integer without a dtype is read as a constant, not here.
pub(super) fn base_of_a_literal(
    method: &Call,
    questions: QuestionContext<'_>,
) -> Result<Option<i64>, EngineError> {
    let Some(Value::Expression(base)) = method.argument("base") else {
        return Ok(None);
    };
    let Root::Call(literal) = base.root() else {
        return Ok(None);
    };
    if literal.entry_id() != "polars.lit" || !base.methods().is_empty() {
        return Ok(None);
    }
    let Some(value) = literal.argument("value") else {
        return Ok(None);
    };
    Ok(match literal.argument("dtype") {
        None => match value {
            Value::Float(float) => integer_part(*float),
            Value::String(string) => string.parse().ok(),
            Value::Boolean(boolean) => boolean.map(i64::from),
            _ => None,
        },
        Some(Value::Dtype(dtype)) => {
            cast_literal(value, dtype, questions)?.and_then(|scalar| match scalar.value() {
                ScalarValue::Integer(integer) => i64::try_from(*integer).ok(),
                ScalarValue::Unsigned(integer) => i64::try_from(*integer).ok(),
                ScalarValue::Date(days) => Some(i64::from(*days)),
                ScalarValue::Time(ticks)
                | ScalarValue::Datetime(ticks)
                | ScalarValue::Duration(ticks) => Some(*ticks),
                ScalarValue::Float16(bits) => integer_part(half_value(*bits)),
                ScalarValue::Float32(bits) => integer_part(f64::from(f32::from_bits(*bits))),
                ScalarValue::Float64(bits) => integer_part(f64::from_bits(*bits)),
                ScalarValue::String(string) => string.parse().ok(),
                ScalarValue::Boolean(boolean) => Some(i64::from(*boolean)),
                ScalarValue::Null | ScalarValue::List(_) => None,
            })
        }
        Some(_) => None,
    })
}

/// The integer part of `float`, where an `i64` holds it.
fn integer_part(float: f64) -> Option<i64> {
    let truncated = float.trunc();
    // The floats from -2^63 up to 2^63 are those an `i64` holds; no infinity or NaN is one.
    (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0)
        .contains(&truncated)
        .then_some(truncated as i64)
}

const NULL_COUNT: &str =
    "n can not be None for extend_constant: Polars reads it as the number of values to add";

fn negative_count(value: i128) -> String {
    format!(
        "n {value} is negative: Polars casts the number of values `extend_constant` adds to a `UInt64`"
    )
}

fn float_unreadable(float: f64) -> Option<String> {
    // The non-negative integers of 64 bits end below 2^64, which a float is cast to null at.
    (!(float > -1.0 && float < 18_446_744_073_709_551_616.0)).then(|| {
        format!(
            "n {float} is out of bounds for a `UInt64`: Polars casts the number of values `extend_constant` adds to a `UInt64`, truncating a float toward zero"
        )
    })
}

fn string_unreadable(string: &str) -> Option<String> {
    string.parse::<u64>().err().map(|_| {
        format!(
            "n \"{string}\" is not a `UInt64`: Polars parses the string `extend_constant` adds by as a `UInt64`"
        )
    })
}

fn scalar_unreadable(value: &ScalarValue) -> Option<String> {
    match value {
        ScalarValue::Null => Some(NULL_COUNT.to_owned()),
        ScalarValue::Integer(value) => (*value < 0).then(|| negative_count(*value)),
        ScalarValue::Float32(bits) => float_unreadable(f64::from(f32::from_bits(*bits))),
        ScalarValue::Float64(bits) => float_unreadable(f64::from_bits(*bits)),
        ScalarValue::Float16(bits) => float_unreadable(half_value(*bits)),
        ScalarValue::String(string) => string_unreadable(string),
        ScalarValue::Date(value) => (*value < 0).then(|| negative_count(i128::from(*value))),
        ScalarValue::Datetime(value) | ScalarValue::Duration(value) => {
            (*value < 0).then(|| negative_count(i128::from(*value)))
        }
        ScalarValue::Unsigned(_)
        | ScalarValue::Boolean(_)
        | ScalarValue::Time(_)
        | ScalarValue::List(_) => None,
    }
}

/// The float that a `Float16` of these bits holds.
fn half_value(bits: u16) -> f64 {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exponent = i32::from((bits >> 10) & 0x1f);
    let fraction = f64::from(bits & 0x3ff);
    match exponent {
        0 => sign * fraction * 2f64.powi(-24),
        0x1f if fraction == 0.0 => sign * f64::INFINITY,
        0x1f => f64::NAN,
        _ => sign * (1.0 + fraction / 1024.0) * 2f64.powi(exponent - 15),
    }
}

/// A numeric literal that a slice reads.
enum SliceLiteral {
    /// An integer, as written or as a dtype of integers makes it.
    Integer(i128),
    /// A float literal without an explicit dtype, which Polars does not read as an integer.
    Float,
}

/// The integer or float that the call is given for `parameter`, where it is a literal alone.
fn slice_literal(
    method: &Call,
    parameter: &str,
    questions: QuestionContext<'_>,
) -> Result<Option<SliceLiteral>, EngineError> {
    let literal = match method.argument(parameter) {
        Some(Value::Integer(integer)) => {
            return Ok(Some(SliceLiteral::Integer(i128::from(*integer))));
        }
        Some(Value::Expression(expression)) if expression.methods().is_empty() => {
            match expression.root() {
                Root::Call(root) if root.entry_id() == "polars.lit" => root,
                _ => return Ok(None),
            }
        }
        _ => return Ok(None),
    };
    let Some(value) = literal.argument("value") else {
        return Ok(None);
    };
    Ok(match (literal.argument("dtype"), value) {
        (None, Value::Integer(integer)) => Some(SliceLiteral::Integer(i128::from(*integer))),
        (None, Value::Float(_)) => Some(SliceLiteral::Float),
        (Some(Value::Dtype(dtype)), value) => cast_literal(value, dtype, questions)?
            .and_then(|scalar| integer_value(scalar.value()))
            .map(SliceLiteral::Integer),
        _ => None,
    })
}

/// An integer literal the call is given for `parameter`, where it is one.
fn integer_literal(method: &Call, parameter: &str) -> Option<i64> {
    match method.argument(parameter)? {
        Value::Integer(integer) => Some(*integer),
        Value::Expression(expression)
            if expression.methods().is_empty()
                && matches!(expression.root(), Root::Call(root)
                    if root.entry_id() == "polars.lit") =>
        {
            let Root::Call(root) = expression.root() else {
                return None;
            };
            match root.argument("value")? {
                Value::Integer(integer) => Some(*integer),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The integer a sample is given as `n`, where it is the count of its values: a literal with no
/// dtype or an integer dtype. A literal given another dtype is cast to it before it is read as a
/// count. The cast gives another count or none: 2 given the dtype `Boolean` is `true`, a count of
/// 1.
fn sampled_integer(method: &Call) -> Option<i64> {
    if let Some(Value::Expression(expression)) = method.argument("n")
        && let Root::Call(root) = expression.root()
        && let Some(Value::Dtype(dtype)) = root.argument("dtype")
        && !matches!(
            dtype.as_dtype(),
            Dtype::Int8
                | Dtype::Int16
                | Dtype::Int32
                | Dtype::Int64
                | Dtype::Int128
                | Dtype::UInt8
                | Dtype::UInt16
                | Dtype::UInt32
                | Dtype::UInt64
                | Dtype::UInt128
        )
    {
        return None;
    }
    integer_literal(method, "n")
}

/// How many values a method that takes some of the values it follows gives, from the integers
/// it is given and, where it follows a count, what that is.
fn counted_by(method: &Call, counting: Counting, held: Option<Count>) -> Count {
    let held = held.unwrap_or(Count::NotKnown);
    // The most that what it follows holds, where that is known.
    let most = held.most();
    let at_most = |bound: Option<u64>| match (bound, most) {
        (Some(bound), Some(most)) => Count::AtMost(bound.min(most)),
        (Some(bound), None) => Count::AtMost(bound),
        (None, Some(most)) => Count::AtMost(most),
        (None, None) => Count::NotKnown,
    };
    // A count that was fixed stays fixed where a method takes the first of them.
    let fixed = |taken: u64| match held {
        Count::Exactly(count) => Count::Exactly(count.min(taken)),
        _ => at_most(Some(taken)),
    };
    let natural = |count: Option<i64>| count.and_then(|count| u64::try_from(count).ok());
    // What Python takes where the count is not given: ten values of `head`, `tail` and `limit`, and
    // five of `top_k` and `bottom_k`.
    let default_of = |parameter: &str| (parameter == "n").then_some(10).or(Some(5));
    match counting {
        Counting::AtMost(parameter) => {
            let given = if method.argument(parameter).is_none() {
                default_of(parameter)
            } else {
                natural(integer_literal(method, parameter))
            };
            given.map_or_else(|| at_most(None), fixed)
        }
        Counting::FromAnOffset => {
            let offset = natural(integer_literal(method, "offset"));
            let length = natural(integer_literal(method, "length"));
            // From an offset at or past the most that there is, there is no value.
            if offset
                .zip(most)
                .is_some_and(|(offset, most)| offset >= most)
                && !matches!(held, Count::Exactly(_))
            {
                return Count::AtMost(0);
            }
            match (held, offset, length) {
                (Count::Exactly(count), Some(offset), Some(length)) => {
                    Count::Exactly(count.saturating_sub(offset).min(length))
                }
                (Count::Exactly(count), Some(offset), None)
                    if method.argument("length").is_none() =>
                {
                    Count::Exactly(count.saturating_sub(offset))
                }
                (_, _, Some(length)) => at_most(Some(length)),
                _ => at_most(None),
            }
        }
        Counting::EveryNth => {
            let every = natural(integer_literal(method, "n")).filter(|every| *every > 0);
            let offset = natural(integer_literal(method, "offset")).unwrap_or(0);
            match (held, every) {
                (Count::Exactly(count), Some(every)) => {
                    Count::Exactly(count.saturating_sub(offset).div_ceil(every))
                }
                (Count::AtMost(count), Some(every)) => Count::AtMost(count.div_ceil(every)),
                _ => at_most(None),
            }
        }
        // The different values, the most common and their indices and counts of a scalar are that
        // value.
        Counting::TheData if held == Count::Exactly(1) => held,
        Counting::TheRuns if held == Count::Exactly(1) => held,
        Counting::TheData | Counting::TheRuns | Counting::TheCondition => at_most(None),
        // The elements of the lists or the arrays it follows are as many as the data hold, whether
        // it follows one list or many, and more than it follows where they hold more than one
        // element each: there is no bound to say, not even from the count of the lists.
        Counting::TheElements => Count::NotKnown,
        // The first dimension is the number of values, and one that is inferred is as many as the
        // data make it.
        Counting::Reshaped(_) => reshape_dimensions(method)
            .and_then(|dimensions| u64::try_from(*dimensions.first()?).ok())
            .map_or(Count::NotKnown, Count::Exactly),
        Counting::Binned => match (method.argument("bin_count"), method.argument("bins")) {
            (Some(Value::Integer(count)), _) => {
                u64::try_from(*count).map_or(Count::NotKnown, Count::Exactly)
            }
            (Some(_), _) | (None, Some(Value::Expression(_))) => Count::NotKnown,
            (None, Some(Value::List(edges))) => {
                Count::Exactly(edges.len().saturating_sub(1) as u64)
            }
            // Python's default where neither is given.
            (None, _) => Count::Exactly(10),
        },
        Counting::TheRowsLess(parameter) => {
            // Python drops one value where it is not told how many.
            let dropped = if method.argument(parameter).is_none() {
                Some(1)
            } else {
                natural(integer_literal(method, parameter))
            };
            match (held, dropped) {
                (Count::Exactly(count), Some(dropped)) => {
                    Count::Exactly(count.saturating_sub(dropped))
                }
                _ => at_most(None),
            }
        }
        // The count is `n` where `n` is an integer literal with no dtype or an integer dtype. It is
        // one where neither `n` nor a fraction is given. The walk says no count for these: a
        // fraction, a float, a string, a literal given another dtype, the table's length and an
        // aggregate. They are as many as those of the values it follows, which an empty one draws
        // none from with replacement: the count is `n` from a receiver of at least one value.
        Counting::Sampled => {
            if method.argument("fraction").is_some() {
                Count::NotKnown
            } else if method.argument("n").is_none() {
                Count::Exactly(1)
            } else {
                natural(sampled_integer(method)).map_or(Count::NotKnown, Count::Exactly)
            }
        }
        // Counted by what they are given, before this is asked.
        Counting::TheArgument(_)
        | Counting::TheArguments
        | Counting::Followed(_)
        | Counting::Extended(_) => Count::NotKnown,
    }
}

/// The result length of `method`. The tables can give a scalar where Polars broadcasts it to an
/// operand with one value per row. The method then has the result length of that operand. An
/// example is the count of nulls before a logarithm whose base is a column. An aggregation stays a
/// scalar.
pub(super) fn broadcast(
    method: &Call,
    arguments: &[(String, Operand)],
    result_length: ResultLength,
    in_group: bool,
) -> ResultLength {
    let entry = admitted_entry(method);
    // A window gives each row of its group the value it gives the group. Thus, a scalar over a
    // window is one value per row, unless the window explodes. A window that explodes gives one
    // value per group. With a partition, these are as many as the groups of the rows.
    if entry.id().as_str() == "Expr.over" && result_length == ResultLength::Scalar {
        let explodes = matches!(
            method.argument("mapping_strategy"),
            Some(Value::Choice(word)) if word == "explode"
        );
        // With no column to partition by, the table is one group, so the window gives a scalar.
        // With a partition, it gives one value per group, as many as the rows decide.
        let partitions = ["partition_by", "more_exprs"].iter().any(|name| {
            matches!(method.argument(name), Some(Value::List(items)) if !items.is_empty())
                || matches!(method.argument(name), Some(Value::Expression(_)))
        });
        // Where a group evaluates it, what is ordered is the rows of the group, which it explodes
        // to a list of them for each group.
        let ordered = in_group
            && arguments.iter().any(|(name, operand)| {
                name == "order_by" && operand.result_length == ResultLength::FrameLength
            });
        return if explodes && !partitions && !ordered {
            result_length
        } else {
            ResultLength::FrameLength
        };
    }
    // Polars broadcasts a scalar receiver to each value of an operand of many, whatever the
    // parameter is. This is a fact about the method. The catalogue holds it apart from how a
    // numeric literal without an explicit dtype adapts. What a replacement lists is a table of
    // values, which gives no more values than what it follows. A shift takes a scalar only. Neither
    // of these broadcasts.
    let given_many = arguments.iter().any(|(name, operand)| {
        operand.result_length == ResultLength::FrameLength
            && is_broadcast_by_its_dtype(entry, name, operand)
    });
    // An aggregate is a scalar of what it follows and what it is given, whatever they are. Thus, a
    // scalar beside the values of another operand gives the scalar that the aggregate of them
    // makes.
    if result_length == ResultLength::Scalar && given_many && !is_an_aggregation(method) {
        ResultLength::FrameLength
    } else {
        result_length
    }
}

/// Whether `entry` is given many values for a parameter that takes as many as another, or one,
/// where that other is a scalar. Examples are `new` beside a scalar `old` and a strict
/// replacement's `default` beside a scalar value. An expression that was not walked to its end has
/// no result length that can be counted on, and is not judged.
pub(super) fn gives_other_numbers_of_values(
    entry: &Entry,
    arguments: &[(String, Operand)],
    receiver: ResultLength,
) -> bool {
    let operand = |name: &str| {
        arguments
            .iter()
            .find(|(given, _)| given == name)
            .map(|(_, operand)| operand)
            .filter(|operand| operand.known && operand.reliable)
    };
    entry.parameters().iter().any(|parameter| {
        let gives_many = parameter.as_many_as().is_some()
            && operand(parameter.name())
                .is_some_and(|mine| mine.result_length == ResultLength::FrameLength);
        if !gives_many {
            return false;
        }
        match parameter.as_many_as() {
            Some(AsManyAs::TheReceiver) => receiver == ResultLength::Scalar,
            Some(AsManyAs::Parameter(other)) => {
                operand(other).is_some_and(|other| other.result_length == ResultLength::Scalar)
            }
            // Exactly as many is judged by [`differs_from_the_receiver_in_number`].
            Some(AsManyAs::ExactlyTheReceiver) | None => false,
        }
    })
}

/// The first parameter of `entry` that Polars reads as a scalar but is given something else. The
/// second part names what it was given: "an expression as long as the table" or "an expression
/// whose length depends on the data". For a parameter that must be a scalar, it can also be "a
/// value selected by a method such as `head` or `filter`". An expression that was not walked to its
/// end is not judged.
pub(super) fn given_other_than_a_scalar<'a>(
    entry: &'a Entry,
    arguments: &[(String, Operand)],
) -> Option<(&'a str, &'static str)> {
    entry.parameters().iter().find_map(|parameter| {
        let how = parameter.scalar_form()?;
        let operand = arguments
            .iter()
            .find(|(name, _)| name == parameter.name())
            .map(|(_, operand)| operand)
            .filter(|operand| operand.known && operand.reliable)?;
        let given = match operand.result_length {
            ResultLength::FrameLength => "an expression as long as the table",
            ResultLength::Counted => "an expression whose length depends on the data",
            ResultLength::Scalar
                if operand.taken.scalar && how == dageist_catalog::ScalarForm::Scalar =>
            {
                "a value selected by a method such as `head` or `filter`"
            }
            ResultLength::Scalar => return None,
        };
        Some((parameter.name(), given))
    })
}

/// Whether the call `entry` is given a count that is not as many, for a parameter that gives as
/// many as another, or one. A count is not the rows, and two fixed counts that differ are not the
/// same. A count of more than one value is not a scalar. [`gives_other_numbers_of_values`] judges a
/// scalar beside one value per row.
pub(super) fn replaces_by_another_count(
    entry: &Entry,
    arguments: &[(String, Operand)],
    receiver: (ResultLength, Count),
) -> bool {
    let operand = |name: &str| {
        arguments
            .iter()
            .find(|(given, _)| given == name)
            .map(|(_, operand)| operand)
            .filter(|operand| operand.known && operand.reliable)
            .map(|operand| (operand.result_length, operand.count))
    };
    entry.parameters().iter().any(|parameter| {
        let (Some(mine), Some(as_many)) = (operand(parameter.name()), parameter.as_many_as())
        else {
            return false;
        };
        let other = match as_many {
            AsManyAs::TheReceiver => Some(receiver),
            AsManyAs::Parameter(other) => operand(other),
            // Exactly as many is judged by [`differs_from_the_receiver_in_number`].
            AsManyAs::ExactlyTheReceiver => return false,
        };
        other.is_some_and(|other| {
            let apart = (mine.0 == ResultLength::Counted || other.0 == ResultLength::Counted)
                && broadcast_pair(mine, other).is_none();
            // Here Polars broadcasts in one direction. It broadcasts a scalar argument of this
            // parameter to the receiver or to the named parameter, whichever is the other side. It
            // does not broadcast a scalar on that side to the argument. Thus, a count of more than
            // one value is refused beside such a scalar.
            let more_than_one = mine.0 == ResultLength::Counted
                && other.0 == ResultLength::Scalar
                && mine.1.most().is_none_or(|most| most > 1);
            apart || more_than_one
        })
    })
}

/// Whether the call `entry` is given values that are not as many as the value it follows, for a
/// parameter that gives exactly as many. Such cases are a scalar on one side alone and a count of
/// values that is not the rows. Two counts that are not known to be the same are also such a case.
/// A rolling window's key is broadcast with the values it follows one by one, and is not broadcast
/// to them nor they to it.
pub(super) fn differs_from_the_receiver_in_number(
    entry: &Entry,
    arguments: &[(String, Operand)],
    receiver: (ResultLength, Count),
) -> bool {
    entry.parameters().iter().any(|parameter| {
        if parameter.as_many_as() != Some(AsManyAs::ExactlyTheReceiver) {
            return false;
        }
        let Some(mine) = arguments
            .iter()
            .find(|(given, _)| given == parameter.name())
            .map(|(_, operand)| operand)
            .filter(|operand| operand.known && operand.reliable)
            .map(|operand| (operand.result_length, operand.count))
        else {
            return false;
        };
        (mine.0 == ResultLength::Scalar) != (receiver.0 == ResultLength::Scalar)
            || broadcast_pair(mine, receiver).is_none()
    })
}

/// The expressions a call is given as its operands. The body of a list is no operand: it is
/// evaluated over the elements of each sub-list, and a reader that asks what a call reads of the
/// table asks [`reads_a_column_in_its_body`] beside them.
pub(super) fn operands(call: &Call) -> Vec<&Expression> {
    fn collect<'a>(value: &'a Value, found: &mut Vec<&'a Expression>) {
        match value {
            Value::Expression(expression) => found.push(expression),
            Value::List(items) => items.iter().for_each(|item| collect(item, found)),
            Value::Pairs(pairs) => pairs.iter().for_each(|(key, entry)| {
                collect(key, found);
                collect(entry, found);
            }),
            _ => {}
        }
    }
    let mut found = Vec::new();
    let entry = dageist_catalog::entry(call.entry_id());
    for given in call.arguments() {
        let is_a_body = entry
            .and_then(|entry| entry.parameter(given.parameter()))
            .is_some_and(|parameter| parameter.body() == Some(Body::ListElements));
        if !is_a_body {
            collect(given.value(), &mut found);
        }
    }
    found
}

/// Whether `call` is given a body of a list that reads a column of the table.
pub(super) fn reads_a_column_in_its_body(call: &Call) -> bool {
    body_of(call).is_some_and(reads_a_column_of_the_table)
}

/// The methods that give a scalar of what they follow, and the root functions `polars.corr`,
/// `polars.cov` and `polars.len`. A join's key may hold one of these alone and not beside a column.
/// Tests hold the methods to the tables in both directions. Each member gives a scalar there, and
/// each method that gives a scalar for every receiver is a member.
pub(in crate::document) const AGGREGATIONS: [&str; 45] = [
    "Expr.sum",
    "Expr.min",
    "Expr.max",
    "Expr.len",
    "Expr.first",
    "Expr.last",
    "Expr.has_nulls",
    "Expr.null_count",
    "Expr.n_unique",
    "Expr.count",
    "Expr.str.join",
    "Expr.mean",
    "Expr.median",
    "Expr.std",
    "Expr.var",
    "Expr.quantile",
    "Expr.product",
    "Expr.skew",
    "Expr.kurtosis",
    "Expr.entropy",
    "Expr.arg_max",
    "Expr.arg_min",
    "Expr.nan_max",
    "Expr.nan_min",
    "Expr.all",
    "Expr.any",
    "Expr.approx_n_unique",
    "Expr.approx_quantile",
    "Expr.bitwise_and",
    "Expr.bitwise_or",
    "Expr.bitwise_xor",
    "Expr.implode",
    "Expr.min_by",
    "Expr.max_by",
    "Expr.dot",
    "Expr.index_of",
    "Expr.is_empty",
    "Expr.is_sorted",
    "Expr.get",
    "Expr.item",
    "Expr.lower_bound",
    "Expr.upper_bound",
    // The root functions that give a scalar: of two expressions, and of the rows of the table.
    "polars.corr",
    "polars.cov",
    "polars.len",
];

/// Whether `call` holds a constraint, which compares a column with its value.
pub(super) fn holds_a_constraint(call: &Call) -> bool {
    matches!(call.argument("constraints"), Some(Value::Pairs(pairs)) if !pairs.is_empty())
}

/// What the values of a connected list are once they are gathered into one list: a list of their
/// dtype, which is a scalar. Where the dtype is not one a list of the tables covers, it is not
/// known.
pub(super) fn imploded(values: Operand) -> Operand {
    let listed = values
        .dtype
        .and_then(|class| Inner::of_class(class).map(Representative::List));
    Operand {
        dtype: listed,
        literal_without_dtype: None,
        adapts_as: None,
        dynamic: false,
        dynamic_in_supertype: false,
        gathered_dynamic: false,
        result_length: ResultLength::Scalar,
        scalar_at_schema_resolution: true,
        count: Count::NotKnown,
        known: values.known && listed.is_some(),
        reliable: values.reliable && listed.is_some(),
        zone: None,
        unit: None,
        width: None,
        decimal: None,
        fields: None,
        string: None,
        carried: None,
        ..values
    }
}

/// Whether the root of `expression` and its first `upto` methods are made of literals alone:
/// a literal, or a function of literals, that no aggregate, no count of values and no column is
/// part of.
pub(super) fn is_made_of_literals(expression: &Expression, upto: usize) -> bool {
    let methods = &expression.methods()[..upto.min(expression.methods().len())];
    let Root::Call(root) = expression.root() else {
        return false;
    };
    let of_literals = |call: &Call| {
        !reads_a_column_in_its_body(call)
            && operands(call)
                .into_iter()
                .all(|inside| is_made_of_literals(inside, inside.methods().len()))
    };
    (root.entry_id() == "polars.lit"
        || (takes_expressions(admitted_entry(root)) && of_literals(root)))
        && methods.iter().all(|method| {
            !is_an_aggregation(method)
                && !is_counting(method)
                // It gives a value for each row, which is no literal.
                && !is_rolling(method)
                && of_literals(method)
        })
}

/// Where Polars refuses values beside a literal in what a group by evaluates, as a method maps the
/// literal or replaces its values. The fields cover the values of the group, with the call alone in
/// `agg` or `having`, or as an operand. They also cover a scalar that an aggregate gave.
#[allow(clippy::struct_excessive_bools)]
struct Beside {
    rows_in_agg_alone: bool,
    rows_in_agg_beside: bool,
    rows_in_having_alone: bool,
    rows_in_having_beside: bool,
    one_in_agg: bool,
    one_in_having: bool,
    /// Whether Polars refuses the call where it ends, and does not refuse it where an aggregate
    /// takes a scalar of its result.
    unless_followed_by_an_aggregation: bool,
}

/// What Polars refuses of what a literal receiver of `entry` is given for `parameter`, as the grid
/// of the methods that are given values beside what they follow shows.
fn beside_a_literal(entry: &str, parameter: &str) -> Option<Beside> {
    match (entry, parameter) {
        // A method that maps a literal takes the values of a group beside it as a map of a scalar
        // beside many. This is so in `agg` and, beside another operand, in a `having`. It takes a
        // scalar that an aggregate gave in the same way, but in a `having` only.
        ("Expr.dt.replace", _) | ("Expr.str.splitn" | "Expr.str.split_exact", "by") => {
            Some(Beside {
                rows_in_agg_alone: true,
                rows_in_agg_beside: true,
                rows_in_having_alone: false,
                rows_in_having_beside: true,
                one_in_agg: false,
                one_in_having: true,
                unless_followed_by_an_aggregation: true,
            })
        }
        // What sorts a literal by the values of the group is as long as they are, not as it is,
        // where it stands alone and not where it stands beside another.
        ("Expr.sort_by", "by") => Some(Beside {
            rows_in_agg_alone: true,
            rows_in_agg_beside: false,
            rows_in_having_alone: false,
            rows_in_having_beside: false,
            one_in_agg: false,
            one_in_having: false,
            unless_followed_by_an_aggregation: true,
        }),
        // A replacement of a literal by one value per row is not yet implemented.
        ("Expr.replace" | "Expr.replace_strict", "old" | "new") => Some(Beside {
            rows_in_agg_alone: true,
            rows_in_agg_beside: true,
            rows_in_having_alone: true,
            rows_in_having_beside: true,
            one_in_agg: true,
            one_in_having: true,
            unless_followed_by_an_aggregation: false,
        }),
        // What fills a replaced literal takes a scalar of an aggregate in `having` as the others
        // do. In `agg`, it takes the values of the group too.
        ("Expr.replace_strict", "default")
        | ("Expr.str.replace" | "Expr.str.replace_all", "value") => Some(Beside {
            rows_in_agg_alone: true,
            rows_in_agg_beside: true,
            rows_in_having_alone: false,
            rows_in_having_beside: true,
            one_in_agg: true,
            one_in_having: true,
            unless_followed_by_an_aggregation: true,
        }),
        _ => None,
    }
}

/// The first parameter of `entry` that a literal receiver is given values beside, in what a group
/// by evaluates in `outer`, standing alone or not, which Polars refuses, with what it was given:
/// `the values of the group`, or `an aggregation`.
pub(super) fn given_values_beside_a_literal<'a>(
    entry: &Entry,
    arguments: &'a [(String, Operand)],
    outer: Outer,
    alone: bool,
    followed_by_an_aggregation: bool,
) -> Option<(&'a str, &'static str)> {
    arguments.iter().find_map(|(name, operand)| {
        let refused = beside_a_literal(entry.id().as_str(), name)?;
        if !operand.known
            || (refused.unless_followed_by_an_aggregation && followed_by_an_aggregation)
        {
            return None;
        }
        let having = outer == Outer::Having;
        let rows = match (having, alone) {
            (false, true) => refused.rows_in_agg_alone,
            (false, false) => refused.rows_in_agg_beside,
            (true, true) => refused.rows_in_having_alone,
            (true, false) => refused.rows_in_having_beside,
        };
        match operand.result_length {
            ResultLength::FrameLength | ResultLength::Counted if rows => {
                Some((name.as_str(), "the values of the group"))
            }
            ResultLength::Scalar
                if !operand.literal
                    && ((refused.one_in_having && having) || (refused.one_in_agg && !having)) =>
            {
                Some((name.as_str(), "an aggregation"))
            }
            _ => None,
        }
    })
}

pub(super) fn is_an_aggregation(call: &Call) -> bool {
    AGGREGATIONS.contains(&call.entry_id()) || is_a_value_of_named_columns(call)
}

/// Whether the call takes some of the values it follows, so that the data and the arguments say how
/// many it gives. These are `head`, `filter`, `unique` and the rest that the catalogue says count.
/// They are also the calls that drop nulls or NaNs, whose count the data decide. A key refuses such
/// a call where the walk cannot ask it. Such a call is not elementwise, whatever it follows.
pub(super) fn is_counting(call: &Call) -> bool {
    if matches!(call.entry_id(), "Expr.drop_nulls" | "Expr.drop_nans") {
        return true;
    }
    let entry = admitted_entry(call);
    let (words, _) = option_words(call, entry);
    let words: Vec<(&str, &str)> = words
        .iter()
        .map(|(name, word)| (name.as_str(), word.as_str()))
        .collect();
    Counting::of(entry, &words).is_some()
}

/// Whether what stands after `method` is a scalar, where `scalar` says it of what stands before
/// and `keeps` says whether a method keeps a scalar that it follows. An aggregation gives a scalar
/// of whatever it follows.
fn is_scalar_after(scalar: bool, method: &Call, keeps: &impl Fn(&Call) -> bool) -> bool {
    is_an_aggregation(method) || scalar && keeps(method)
}

/// Whether the root function `root` gives a scalar, where `keeps` says whether it keeps the scalars
/// that it is given: a condition and a function that takes expressions are scalars where it does.
/// A range or a repeat, which is a count of values, is none, and an aggregation, as a correlation,
/// is one whatever it is given.
fn is_a_scalar_function(root: &Call, keeps: &impl Fn(&Call) -> bool) -> bool {
    if root.entry_id() == "polars.when" {
        return keeps(root);
    }
    let entry = admitted_entry(root);
    Counting::of(entry, &[]) != Some(Counting::TheArguments)
        && (is_an_aggregation(root) || takes_expressions(entry) && keeps(root))
}

/// Whether the first `upto` methods of `expression` give a scalar and no call beside them does not,
/// as execution finds it. This is so where an aggregate among them has only scalar results after
/// it. With `literals`, it is also so where the root is made of literals. It is also so for a
/// condition whose parts are scalars. [`is_scalar_at_schema_resolution_after`] asks what schema
/// resolution finds, which differs.
pub(super) fn wholly_scalar(expression: &Expression, upto: usize, literals: bool) -> bool {
    let methods = &expression.methods()[..upto.min(expression.methods().len())];
    let scalar = |call: &Call| {
        // What a replacement lists is a table of values, which gives no more values than what it
        // follows, and its default is as many as that or one. A call that takes some of the values
        // of what it follows is not elementwise. Thus, it gives no scalar, even of a literal.
        !is_counting(call)
            // It gives a value for each row, even of a scalar.
            && !is_rolling(call)
            // A body that reads a column gives a value for each row, even of a scalar.
            && !reads_a_column_in_its_body(call)
            && (is_a_replacement(call)
            // An interval with a null bound that has no dtype is folded whole into a null, and
            // what its other bound reads is not broadcast.
            || (call.entry_id() == "Expr.is_between"
                && operands(call).into_iter().any(is_a_null_literal_without_dtype))
            || operands(call)
                .into_iter()
                .all(|inside| wholly_scalar(inside, inside.methods().len(), true)))
    };
    let root = match expression.root() {
        Root::Call(root) if root.entry_id() == "polars.lit" => literals,
        Root::Call(root) => is_a_scalar_function(root, &scalar),
        Root::Input(_) | Root::Hole => false,
    };
    methods
        .iter()
        .fold(root, |held, method| is_scalar_after(held, method, &scalar))
}

/// Whether schema resolution of Polars takes `root`, the root of an expression, for a scalar,
/// where `operands` are the expressions that it is given and does not leave out.
pub(super) fn is_a_scalar_root_at_schema_resolution(
    root: &Call,
    operands: &[(String, Operand)],
) -> bool {
    match root.entry_id() {
        "polars.lit" => true,
        // The indices that sort the values of expressions are one for each row.
        "polars.arg_sort_by" => false,
        _ => is_a_scalar_function(root, &|call| {
            keeps_a_scalar_at_schema_resolution(call, operands)
        }),
    }
}

/// Whether schema resolution of Polars takes what stands after `method` for a scalar, where
/// `scalar` says it of what stands before, and `operands` are the expressions that the method is
/// given and does not leave out. It decides the dtype of what `Expr.rolling` gives, and execution
/// can differ from it.
pub(super) fn is_scalar_at_schema_resolution_after(
    scalar: bool,
    method: &Call,
    operands: &[(String, Operand)],
) -> bool {
    is_scalar_after(scalar, method, &|call| {
        keeps_a_scalar_at_schema_resolution(call, operands)
    })
}

/// Whether what `call` gives is a scalar at schema resolution, where the value that it follows is
/// one or, as the root of an expression, where its arguments are: it takes and makes no count of
/// values, it is no window, and each of `operands` is a scalar, among them one for each comparison
/// of a constraint. Polars reads no height of what a replacement looks up and replaces it with.
fn keeps_a_scalar_at_schema_resolution(call: &Call, operands: &[(String, Operand)]) -> bool {
    !is_counting(call)
        && !is_rolling(call)
        && call.entry_id() != "Expr.over"
        && operands.iter().all(|(parameter, operand)| {
            operand.scalar_at_schema_resolution
                || is_a_replacement(call) && matches!(parameter.as_str(), "old" | "new")
        })
}

/// Whether `entry` is a root function that takes expressions, as the ones
/// that make a date, a `Datetime` or a `Duration` do: it gives as many values as its widest
/// argument.
pub(super) fn takes_expressions(entry: &Entry) -> bool {
    entry.applies() == Applies::Function
        && entry
            .parameters()
            .iter()
            .any(|parameter| matches!(parameter.kind(), Kind::Expression(_)))
}
