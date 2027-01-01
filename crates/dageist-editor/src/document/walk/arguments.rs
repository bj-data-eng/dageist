//! Walking the arguments of a call, and what the tables are told of them.

use super::counts::imploded;
use super::literals::{list_literal_of, literal_class};
use super::output_names::Reading;
use super::selection::{Against, Picked, is_a_value_of_named_columns, picked, picks_no_column};
use super::time::made_dtype;
use super::{BodyScope, ElementScope, Operand, Walker};
use crate::document::model::admitted_entry;
use dageist_catalog::allowed::{
    ContextPosition, Nested, Outer, Representative, ResultLength, rule_refusal_because,
};
use dageist_catalog::call::{
    fill_given_refused, per_key_booleans_refused, reinterpret_given_refused,
    reshape_dimensions_refused, sample_given_refused, unique_keys_refused,
};
use dageist_catalog::{Body, Entry, Kind, Parameter};
use dageist_engine_contract::{
    Call, Dtype, EngineError, InputLiteral, Root, Schema, Segment, Value,
};
use std::borrow::Cow;

/// The word of a Boolean or a choice, as the option table writes it.
fn option_word(value: &Value) -> Option<String> {
    match value {
        Value::Boolean(Some(true)) => Some("true".to_owned()),
        Value::Boolean(Some(false)) => Some("false".to_owned()),
        Value::Boolean(None) => Some("unset".to_owned()),
        Value::Choice(word) => Some(word.clone()),
        _ => None,
    }
}

/// The options `call` was given, each by the parameter and its word as the option table writes
/// it: a Boolean, a choice, and a dtype, which the table writes as the name of its class, such as
/// `Int64`. A dtype that is none of the classes has no word, and is reported apart: what the
/// call gives depends on it, and the tables do not cover it.
pub(super) fn option_words(call: &Call, entry: &Entry) -> (Vec<(String, String)>, bool) {
    let mut unknown = false;
    let mut words = Vec::new();
    for given in call.arguments() {
        let Some(parameter) = entry
            .parameters()
            .iter()
            .find(|parameter| parameter.name() == given.parameter())
        else {
            continue;
        };
        let word = match (parameter.kind(), given.value()) {
            (Kind::Boolean | Kind::Choice(_), value) => option_word(value),
            (Kind::Dtype, Value::Dtype(dtype)) => {
                let class = Representative::of(dtype.as_dtype());
                unknown |= class.is_none();
                class.map(|class| class.name().to_owned())
            }
            _ => None,
        };
        words.extend(word.map(|word| (given.parameter().to_owned(), word)));
    }
    (words, unknown)
}

impl Walker<'_> {
    /// The options a step was given, asked of the option table. The options of
    /// a method are asked of [`allowed::offer`], with the call.
    pub(super) fn step_options(&mut self, step: &Call) {
        let entry = admitted_entry(step);
        let (chosen, _) = option_words(step, entry);
        let chosen: Vec<(&str, &str)> = chosen
            .iter()
            .map(|(name, word)| (name.as_str(), word.as_str()))
            .collect();
        if let Err(refusal) = dageist_catalog::allowed::options(entry, &chosen) {
            self.refuse(&refusal, false);
        }
    }

    pub(super) fn is_input_list(&self, name: &str) -> bool {
        matches!(self.inputs.literal(name), Some(InputLiteral::List(_)))
    }

    /// Whether `value` is, or holds, an expression whose root is a connected list.
    fn root_is_a_list(&self, value: &Value) -> bool {
        match value {
            Value::Expression(expression) => {
                matches!(expression.root(), Root::Input(name) if self.is_input_list(name))
            }
            Value::List(items) => items.iter().any(|item| self.root_is_a_list(item)),
            _ => false,
        }
    }

    /// Whether `call` is given, as an argument that gives a count of values, an expression from a
    /// connected list.
    pub(super) fn is_given_a_list(&self, call: &Call, arguments: &[(String, Operand)]) -> bool {
        arguments.iter().any(|(name, operand)| {
            operand.result_length == ResultLength::Counted
                && call
                    .argument(name)
                    .is_some_and(|value| self.root_is_a_list(value))
        })
    }

    /// Walks the arguments of `call`, and gives what each expression it holds
    /// has, by the parameter that holds it. `values_end` says whether the values
    /// of a condition that `call` is a method of end the predicate: the condition
    /// is all the expression is.
    ///
    /// `scope` is the scope of the bodies that `call` holds: that of the elements of what it
    /// follows, or of the fields of the struct it follows.
    pub(super) fn arguments(
        &mut self,
        call: &Call,
        values_end: bool,
        scope: Option<&BodyScope>,
    ) -> Result<Vec<(String, Operand)>, EngineError> {
        let entry = call.entry_id();
        let mut found = Vec::new();
        // The Booleans given for each key are refused as Python refuses them, before Polars is
        // asked.
        let per_key_booleans_refused = per_key_booleans_refused(call, admitted_entry(call))
            .or_else(|| unique_keys_refused(call, admitted_entry(call)))
            .or_else(|| {
                fill_given_refused(call, admitted_entry(call))
                    .and_then(|(parameter, rule, said)| Some((parameter?, rule, said)))
            })
            .or_else(|| {
                reinterpret_given_refused(call, admitted_entry(call))
                    .and_then(|(parameter, rule, said)| Some((parameter?, rule, said)))
            })
            .or_else(|| {
                sample_given_refused(call, admitted_entry(call))
                    .and_then(|(parameter, rule, said)| Some((parameter?, rule, said)))
            })
            .or_else(|| reshape_dimensions_refused(call));
        // What `fill_null` and `reinterpret` are given is refused as Python refuses it, at the
        // argument it names or, where they are given no argument, at the call.
        if let Some((None, rule, said)) = fill_given_refused(call, admitted_entry(call))
            .or_else(|| reinterpret_given_refused(call, admitted_entry(call)))
        {
            self.refuse(&rule_refusal_because(rule, &said), false);
        }
        let none_was_left_out = self.none_is_left_out;
        self.none_is_left_out = none_was_left_out || super::expressions::leaves_none_out(call);
        for given in call.arguments() {
            self.path
                .push(Segment::Parameter(given.parameter().to_owned()));
            if let Some((parameter, rule, said)) = &per_key_booleans_refused
                && *parameter == given.parameter()
            {
                self.refuse(&rule_refusal_because(*rule, said), false);
            }
            let context_position = ContextPosition::of_parameter(entry, given.parameter());
            self.context_positions.extend(context_position);
            // A body is walked in a scope of its own, and the scope around it is saved.
            let body = admitted_entry(call)
                .parameter(given.parameter())
                .and_then(Parameter::body);
            let outside = body.map(|body| {
                self.enter(match body {
                    Body::GroupValues => {
                        Some(BodyScope::Elements(self.scope_of_a_pivot_aggregate()))
                    }
                    Body::ListElements
                    | Body::ArrayElements
                    | Body::PrefixElements
                    | Body::StructFields => scope.cloned(),
                })
            });
            // What surrounds the call is no part of a body over the elements: it is no window of
            // the table, and its context is its own.
            let (window, rolling) = (self.in_a_window, self.receiver_of_rolling);
            if body.is_some_and(Body::is_over_elements) {
                self.in_a_window = false;
                self.receiver_of_rolling = None;
            }
            // What an expression held here ends: a filter's predicate does, and
            // a value of a condition does when the condition does.
            let ends = match context_position {
                Some(ContextPosition::Outer(Outer::Filter | Outer::Having)) => true,
                Some(ContextPosition::Nested(Nested::ConditionValue)) => values_end,
                _ => false,
            };
            self.value(
                given.value(),
                given.parameter(),
                context_position.is_some().then_some(ends),
                &mut found,
            )?;
            // A connected list given to `is_in` is looked up as one list of its values, which is
            // how the run builds it, and not as a collection of their dtype.
            if entry == "Expr.is_in"
                && given.parameter() == "other"
                && matches!(
                    given.value(),
                    Value::Expression(expression)
                        if expression.methods().is_empty()
                            && matches!(
                                expression.root(),
                                Root::Input(name) if self.is_input_list(name)
                            )
                )
                && let Some((_, operand)) = found.last_mut()
            {
                *operand = imploded(*operand);
            }
            // `on` is the keys of both tables: Polars evaluates it against the other
            // one as well, so what the tables say of it there is asked too. Its
            // expressions are the left's first, at the same `Location`s.
            if context_position == Some(ContextPosition::Outer(Outer::JoinLeft))
                && given.parameter() == "on"
            {
                self.context_positions.pop();
                self.context_positions
                    .push(ContextPosition::Outer(Outer::JoinRight));
                let mut of_other = Vec::new();
                self.value(given.value(), given.parameter(), Some(false), &mut of_other)?;
                self.ons_of_other = of_other.iter().map(|(_, operand)| *operand).collect();
                self.on_of_other = of_other.pop().map(|(_, operand)| operand);
            }
            if context_position.is_some() {
                self.context_positions.pop();
            }
            if let Some(outside) = outside {
                self.leave(outside);
                (self.in_a_window, self.receiver_of_rolling) = (window, rolling);
            }
            self.path.pop();
        }
        self.none_is_left_out = none_was_left_out;
        self.record_a_constraint_without_dtype(call);
        // The expressions are met in the order the entry declares its parameters, as Python's call
        // takes them, whatever order the document writes the arguments in.
        let declared = admitted_entry(call).parameters();
        found.sort_by_key(|(name, _)| {
            declared
                .iter()
                .position(|parameter| parameter.name() == name)
                .unwrap_or(declared.len())
        });
        Ok(found)
    }

    pub(super) fn value(
        &mut self,
        value: &Value,
        parameter: &str,
        held: Option<bool>,
        found: &mut Vec<(String, Operand)>,
    ) -> Result<(), EngineError> {
        match value {
            Value::Expression(expression) => {
                let operand = self.expression(expression, held)?;
                found.push((parameter.to_owned(), operand));
            }
            Value::List(items) => {
                for (at, item) in items.iter().enumerate() {
                    self.path.push(Segment::Item(at));
                    self.value(item, parameter, held, found)?;
                    self.path.pop();
                }
            }
            Value::Pairs(pairs) => {
                for (at, (key, entry)) in pairs.iter().enumerate() {
                    self.path.push(Segment::Key(at));
                    self.value(key, parameter, held, found)?;
                    self.path.pop();
                    // The name the pair gives what it holds, which an item of a select is written
                    // under.
                    self.pair_key = match key {
                        Value::Columns(names) => match names.as_slice() {
                            [name] => Some(name.clone()),
                            _ => None,
                        },
                        _ => None,
                    };
                    self.path.push(Segment::Value(at));
                    let before = found.len();
                    self.value(entry, parameter, held, found)?;
                    self.path.pop();
                    // A constraint stands for the comparison of its column with its value,
                    // which is a scalar only where the key is known to pick no column, and in a
                    // body over the elements, where the column is the value of the row, where the
                    // value is one.
                    if parameter == "constraints" {
                        let compares_nothing = picks_no_column(key, self.against());
                        let of_a_row = self.in_a_body_of_elements();
                        for (_, operand) in &mut found[before..] {
                            operand.scalar_at_schema_resolution =
                                compares_nothing || of_a_row && operand.scalar_at_schema_resolution;
                        }
                    }
                    self.pair_key = None;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// What the selections of the expression being walked are read against.
    pub(super) fn against(&self) -> Against<'_> {
        let aggregates = matches!(
            self.context_positions.first(),
            Some(ContextPosition::Outer(Outer::Aggregate | Outer::Having))
        );
        // Polars leaves no key out of what `*` or a pattern selects in a body over the elements.
        let in_a_body_of_elements = self.in_a_body_of_elements();
        Against {
            schema: self.read_against(),
            keys: if aggregates && !in_a_body_of_elements {
                self.group_keys.as_deref()
            } else {
                Some(&[])
            },
            in_a_body: self.element.is_some(),
            in_a_body_of_elements,
            in_a_pivot: self.in_a_pivot_aggregate(),
            patterns: &self.patterns,
        }
    }

    /// The one column that the root takes, where it is a selection that takes one.
    pub(super) fn one_column(&self, root: &Call) -> Option<String> {
        match picked(root, self.against())? {
            Picked::Columns(mut names) if names.len() == 1 => names.pop(),
            _ => None,
        }
    }

    /// The schema of the table the expression being walked reads its columns
    /// from: the other table's for a join's `right_on`, and for `on`, which is
    /// read against it as well, the columns of both tables for a predicate of
    /// `join_where`, and the table the step begins with otherwise.
    /// `None` where it reads the other table and that is not known, or where two columns of the two
    /// tables of a `join_where` take one name.
    pub(super) fn read_against(&self) -> Option<&Schema> {
        if self.in_a_predicate_of_join_where() {
            self.of_both.as_ref()
        } else if self.context_positions.first() == Some(&ContextPosition::Outer(Outer::JoinRight))
        {
            self.other.as_ref()
        } else {
            Some(self.source)
        }
    }

    /// Says the tables cannot tell what follows a column of a join's `on` that
    /// the table it is read against does not have, which Polars refuses as not
    /// found. `on` is read against both tables, so a column in only one of them is
    /// a mistake the walk can see. The editor picks the columns of other positions
    /// from the table they are read against, which the walk does not ask.
    pub(super) fn blind_to_a_missing_column(&mut self, call: &Call) {
        let in_on = matches!(
            self.path.first(),
            Some(Segment::Parameter(parameter)) if parameter == "on"
        ) && matches!(
            self.step.entry_id(),
            "LazyFrame.join" | "LazyFrame.join_asof"
        );
        if !in_on || call.entry_id() != "polars.col" {
            return;
        }
        let Some(name) = self.one_column(call) else {
            return;
        };
        match self.read_against() {
            Some(schema) if schema.get(&name).is_some() => {}
            Some(_) => self.blind(format!("the table has no column {name:?}")),
            None => self.blind("the schema of the other table is not known"),
        }
    }

    /// The scope of the aggregate of a `pivot`: an element is a value of the column that the
    /// `pivot` takes its values from. Where it takes them from several columns, `element()` is of
    /// no one dtype.
    fn scope_of_a_pivot_aggregate(&self) -> ElementScope {
        let dtype = match self.step.argument("values") {
            Some(Value::Columns(names)) => match names.as_slice() {
                [name] => self.source.get(name).cloned(),
                _ => None,
            },
            _ => None,
        };
        ElementScope {
            width: None,
            body: Body::GroupValues,
            // A value of a column of the table.
            exact: dtype.clone(),
            class: dtype.as_ref().and_then(Representative::of),
            dtype,
            depth: None,
        }
    }

    /// The dtype in full of `element()` here, where the walk stands in a body and knows it.
    fn element_dtype(&self) -> Option<&Dtype> {
        self.element.as_ref()?.dtype.as_ref()
    }

    /// What the names of an expression are read against here.
    pub(super) fn reading(&self) -> Reading<'_> {
        Reading {
            questions: self.questions,
            against: self.against(),
            gave_none: &self.gave_none,
        }
    }

    /// Whether the expression being walked stands in the aggregate of a pivot, which reads no
    /// column, and in which Polars puts the values it aggregates in the place of `element()`.
    pub(super) fn in_a_pivot_aggregate(&self) -> bool {
        self.step.entry_id() == "LazyFrame.pivot"
            && self.context_positions.first()
                == Some(&ContextPosition::Outer(Outer::PivotAggregate))
    }

    /// The dtype a root gives, where its arguments decide it: that of the column it reads, or
    /// of the dtype a literal is given.
    pub(super) fn root_dtype<'dtype>(
        &'dtype self,
        root: &'dtype Call,
    ) -> Option<Cow<'dtype, Dtype>> {
        match root.entry_id() {
            // The column a selection takes, where it takes one and the table is known, and what a
            // body reads as `element()`.
            // `all` of names gives a `Boolean` of each column it reads.
            "polars.all" if is_a_value_of_named_columns(root) => {
                match picked(root, self.against())? {
                    Picked::Columns(names) if names.len() == 1 => Some(Cow::Owned(Dtype::Boolean)),
                    _ => None,
                }
            }
            "polars.col" | "polars.all" | "polars.exclude" | "polars.first" | "polars.last"
            | "polars.nth" => match picked(root, self.against())? {
                Picked::Columns(names) => {
                    let [name] = names.as_slice() else {
                        return None;
                    };
                    self.read_against()?.get(name).map(Cow::Borrowed)
                }
                Picked::Element => self.element_dtype().map(Cow::Borrowed),
                Picked::Refused(_) | Picked::ReadsAColumn | Picked::Unknown => None,
            },
            "polars.lit" => match (list_literal_of(root), root.argument("dtype")) {
                (Some(list), _) => list.ok().map(Cow::Owned),
                (None, Some(Value::Dtype(dtype))) => Some(Cow::Borrowed(dtype.as_dtype())),
                _ => None,
            },
            "polars.element" => self.element_dtype().map(Cow::Borrowed),
            "polars.field" => self.field_dtype(root).map(Cow::Borrowed),
            _ => made_dtype(root, self.questions.time_zone_policy()).map(Cow::Owned),
        }
    }

    /// Whether a selection takes no column, or several, or columns that are not known: the walk
    /// then gives no dtype.
    pub(super) fn selects_other_than_one(&self, root: &Call) -> bool {
        match picked(root, self.against()) {
            Some(Picked::Columns(names)) => names.len() != 1,
            Some(Picked::Unknown) => true,
            Some(Picked::Element | Picked::Refused(_) | Picked::ReadsAColumn) | None => false,
        }
    }

    /// The class of the one column that `root` reads, where it reads one.
    pub(super) fn column_class(&self, root: &Call) -> Option<Representative> {
        Representative::of(self.read_against()?.get(&self.one_column(root)?)?)
    }

    /// The class a root gives, where its arguments decide it.
    pub(super) fn root_class(&self, root: &Call) -> Result<Option<Representative>, EngineError> {
        Ok(match root.entry_id() {
            "polars.lit" => literal_class(root, self.questions)?,
            "polars.element" => self.element.as_ref().and_then(|element| element.class),
            "polars.col" | "polars.all" | "polars.exclude" | "polars.first" | "polars.last"
            | "polars.nth" | "polars.field" => {
                // The class of an element is known where its dtype in full may not be.
                if picked(root, self.against()) == Some(Picked::Element) {
                    self.element.as_ref().and_then(|element| element.class)
                } else {
                    self.root_dtype(root)
                        .as_deref()
                        .and_then(Representative::of)
                }
            }
            // A struct is the class of a struct, whatever fields it is made of.
            "polars.struct" => Some(Representative::Struct),
            _ => made_dtype(root, self.questions.time_zone_policy())
                .as_ref()
                .and_then(Representative::of),
        })
    }
}
