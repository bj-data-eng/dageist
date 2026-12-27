//! Edits of the arguments of a call: setting one, taking one away, adding an
//! option, and the items, entries and tests of the lists and pairs they hold.
//!
//! The `Location` of an argument is the way from its step: the parameter, then an
//! item of a list, or the key or value of an entry of pairs, then the root or
//! a method of an expression, and the parameter of that call, as far as it
//! goes.

use dageist_catalog::Shape;
use dageist_catalog::call::one_boolean_applies_to_every_key;
use dageist_engine_contract::BuildError;

use super::super::defaults::{key_count, key_offset};
use super::super::error::{Cause, Location, Segment};
use super::super::model::{Document, admitted_entry};
use super::error::{EditError, EditProblem, Thing, Wanted};
use super::path::{Fault, Leaf, with_named_argument, with_named_argument_alone};
use super::starting::{default_value, option_start, started_predicate};
use dageist_engine_contract::{Call, Value};

/// What a list, or pairs, is changed by.
enum Change {
    Insert { at: usize, item: Value },
    Remove { at: usize },
    Move { at: usize, to: usize },
}

impl Document {
    /// The document with the argument at `location` set to `value`, in place of
    /// what was there.
    ///
    /// The `Location` ends at a parameter, which is given `value` if it was not
    /// given, or at an item of a list, or at the key or the value of an entry
    /// of pairs, which are replaced. Setting an option, a list of columns, a
    /// literal or a condition is setting the argument of its parameter, or of
    /// an item of it.
    ///
    /// Where this changes how many keys a call has, as setting the list `by` of a
    /// sort does, a parameter that holds a value for each key, as `descending`
    /// does, keeps one for each: a new key holds the default, those of keys that
    /// are gone go, and one value shared by every key stays. So do
    /// [`clear_argument`](Self::clear_argument) and [`add_option`](Self::add_option).
    /// A list of values that has another number of values than there are keys is
    /// not made right: the stretch of the keys that changed is taken as far as the
    /// list goes, and the values beyond it stay, strays included.
    ///
    /// # Errors
    ///
    /// When the `Location` names no step or no part of it, or the model refuses the
    /// call made with `value`: it has the wrong type for the parameter, the
    /// parameter is not one of the call's entry, a float is not finite.
    pub fn set_argument(&self, location: &Location, value: Value) -> Result<Self, EditError> {
        let (parent, last) = split(location)?;
        let walk = parent.path().len();
        match &last {
            Segment::Parameter(name) => self.edited_at(
                location,
                walk,
                &Leaf::Call(&|call| with_named_argument(call, name, Some(value.clone()))),
            ),
            Segment::Item(at) => self.edited_at(
                location,
                walk,
                &Leaf::Value(&|list| match list {
                    Value::List(items) => {
                        let mut items = items.clone();
                        let slot = items
                            .get_mut(*at)
                            .ok_or_else(|| Fault::beyond(1, EditProblem::Absent))?;
                        *slot = value.clone();
                        Ok(Value::List(items))
                    }
                    other => Err(does_not_fit(other)),
                }),
            ),
            Segment::Key(at) | Segment::Value(at) => {
                let key = matches!(last, Segment::Key(_));
                self.edited_at(
                    location,
                    walk,
                    &Leaf::Value(&|pairs| match pairs {
                        Value::Pairs(entries) => {
                            let mut entries = entries.clone();
                            let (first, second) = entries
                                .get_mut(*at)
                                .ok_or_else(|| Fault::beyond(1, EditProblem::Absent))?;
                            *(if key { first } else { second }) = value.clone();
                            Ok(Value::Pairs(entries))
                        }
                        other => Err(does_not_fit(other)),
                    }),
                )
            }
            Segment::Start | Segment::Root | Segment::Method(_) => Err(wrong_location(
                location,
                Wanted::Argument,
                Thing::of_segment(&last),
            )),
        }
    }

    /// The document with the argument at `location` taken away, so that the
    /// parameter holds its default again. The `Location` ends at the parameter.
    ///
    /// # Errors
    ///
    /// When the `Location` names no step, no part of it, or a parameter that is not
    /// given.
    pub fn clear_argument(&self, location: &Location) -> Result<Self, EditError> {
        let (parent, last) = split(location)?;
        let Segment::Parameter(name) = last else {
            return Err(wrong_location(
                location,
                Wanted::Parameter,
                Thing::of_segment(&last),
            ));
        };
        self.edited_at(
            location,
            parent.path().len(),
            &Leaf::Call(&|call| {
                if call.argument(&name).is_none() {
                    return Err(Fault::beyond(1, EditProblem::Absent));
                }
                with_named_argument(call, &name, None)
            }),
        )
    }

    /// The document with the option `parameter` of the call at `call` added,
    /// set to its initial value: the catalogue's first value for it, which
    /// for a Boolean or a choice is the word that differs from its default and
    /// that Polars allows beside the options already set, and for a list a
    /// list of one that is still to be given, or the whole default of a list of
    /// Booleans. An option that is already given
    /// stays as it is. The call is the step itself, or the root or a method
    /// of an expression.
    ///
    /// # Errors
    ///
    /// When the `Location` names no call, `parameter` is not one of its entry's,
    /// Polars refuses every word the option could be set to, or its initial
    /// value is no value a document holds, as a string still to be entered is
    /// ([`EditProblem::NeedsValue`]): give such an option its value with
    /// [`set_argument`](Self::set_argument).
    pub fn add_option(&self, call: &Location, parameter: &str) -> Result<Self, EditError> {
        self.edited_at(
            call,
            call.path().len(),
            &Leaf::Call(&|held| {
                if held.argument(parameter).is_some() {
                    return Ok(held.clone());
                }
                let Some(found) = admitted_entry(held)
                    .parameters()
                    .iter()
                    .find(|known| known.name() == parameter)
                else {
                    return Err(unknown_parameter(parameter));
                };
                with_named_argument(held, parameter, Some(option_start(held, found)?))
            }),
        )
    }

    /// The document with the value of `parameter` for the `item`th item of
    /// the parameter it follows set to `value`, for a parameter that holds one
    /// value for each item of another, as a sort's `descending` does for each
    /// key. The call is the step itself, or the root or a method of an
    /// expression.
    ///
    /// The values of the other items stay as they were: those the parameter
    /// holds, or the one value it holds for every item, or its default. Where
    /// the parameter held another number of values than there are items, the
    /// others are made as many.
    ///
    /// # Errors
    ///
    /// When the `Location` names no call, `parameter` is not one of its entry's or
    /// does not hold a value for each item, `item` is not one of the items,
    /// the parameter has no default to fill the others with, or the model
    /// refuses `value`.
    pub fn set_for_item(
        &self,
        call: &Location,
        parameter: &str,
        item: usize,
        value: Value,
    ) -> Result<Self, EditError> {
        self.edited_at(
            call,
            call.path().len(),
            &Leaf::Call(&|held| set_for_item(held, parameter, item, &value)),
        )
    }

    /// The document with `item` put into the list at `list`, so that it is the
    /// `at`th item, counted from zero, and the items from there on follow it.
    /// `at` is the number of items to add it at the end.
    ///
    /// A parameter that holds one value for each item of the list, as a sort's
    /// `descending` does for each key, is given its default for the new item,
    /// where it holds a list.
    ///
    /// # Errors
    ///
    /// When the `Location` names no list, `at` is out of bounds, or the model
    /// refuses the item: it has the wrong type.
    pub fn insert_item(&self, list: &Location, at: usize, item: Value) -> Result<Self, EditError> {
        self.change_list(list, list, &Change::Insert { at, item })
    }

    /// The document without the item at `item`, whose `Location` ends at the item.
    /// A parameter that holds one value for each item of the list, as a sort's
    /// `descending` does for each key, loses the value for it, where it holds a
    /// list.
    ///
    /// # Errors
    ///
    /// When the `Location` names no item.
    pub fn remove_item(&self, item: &Location) -> Result<Self, EditError> {
        let (list, last) = split(item)?;
        let Segment::Item(at) = last else {
            return Err(wrong_location(item, Wanted::Item, Thing::of_segment(&last)));
        };
        self.change_list(item, &list, &Change::Remove { at })
    }

    /// The document with the item at `item` moved to the position `to` among the
    /// items of its list, and the items between moved over by one. A parameter
    /// that holds one value for each item of the list, as a sort's `descending`
    /// does for each key, moves the value of the item with it, where it holds a
    /// list.
    ///
    /// # Errors
    ///
    /// When the `Location` names no item, or `to` is not the position of an item.
    pub fn move_item(&self, item: &Location, to: usize) -> Result<Self, EditError> {
        let (list, last) = split(item)?;
        let Segment::Item(at) = last else {
            return Err(wrong_location(item, Wanted::Item, Thing::of_segment(&last)));
        };
        self.change_list(item, &list, &Change::Move { at, to })
    }

    /// The document with a new test put into the list of conditions at `list`,
    /// as the `at`th item: a comparison of a column and a value, each still to be
    /// given, as a new filter is added with. Which comparison it is added as is the
    /// catalogue's to say.
    ///
    /// # Errors
    ///
    /// As [`insert_item`](Self::insert_item).
    pub fn insert_predicate(&self, list: &Location, at: usize) -> Result<Self, EditError> {
        let test = started_predicate().map_err(|fault| fault.at(list))?;
        self.insert_item(list, at, test)
    }

    /// The document with an entry put into the pairs at `pairs`, as the `at`th
    /// entry, counted from zero, with the key and value given.
    ///
    /// # Errors
    ///
    /// When the `Location` names no pairs, `at` is out of bounds, or the model
    /// refuses the entry: a side has the wrong type.
    pub fn insert_pair(
        &self,
        pairs: &Location,
        at: usize,
        key: Value,
        value: Value,
    ) -> Result<Self, EditError> {
        self.edited_at(
            pairs,
            pairs.path().len(),
            &Leaf::Value(&|held| match held {
                Value::Pairs(entries) => {
                    if at > entries.len() {
                        return Err(Fault::here(EditProblem::OutOfBounds {
                            index: at,
                            length: entries.len(),
                        }));
                    }
                    let mut entries = entries.clone();
                    entries.insert(at, (key.clone(), value.clone()));
                    Ok(Value::Pairs(entries))
                }
                other => Err(wrong_found(Wanted::Pairs, other)),
            }),
        )
    }

    /// The document without the entry of pairs whose key or value is at
    /// `entry`: the `Location` ends at either.
    ///
    /// # Errors
    ///
    /// When the `Location` names no entry.
    pub fn remove_pair(&self, entry: &Location) -> Result<Self, EditError> {
        let (pairs, last) = split(entry)?;
        let (Segment::Key(at) | Segment::Value(at)) = last else {
            return Err(wrong_location(
                entry,
                Wanted::PairPart,
                Thing::of_segment(&last),
            ));
        };
        self.edited_at(
            entry,
            pairs.path().len(),
            &Leaf::Value(&|held| match held {
                Value::Pairs(entries) => {
                    if at >= entries.len() {
                        return Err(Fault::beyond(1, EditProblem::Absent));
                    }
                    let mut entries = entries.clone();
                    entries.remove(at);
                    Ok(Value::Pairs(entries))
                }
                other => Err(does_not_fit(other)),
            }),
        )
    }

    /// The document with the entry of pairs whose key or value is at `entry`
    /// moved to the position `to` among the entries, and the entries between
    /// moved over by one.
    ///
    /// # Errors
    ///
    /// When the `Location` names no entry, or `to` is not the position of an entry.
    pub fn move_pair(&self, entry: &Location, to: usize) -> Result<Self, EditError> {
        let (pairs, last) = split(entry)?;
        let (Segment::Key(at) | Segment::Value(at)) = last else {
            return Err(wrong_location(
                entry,
                Wanted::PairPart,
                Thing::of_segment(&last),
            ));
        };
        self.edited_at(
            entry,
            pairs.path().len(),
            &Leaf::Value(&|held| match held {
                Value::Pairs(entries) => {
                    if at >= entries.len() {
                        return Err(Fault::beyond(1, EditProblem::Absent));
                    }
                    if to >= entries.len() {
                        return Err(Fault::here(EditProblem::OutOfBounds {
                            index: to,
                            length: entries.len(),
                        }));
                    }
                    let mut entries = entries.clone();
                    let moved = entries.remove(at);
                    entries.insert(to, moved);
                    Ok(Value::Pairs(entries))
                }
                other => Err(does_not_fit(other)),
            }),
        )
    }

    /// Makes `change` to the list at `list`, as an edit at `location`. A list
    /// that is the argument of a parameter is changed with the call that holds
    /// it, so that what it keeps in step goes with it.
    fn change_list(
        &self,
        location: &Location,
        list: &Location,
        change: &Change,
    ) -> Result<Self, EditError> {
        let (parent, last) = split(list)?;
        let Segment::Parameter(name) = last else {
            return self.edited_at(
                location,
                list.path().len(),
                &Leaf::Value(&|held| changed(held, change)),
            );
        };
        // The way to the call that holds the parameter is one segment shorter than the list's,
        // so what goes wrong in the list is one segment further than the call.
        self.edited_at(
            location,
            parent.path().len(),
            &Leaf::Call(&|call| {
                let held = call
                    .argument(&name)
                    .ok_or_else(|| Fault::beyond(1, EditProblem::Absent))?;
                let items = changed(held, change).map_err(|fault| fault.shifted(1))?;
                let mut made = with_named_argument_alone(call, &name, Some(items))?;
                let entry = admitted_entry(call);
                for follower in entry.parameters() {
                    // The values go with the keys: those of the list, and, for the list that
                    // holds the first keys, the ones that follow.
                    let Shape::PerItem(of) = follower.shape() else {
                        continue;
                    };
                    let Some(offset) = key_offset(call, entry, of, &name) else {
                        continue;
                    };
                    if one_boolean_applies_to_every_key(call, entry, follower) {
                        continue;
                    }
                    let Some(Value::List(values)) = made.argument(follower.name()) else {
                        continue;
                    };
                    let mut values = values.clone();
                    match change {
                        Change::Insert { at, .. } => {
                            if let Some(default) = default_value(follower)
                                && offset + *at <= values.len()
                            {
                                values.insert(offset + *at, default);
                            }
                        }
                        Change::Remove { at } => {
                            if offset + *at < values.len() {
                                values.remove(offset + *at);
                            }
                        }
                        Change::Move { at, to } => {
                            if offset + *at < values.len() && offset + *to < values.len() {
                                let moved = values.remove(offset + *at);
                                values.insert(offset + *to, moved);
                            }
                        }
                    }
                    made = with_named_argument_alone(
                        &made,
                        follower.name(),
                        Some(Value::List(values)),
                    )?;
                }
                Ok(made)
            }),
        )
    }
}

/// The list `held` with `change` made to it.
fn changed(held: &Value, change: &Change) -> Result<Value, Fault> {
    let Value::List(items) = held else {
        return Err(wrong_found(Wanted::List, held));
    };
    let mut items = items.clone();
    match change {
        Change::Insert { at, item } => {
            if *at > items.len() {
                return Err(Fault::here(EditProblem::OutOfBounds {
                    index: *at,
                    length: items.len(),
                }));
            }
            items.insert(*at, item.clone());
        }
        Change::Remove { at } => {
            if *at >= items.len() {
                return Err(Fault::beyond(1, EditProblem::Absent));
            }
            items.remove(*at);
        }
        Change::Move { at, to } => {
            if *at >= items.len() {
                return Err(Fault::beyond(1, EditProblem::Absent));
            }
            if *to >= items.len() {
                return Err(Fault::here(EditProblem::OutOfBounds {
                    index: *to,
                    length: items.len(),
                }));
            }
            let moved = items.remove(*at);
            items.insert(*to, moved);
        }
    }
    Ok(Value::List(items))
}

/// `call` with the value of `parameter` for its `item`th item set.
fn set_for_item(call: &Call, parameter: &str, item: usize, value: &Value) -> Result<Call, Fault> {
    let entry = admitted_entry(call);
    let Some(found) = entry
        .parameters()
        .iter()
        .find(|known| known.name() == parameter)
    else {
        return Err(unknown_parameter(parameter));
    };
    let Shape::PerItem(of) = found.shape() else {
        return Err(at_parameter(parameter, EditProblem::NotPerItem));
    };
    let items = key_count(call, entry, of);
    if item >= items {
        return Err(at_parameter(
            parameter,
            EditProblem::OutOfBounds {
                index: item,
                length: items,
            },
        ));
    }
    // An item that the parameter has no value of its own for holds the one it is shared, or else
    // the parameter's default.
    let default = default_value(found);
    let no_default = || at_parameter(parameter, EditProblem::NoDefault);
    let mut values = match call.argument(parameter) {
        Some(Value::List(held)) if one_boolean_applies_to_every_key(call, entry, found) => {
            held.iter().cycle().take(items).cloned().collect()
        }
        Some(Value::List(held)) => held.clone(),
        Some(one) => vec![one.clone(); items],
        None => vec![default.clone().ok_or_else(no_default)?; items],
    };
    values.truncate(items);
    if values.len() < items {
        values.resize(items, default.ok_or_else(no_default)?);
    }
    if let Some(slot) = values.get_mut(item) {
        *slot = value.clone();
    }
    with_named_argument(call, parameter, Some(Value::List(values)))
}

/// The `Location` without its last segment, and the last segment.
pub(super) fn split(location: &Location) -> Result<(Location, Segment), EditError> {
    let Some((last, before)) = location.path().split_last() else {
        return Err(wrong_location(location, Wanted::PartOfStep, Thing::Step));
    };
    let mut parent = Location::of_step(
        location.step_index().unwrap_or_default(),
        location.step_id().cloned(),
    );
    for segment in before {
        parent = parent.then(segment.clone());
    }
    Ok((parent, last.clone()))
}

pub(super) fn wrong_location(location: &Location, needs: Wanted, found: Thing) -> EditError {
    EditError::new(
        location.clone(),
        EditProblem::WrongLocation { needs, found },
    )
}

fn wrong_found(needs: Wanted, found: &Value) -> Fault {
    Fault::here(EditProblem::WrongLocation {
        needs,
        found: Thing::of_value(found),
    })
}

fn does_not_fit(found: &Value) -> Fault {
    Fault::beyond(
        1,
        EditProblem::DoesNotFit {
            found: Thing::of_value(found),
        },
    )
}

/// A fault at the argument of `parameter` of the call the edit has come to.
fn at_parameter(parameter: &str, problem: EditProblem) -> Fault {
    Fault::inside(vec![Segment::Parameter(parameter.to_owned())], problem)
}

pub(super) fn unknown_parameter(parameter: &str) -> Fault {
    Fault::inside(
        vec![Segment::Parameter(parameter.to_owned())],
        EditProblem::Refused(Cause::Arguments(BuildError::UnknownParameter {
            parameter: parameter.to_owned(),
        })),
    )
}
