//! Walking an expression: its root, then each method after it.

use super::arguments::option_words;
use super::bodies::{
    Followed, StructBody, field_names, holds_a_nested_cast, holds_the_elements_of, is_known_in_full,
};
use super::categories;
use super::conditions::{
    array_widths, arrays_of_other_widths, literal_of_all, structs_of_other_fields, unify,
};
use super::counts::{
    base_of_a_literal, broadcast, broadcast_pair, differs_from_the_receiver_in_number,
    given_other_than_a_scalar, gives_other_numbers_of_values,
    is_a_scalar_root_at_schema_resolution, is_an_aggregation, is_made_of_literals,
    is_scalar_at_schema_resolution_after, replaces_by_another_count, taken_after,
    takes_expressions, wholly_scalar,
};
use super::exact::{exact_after, of_the_class_alone};
use super::forms::value_of_a_cast;
use super::gathered::{Parts, has_a_part};
use super::integers::{Fold, fold_of_a_missing_comparison};
use super::literals::{
    ForLookup, adapts_after_a_call, dtype_beside_literals, dynamic_after,
    is_an_operand_of_the_receiver, is_followed_as_a_literal, keeps_both_dtypes, keeps_the_class,
    list_literal_of, literal_after, literal_beside_none_with_a_dtype, literal_without_dtype,
    literals_beside, takes_an_operand, widens,
};
use super::nulls::{
    Comparisons, holds_what_polars_evaluates, is_a_null, is_not_elementwise, keeps_a_null,
    root_is_a_null, root_is_a_temporal_with_a_null_part, with_null_columns_as_literals,
};
use super::output_names::{
    RootName, flattens_its_inputs, name_after, names_after, root_output_name, root_through,
};
use super::selection::{
    Picked, is_a_selection, is_a_value_of_named_columns, leading_excludes, may_be_excluded_from,
    picked, selected,
};
use super::structs::{
    StructInput, carried_after, cast_dtype, keeps_the_dtype_in_full, width_after,
};
use super::time::{
    Supertype, array_width_refused, date_diff_refused, incompatible_bounds,
    is_folded_into_a_literal, range_class, unit_after, unit_of,
};
use super::windows::{Rolled, is_rolling, receiver_of_a_rolling, rolled_dtype};
use super::{
    Around, BodyScope, CategoriesAt, Cur, FieldScope, FieldsAt, NameAt, Operand, StructScope,
    Taken, Valued, WalkedCall, WalkedExpression, Walker, Zone,
};
use crate::allowed;
use crate::allowed::{
    After, Chosen, ConditionState, Ending, Fields, InsertionPoint, RolledResult, StructArgument,
    Unknown, Verdict,
};
use crate::document::model::admitted_entry;
use crate::document::ranges::{Made, made_by, refused_for_each_row};
use dageist_catalog::allowed::table::{coerces, coerces_to_supertype};
use dageist_catalog::allowed::{
    Context, Count, Inner, LiteralWithoutDtype, Nested, Outer, Receiver, Representative,
    ResultDtype, ResultLength, adapted_dtype, adapts_to_numeric_only, dtype_a_cast_reads,
    dtype_name, format_refusal, holds_a_null_literal, is_about_counts, is_count,
    is_left_unresolved, is_numeric, is_refused_as_a_count, is_required, keeps_its_dtype,
    key_count_rule, operand_adapts, receiver_beside, refusal_of_a_connected_list,
    rule_forbids_a_cast, rule_forbids_a_column_read_in_a_pivot,
    rule_forbids_a_datetime_nanoseconds_do_not_hold, rule_forbids_a_dtype_with_no_one_or_zero,
    rule_forbids_a_folded_function_in_a_join_key, rule_forbids_a_key_known_not_elementwise,
    rule_forbids_a_parameter_given_more_than_one_value, rule_forbids_a_range_that_cannot_be_made,
    rule_refusal, rule_refusal_because, unknown_dtype,
};
use dageist_catalog::binning::{bin_parameter, bins_by_the_data};
use dageist_catalog::call::{
    Constant, constants, datetime_parts, durations, floats, integers, json_paths, names,
    non_literal_every, parsed_dtype, patterns, replacement_lists_refused, reshape_dimensions,
    reshape_dimensions_refused, time_zones, week_mask_refused, zfill_too_wide,
};
use dageist_catalog::{Applies, Body, BodyGives, Counting};
use dageist_engine_contract::{
    Call, Dtype, EngineError, Expression, InputLiteral, Root, Rule, Segment, TimeUnit, Value,
};
use std::borrow::Cow;

impl Walker<'_> {
    /// Whether the root of `expression` is a call that picks no column of the table, as `nth()`
    /// does and an index that `strict` set to false leaves out does: Polars makes no expression
    /// of it.
    fn root_picks_no_column(&self, expression: &Expression) -> bool {
        if let Root::Call(root) = expression.root()
            && root.entry_id() == "polars.field"
            && matches!(self.structs, StructScope::Innermost(_))
            && field_names(root).is_empty()
        {
            return true;
        }
        matches!(
            expression.root(),
            Root::Call(root)
                if matches!(
                    picked(root, self.against()),
                    Some(Picked::Columns(names)) if names.is_empty()
                )
        )
    }

    /// Walks `expression`, which a position holds when `held` says whether it ends
    /// the predicate there, and which is an argument of a call otherwise.
    pub(super) fn expression(
        &mut self,
        expression: &Expression,
        held: Option<bool>,
    ) -> Result<Operand, EngineError> {
        self.expression_depth += 1;
        let walked = self.expression_inside(expression, held);
        self.expression_depth -= 1;
        // What an expression gave the last time it was walked is what the names of what holds it
        // follow: a join's `on` is walked twice, against each table, and the second walk
        // says its own.
        if let Ok(operand) = &walked {
            let at = std::ptr::from_ref(expression) as usize;
            if operand.gives_none {
                self.gave_none.insert(at);
            } else {
                self.gave_none.remove(&at);
            }
        }
        walked
    }

    fn expression_inside(
        &mut self,
        expression: &Expression,
        held: Option<bool>,
    ) -> Result<Operand, EngineError> {
        let none_before = self.gave_no_expression;
        let not_known_at_the_start = self.not_known.clone();
        let not_known_before = self.not_known.is_some();
        let undecided_before = self.undecided_folds;
        let repeated_before = self.repeated_comparisons;
        let keyed_before = self.keyed_unnests;
        // The values of a condition end the predicate where the condition is
        // all the expression is: a method that goes on from it is what ends it.
        let values_end = held == Some(true)
            && matches!(expression.root(), Root::Call(root) if admitted_entry(root).applies() == Applies::Condition)
            && expression
                .methods()
                .iter()
                .all(|method| admitted_entry(method).applies() == Applies::Condition);
        let location = self.here();
        // What an `over` follows is evaluated for each window, what it is given included.
        let window_around = self.in_a_window;
        let over_at = expression
            .methods()
            .iter()
            .rposition(|method| method.entry_id() == "Expr.over");
        self.in_a_window = window_around || over_at.is_some();
        // The receiver of the last `Expr.rolling` is walked as Polars evaluates it, for each
        // window. A pivot's aggregate keeps its context: Polars refuses the call there.
        let around_receiver = self.receiver_of_rolling;
        let context = self.context_here();
        let rolling_at = expression
            .methods()
            .iter()
            .rposition(is_rolling)
            .filter(|_| context.is_some_and(|context| context.outer() != Outer::PivotAggregate));
        let in_the_receiver = rolling_at.map(|_| self.context_positions.len());
        self.receiver_of_rolling = in_the_receiver.or(around_receiver);
        let receiver_context = self.context_here();
        let unsaid = Operand {
            dtype: None,
            literal_without_dtype: None,
            adapts_as: None,
            dynamic: false,
            dynamic_in_supertype: false,
            gathered_dynamic: false,
            result_length: ResultLength::FrameLength,
            scalar_at_schema_resolution: false,
            literal: false,
            count: Count::NotKnown,
            taken: Taken::default(),
            known: false,
            reliable: false,
            zone: None,
            unit: None,
            width: None,
            decimal: None,
            fields: None,
            full: None,
            exact: None,
            categories: None,
            string: None,
            carried: None,
            name: None,
            gives_none: false,
        };
        // Whether the root of the expression is a connected list, which the words of a refusal then
        // say.
        let from_a_list =
            matches!(expression.root(), Root::Input(name) if self.is_input_list(name));
        let mut calls: Vec<WalkedCall> = Vec::new();
        let mut last_end: Option<Ending> = None;
        let mut cur = Cur::Dead;
        let mut root_given: Option<String> = None;
        // What a function that finds the supertype of its expressions gives, which is not what the
        // root itself says: that supertype, and the unit, the zone and the width it has where
        // the expressions agree on one.
        let mut root_supertype: Option<Supertype> = None;
        let mut root_arguments: Vec<(String, Operand)> = Vec::new();
        match expression.root() {
            Root::Call(root) => {
                self.path.push(Segment::Root);
                root_arguments = self.arguments(root, values_end, None)?;
                self.path.pop();
            }
            Root::Input(_) | Root::Hole => {}
        }
        // Whether the root is a call given what gives no expression that it does not leave
        // out.
        let root_given_none = matches!(
            expression.root(),
            Root::Call(root) if gives_none_given(root, &root_arguments, false)
        );
        // The operands as they stand in the call, which a struct pairs with its inputs by position.
        let all_root_arguments = root_arguments.clone();
        if !root_given_none && let Root::Call(root) = expression.root() {
            root_arguments = without_what_is_left_out(root, root_arguments);
            self.adapt_string_literals(root.entry_id(), None, &mut root_arguments);
        }
        self.record_a_value_without_dtype(&root_arguments);
        // The `exclude` calls that are part of the selection at the root.
        let excludes = leading_excludes(expression.methods()).len();
        let (Some(context), Some(receiver_context)) = (context, receiver_context) else {
            self.receiver_of_rolling = around_receiver;
            self.in_a_window = window_around;
            self.blind("the context of the expression is not known");
            self.walked.push(WalkedExpression {
                location,
                context: None,
                receiver: None,
                calls,
                next: None,
                scalars_at_schema_resolution: Vec::new(),
                ending: None,
                count: None,
                fields: Vec::new(),
                output_name: None,
                names: Vec::new(),
                item_names: None,
                gives_none: false,
                in_a_body: self.is_in_a_body_here(),
            });
            return Ok(unsaid);
        };
        match expression.root() {
            Root::Call(root) => {
                self.path.push(Segment::Root);
                let entry = admitted_entry(root);
                let takes_expressions = takes_expressions(entry);
                let counted_by_arguments = Counting::of(entry, &[]) == Some(Counting::TheArguments);
                // The two ends of a range of `Datetime` values are in one time zone, as the two
                // ends of a linear space and of a `date_diff` are: Polars finds no dtype that two
                // zones have in common.
                let clash = if matches!(
                    root.entry_id(),
                    "polars.date_diff"
                        | "polars.datetime_range"
                        | "polars.datetime_ranges"
                        | "polars.linear_space"
                        | "polars.linear_spaces"
                ) {
                    self.bounds_clash(&root_arguments)
                } else if coerces_to_supertype(root.entry_id()) {
                    self.supertype_zone_clash(&root_arguments)
                } else {
                    None
                };
                // What a function that takes expressions gives is said only where each argument's
                // dtype is known, as for a method: the tables are not asked of one that is not, and
                // Polars may refuse it for its dtype.
                let class = self
                    .root_class(root)?
                    .or_else(|| {
                        range_class(root, &root_arguments, self.questions.time_zone_policy())
                    })
                    .filter(|_| {
                        !takes_expressions
                            || counted_by_arguments
                            || root_arguments
                                .iter()
                                .all(|(_, operand)| operand.dtype.is_some())
                    });
                self.blind_to_a_missing_column(root);
                // A function that takes expressions is judged for what it is given, and gives as
                // many values as its widest argument.
                // A numeric literal without an explicit dtype, alone or through the calls that keep
                // it open, is not told by the tables, which hold the dtypes of columns: Polars
                // keeps it open beside the expressions it is combined with, and finds no supertype
                // of it and a `Datetime`, so the supertype is left not known where the function
                // finds the supertype of its expressions.
                let kept_dynamic = |operand: &Operand| coerces(root.entry_id()) && operand.dynamic;
                let given: Vec<(&str, Representative)> = root_arguments
                    .iter()
                    .filter(|(_, operand)| !kept_dynamic(operand))
                    .filter_map(|(name, operand)| operand.dtype.map(|dtype| (name.as_str(), dtype)))
                    .collect();
                let unclassed: Vec<&str> = root_arguments
                    .iter()
                    .filter(|(_, operand)| operand.dtype.is_none() || kept_dynamic(operand))
                    .map(|(name, _)| name.as_str())
                    .collect();
                let (words, _) = option_words(root, entry);
                let words: Vec<(&str, &str)> = words
                    .iter()
                    .map(|(name, word)| (name.as_str(), word.as_str()))
                    .collect();
                let time_zones = time_zones(root, entry);
                // The fields of a column that is a struct, which its schema gives, and what a
                // function that makes a struct is made of.
                let root_fields = self
                    .root_dtype(root)
                    .and_then(|dtype| Fields::held_by(&dtype));
                let inputs_made: Vec<StructInput> =
                    self.struct_inputs_made(root, &all_root_arguments);
                let input_names: Vec<StructArgument<'_>> =
                    inputs_made.iter().map(StructInput::argument).collect();
                root_given = inputs_made.first().and_then(|input| input.name.clone());
                let names = names(root, entry);
                let integer_arguments = integers(root, entry);
                let datetime = datetime_parts(root, entry);
                let week_mask = week_mask_refused(root, entry);
                let chosen = Chosen::default()
                    .with_datetime(datetime)
                    .with_week_mask(week_mask.as_ref())
                    .following_fields(root_fields.as_ref())
                    .among_others(self.siblings_of_the_item())
                    .of_a_null_literal(
                        root.entry_id() == "polars.lit"
                            && matches!(root.argument("value"), Some(Value::Boolean(None))),
                    )
                    .with_names(&names)
                    .with_integers(&integer_arguments)
                    .with_struct_arguments(&input_names);
                let chosen = match class {
                    Some(dtype) => chosen.giving(dtype),
                    None => chosen,
                };
                let chosen = if takes_expressions {
                    let chosen = chosen
                        .with_arguments(&given)
                        .with_unclassed(&unclassed)
                        .with_options(&words)
                        .with_time_zones(&time_zones)
                        .with_zone_clash(
                            clash
                                .as_ref()
                                .map(|(first, second)| (first.as_str(), second.as_str())),
                        )
                        .following(self.root_time_unit(root))
                        .following_width(self.root_width(root));
                    if counted_by_arguments {
                        // A range or a repeat gives as many values as its arguments fix, which is
                        // neither a scalar nor as many as the table has rows.
                        chosen.giving_result_length(ResultLength::Counted)
                    } else if is_an_aggregating_function(root.entry_id())
                        || (!ranks_every_row(root.entry_id())
                            && root_arguments
                                .iter()
                                .all(|(_, operand)| operand.result_length == ResultLength::Scalar))
                    {
                        chosen.giving_one()
                    } else {
                        chosen.giving_many()
                    }
                } else {
                    chosen
                };
                // The first or the last value of the columns named is one value for each of them.
                let chosen = if is_a_value_of_named_columns(root) {
                    chosen.giving_one()
                } else {
                    chosen
                };
                let mut verdict = match rule_forbids_a_folded_function_in_a_join_key(context) {
                    // The element of a body over the elements is in no table of a context: it is
                    // a value of the inner dtype of the receiver, one of each element.
                    // `field` in a struct body, or in a body of elements inside one.
                    _ if root.entry_id() == "polars.field"
                        && !matches!(self.structs, StructScope::None) =>
                    {
                        self.field_verdict(root)
                    }
                    _ if self.is_the_element_in_a_body(root, excludes) => {
                        Verdict::Allowed(allowed::Allowance::of_an_element(self.element_result()))
                    }
                    Err(refusal) if is_folded_into_a_literal(root, self.questions)? => {
                        Verdict::Refused(refusal)
                    }
                    _ => allowed::offer(
                        entry,
                        &InsertionPoint::new(receiver_context, After::Root),
                        &chosen,
                        self.questions,
                    )?,
                };
                // A list literal is typed as Python's constructor of a series types it, which
                // refuses what it cannot read as one dtype before Polars is asked.
                if let Some(Err((rule, said))) = list_literal_of(root) {
                    verdict = Verdict::Refused(rule_refusal_because(rule, &said));
                }
                // The holidays are a list of dates, whatever the call is given besides, which
                // Polars finds when it works out the schema, and the rule says it before the
                // tables, after a week mask that Python refuses before it asks
                // Polars.
                if week_mask.is_none()
                    && let Some(said) = self.holidays_refused(entry, &root_arguments)
                {
                    verdict = Verdict::Refused(rule_refusal_because(
                        Rule::HolidaysAreAListOfDates,
                        &said,
                    ));
                }
                // A template is read where the call is built, whatever it is given and the rows
                // hold: a placeholder for each expression and no other brace.
                if verdict.is_allowed()
                    && root.entry_id() == "polars.format"
                    && let Some(Value::String(template)) = root.argument("f_string")
                {
                    let given = match root.argument("args") {
                        Some(Value::List(items)) => items.len(),
                        _ => 0,
                    };
                    if let Some(said) = format_refusal(template, given) {
                        verdict = Verdict::Refused(rule_refusal_because(
                            Rule::FormatPlacesAreTheArguments,
                            &said,
                        ));
                    }
                }
                // The values gathered into an array are of one dtype to the unit and the precision,
                // which the classes of the tables do not say apart, and none is a numeric literal
                // without an explicit dtype.
                if verdict.is_allowed()
                    && root.entry_id() == "polars.concat_arr"
                    && (gathers_other_dtypes(&root_arguments)
                        || self.gathers_other_parts(&root_arguments))
                {
                    verdict = Verdict::Refused(rule_refusal(Rule::ConcatArrMeetsOneDtype));
                }
                // Polars takes the width of the `Array` of `linear_spaces` of a constant integer
                // alone.
                if verdict.is_allowed()
                    && let Some(said) = array_width_refused(root)
                {
                    verdict =
                        Verdict::Refused(rule_refusal_because(Rule::ArrayWidthIsALiteral, &said));
                }
                // Polars finds what `date_diff` cannot count between only at execution, which the
                // tables judge one value at a time.
                if verdict.is_allowed()
                    && let Some(said) = date_diff_refused(root, &root_arguments)
                {
                    verdict = Verdict::Refused(rule_refusal_because(
                        Rule::DateDiffTakesDatesOrTimes,
                        &said,
                    ));
                }
                // The positions of the values of a condition that hold are a count, as many as
                // the values it is at most.
                let held_by_condition = (verdict.is_allowed()
                    && Counting::of(entry, &[]) == Some(Counting::TheCondition))
                .then(|| {
                    let condition = root_arguments
                        .iter()
                        .find(|(name, _)| name == "condition")
                        .map(|(_, operand)| operand)
                        .filter(|operand| operand.known && operand.reliable);
                    let most = match condition.map(|operand| (operand.result_length, operand.count))
                    {
                        Some((ResultLength::Scalar, _)) => Some(1),
                        Some((ResultLength::Counted, count)) => count.most(),
                        _ => None,
                    };
                    most.map_or(Count::NotKnown, Count::AtMost)
                });
                let broadcast_in_count =
                    (verdict.is_allowed() && broadcasts_its_inputs(root.entry_id())).then(|| {
                        self.broadcast_all(
                            root_arguments
                                .iter()
                                .filter(|(_, operand)| operand.known && operand.reliable)
                                .map(|(_, operand)| (operand.result_length, operand.count))
                                // The positions are those of the table's rows, which the keys
                                // that rank them are as many as.
                                .chain(
                                    ranks_every_row(root.entry_id())
                                        .then_some((ResultLength::FrameLength, Count::NotKnown)),
                                ),
                            self.is_given_a_list(root, &root_arguments),
                        )
                    });
                // What it gives is a count where the values it gathers are, or the values that
                // hold, and the contexts of the tables that a count may stand in
                // are asked of that.
                if let Verdict::Allowed(allowance) = &verdict {
                    let counted = matches!(broadcast_in_count, Some((ResultLength::Counted, _)))
                        || held_by_condition.is_some();
                    if counted && allowance.result_length() != ResultLength::Counted {
                        verdict = allowed::offer(
                            entry,
                            &InsertionPoint::new(receiver_context, After::Root),
                            &chosen.giving_result_length(ResultLength::Counted),
                            self.questions,
                        )?;
                    }
                }
                // The tables measured what a function that finds the supertype of its expressions
                // gives on one dtype of a class, and the unit, the zone and the precision of what
                // it is given decide it in full.
                let exact = match &verdict {
                    Verdict::Allowed(allowance)
                        if root.entry_id() == "polars.list" && unclassed.is_empty() =>
                    {
                        self.collected_list(&root_arguments, allowance.result())
                    }
                    Verdict::Allowed(allowance) if coerces(root.entry_id()) => self
                        .gathered_dtype(root.entry_id(), &root_arguments)
                        .or_else(|| {
                            Supertype::of_a_width(
                                root.entry_id(),
                                &root_arguments,
                                allowance.result(),
                            )
                        })
                        .or_else(|| {
                            Supertype::of(root.entry_id(), allowance.result(), &root_arguments)
                                .and_then(|supertype| {
                                    supertype.dtype(root.entry_id(), &root_arguments, &self.zones)
                                })
                        })
                        // What is gathered into a list or an array that has a unit, a zone or a
                        // precision at some depth is not the one the tables measured, which has
                        // one of its own: the class is all that is known of it.
                        .or_else(|| {
                            let result = allowance.result()?;
                            let class = result.class()?;
                            (matches!(root.entry_id(), "polars.concat_list" | "polars.concat_arr")
                                && result.dtype().is_some_and(has_a_part))
                            .then(|| ResultDtype::of_class_alone(class))
                        }),
                    _ => None,
                };
                // The values of a range of `Datetime` values and the lists of a range for each row
                // are of the dtype, the time unit, the zone and the width that its arguments
                // decide, which the tables measured at one of each.
                let exact = exact.or_else(|| match &verdict {
                    Verdict::Allowed(_) => self.dtype_of_range(root, &root_arguments, class),
                    _ => None,
                });
                if let (Verdict::Allowed(allowance), Some(exact)) = (&verdict, exact) {
                    verdict = Verdict::Allowed(allowance.clone().with_result_dtype(exact));
                }
                // The `List` or the `Array` of `Struct` that a function gathers from values of
                // one set of fields holds those fields, which the tables, measured on one set,
                // do not say.
                if let Verdict::Allowed(allowance) = &verdict
                    && let Some(filled) =
                        self.with_the_fields_gathered(root, &root_arguments, allowance.result())
                {
                    verdict = Verdict::Allowed(allowance.clone().with_result_dtype(filled));
                }
                // `repeat` casts its value to the dtype it is given.
                if verdict.is_allowed() {
                    let value = root_arguments
                        .iter()
                        .find(|(name, _)| name == "value")
                        .and_then(|(_, operand)| {
                            let full = operand
                                .full
                                .or(operand.carried)
                                .or(operand.exact)
                                .map(|at| &self.fulls[at.0]);
                            let null_literal = matches!(
                                root.argument("value"),
                                Some(Value::Expression(given))
                                    if holds_a_null_literal(given, given.methods().len())
                            );
                            value_of_a_cast(operand.dtype, full)
                                .map(|dtype| dtype_a_cast_reads(dtype, null_literal))
                        });
                    if let Some(value) = value
                        && let Err(refusal) = rule_forbids_a_cast(root, Some("value"), &value)
                    {
                        verdict = Verdict::Refused(refusal);
                    }
                }
                // A range or a repeat reads each argument it takes as a scalar, and refuses what
                // no literal arguments make a range of, as a range for each row does, whose
                // arguments need be no scalar.
                let for_each_row = gives_a_range_for_each_row(root.entry_id());
                let made = if counted_by_arguments {
                    made_by(root, entry, self.questions)?
                } else if for_each_row {
                    refused_for_each_row(root, self.questions)?
                } else {
                    None
                };
                if verdict.is_allowed() && (counted_by_arguments || for_each_row) {
                    let not_one_value = counted_by_arguments
                        .then(|| given_other_than_a_scalar(entry, &root_arguments))
                        .flatten()
                        .filter(|_| self.a_length_may_refuse());
                    let refusal = not_one_value
                        .and_then(|(parameter, given)| {
                            rule_forbids_a_parameter_given_more_than_one_value(parameter, given)
                                .err()
                        })
                        .or_else(|| {
                            if let Some(Made::NanosecondDatetimeNotHeld(said)) = &made {
                                return rule_forbids_a_datetime_nanoseconds_do_not_hold(said).err();
                            }
                            let said = match &made {
                                Some(Made::Refused(said)) => Some(said.clone()),
                                _ => incompatible_bounds(root, &root_arguments, &|operand| {
                                    self.dtype_given(operand)
                                }),
                            }?;
                            rule_forbids_a_range_that_cannot_be_made(&said).err()
                        });
                    if let Some(refusal) = refusal {
                        verdict = Verdict::Refused(refusal);
                    }
                }
                // The first or the last value of the columns named is what Python makes it: `col`
                // of them followed by `first` or `last`, so the call it is made of
                // stands where the root does, which the tables of the call
                // after a column say.
                if verdict.is_allowed()
                    && is_a_value_of_named_columns(root)
                    && let Some(class) = self.column_class(root)
                    && let Some(made_of) = dageist_catalog::entry(match root.entry_id() {
                        "polars.first" => "Expr.first",
                        "polars.last" => "Expr.last",
                        _ => "Expr.all",
                    })
                    && let Verdict::Refused(refusal) = allowed::offer(
                        made_of,
                        &InsertionPoint::new(
                            receiver_context,
                            After::Value {
                                dtype: class,
                                result_length: ResultLength::FrameLength,
                            },
                        ),
                        &Chosen::default(),
                        self.questions,
                    )?
                {
                    verdict = Verdict::Refused(refusal);
                }
                // What these functions give is the dtype of the column the table holds, or the one
                // or the `schema` the call is given, in full: the unit, the zone, the precision and
                // the elements of a list or an array that the class of the tables
                // does not say.
                if let Verdict::Allowed(allowance) = &verdict
                    && (matches!(
                        root.entry_id(),
                        "polars.row_index"
                            | "polars.ones"
                            | "polars.zeros"
                            | "polars.repeat"
                            | "polars.int_range"
                            | "polars.struct"
                            | "polars.all"
                            | "polars.exclude"
                            | "polars.first"
                            | "polars.last"
                            | "polars.nth"
                    ) || root.entry_id() == "polars.col"
                        && class.is_some_and(Representative::is_of_structs))
                    && let Some(exact) = self.root_dtype(root)
                {
                    verdict = Verdict::Allowed(
                        allowance
                            .clone()
                            .with_result_dtype(ResultDtype::of_dtype(exact.into_owned())),
                    );
                }
                // A selection that Polars refuses whatever the rows, and a dtype that Python has no
                // one or zero of, are refused.
                if !refused_by_a_rule(&verdict)
                    && let Some(Picked::Refused(refusal)) = picked(root, self.against())
                {
                    verdict = Verdict::Refused(refusal);
                }
                if !refused_by_a_rule(&verdict)
                    && picked(root, self.against()) == Some(Picked::ReadsAColumn)
                    && let Err(refusal) = rule_forbids_a_column_read_in_a_pivot()
                {
                    verdict = Verdict::Refused(refusal);
                }
                if !refused_by_a_rule(&verdict)
                    && matches!(root.entry_id(), "polars.ones" | "polars.zeros")
                    && let Some(Value::Dtype(dtype)) = root.argument("dtype")
                    && let Err(refusal) =
                        rule_forbids_a_dtype_with_no_one_or_zero(root.entry_id(), dtype.as_dtype())
                {
                    verdict = Verdict::Refused(refusal);
                }
                if let Some(refusal) = self.refused_in_a_join(root, context)? {
                    verdict = Verdict::Refused(refusal);
                }
                if !refused_by_a_rule(&verdict) && self.sorts_by_an_unnamed_key(root) {
                    verdict = Verdict::Refused(rule_refusal(Rule::ArgSortByNamesItsFirstKey));
                }
                // A column that a body over the elements reads gives the value of the row.
                let of_a_row = self.reads_the_value_of_a_row(root, excludes);
                if of_a_row && let Verdict::Allowed(allowance) = &verdict {
                    verdict = Verdict::Allowed(allowance.clone().of_a_scalar());
                }
                // Values of categories that clash have no supertype, and a `coalesce` of an `Enum`
                // takes no string literal.
                if verdict.is_allowed()
                    && let Some((rule, said)) =
                        self.categories_of_function_refused(root, &all_root_arguments)
                {
                    verdict = Verdict::Refused(rule_refusal_because(rule, &said));
                }
                match &verdict {
                    Verdict::Refused(refusal) => self.refuse(refusal, false),
                    Verdict::Allowed(allowance) => {
                        last_end = Some(allowance.can_end().clone());
                        // What the tables are not told is not guessed: an argument whose dtype is
                        // not known leaves whether it may end, and fits, not known.
                        if takes_expressions && !unclassed.is_empty() {
                            self.blind(format!(
                                "the dtype of an argument of `{}` is not known",
                                root.entry_id()
                            ));
                            last_end = None;
                        }
                        // An expansion has a dtype for each column, so whether it
                        // may end is not known, whatever the table measured.
                        if self.selects_other_than_one(root) && last_end == Some(Ending::Allowed) {
                            last_end = Some(Ending::NotKnown(Unknown::TheFunctionsDtype));
                        }
                        // The two expressions of a correlation, a covariance and an angle are as
                        // many as one another, or one of them is a scalar.
                        if coerces(root.entry_id())
                            && unclassed.is_empty()
                            && let Some(reason) =
                                self.supertype_not_known(root.entry_id(), &root_arguments)
                        {
                            self.blind(reason);
                            last_end = None;
                        } else {
                            root_supertype = coerces(root.entry_id())
                                .then(|| {
                                    Supertype::of(
                                        root.entry_id(),
                                        allowance.result(),
                                        &root_arguments,
                                    )
                                })
                                .flatten();
                        }
                        cur = if root.entry_id() == "polars.when" {
                            Cur::Condition {
                                state: ConditionState::When,
                                values: Vec::new(),
                                broadcast_length: self.broadcast_all(
                                    root_arguments
                                        .iter()
                                        .filter(|(_, operand)| operand.known && operand.reliable)
                                        .map(|(_, operand)| (operand.result_length, operand.count)),
                                    self.is_given_a_list(root, &root_arguments),
                                ),
                                taken: root_arguments
                                    .iter()
                                    .fold(Taken::default(), |all, (_, operand)| {
                                        all.or(operand.taken)
                                    }),
                                zones: Vec::new(),
                                widths: Vec::new(),
                                structs: Vec::new(),
                                read: Vec::new(),
                                scalar: !self.constrains_a_window_key(root, receiver_context)
                                    && root_arguments.iter().all(|(_, operand)| {
                                        !operand.known
                                            || operand.result_length == ResultLength::Scalar
                                    }),
                                values_scalar: true,
                                known: root_arguments.iter().all(|(_, operand)| operand.known),
                            }
                        } else {
                            Cur::Value {
                                dtype: class
                                    .or(root_supertype.as_ref().map(|supertype| supertype.class))
                                    .or_else(|| {
                                        gives_one_dtype(root.entry_id())
                                            .then(|| {
                                                allowance.result().and_then(ResultDtype::class)
                                            })
                                            .flatten()
                                    }),
                                // What a function that gathers its expressions gives is as many
                                // values as they are where they are
                                // a count, which is a count beside the table
                                // and not the table's rows.
                                result_length: match (broadcast_in_count, held_by_condition) {
                                    (Some((ResultLength::Counted, _)), _) | (_, Some(_)) => {
                                        ResultLength::Counted
                                    }
                                    _ => allowance.result_length(),
                                },
                                count: match (made, broadcast_in_count, held_by_condition) {
                                    (Some(Made::Counts(count)), _, _) => count,
                                    (_, _, Some(count)) => count,
                                    (_, Some((ResultLength::Counted, count)), _) => count,
                                    _ => Count::NotKnown,
                                },
                                // A function that makes a value of what it is given gives one that
                                // was taken where one of them is.
                                taken: root_arguments
                                    .iter()
                                    .fold(Taken::default(), |all, (_, operand)| {
                                        all.or(operand.taken)
                                    })
                                    .if_one(allowance.result_length())
                                    .or(Taken {
                                        ranked: ranks_every_row(root.entry_id())
                                            && root_arguments
                                                .iter()
                                                .any(|(_, operand)| operand.taken.window),
                                        ..Taken::default()
                                    }),
                            }
                        };
                    }
                }
                calls.push(WalkedCall {
                    follows: Some(After::Root),
                    verdict: Some(verdict),
                });
                self.path.pop();
            }
            Root::Hole => {
                // No function is picked, so no question is asked of what follows.
                calls.push(WalkedCall::not_asked());
                cur = Cur::Value {
                    dtype: None,
                    result_length: ResultLength::FrameLength,
                    count: Count::NotKnown,
                    taken: Taken::default(),
                };
            }
            Root::Input(name) => {
                cur = Cur::Value {
                    dtype: None,
                    result_length: ResultLength::FrameLength,
                    count: Count::NotKnown,
                    taken: Taken::default(),
                };
                let walked_call =
                    self.input_root(name, receiver_context, &mut cur, &mut last_end)?;
                calls.push(walked_call);
            }
        }
        self.counted_as_the_elements(&mut cur, true);
        // Values that are one expression make the condition that expression, and
        // its predicates are dropped.
        let statements: Vec<&Expression> = expression
            .methods()
            .iter()
            .filter_map(|method| match method.argument("statement") {
                Some(Value::Expression(statement)) => Some(statement),
                _ => None,
            })
            .collect();
        // Where both values are the same scalar Polars may drop the predicate, whose length then
        // does not matter. Where they are the same rows or the same count it does not, and a
        // predicate that is not as many refuses the condition as it would two values that
        // differ. Where a group evaluates the expression it keeps the predicate, and what
        // it gives is the rows of the group, a list for each group. A key of a window grouping
        // gives as many values as its predicate, whatever the values are, and Polars does not
        // broadcast it.
        let keeps_the_predicate =
            matches!(receiver_context.outer(), Outer::Aggregate | Outer::Having)
                || self.is_a_key_of_a_window_grouping(receiver_context);
        let mut branches_are_one = !keeps_the_predicate
            && statements.len() > 1
            && statements.windows(2).all(|pair| pair[0] == pair[1])
            && statements
                .iter()
                .all(|statement| wholly_scalar(statement, statement.methods().len(), true));
        let mut widened = false;
        let mut unit = match expression.root() {
            Root::Call(root) => self
                .root_time_unit(root)
                .or_else(|| root_supertype.as_ref().and_then(|supertype| supertype.unit)),
            _ => None,
        };
        let mut width = match expression.root() {
            Root::Call(root) => self.root_width(root).or_else(|| {
                root_supertype
                    .as_ref()
                    .and_then(|supertype| supertype.width)
            }),
            _ => None,
        };
        let mut zone = match expression.root() {
            Root::Call(root) => self
                .root_time_zone(root)
                .or_else(|| root_supertype.as_ref().and_then(|supertype| supertype.zone)),
            _ => None,
        };
        let mut held_fields: Vec<Option<FieldsAt>> = Vec::new();
        let mut fields: Option<FieldsAt> = match expression.root() {
            Root::Call(root) => {
                let held = self
                    .root_dtype(root)
                    .and_then(|dtype| Fields::held_by(&dtype));
                match held {
                    Some(found) => Some(self.hold(found)),
                    None => calls
                        .first()
                        .and_then(|walked_call| self.fields_after(walked_call)),
                }
            }
            _ => None,
        };
        held_fields.push(fields);
        // The name the expression is written under: its root's, then what a field read or an
        // unnest says. A struct is named as the first value it is made of, as the walk found it.
        let mut name: Option<String> = match expression.root() {
            Root::Call(root) if root.entry_id() == "polars.struct" => root_given,
            root => root_output_name(root, expression.methods(), self.reading())?,
        };
        // The names the expression gives at its root and after each method, in the order of
        // its calls. A selection gives the name of each column it takes, where the walk knows
        // them, and what follows a selection whose columns are not known gives as many columns as
        // it takes.
        let mut listed: Option<Vec<String>> = match expression.root() {
            Root::Call(root) if is_a_selection(root) => match picked(root, self.against()) {
                Some(Picked::Columns(names)) => Some(names),
                _ => None,
            },
            // `field` of several names gives a column of each.
            Root::Call(root) if root.entry_id() == "polars.field" => {
                Some(field_names(root).into_iter().map(str::to_owned).collect())
            }
            _ => name.clone().map(|held| vec![held]),
        };
        let mut listed_is_dynamic = matches!(expression.root(), Root::Call(root)
                if is_a_selection(root) && listed.is_none());
        // What is given what gives no expression, and does not leave it out, gives no column.
        if root_given_none {
            listed = Some(Vec::new());
        }
        let mut held_names: Vec<Option<Vec<String>>> = vec![listed.clone()];
        let mut folds_to_a_repeat = false;
        // Whether the root picks no column, or is a call given what gives no expression that
        // it does not leave out.
        let root_gives_none = self.root_picks_no_column(expression) || root_given_none;
        let mut gives_no_expression = root_gives_none;
        // Whether what an earlier call was given gives no expression, which makes what follows none
        // as well.
        let mut arguments_gave_none = false;
        // Whether the value the expression has so far is a null: a null literal, a `Datetime` made
        // with a null part, and a condition whose values are all nulls are, and what keeps a null
        // keeps it.
        let mut null_so_far = root_is_a_null(expression)
            || root_is_a_temporal_with_a_null_part(expression)
            || (matches!(expression.root(), Root::Call(root)
                if root.entry_id() == "polars.when")
                && !statements.is_empty()
                && statements.iter().all(|statement| {
                    root_is_a_null(statement) && statement.methods().iter().all(keeps_a_null)
                }));
        // Whether the value the expression has so far is a dynamic literal: a numeric
        // literal without an explicit dtype, or `repeat` of one, and what the calls that keep it so
        // leave of it.
        let mut dynamic = match expression.root() {
            Root::Call(root) => {
                literal_without_dtype(root).is_some()
                    || (root.entry_id() == "polars.repeat"
                        && root.argument("dtype").is_none()
                        && root_arguments
                            .iter()
                            .any(|(name, operand)| name == "value" && operand.dynamic))
            }
            _ => false,
        };
        // Whether each value of the condition the expression holds is a dynamic literal.
        let mut values_dynamic: Vec<bool> = Vec::new();
        let mut values_adapt_as: Vec<Valued> = Vec::new();
        // What the expression is to a lookup: a dynamic literal, or the list that
        // gathers such literals.
        let mut for_lookup = if dynamic {
            ForLookup::Dynamic
        } else if lists_dynamic_literals(expression.root(), &root_arguments) {
            ForLookup::Gathered
        } else {
            ForLookup::Concrete
        };
        // Whether the value the expression has so far is a numeric literal that Polars resolves
        // without a dtype, where it resolves a call that asks for the dtype: it is at first a
        // numeric literal without one, or the values of a condition that are such literals.
        // It stays one through the calls that keep it open, until a call settles it or a
        // cumulative sum gives it the dtype it falls back to.
        let mut dynamic_value = dynamic;
        // The numeric literal without an explicit dtype that the value the expression has so far
        // is, which adapts to the operand beside it: the root, what a call keeps of one or gives
        // of two, or a condition of such literals.
        let mut adapts_as = match expression.root() {
            Root::Call(root) => literal_without_dtype(root),
            _ => None,
        };
        // What the method after the leading `exclude` calls follows is what the root gives
        // where there is none.
        let mut decimal_of_start = match expression.root() {
            Root::Call(root) => self.root_decimal(root),
            _ => None,
        };
        // The categories of the value the expression has so far, and the string literal it is,
        // where it is one to Polars.
        let mut string = self.root_string(expression.root())?;
        let offered = self.root_categories(expression.root(), &root_arguments);
        if let Some(root) = calls.first_mut() {
            self.told_categories(root, offered);
        }
        let mut categories = self.categories_of_value(&cur, calls.first());
        // The dtype in full of the value the expression has so far, where the walk carries it. A
        // function that makes a `Struct` of a value of no class has no class itself, and is
        // carried by its fields.
        let mut carried: Option<Dtype> = match expression.root() {
            Root::Call(root) => self.root_dtype(root).map(Cow::into_owned).or_else(|| {
                let made = calls.first()?.verdict()?.allowance()?.fields()?;
                Some(made.dtype())
            }),
            _ => None,
        };
        // Whether the dtype that the walk carries is the one the value has, unit, zone and
        // precision included: that of the root where its arguments decide it, through the calls
        // that give the dtype they follow. A dtype that a call of the tables gives is the one
        // they measured.
        let mut carried_is_exact = matches!(expression.root(), Root::Call(root)
            if self.root_dtype(root).is_some());
        // The dtype in full that the elements of a body are of, followed beside what the walk
        // carries: that of a connected list or value, or the one a cast names, through the calls
        // that give the dtype they follow.
        let mut elements_dtype = self.input_dtype(expression.root());
        // The dtype in full of the value the expression has so far, where the walk follows it
        // exactly.
        let mut followed_exact = self.exact_of_root(expression.root(), excludes);
        // Whether schema resolution takes the root for a scalar, and then each method, judged
        // from the operands that each call does not leave out.
        let mut scalars = vec![match expression.root() {
            // A column that a body over the elements reads is the one value of its row.
            Root::Call(root) => {
                is_a_scalar_root_at_schema_resolution(root, &root_arguments)
                    || self.reads_the_value_of_a_row(root, excludes)
            }
            Root::Input(name) => !self.is_input_list(name),
            Root::Hole => false,
        }];
        for (at, method) in expression.methods().iter().enumerate() {
            self.path.push(Segment::Method(at));
            // A method that the walk goes past without its arguments gives no scalar.
            scalars.push(false);
            self.in_a_window = window_around || over_at.is_some_and(|over| at < over);
            let in_receiver = rolling_at.is_some_and(|last| at < last);
            self.receiver_of_rolling = if in_receiver {
                in_the_receiver
            } else {
                around_receiver
            };
            let method_context = if in_receiver {
                receiver_context
            } else {
                context
            };
            // `exclude` follows a selection and no other expression, which Python refuses as it
            // builds it, whatever the expression gives.
            if method.entry_id() == "Expr.exclude"
                && !matches!(expression.root(), Root::Hole)
                && !(at < excludes
                    && matches!(expression.root(), Root::Call(root) if may_be_excluded_from(root)))
            {
                let refusal = rule_refusal(Rule::ExcludeFollowsASelection);
                self.refuse(&refusal, false);
                calls.push(WalkedCall {
                    follows: None,
                    verdict: Some(Verdict::Refused(refusal)),
                });
                held_fields.push(None);
                held_names.push(None);
                cur = Cur::Dead;
                last_end = None;
                self.path.pop();
                continue;
            }
            if let Some(refusal) = self.refused_in_a_join(method, context)? {
                self.refuse(&refusal, false);
                calls.push(WalkedCall {
                    follows: None,
                    verdict: Some(Verdict::Refused(refusal)),
                });
                held_fields.push(None);
                held_names.push(None);
                cur = Cur::Dead;
                last_end = None;
                self.path.pop();
                continue;
            }
            // What follows a root, or a call given an expression, that gives no expression is
            // none either.
            if root_gives_none || arguments_gave_none {
                calls.push(WalkedCall::not_asked());
                held_fields.push(None);
                held_names.push(None);
                cur = Cur::Dead;
                self.path.pop();
                continue;
            }
            if at < excludes
                && let Root::Call(root) = expression.root()
                && method.entry_id() == "Expr.exclude"
            {
                let selection = selected(root, &expression.methods()[..=at], self.against());
                // In a body over the elements, `first()` alone is the element, and with an
                // `exclude` after it a column: no dtype before the `exclude` is said of it.
                let of_the_element = self.in_a_body_of_elements()
                    && super::selection::is_read_as_the_element_of_elements(root);
                let mut excluded =
                    self.excluded(selection, method_context, &mut cur, &mut last_end)?;
                if of_the_element {
                    excluded.walked_call.follows = None;
                }
                gives_no_expression |= excluded.none;
                arguments_gave_none |= excluded.none;
                calls.push(excluded.walked_call);
                listed = excluded.names;
                listed_is_dynamic = listed.is_none();
                name = match listed.as_deref() {
                    Some([one]) => Some(one.clone()),
                    _ => None,
                };
                unit = excluded.dtype.as_ref().and_then(unit_of);
                width = match &excluded.dtype {
                    Some(Dtype::Array(_, width)) => Some(*width),
                    _ => None,
                };
                zone = excluded
                    .dtype
                    .as_ref()
                    .and_then(|dtype| self.zone_of_dtype(dtype));
                decimal_of_start = match &excluded.dtype {
                    Some(Dtype::Decimal(precision, scale)) => Some((*precision, *scale)),
                    _ => None,
                };
                categories = excluded
                    .dtype
                    .as_ref()
                    .and_then(|dtype| self.hold_categories(dtype));
                string = None;
                carried.clone_from(&excluded.dtype);
                followed_exact = excluded.dtype.clone().filter(is_known_in_full);
                fields = excluded
                    .dtype
                    .as_ref()
                    .and_then(Fields::held_by)
                    .map(|found| self.hold(found));
                held_fields.push(fields);
                held_names.push(listed.clone());
                self.path.pop();
                continue;
            }
            // The dtype of the column or the typed literal at the root, which the method that
            // follows it directly follows as it is.
            let received = match expression.root() {
                Root::Call(root) if at == 0 && literal_without_dtype(root).is_none() => {
                    self.root_dtype(root).map(Cow::into_owned)
                }
                _ => None,
            };
            // The body of a list or an array is walked in the scope of the elements of what it
            // follows.
            let elements = admitted_entry(method)
                .body_parameter()
                .map(|(_, body)| body)
                .filter(|body| body.is_over_elements())
                .map(|over| {
                    // After a cast to a nested dtype, the class can be that of the value before it.
                    let cast = holds_a_nested_cast(expression, at);
                    self.scope_of_the_elements(
                        over,
                        Followed {
                            class: match &cur {
                                Cur::Value { dtype, .. } => *dtype,
                                _ => None,
                            },
                            received: received.as_ref().filter(|_| !cast),
                            exact: followed_exact.as_ref(),
                            carried: carried
                                .as_ref()
                                .filter(|_| carried_is_exact && !cast)
                                .or(elements_dtype.as_ref()),
                            unit,
                            zone,
                            decimal: decimal_of_start.filter(|_| at == excludes),
                            width,
                            fields,
                            categories,
                            holds_a_nested_cast: cast,
                        },
                    )
                });
            // The items of a struct body are walked in the scope of the fields of what the call
            // follows, inside the scopes around it.
            let takes_struct_items = admitted_entry(method).takes_struct_items();
            let receiver_fields = fields
                .filter(|_| {
                    !matches!(&cur, Cur::Value { dtype: Some(class), .. } if class.is_of_structs())
                })
                .map(|at| self.fieldsets[at.0].clone());
            let scope = if takes_struct_items {
                let values = self.receiver_values(&cur, expression, at);
                Some(BodyScope::Fields(FieldScope {
                    fields: receiver_fields.clone(),
                    may_be_one: values.is_some_and(|values| values.may_be_one),
                    held: values.map(|values| values.held).unwrap_or_default(),
                }))
            } else {
                elements.map(BodyScope::Elements)
            };
            let mut arguments = self.arguments(method, values_end, scope.as_ref())?;
            if takes_struct_items
                && let Some((item, rule)) = self.struct_item_refused(
                    StructBody {
                        method,
                        arguments: &arguments,
                        cur: &cur,
                        expression,
                        at,
                        planned_as_a_scalar: scalars[at],
                    },
                    method_context,
                )
            {
                let refusal = rule_refusal(rule);
                let of_the_call = self.path.len();
                if let Some((parameter, place)) = item {
                    self.path.push(Segment::Parameter(parameter.to_owned()));
                    self.path.push(place);
                }
                self.refuse(&refusal, false);
                self.path.truncate(of_the_call);
                calls.push(WalkedCall {
                    follows: None,
                    verdict: Some(Verdict::Refused(refusal)),
                });
                held_fields.push(None);
                held_names.push(None);
                cur = Cur::Dead;
                self.path.pop();
                continue;
            }
            if let Some((parameter, refusal)) = Walker::constant_body_refused(method) {
                self.path.push(Segment::Parameter(parameter.to_owned()));
                self.refuse(&refusal, false);
                self.path.pop();
                calls.push(WalkedCall {
                    follows: None,
                    verdict: Some(Verdict::Refused(refusal)),
                });
                held_fields.push(None);
                held_names.push(None);
                cur = Cur::Dead;
                self.path.pop();
                continue;
            }
            // A call given what gives no expression is made as if it were not there, so what it
            // gives is not told, nor is what follows it, unless it leaves that input
            // out.
            if gives_none_given(method, &arguments, true) {
                gives_no_expression = true;
                arguments_gave_none = true;
                calls.push(WalkedCall::not_asked());
                held_fields.push(None);
                held_names.push(None);
                cur = Cur::Dead;
                self.path.pop();
                continue;
            }
            // The items are no operands of the call: what they write is what the struct it gives
            // is made of, and its values are those of the struct it follows.
            let struct_items = if takes_struct_items {
                let made = self.struct_items_made(method, &arguments, receiver_fields.as_ref());
                arguments.clear();
                made
            } else {
                Vec::new()
            };
            let mut arguments = without_what_is_left_out(method, arguments);
            scalars[at + 1] = is_scalar_at_schema_resolution_after(scalars[at], method, &arguments);
            let receiver_class = match &cur {
                Cur::Value { dtype, .. } => *dtype,
                _ => None,
            };
            self.adapt_string_literals(method.entry_id(), receiver_class, &mut arguments);
            self.strings_of_a_strict_replacement(method, &mut arguments);
            self.record_a_value_without_dtype(&arguments);
            // The body is no operand of the call: it is taken out of what the call is given.
            let elements = match &scope {
                Some(BodyScope::Elements(elements)) => Some(elements),
                _ => None,
            };
            let body = elements.and_then(|scope| {
                self.take_the_body(
                    method,
                    &mut arguments,
                    expression,
                    at,
                    scope,
                    branches_are_one,
                )
            });
            // What a call of a body gives is a scalar where the value it follows is and the body
            // reads no column, whatever the body gives of each element.
            if let Some(body) = &body {
                scalars[at + 1] =
                    is_scalar_at_schema_resolution_after(scalars[at], method, &arguments)
                        && !(body.reads_a_column && body.outermost);
            }
            if let Some((_, operand)) = arguments.iter().find(|(name, _)| name == "statement") {
                values_adapt_as.push((operand.dtype, operand.adapts_as));
                values_dynamic.push(
                    operand.literal_without_dtype.is_some()
                        || operand.dynamic
                        || operand.fields.is_some_and(|at| {
                            self.fieldsets[at.0].has_a_literal_without_dtype_field()
                        }),
                );
            }
            let follows_dynamic = dynamic;
            // The first method follows the root, and a later one what a call gives.
            let receiver_literal_without_dtype = adapts_as.filter(|literal| {
                at == 0 || is_followed_as_a_literal(admitted_entry(method), *literal, &arguments)
            });
            // A condition whose predicates and values are all scalars gives a scalar whether
            // or not Polars drops its predicates, so what follows it need not wait on that.
            // Values that are many are many whether or not Polars drops the predicates.
            let all_scalar = matches!(
                &cur,
                Cur::Condition { scalar: true, .. }
                    | Cur::Condition {
                        values_scalar: false,
                        ..
                    }
            );
            let receiver_result_length = match &cur {
                Cur::Value { result_length, .. } => Some(*result_length),
                _ => None,
            };
            // Polars decides some comparisons of missing values of a column of integers while it
            // coerces the types, for no value of the column is the literal: one with a float with a
            // non-zero fractional part, or with an integer that the dtype of the column cannot
            // hold. What it leaves is a constant repeated to the length of the column, which a join
            // refuses as not elementwise, for `repeat` is no elementwise call and the length is an
            // aggregate. Whether the key is one is for what ends the expression to say: a key that
            // is a scalar, as the count or the sum of the comparison is, is taken whole. Where the
            // dtype of the column is not known the expression says so, and the walk does not judge
            // the key.
            match fold_of_a_missing_comparison(expression, at, &cur, &arguments, self.questions)? {
                Fold::Repeats => folds_to_a_repeat = true,
                Fold::Undecided => self.undecided_folds += 1,
                Fold::Kept => {}
            }
            let fields_followed: Option<Fields> = fields.map(|at| self.fieldsets[at.0].clone());
            if method.entry_id() == "Expr.struct.unnest"
                && fields_followed.as_ref().is_some_and(Fields::is_empty)
            {
                gives_no_expression = true;
                arguments_gave_none = true;
            }
            let name_before = name.clone();
            // The column whose name `name.keep` keeps: the first the expression reads up to this
            // call.
            let root = root_through(expression, at + 1, self.reading());
            let entry = admitted_entry(method);
            // The difference of a scalar is a null, as no value comes before it.
            let null_kept = (null_so_far
                && (keeps_a_null(method) || entry.applies() == Applies::Condition))
                || (method.entry_id() == "Expr.diff"
                    && receiver_result_length == Some(ResultLength::Scalar));
            null_so_far = null_kept;
            // What a call gives of its body holds the categories of the body. The `List` that
            // `list.filter` gives has its categories in its dtype.
            let made = match &body {
                Some(body) => body.operand.categories,
                None => self.categories_after(method, receiver_class, categories, &arguments),
            };
            self.condition_categories = None;
            let rolled = receiver_of_a_rolling(expression, at, scalars[at]);
            let around_exact = followed_exact.clone();
            let (next, mut walked_call) = self.method(
                method,
                &arguments,
                method_context,
                cur,
                &mut last_end,
                Around {
                    branches_are_one,
                    receiver_literal_without_dtype,
                    follows_dynamic,
                    follows_dynamic_in_supertype: for_lookup == ForLookup::Dynamic,
                    follows_a_dynamic_value: dynamic_value,
                    unit,
                    width,
                    decimal: decimal_of_start.filter(|_| at == excludes),
                    widened,
                    zone,
                    fields,
                    struct_items: &struct_items,
                    categories,
                    string,
                    from_a_list,
                    received: received.as_ref(),
                    exact: around_exact.as_ref(),
                    // A list that has no class is asked of `list.eval` by the dtype in full that
                    // its elements are of.
                    carried: carried
                        .as_ref()
                        .or(elements_dtype.as_ref().filter(|_| body.is_some())),
                    output_name: name_before.as_deref(),
                    null_kept,
                    literal: is_made_of_literals(expression, at),
                    alone: held.is_some() || in_receiver,
                    rolled,
                    followed_by_an_aggregation: expression
                        .methods()
                        .get(at + 1)
                        .is_some_and(is_an_aggregation),
                    reads_no_column: root == RootName::Absent,
                    follows_a_null_literal: holds_a_null_literal(expression, at),
                    body,
                },
            )?;
            let held = self.condition_categories.take().or(made);
            self.told_categories(&mut walked_call, held);
            categories = self.categories_of_value(&next, Some(&walked_call));
            string = Walker::string_after(method, string);
            // What a call gives of such literals has a dtype of its own, and so does the root where
            // the call after it was not asked.
            let walked_call = match (receiver_class, receiver_result_length) {
                (Some(class), Some(result_length))
                    if receiver_literal_without_dtype.is_some()
                        && (at > 0 || walked_call.verdict().is_none()) =>
                {
                    walked_call.after_a_literal_of(class, result_length)
                }
                _ => walked_call,
            };
            // An aggregate that directly follows a literal at the root of the expression is a value
            // Polars settles as it folds the literal, as it settles the literal that stands alone
            // as a key. An aggregate after a call that kept the literal dynamic keeps it open, as
            // what gathers the values of a repeat or of a condition does.
            let settled_by_an_aggregate = at == 0
                && is_an_aggregation(method)
                && matches!(expression.root(), Root::Call(root)
                    if root.entry_id() == "polars.lit");
            let followed_for_lookup = if settled_by_an_aggregate {
                ForLookup::Concrete
            } else {
                for_lookup
            };
            let given_class = walked_call
                .verdict()
                .and_then(Verdict::allowance)
                .and_then(allowed::Allowance::result)
                .and_then(ResultDtype::class);
            let coerces_dynamic_literals = followed_for_lookup == ForLookup::Dynamic
                && arguments
                    .iter()
                    .any(|(name, _)| operand_adapts(entry, name))
                && arguments
                    .iter()
                    .filter(|(name, _)| operand_adapts(entry, name))
                    .all(|(_, operand)| operand.dynamic || operand.literal_without_dtype.is_some())
                && keeps_the_class(given_class, receiver_class);
            let beside =
                receiver_literal_without_dtype.and_then(|_| literals_beside(entry, &arguments));
            (dynamic, adapts_as) =
                if let Some((literal, beside)) = receiver_literal_without_dtype.zip(beside) {
                    let kept = literal_after(entry, literal, &beside, given_class);
                    (kept.is_some(), kept)
                } else {
                    let dynamic = dynamic_after(
                        entry,
                        &arguments,
                        follows_dynamic && !settled_by_an_aggregate,
                        receiver_class,
                        &walked_call,
                        &values_dynamic,
                        self.questions,
                    )?;
                    // A cumulative sum is made on the dtype the literal falls back to, and an array
                    // that holds the literal is none.
                    let kept = match method.entry_id() {
                        "When.then"
                        | "ChainedWhen.then"
                        | "Then.otherwise"
                        | "ChainedThen.otherwise" => literal_of_all(&values_adapt_as),
                        "Expr.cum_sum" => None,
                        _ => adapts_as
                            .filter(|literal| dynamic && given_class == Some(literal.alone())),
                    };
                    // Beside a null, and a float beside a Boolean, the literal is what the call
                    // gives, whichever comes first.
                    let kept = kept.or_else(|| {
                        literal_beside_none_with_a_dtype(
                            entry,
                            &arguments,
                            adapts_as,
                            receiver_class?,
                            given_class?,
                        )
                    });
                    (dynamic || kept.is_some(), kept)
                };
            // A cumulative sum is made on the dtype the literal falls back to, so that what it
            // gives is typed. A list keeps what it gathers through the calls that give
            // a list back.
            for_lookup = match followed_for_lookup {
                // A condition is such a literal where its values are, and no other is followed.
                _ if entry.applies() == Applies::Condition => match adapts_as {
                    Some(_) => ForLookup::Dynamic,
                    None => ForLookup::Concrete,
                },
                ForLookup::Dynamic
                    if matches!(method.entry_id(), "Expr.implode" | "Expr.repeat_by")
                        || reshape_dimensions(method).is_some_and(|given| given.len() > 1) =>
                {
                    ForLookup::Gathered
                }
                ForLookup::Dynamic
                    if (dynamic || coerces_dynamic_literals)
                        && !matches!(method.entry_id(), "Expr.cum_sum" | "Expr.fill_null") =>
                {
                    ForLookup::Dynamic
                }
                ForLookup::Gathered if keeps_the_class(given_class, receiver_class) => {
                    ForLookup::Gathered
                }
                _ => ForLookup::Concrete,
            };
            dynamic_value = match method.entry_id() {
                "Then.otherwise" | "ChainedThen.otherwise" => dynamic,
                // The structure refuses a method after a condition that has not ended.
                _ if entry.applies() == Applies::Condition => false,
                "Expr.cum_sum" => false,
                _ => dynamic && (dynamic_value || adapts_as.is_some()),
            };
            unit = unit_after(entry, unit, &walked_call);
            // A field read of an array has the width the field holds.
            width = walked_call
                .verdict()
                .and_then(Verdict::allowance)
                .and_then(allowed::Allowance::width)
                .or_else(|| width_after(method, width, &walked_call));
            // What a call makes of its body has the parts of the dtype that the walk says of it.
            let made_of_the_body = body.and_then(|_| {
                walked_call
                    .verdict()?
                    .allowance()?
                    .result()?
                    .dtype()
                    .cloned()
            });
            if let Some(Dtype::Array(_, of_the_body)) = &made_of_the_body {
                width = Some(*of_the_body);
            } else if let Some(body) = &body
                && matches!(body.over, Body::ArrayElements | Body::PrefixElements)
            {
                // The width of the value followed is that of `arr.eval` without `as_list` alone.
                width = width.filter(|_| body.gives == BodyGives::Arrayed && !body.as_list);
            }
            zone = self.zone_after(entry, zone, &walked_call);
            // A condition is named for its first value as that value is walked, where the walk
            // gives the value a name; where it gives none, the name taken at the root
            // stands.
            if method.entry_id() == "When.then"
                && matches!(expression.root(), Root::Call(root) if root.entry_id() == "polars.when")
                && !gives_no_expression
                && held_names.len() == 1
                && let Some((_, value)) = arguments
                    .iter()
                    .find(|(parameter, _)| parameter == "statement")
                && let Some(at) = value.name
            {
                let said = self.names[at.0].clone();
                name = Some(said.clone());
                listed = Some(vec![said]);
                held_names[0].clone_from(&listed);
            }
            name = name_after(method, name, fields_followed.as_ref(), &root);
            // An unnest of a struct whose fields are not known gives as many columns as it has.
            listed_is_dynamic |=
                method.entry_id() == "Expr.struct.unnest" && fields_followed.is_none();
            listed = if listed_is_dynamic {
                None
            } else {
                names_after(method, listed.as_deref(), fields_followed.as_ref(), &root)
            };
            // What the method followed: the fields of a `Struct`, where the walk knows them, say
            // more of it than the dtype it was read with.
            let followed = fields_followed
                .as_ref()
                .filter(|_| receiver_class == Some(Representative::Struct))
                .map(Fields::dtype)
                .or_else(|| carried.take());
            carried = if is_rolling(method) && walked_call.verdict().is_none() {
                // A receiver of no class, which the call is not asked of.
                match rolled {
                    Rolled::Scalar => followed,
                    Rolled::Column | Rolled::NotAScalar => {
                        followed.map(|dtype| Dtype::List(Box::new(dtype)))
                    }
                }
            } else {
                carried_after(method, followed, &walked_call)
            };
            // A cast gives the dtype it names, whatever it follows, which the class of the
            // tables does not say of a list.
            elements_dtype = match cast_dtype(method) {
                Some(named) => Some(named.clone()),
                None => elements_dtype
                    .filter(|_| keeps_the_dtype_in_full(method))
                    .and_then(|followed| carried_after(method, Some(followed), &walked_call)),
            };
            carried_is_exact = match &body {
                Some(_) => carried.as_ref().is_some_and(is_known_in_full),
                None => carried_is_exact && keeps_the_dtype_in_full(method),
            };
            followed_exact = exact_after(method, followed_exact);
            fields = match &made_of_the_body {
                Some(made) => Fields::held_by(made).map(|found| self.hold(found)),
                None => self.fields_after(&walked_call),
            };
            held_fields.push(fields);
            held_names.push(listed.clone());
            widened = widens(entry, &arguments, receiver_result_length, &next, widened);
            if branches_are_one
                && all_scalar
                && matches!(
                    method.entry_id(),
                    "Then.otherwise" | "ChainedThen.otherwise"
                )
            {
                branches_are_one = false;
            }
            // An aggregation of what a condition of identical values may give is a scalar however
            // the optimizer treats the condition. It is a scalar by its own nature. A scalar after
            // a method that follows the condition and keeps its length is only the scalar that the
            // condition may be, which is not counted.
            if branches_are_one && is_an_aggregation(method) {
                branches_are_one = false;
            }
            cur = next;
            self.counted_as_the_elements(&mut cur, false);
            calls.push(walked_call);
            self.path.pop();
        }
        self.receiver_of_rolling = around_receiver;
        self.in_a_window = window_around;
        // A condition that has no `otherwise` and holds a numeric literal without an explicit dtype
        // beside a value of another dtype has no dtype to give, and Polars may find none for the
        // two.
        // A condition of categoricals and enums that ends without `otherwise` gives what Polars
        // makes of its values and a null, which may refuse it.
        let mut condition_categories: Option<(Option<Representative>, Option<CategoriesAt>)> = None;
        if let Cur::Condition {
            values,
            read,
            structs,
            ..
        } = &cur
        {
            match self.folded(values, read, structs, false) {
                Some(Ok((class, held))) => {
                    // What a condition of dtypes that the walk knows no supertype of gives, or
                    // whether Polars finds one, is not known.
                    if class.is_none() && !matches!(last_end, Some(Ending::Refused(_))) {
                        last_end = Some(Ending::NotKnown(Unknown::TheResultsDtype));
                    }
                    let held = held.and_then(|held| self.hold_categories(&held));
                    condition_categories =
                        Some((class, categories::held_by_the_class(class, held)));
                }
                Some(Err((rule, said))) => {
                    let refusal = rule_refusal_because(rule, &said);
                    self.refuse(&refusal, false);
                    last_end = Some(Ending::Refused(refusal));
                }
                None => {}
            }
        }
        if let Cur::Condition { values, .. } = &cur
            && condition_categories.is_none()
            && unify(values).is_none()
            && values.iter().any(|(_, literal)| literal.is_some())
            && !matches!(last_end, Some(Ending::Refused(_)))
        {
            last_end = Some(Ending::NotKnown(Unknown::TheResultsDtype));
        }
        // An expression that goes on from a connected list and still gives a count of its values is
        // the values of another table, which the words of a refusal of it say.
        let of_a_list = from_a_list
            && matches!(
                &cur,
                Cur::Value {
                    result_length: ResultLength::Counted,
                    ..
                }
            );
        if of_a_list {
            self.of_lists.push(location.clone());
        }
        // An unnest anywhere in a join's key, inside a condition too, leaves the key not told.
        if self.keyed_unnests > keyed_before && !matches!(last_end, Some(Ending::Refused(_))) {
            last_end = Some(Ending::NotKnown(Unknown::AnUnnestAsAKey));
        }
        // What a comparison that Polars decides leaves, where the expression goes on to end with a
        // value for each row, is as many constants as the column has values, which a key that holds
        // one, at any depth, is not elementwise for.
        if folds_to_a_repeat
            && matches!(
                &cur,
                Cur::Value {
                    result_length: ResultLength::FrameLength,
                    ..
                }
            )
        {
            self.repeated_comparisons += 1;
        }
        let mut ending = None;
        if held.is_some() && !matches!(cur, Cur::Dead) {
            // A value of a condition in a filter need be a Boolean only where
            // the condition ends the predicate.
            let asked = held == Some(true)
                || (context != Context::inside(Outer::Filter, Nested::ConditionValue)
                    && context != Context::inside(Outer::Having, Nested::ConditionValue));
            if asked {
                ending = last_end;
            }
            // Polars keeps a numeric literal without an explicit dtype open through the calls that
            // keep it so, as `dyn float` in the dtype of a join's key, which it does not match with
            // the dtype the other table's key resolves to: such a key is not told.
            if dynamic
                && !expression.methods().is_empty()
                && matches!(context.outer(), Outer::JoinLeft | Outer::JoinRight)
                && context.nested().is_none()
                && matches!(
                    ending,
                    Some(Ending::Allowed | Ending::NotKnown(Unknown::TheResultsDtype)) | None
                )
            {
                ending = Some(Ending::NotKnown(Unknown::ALiteralWithoutDtypeInAKey));
                // What the key holds is the reason it is not told, rather than the dtype a call
                // after a condition of a dynamic literal and another value may lack, which it is
                // the first of to say.
                if !not_known_before {
                    self.not_known = None;
                }
            }
            if let Some(Ending::Refused(refusal)) = &ending
                && is_about_counts(refusal)
                && !self.a_length_may_refuse()
            {
                ending = None;
            }
            if let Some(Ending::Refused(refusal)) = &ending {
                let refusal = if of_a_list {
                    refusal_of_a_connected_list(refusal)
                } else {
                    refusal.clone()
                };
                self.refuse(&refusal, true);
                ending = Some(Ending::Refused(refusal));
            } else if let Some(Ending::NotKnown(unknown)) = &ending {
                self.blind(format!(
                    "whether the expression may end in its context is not known: {unknown}"
                ));
            }
            // A join's key that holds an aggregate beside a column, or a column
            // compared with a null, is not elementwise, which only the whole key
            // shows.
            // A column of the dtype Null holds a null in every row, so what compares it with a
            // null or a column leaves no value to replace, though it is a column to an aggregate
            // beside it.
            let as_read = self
                .read_against()
                .and_then(|schema| with_null_columns_as_literals(expression, schema));
            // A key that is wholly a scalar is taken whole, whatever the aggregate that makes it
            // is given, as it is for the aggregate beside a column.
            let repeats = self.repeated_comparisons > repeated_before
                && !wholly_scalar(expression, expression.methods().len(), true);
            let comparisons = if self.undecided_folds > undecided_before {
                Comparisons::SomeUndecided
            } else {
                Comparisons::AllJudged
            };
            // Polars reads the `partition_by` of a window in a group by by what it holds, so a key
            // whose bins the data decide is refused there even where it is wholly a scalar.
            let bins_in_a_partition = context.is_a_group_window_key()
                && context.nested() == Some(Nested::PartitionBy)
                && holds_what_polars_evaluates(expression, &bins_by_the_data);
            // An expression that holds what gives no expression is judged without it, which the
            // syntax of the whole does not show.
            if self.gave_no_expression == none_before
                && (is_not_elementwise(
                    expression,
                    as_read.as_ref().unwrap_or(expression),
                    comparisons,
                ) || repeats
                    || bins_in_a_partition)
                && !(context.is_a_group_window_key() && self.has_no_key())
                && let Err(refusal) = rule_forbids_a_key_known_not_elementwise(context)
            {
                self.refuse(&refusal, true);
                ending = Some(Ending::Refused(refusal));
            }
        }
        let next = match &cur {
            Cur::Value {
                dtype: Some(dtype),
                result_length,
                ..
            } => Some(After::Value {
                dtype: *dtype,
                result_length: *result_length,
            }),
            Cur::Condition { state, .. } => Some(After::Condition(*state)),
            _ => None,
        };
        let count = match &cur {
            Cur::Value {
                dtype: Some(_),
                result_length: ResultLength::Counted,
                count,
                ..
            } => Some(*count),
            _ => None,
        };
        // What gives no expression is no column, so it is named by no column it writes, an alias
        // after what gives none included.
        if gives_no_expression {
            name = None;
        }
        let held_here = held.is_some() && context == Context::step(Outer::Select);
        // The keys of a group by are as many as one another as the items of a select are.
        let held_location = (held_here
            || (held.is_some() && context == Context::step(Outer::GroupKey)))
        .then(|| location.clone());
        let mut item_names = None;
        if held_here {
            let names = self.names_written(expression, &calls, name.as_ref());
            item_names.clone_from(&names);
            let by_a_field = expression.methods().iter().any(|method| {
                matches!(
                    method.entry_id(),
                    "Expr.struct.field" | "Expr.struct.unnest" | "Expr.struct.__getitem__"
                )
            });
            self.written.push((location.clone(), names, by_a_field));
        }
        // The dtype in full of a column, a typed value or a call that gathers expressions, where
        // the expression is no more than it.
        let full_dtype = match expression.root() {
            // What a call gives of its body holds it in full.
            _ if expression
                .methods()
                .last()
                .is_some_and(|method| admitted_entry(method).body_parameter().is_some()) =>
            {
                carried.clone().filter(is_known_in_full)
            }
            // In a body over the elements, what the element or a column holds through the calls
            // that keep its dtype: what `list.eval` gives is a list of it, and `arr.eval` an
            // array.
            _ if self.in_a_body_of_elements() && carried_is_exact => {
                carried.clone().filter(is_known_in_full)
            }
            Root::Call(root) if expression.methods().is_empty() => match root.entry_id() {
                "polars.concat_list"
                | "polars.concat_arr"
                | "polars.datetime_ranges"
                | "polars.linear_spaces"
                | "polars.list" => calls
                    .first()
                    .and_then(|walked_call| {
                        walked_call
                            .verdict()?
                            .allowance()?
                            .result()?
                            .dtype()
                            .cloned()
                    })
                    // A dtype with a part the walk does not know is not one it holds in full.
                    .filter(|dtype| !dtype_name(dtype).contains('?')),
                _ => self.root_dtype(root).map(Cow::into_owned),
            },
            _ => None,
        };
        // Every insertion point of an expression in a receiver is in that receiver.
        // Every insertion point of an expression in a body over the elements has the aggregation
        // context.
        let receiver = match around_receiver {
            Some(_) => Some((context, usize::MAX)),
            None if self.in_a_body_of_elements() => Some((context, usize::MAX)),
            None => rolling_at.map(|last| (receiver_context, last)),
        };
        let scalar_at_schema_resolution = scalars.last() == Some(&true);
        self.walked.push(WalkedExpression {
            location,
            context: Context::from_context_positions(&self.context_positions),
            receiver,
            calls,
            next,
            scalars_at_schema_resolution: scalars,
            ending,
            count,
            fields: held_fields
                .iter()
                .map(|at| at.map(|at| self.fieldsets[at.0].clone()))
                .collect(),
            output_name: name.clone(),
            names: held_names,
            item_names,
            gives_none: gives_no_expression,
            in_a_body: self.is_in_a_body_here(),
        });
        let name_at = name.clone().map(|held| {
            self.names.push(held);
            NameAt(self.names.len() - 1)
        });
        // What gives no expression is left out by what holds it, as Polars does: it is no value to
        // judge, and what holds it cannot be told without it.
        if gives_no_expression {
            self.gave_no_expression += 1;
            // What holds it leaves it out or gives none itself, so what it did not know does not
            // matter, and it is told where no expression holds it.
            self.not_known = not_known_at_the_start;
            if self.expression_depth == 1 && !self.none_is_left_out {
                self.blind("`struct.unnest` of a `Struct` with no fields, or a function that selects no column, gives no expression");
            }
            return Ok(Operand {
                gives_none: true,
                ..unsaid
            });
        }
        let decimal = match expression.root() {
            Root::Call(root) if expression.methods().is_empty() => self.root_decimal(root),
            _ => None,
        };
        let full = full_dtype.map(|dtype| self.hold_full(dtype));
        let exact = followed_exact.map(|dtype| self.hold_full(dtype));
        let carried = carried.map(|dtype| self.hold_full(dtype));
        let operand = match cur {
            Cur::Value {
                dtype,
                result_length,
                count,
                taken,
            } => Operand {
                dtype,
                literal_without_dtype: match expression.root() {
                    Root::Call(root) if expression.methods().is_empty() => {
                        literal_without_dtype(root)
                    }
                    _ => None,
                },
                adapts_as,
                dynamic,
                dynamic_in_supertype: for_lookup == ForLookup::Dynamic,
                gathered_dynamic: for_lookup == ForLookup::Gathered,
                result_length,
                scalar_at_schema_resolution,
                literal: is_made_of_literals(expression, expression.methods().len()),
                count,
                taken,
                // What was not asked has no shape that can be counted on.
                known: dtype.is_some(),
                reliable: dtype.is_some() && !branches_are_one,
                zone,
                unit,
                width,
                decimal,
                fields,
                full,
                exact,
                categories,
                string,
                carried: carried.filter(|_| dtype.is_none()),
                name: name_at,
                gives_none: false,
            },
            Cur::Condition {
                values,
                broadcast_length,
                taken,
                widths,
                scalar,
                values_scalar,
                ..
            } => Operand {
                dtype: match condition_categories {
                    Some((class, _)) => class,
                    None => unify(&values),
                },
                literal_without_dtype: None,
                adapts_as: literal_of_all(&values),
                dynamic,
                dynamic_in_supertype: for_lookup == ForLookup::Dynamic,
                gathered_dynamic: false,
                // A condition that is given one value for each group, and gives one for each, as
                // its predicates and its values are scalars, is a scalar in a group and in a key
                // of a window grouping; elsewhere it is the rows, as what is made of a scalar and
                // rows is.
                result_length: if broadcast_length.0 == ResultLength::Counted {
                    ResultLength::Counted
                } else if self.a_scalar_condition_stays_scalar(context) && scalar && values_scalar {
                    ResultLength::Scalar
                } else {
                    ResultLength::FrameLength
                },
                scalar_at_schema_resolution,
                literal: false,
                count: broadcast_length.1,
                taken,
                known: true,
                reliable: !branches_are_one,
                zone: None,
                unit: None,
                decimal: None,
                fields: None,
                full: None,
                exact: None,
                categories: condition_categories.and_then(|(_, held)| held),
                string: None,
                carried: None,
                name: name_at,
                gives_none: false,
                // The width the arrays among the values share, where they are of one.
                width: widths
                    .iter()
                    .zip(&values)
                    .filter(|(_, (class, _))| matches!(class, Some(Representative::Array(_))))
                    .map(|(width, _)| *width)
                    .reduce(|first, other| if first == other { first } else { None })
                    .flatten(),
            },
            Cur::Dead => unsaid,
        };
        // What an item of a select gives is broadcast with what the others give. The result
        // length of a key is known where its dtype is not.
        if let Some(location) = held_location {
            if context == Context::step(Outer::GroupKey) {
                self.key_lengths
                    .push((location.clone(), operand.result_length));
            }
            if operand.known && operand.reliable {
                self.selected
                    .push((location, operand.result_length, operand.count));
            }
        }
        Ok(operand)
    }

    /// Asks the tables about an expression whose root is the connected input
    /// `name`, which the run makes a literal of its dtype. `cur` and `last_end`
    /// are what the expression has afterwards, as for any other root.
    fn input_root(
        &mut self,
        name: &str,
        context: Context,
        cur: &mut Cur,
        last_end: &mut Option<Ending>,
    ) -> Result<WalkedCall, EngineError> {
        let Some(literal) = self.inputs.literal(name) else {
            self.blind(format!("no connected input is named {name:?}"));
            return Ok(WalkedCall::not_asked());
        };
        let (dtype, result_length) = match literal {
            InputLiteral::Value(dtype) => (dtype, ResultLength::Scalar),
            InputLiteral::List(dtype) => (dtype, ResultLength::Counted),
        };
        let Some(class) = Representative::of(dtype) else {
            self.blind(format!(
                "the dtype of the connected input {name:?} is not supported"
            ));
            return Ok(WalkedCall::not_asked());
        };
        let verdict = allowed::offer_input(
            &InsertionPoint::new(context, After::Root),
            class,
            result_length,
            self.questions,
        )?;
        match &verdict {
            Verdict::Refused(refusal) => {
                self.refuse(refusal, false);
                *cur = Cur::Dead;
            }
            Verdict::Allowed(allowance) => {
                *last_end = Some(allowance.can_end().clone());
                *cur = Cur::Value {
                    dtype: Some(class),
                    result_length: allowance.result_length(),
                    count: Count::NotKnown,
                    taken: Taken::default(),
                };
            }
        }
        Ok(WalkedCall {
            follows: Some(After::Root),
            verdict: Some(verdict),
        })
    }

    /// Asks whether `method` may stand after what `cur` has, and gives what the
    /// expression has after it.
    pub(super) fn method(
        &mut self,
        method: &Call,
        arguments: &[(String, Operand)],
        context: Context,
        cur: Cur,
        last_end: &mut Option<Ending>,
        around: Around<'_>,
    ) -> Result<(Cur, WalkedCall), EngineError> {
        let Around {
            branches_are_one,
            receiver_literal_without_dtype,
            follows_dynamic,
            unit,
            width,
            decimal,
            zone,
            fields,
            struct_items,
            from_a_list,
            output_name,
            null_kept,
            received,
            exact,
            categories: receiver_categories,
            carried,
            rolled,
            body,
            ..
        } = around;
        // What the call says of a struct: the fields it follows, the names and integers it is
        // given.
        let fields_followed: Option<Fields> = fields.map(|at| self.fieldsets[at.0].clone());
        let followed_categories: Option<Dtype> = self.categories_at(receiver_categories).cloned();
        let entry = admitted_entry(method);
        let names = names(method, entry);
        let integer_arguments = integers(method, entry);
        let floats = floats(method, entry);
        let parsed_dtype = parsed_dtype(method, entry);
        let mut constants = constants(method, entry);
        // The rule on the base of `str.to_integer` judges every literal, whatever its dtype, by
        // the integer that Polars casts it to.
        if entry.id().as_str() == "Expr.str.to_integer"
            && let Some(base) = base_of_a_literal(method, self.questions)?
        {
            for (name, constant) in &mut constants {
                if *name == "base" {
                    *constant = Constant::Integer(base);
                }
            }
        }
        // What the method follows is the values of another table where the expression, with a
        // connected list at its root, still gives a count of its values.
        let receiver_listed = from_a_list
            && matches!(
                &cur,
                Cur::Value {
                    result_length: ResultLength::Counted,
                    ..
                }
            );
        let involves_a_list = receiver_listed || self.is_given_a_list(method, arguments);
        if is_rolling(method) && !matches!(cur, Cur::Dead) && self.in_a_body_of_elements() {
            let refusal = rule_refusal(Rule::RollingStandsInNoElementBody);
            self.refuse(&refusal, false);
            return Ok((
                Cur::Dead,
                WalkedCall {
                    follows: None,
                    verdict: Some(Verdict::Refused(refusal)),
                },
            ));
        }
        // The index column and the durations of `Expr.rolling` are judged whatever the dtype of
        // what it follows.
        if is_rolling(method)
            && !matches!(cur, Cur::Dead)
            && let Some((parameter, rule, said)) = self.rolling_refused(method)?
        {
            let refusal = rule_refusal_because(rule, &said);
            self.path.push(Segment::Parameter(parameter.to_owned()));
            self.refuse(&refusal, false);
            self.path.pop();
            return Ok((
                Cur::Dead,
                WalkedCall {
                    follows: None,
                    verdict: Some(Verdict::Refused(refusal)),
                },
            ));
        }
        if let Some(refusal) =
            self.refused_before_the_tables(method, arguments, context, &cur, around)?
        {
            self.refuse(&refusal, false);
            return Ok((
                Cur::Dead,
                WalkedCall {
                    follows: None,
                    verdict: Some(Verdict::Refused(refusal)),
                },
            ));
        }
        // The bins of a binning method are of the dtype that its labels and breakpoints say, and
        // Polars refuses some of them beside the column.
        // Only a binning method needs the dtype in full of what it follows.
        let binned = if bin_parameter(method.entry_id()).is_none() {
            None
        } else {
            let class = match &cur {
                Cur::Value { dtype, .. } => *dtype,
                _ => None,
            };
            // A numeric literal without an explicit dtype has no dtype in full until Polars
            // settles it, which the class it has alone does not say.
            let full = received.cloned().or_else(|| {
                self.dtype_of_parts(
                    class
                        .filter(|_| receiver_literal_without_dtype.is_none() && !follows_dynamic)?,
                    Parts {
                        unit,
                        zone,
                        decimal,
                        width,
                        fields,
                        categories: receiver_categories,
                    },
                )
            });
            // The breakpoints are written into fields, which take an exact dtype alone.
            let mut binned = self.binned(method, class, full)?;
            if exact.is_none() {
                binned.bins.breakpoint = binned.bins.breakpoint.map(of_the_class_alone);
            }
            Some(binned)
        };
        if let Some((rule, said)) = binned.as_ref().and_then(|binned| binned.refused.clone()) {
            let refusal = rule_refusal_because(rule, &said);
            self.refuse(&refusal, false);
            return Ok((
                Cur::Dead,
                WalkedCall {
                    follows: None,
                    verdict: Some(Verdict::Refused(refusal)),
                },
            ));
        }
        let bins = binned.as_ref().map(|binned| &binned.bins);
        // `Datetime` values in two zones that a method is given to compare, subtract, fill or bind
        // by one another have no dtype in common.
        let clash = self
            .zone_clash(entry, arguments, zone)
            .or_else(|| self.condition_zone_clash(entry, &cur, arguments));
        let clash_of_zones = clash
            .as_ref()
            .map(|(first, second)| (first.as_str(), second.as_str()));
        // The zone of the `Datetime` the call follows, which a `Duration` given to it is read in.
        let zone_name = match zone {
            Some(Zone::Named(at)) => Some(self.zones[at].clone()),
            _ => None,
        };
        // A numeric literal without an explicit dtype that a method takes another operand beside
        // adapts to it, as the dtype of that operand where it fits it, or keeps the dtype it has
        // alone, as the base of a power does. Where there is no such operand the tables, measured
        // with typed columns, cannot say what it follows.
        // Beside another such literal it has the dtype that Polars gives the two.
        let beside = receiver_literal_without_dtype.and_then(|_| literals_beside(entry, arguments));
        let follows_a_pair = beside.is_some();
        let cur = match (cur, receiver_literal_without_dtype) {
            (
                Cur::Value {
                    result_length,
                    count,
                    taken,
                    ..
                },
                Some(literal),
            ) if follows_a_pair => Cur::Value {
                dtype: beside.map(|beside| dtype_beside_literals(entry, literal, &beside)),
                result_length,
                count,
                taken,
            },
            (
                Cur::Value {
                    result_length,
                    count,
                    taken,
                    dtype: alone,
                },
                Some(literal),
            ) if takes_an_operand(entry)
                && arguments.iter().any(|(name, _)| !is_count(entry, name)) =>
            {
                let besides: Vec<(Receiver, &Operand)> = arguments
                    .iter()
                    .filter_map(|(name, operand)| {
                        receiver_beside(entry, name, literal).map(|beside| (beside, operand))
                    })
                    .collect();
                // A literal that is extended by a typed constant keeps its dtype too.
                let keeps = entry.id().as_str() == "Expr.extend_constant"
                    || !besides.is_empty()
                        && besides.iter().all(|(beside, _)| *beside == Receiver::Keeps);
                let dtype = if keeps {
                    alone
                } else {
                    besides
                        .iter()
                        .filter(|(beside, operand)| {
                            *beside == Receiver::Adapts && operand.adapts_as.is_none()
                        })
                        .map(|(_, operand)| operand.dtype)
                        .collect::<Option<Vec<_>>>()
                        .and_then(|dtypes| match dtypes.as_slice() {
                            [dtype, others @ ..] if others.iter().all(|other| other == dtype) => {
                                literal.beside(*dtype)
                            }
                            _ => None,
                        })
                };
                // A literal that stays no dtype beside values for each row is a value for each row
                // with them, as it is where its dtype is known.
                let result_length = if dtype.is_none()
                    && result_length == ResultLength::Scalar
                    && besides.iter().any(|(_, operand)| {
                        operand.known && operand.result_length == ResultLength::FrameLength
                    }) {
                    ResultLength::FrameLength
                } else {
                    result_length
                };
                Cur::Value {
                    dtype,
                    result_length,
                    count,
                    taken,
                }
            }
            // A numeric literal without an explicit dtype that is cast has the dtype it is cast to.
            (
                Cur::Value {
                    result_length,
                    count,
                    taken,
                    ..
                },
                Some(_),
            ) if entry.id().as_str() == "Expr.cast" => Cur::Value {
                dtype: match method.argument("dtype") {
                    Some(Value::Dtype(dtype)) => Representative::of(dtype.as_dtype()),
                    _ => None,
                },
                result_length,
                count,
                taken,
            },
            (other, _) => other,
        };
        // A call with a body takes a `List` or an `Array`, as its namespace names, of every inner
        // dtype, one of no class among them, which the tables are asked of as they are of one of
        // `Int64`: the body says what it gives. Polars refuses the other of the two as it resolves
        // the schema, so such a value stays of no class, of which the walk cannot tell.
        let mut of_no_class = false;
        let cur = match (cur, &body, carried) {
            (
                Cur::Value {
                    dtype: None,
                    result_length,
                    count,
                    taken,
                },
                Some(body),
                Some(followed),
            ) if holds_the_elements_of(body.over, followed) => {
                of_no_class = true;
                Cur::Value {
                    dtype: Some(match body.over {
                        Body::ArrayElements => Representative::Array(Inner::Int64),
                        // `cumulative_eval` takes a value of every dtype.
                        Body::PrefixElements => Representative::Int64,
                        Body::ListElements | Body::GroupValues | Body::StructFields => {
                            Representative::List(Inner::Int64)
                        }
                    }),
                    result_length,
                    count,
                    taken,
                }
            }
            (other, _, _) => other,
        };
        let of_the_body = body.and_then(|body| self.body_result(&body));
        let after = match &cur {
            Cur::Dead => return Ok((Cur::Dead, WalkedCall::not_asked())),
            Cur::Value {
                dtype: None,
                result_length,
                count,
                taken,
            } => {
                // A numeric literal without an explicit dtype that the call follows has none beside
                // a date, a `Datetime`, a `Duration` or a `Time` it is given, where no dtype it
                // could take lets the call stand: Polars refuses it as it refuses it given to them.
                let refused = receiver_literal_without_dtype
                    .and_then(|literal| {
                        arguments
                            .iter()
                            .filter(|(name, operand)| {
                                operand.adapts_as.is_none()
                                    && receiver_beside(entry, name, literal)
                                        == Some(Receiver::Adapts)
                            })
                            .find_map(|(name, operand)| {
                                allowed::refused_for_every_receiver_without_dtype(
                                    entry,
                                    context,
                                    *result_length,
                                    (name.as_str(), operand.dtype?),
                                    literal,
                                    self.questions,
                                )
                                .transpose()
                            })
                    })
                    .transpose()?;
                if let Some(refusal) = refused {
                    self.refuse(&refusal, false);
                    return Ok((
                        Cur::Dead,
                        WalkedCall {
                            follows: None,
                            verdict: Some(Verdict::Refused(refusal)),
                        },
                    ));
                }
                self.blind(format!(
                    "the dtype of the expression before `{}` is not known",
                    entry.id().as_str()
                ));
                *last_end = None;
                self.without_dtype.push(self.here());
                // `Expr.rolling` gives one value for each row, whatever it follows.
                let (result_length, count, taken) = if is_rolling(method) {
                    (ResultLength::FrameLength, Count::NotKnown, Taken::default())
                } else {
                    (*result_length, *count, *taken)
                };
                return Ok((
                    Cur::Value {
                        dtype: None,
                        result_length,
                        count,
                        taken,
                    },
                    WalkedCall::not_asked(),
                ));
            }
            Cur::Value {
                dtype: Some(dtype),
                result_length,
                ..
            } => After::Value {
                dtype: *dtype,
                result_length: *result_length,
            },
            Cur::Condition { state, .. } => After::Condition(*state),
        };
        // A numeric literal without an explicit dtype that a method takes as an operand adapts to
        // what it follows. Its dtype is that of what the method follows where it fits it, and
        // otherwise not known to the tables, unless it counts rows.
        let receiver = match &cur {
            Cur::Value { dtype, .. }
                if receiver_literal_without_dtype.is_none() || follows_a_pair =>
            {
                *dtype
            }
            _ => None,
        };
        let resolved: Vec<(&str, Option<Representative>, Option<LiteralWithoutDtype>)> = arguments
            .iter()
            .map(|(name, operand)| {
                let counts = operand.literal_without_dtype.is_some_and(|literal| {
                    literal.is_integer() && !is_refused_as_a_count(entry, name, literal)
                });
                let literal = operand.literal_without_dtype.or_else(|| {
                    operand
                        .adapts_as
                        .filter(|_| adapts_after_a_call(entry, name, operand, receiver))
                });
                let hidden = entry.applies() == Applies::Expression
                    && literal.is_some()
                    && !(counts && is_count(entry, name))
                    && !keeps_its_dtype(entry, name);
                let dtype = if hidden && follows_a_pair && operand_adapts(entry, name) {
                    // Each literal of a pair adapts to the dtype of the two, or keeps its own.
                    literal.map(|literal| {
                        receiver
                            .filter(|_| !keeps_both_dtypes(entry))
                            .and_then(|receiver| adapted_dtype(entry, name, literal, receiver))
                            .unwrap_or_else(|| literal.alone())
                    })
                } else if hidden {
                    literal
                        .zip(receiver)
                        .filter(|_| operand_adapts(entry, name))
                        .filter(|(literal, receiver)| {
                            !is_left_unresolved(entry, name, *literal, *receiver)
                        })
                        .and_then(|(literal, receiver)| {
                            adapted_dtype(entry, name, literal, receiver)
                        })
                } else {
                    operand.dtype
                };
                (name.as_str(), dtype, literal.filter(|_| hidden))
            })
            .collect();
        let given: Vec<(&str, Representative)> = resolved
            .iter()
            .filter_map(|(name, dtype, _)| dtype.map(|dtype| (*name, dtype)))
            .collect();
        // Where every argument the tables are not told is a numeric literal given to a parameter
        // that must be given, what the call gives may be the same whatever dtype the literal takes.
        let missing: Vec<&str> = resolved
            .iter()
            .filter(|(_, dtype, _)| dtype.is_none())
            .map(|(name, _, _)| *name)
            .collect();
        let only_a_literal = match missing.as_slice() {
            [name] => {
                resolved
                    .iter()
                    .any(|(given, _, literal)| given == name && literal.is_some())
                    && operand_adapts(entry, name)
                    && is_required(entry, name)
                    // A literal that adapts to numeric values only takes its dtype from a numeric
                    // receiver. Beside a receiver that is not numeric, Polars refuses it for some
                    // methods.
                    && (!adapts_to_numeric_only(entry, name)
                        || receiver.is_some_and(is_numeric))
            }
            _ => false,
        };
        let (words, unrepresented) = option_words(method, entry);
        let words: Vec<(&str, &str)> = words
            .iter()
            .map(|(name, word)| (name.as_str(), word.as_str()))
            .collect();
        let patterns = patterns(method, entry);
        let json_paths = json_paths(method, entry);
        let durations = durations(method, entry);
        let non_literal_every = non_literal_every(method, entry);
        let datetime = datetime_parts(method, entry);
        let zfill_too_wide = zfill_too_wide(method, entry);
        let week_mask = week_mask_refused(method, entry);
        let replacement_lists = replacement_lists_refused(method, entry);
        let time_zones = time_zones(method, entry);
        let insertion_point = InsertionPoint::new(context, after);
        // Two arguments that are cast to the supertype of their dtypes are judged each apart, so
        // where their dtypes differ, whether Polars finds a supertype is not known, and what
        // the tables say of either beside a companion of the dtype of the other is not
        // what Polars says of the two.
        let class_of_given = |name: &str| {
            given
                .iter()
                .find(|(given, _)| *given == name)
                .map(|(_, class)| *class)
        };
        let supertyped_names: Vec<&str> = entry
            .parameters()
            .iter()
            .filter_map(|parameter| {
                let other = parameter.shares_a_dtype_with()?;
                match (class_of_given(parameter.name()), class_of_given(other)) {
                    (Some(first), Some(second)) if first != second => {
                        Some([parameter.name(), other])
                    }
                    _ => None,
                }
            })
            .flatten()
            .collect();
        // A null literal of another dtype than what it fills is folded away by Polars at
        // execution, which then gives the dtype of what it fills, where schema resolution gives the
        // supertype of the two, so what the call gives is not known.
        let fills_with_a_null_of_another_dtype = entry.id().as_str() == "Expr.fill_null"
            && matches!(method.argument("value"), Some(Value::Expression(filler)) if is_a_null(filler))
            && matches!(
                (class_of_given("value"), receiver),
                (Some(filler), Some(follows)) if filler != follows
            );
        let mut supertyped_names = supertyped_names;
        if fills_with_a_null_of_another_dtype {
            supertyped_names.push("value");
        }
        // Polars joins three lists or more by the supertype of one after another, to which it casts
        // each, which the pairs of the tables do not say, so what `list.concat` gives of several
        // lists of more than one class is not known (#384).
        let joined_classes: Vec<Representative> = receiver
            .into_iter()
            .chain(
                given
                    .iter()
                    .filter(|(name, _)| *name == "other")
                    .map(|(_, class)| *class),
            )
            .collect();
        if entry.id().as_str() == "Expr.list.concat"
            && joined_classes.len() > 2
            && joined_classes
                .iter()
                .any(|class| *class != joined_classes[0])
        {
            supertyped_names.push("other");
        }
        let supertyped = !supertyped_names.is_empty();
        // What the tables are not told is not guessed: an argument whose dtype
        // is not known leaves the call to be offered for any dtype that fits,
        // which says it stands, not that this argument fits. The dtype a call is given is
        // an argument too, which a cast to a dtype the tables do not cover leaves unknown.
        if given.len() < arguments.len() || unrepresented || supertyped {
            self.blind(format!(
                "the dtype of an argument of `{}` is not known",
                entry.id().as_str()
            ));
            *last_end = None;
            // The call is still offered, for a refusal is a refusal whatever
            // the argument, but no dtype is said of what it gives.
            let judged: Vec<(&str, Representative)> = given
                .iter()
                .filter(|(name, _)| !supertyped_names.contains(name))
                .copied()
                .collect();
            let unjudged: Vec<&str> = arguments
                .iter()
                .map(|(name, _)| name.as_str())
                .filter(|name| !judged.iter().any(|(judged, _)| judged == name))
                .collect();
            let held_by_arguments: Vec<(&str, Fields)> = arguments
                .iter()
                .filter_map(|(name, operand)| {
                    Some((name.as_str(), self.fieldsets[operand.fields?.0].clone()))
                })
                .collect();
            let argument_fields: Vec<(&str, &Fields)> = held_by_arguments
                .iter()
                .map(|(name, fields)| (*name, fields))
                .collect();
            let literals_without_dtype: Vec<&str> = resolved
                .iter()
                .filter(|(_, _, literal)| literal.is_some())
                .map(|(name, _, _)| *name)
                .collect();
            let verdict = allowed::offer(
                entry,
                &insertion_point,
                &Chosen::default()
                    .with_literals_without_dtype(&literals_without_dtype)
                    .following_a_literal_without_dtype(follows_dynamic)
                    .among_others(self.siblings_of_the_item())
                    .of_a_null_literal(null_kept)
                    .with_argument_fields(&argument_fields)
                    .with_arguments(&judged)
                    .with_unclassed(&unjudged)
                    .with_options(&words)
                    .with_patterns(&patterns)
                    .with_json_paths(&json_paths)
                    .with_durations(&durations)
                    .with_non_literal_every(non_literal_every)
                    .with_datetime(datetime)
                    .with_zfill_too_wide(zfill_too_wide)
                    .with_week_mask(week_mask.as_ref())
                    .with_replacement_lists(replacement_lists.as_ref())
                    .with_bins(bins)
                    .with_time_zones(&time_zones)
                    .following(unit)
                    .following_width(width)
                    .following_fields(fields_followed.as_ref())
                    .following_categories(followed_categories.as_ref())
                    .following_dtype(exact)
                    .with_names(&names)
                    .with_integers(&integer_arguments)
                    .with_floats(&floats)
                    .with_strptime_dtype(parsed_dtype.as_ref())
                    .with_constants(&constants)
                    .named(output_name)
                    .in_zone(zone_name.as_deref())
                    .with_zone_clash(clash_of_zones),
                self.questions,
            )?;
            // A numeric literal without an explicit dtype that adapts to what the call follows has
            // none beside what is not numeric, so where no dtype it could take lets the call stand,
            // Polars refuses it whatever the literal is.
            let refused_for_a_literal = match (&verdict, missing.as_slice()) {
                (Verdict::Allowed(_), [name]) if operand_adapts(entry, name) => resolved
                    .iter()
                    .find(|(given, _, _)| given == name)
                    .and_then(|(_, _, literal)| *literal)
                    .and_then(|literal| {
                        allowed::refused_for_every_literal_without_dtype(
                            entry,
                            &insertion_point,
                            &Chosen::default()
                                .with_arguments(&given)
                                .with_options(&words),
                            name,
                            literal,
                            self.questions,
                        )
                        .map(|refusal| {
                            refusal.or_else(|| {
                                allowed::refused_as_ambiguous(entry, &insertion_point, name)
                            })
                        })
                        .transpose()
                    })
                    .transpose()?,
                _ => None,
            };
            let verdict = refused_for_a_literal.map_or(verdict, Verdict::Refused);
            let walked_call = WalkedCall {
                follows: Some(after),
                verdict: Some(verdict.clone()),
            };
            if let Verdict::Refused(refusal) = &verdict {
                self.refuse_blind(refusal);
                return Ok((Cur::Dead, walked_call));
            }
            let same = match (&verdict, missing.as_slice()) {
                (Verdict::Allowed(_), [name]) if only_a_literal => {
                    allowed::same_for_any_literal_without_dtype(
                        entry,
                        &insertion_point,
                        &Chosen::default()
                            .with_arguments(&given)
                            .with_options(&words),
                        name,
                        self.questions,
                    )?
                }
                _ => None,
            };
            let (dtype, result_length) = match same {
                Some((result, result_length)) => (result.class(), result_length),
                None => (None, ResultLength::FrameLength),
            };
            // A scalar is broadcast to the values of an operand of many, whatever dtype the
            // operand that is not known has.
            let result_length = broadcast(
                method,
                arguments,
                result_length,
                matches!(
                    insertion_point.context().outer(),
                    Outer::Aggregate | Outer::Having
                ),
            );
            // What a method that takes some of the values gives of how many is the arguments' to
            // say, whether or not the dtype of one of them is known.
            let (result_length, count) = match (&verdict, after) {
                (
                    Verdict::Allowed(allowance),
                    After::Value {
                        dtype: receiver_dtype,
                        ..
                    },
                ) if Counting::of(entry, &words).is_some() => {
                    let receiver = match &cur {
                        Cur::Value {
                            result_length,
                            count,
                            ..
                        } => (*result_length, *count),
                        _ => (ResultLength::FrameLength, Count::NotKnown),
                    };
                    self.counted_after(
                        method,
                        receiver,
                        receiver_dtype,
                        arguments,
                        allowance,
                        matches!(
                            insertion_point.context().outer(),
                            Outer::Aggregate | Outer::Having
                        ),
                    )
                    .unwrap_or((result_length, Count::NotKnown))
                }
                _ => (result_length, Count::NotKnown),
            };
            let receiver_taken = match &cur {
                Cur::Value { taken, .. } => *taken,
                _ => Taken::default(),
            };
            let taken = taken_after(method, receiver_taken, arguments, result_length);
            return Ok((
                Cur::Value {
                    dtype,
                    result_length,
                    count,
                    taken,
                },
                walked_call,
            ));
        }
        let statement = arguments
            .iter()
            .find(|(name, _)| name == "statement")
            .map(|(_, operand)| *operand);
        let statement_class: Valued = (
            statement.and_then(|operand| operand.dtype),
            statement.and_then(|operand| operand.adapts_as),
        );
        // Whether the predicates and the value this method is given are scalars.
        let given_known = arguments
            .iter()
            .filter(|(name, _)| matches!(name.as_str(), "predicates" | "statement"))
            .all(|(_, operand)| operand.known);
        // What the walk has no dtype for has no shape it can count on either, and is not taken for
        // many: the condition it stands in is then not told, and not refused.
        let given_values_scalar = arguments
            .iter()
            .filter(|(name, _)| name == "statement")
            .all(|(_, operand)| !operand.known || operand.result_length == ResultLength::Scalar);
        let given_scalar = !self.constrains_a_window_key(method, context)
            && arguments
                .iter()
                .filter(|(name, _)| matches!(name.as_str(), "predicates" | "statement"))
                .all(|(_, operand)| {
                    !operand.known || operand.result_length == ResultLength::Scalar
                });
        // A condition that ends gives the dtype its values have, when they
        // have one.
        let statement_read = (
            statement.and_then(|operand| operand.categories),
            statement.and_then(|operand| operand.string),
        );
        let gives = match (&cur, entry.id().as_str()) {
            (
                Cur::Condition {
                    values,
                    read,
                    structs,
                    ..
                },
                "Then.otherwise" | "ChainedThen.otherwise",
            ) => {
                let mut all = values.clone();
                all.push(statement_class);
                let mut held = read.clone();
                held.push(statement_read);
                let mut fields = structs.clone();
                fields.push(self.fields_of(statement.as_ref()));
                match self.folded(&all, &held, &fields, true) {
                    Some(Ok((class, _))) => class,
                    Some(Err(_)) => None,
                    None => unify(&all),
                }
            }
            _ => None,
        };
        let unclassed: Vec<&str> = arguments
            .iter()
            .map(|(name, _)| name.as_str())
            .filter(|name| !given.iter().any(|(given, _)| given == name))
            .collect();
        let held_by_arguments: Vec<(&str, Fields)> = arguments
            .iter()
            .filter_map(|(name, operand)| {
                Some((name.as_str(), self.fieldsets[operand.fields?.0].clone()))
            })
            .collect();
        let argument_fields: Vec<(&str, &Fields)> = held_by_arguments
            .iter()
            .map(|(name, fields)| (*name, fields))
            .collect();
        // `reshape` gives the inner dtype of what it follows, in the arrays its dimensions make,
        // which the tables, measured with one dimension, do not say. A literal without an explicit
        // dtype stays dynamic through it, so that the walk gives what it makes of one no class.
        let reshaped = match (&cur, reshape_dimensions(method)) {
            (
                Cur::Value {
                    dtype: Some(class), ..
                },
                Some(dimensions),
            ) if !dimensions.is_empty() && reshape_dimensions_refused(method).is_none() => {
                let parts = Parts {
                    unit,
                    zone,
                    decimal,
                    width,
                    fields,
                    categories: receiver_categories,
                };
                let result = self.reshaped_result(*class, received, parts, &dimensions);
                let into_arrays = dimensions.len() > 1;
                let made = dimensions
                    .get(1)
                    .and_then(|width| usize::try_from(*width).ok());
                let result = if follows_dynamic {
                    result.without_class()
                } else {
                    result
                };
                Some((result, made, !into_arrays))
            }
            _ => None,
        };
        // `Expr.rolling` gives the dtype of what is a scalar at schema resolution and a `List` of
        // it elsewhere, which the tables, measured on columns of one dtype of a class, do not say
        // in full.
        let rolled_result = match &cur {
            Cur::Value {
                dtype: Some(class), ..
            } if is_rolling(method) => {
                let full = received.or(carried).cloned().or_else(|| {
                    self.dtype_of_parts(
                        *class,
                        Parts {
                            unit,
                            zone,
                            decimal,
                            width,
                            fields,
                            categories: receiver_categories,
                        },
                    )
                });
                Some(rolled_dtype(rolled, *class, full))
            }
            _ => None,
        };
        let literals_without_dtype: Vec<&str> = resolved
            .iter()
            .filter(|(_, _, literal)| literal.is_some())
            .map(|(name, _, _)| *name)
            .collect();
        let item_arguments: Vec<StructArgument<'_>> =
            struct_items.iter().map(StructInput::argument).collect();
        let chosen = Chosen::default()
            .with_struct_arguments(&item_arguments)
            .with_literals_without_dtype(&literals_without_dtype)
            .following_a_literal_without_dtype(follows_dynamic)
            .among_others(self.siblings_of_the_item())
            .of_a_null_literal(null_kept)
            .with_argument_fields(&argument_fields)
            .with_arguments(&given)
            .with_unclassed(&unclassed)
            .with_options(&words)
            .with_patterns(&patterns)
            .with_json_paths(&json_paths)
            .with_durations(&durations)
            .with_non_literal_every(non_literal_every)
            .with_datetime(datetime)
            .with_zfill_too_wide(zfill_too_wide)
            .with_week_mask(week_mask.as_ref())
            .with_replacement_lists(replacement_lists.as_ref())
            .with_bins(bins)
            .with_time_zones(&time_zones)
            .following(unit)
            // What an array method gives of its body has the width of what the body gives, and
            // not that of the value followed.
            .following_width(width.filter(|_| {
                body.is_none_or(|body| {
                    !matches!(body.over, Body::ArrayElements | Body::PrefixElements)
                })
            }))
            .following_fields(fields_followed.as_ref())
            .following_categories(followed_categories.as_ref())
            .following_dtype(exact)
            .with_names(&names)
            .with_integers(&integer_arguments)
            .with_floats(&floats)
            .with_strptime_dtype(parsed_dtype.as_ref())
            .with_constants(&constants)
            .named(output_name)
            .in_zone(zone_name.as_deref())
            .with_zone_clash(clash_of_zones)
            .shaped(
                of_the_body
                    .as_ref()
                    .or_else(|| reshaped.as_ref().map(|(result, _, _)| result)),
            )
            .giving_the_value_of_a_body(body.is_some_and(|body| {
                matches!(
                    body.gives,
                    BodyGives::Aggregated | BodyGives::ValuePerPrefix
                ) && body.operand.scalar_at_schema_resolution
            }))
            .rolled(rolled_result.as_ref().map(|result| RolledResult {
                result,
                of_a_column: rolled == Rolled::Column,
            }));
        let chosen = match gives {
            Some(dtype) => chosen.giving(dtype),
            None => chosen,
        };
        let verdict = allowed::offer(entry, &insertion_point, &chosen, self.questions)?;
        // A call that finds the supertype of two lists gives a list whose inner dtype has the unit,
        // the zone or the precision of that supertype, which the class the tables measured does not
        // say: the class is all that is known of it.
        let verdict = match verdict {
            Verdict::Allowed(allowance) if combines_lists(entry.id().as_str()) => {
                let class_alone = allowance.result().and_then(|result| {
                    let dtype = result.dtype()?;
                    if !has_a_part(dtype) && !holds_an_array(dtype) {
                        return None;
                    }
                    Some(match result.class() {
                        Some(class) => ResultDtype::of_class_alone(class),
                        // A list of arrays has no class: the walk knows it is a list.
                        None => ResultDtype::of_dtype(Dtype::List(Box::new(unknown_dtype()))),
                    })
                });
                Verdict::Allowed(match class_alone {
                    Some(result) => allowance.with_result_dtype(result),
                    None => allowance,
                })
            }
            other => other,
        };
        // `repeat_by` gives a list of the value it follows, whatever `by` is, with every part of
        // its dtype, which the tables, measured on one dtype of a class, do not say. A literal
        // without an explicit dtype stays dynamic in the list, so that the walk gives it no class.
        let repeated = match &cur {
            Cur::Value {
                dtype: Some(class), ..
            } if entry.id().as_str() == "Expr.repeat_by" => {
                let received = received.cloned().or_else(|| {
                    self.dtype_of_parts(
                        *class,
                        Parts {
                            unit,
                            zone,
                            decimal,
                            width,
                            fields,
                            categories: receiver_categories,
                        },
                    )
                });
                let result = Self::repeated_result(*class, received);
                Some(if follows_dynamic {
                    result.without_class()
                } else {
                    result
                })
            }
            _ => None,
        };
        // A cast that the rules allow gives the dtype that it names, in full. Its class is that of
        // the dtype, and none where the dtype has none.
        let cast_to = cast_dtype(method);
        let with_the_dtype = |verdict: Verdict| match (verdict, &repeated, &reshaped) {
            (Verdict::Allowed(allowance), Some(list), _) => {
                Verdict::Allowed(allowance.with_result_dtype(list.clone()))
            }
            (Verdict::Allowed(allowance), None, Some((_, width, keeps_the_fields))) => {
                Verdict::Allowed(allowance.reshaped(*width, *keeps_the_fields))
            }
            (Verdict::Allowed(allowance), None, None) => Verdict::Allowed(match cast_to {
                Some(named) => allowance.with_result_dtype(ResultDtype::of_dtype(named.clone())),
                None => allowance,
            }),
            (other, _, _) => other,
        };
        let verdict = with_the_dtype(verdict);
        if matches!(
            &verdict,
            Verdict::Allowed(found) if matches!(found.can_end(), Ending::NotKnown(Unknown::AnUnnestAsAKey))
        ) {
            self.keyed_unnests += 1;
        }
        let mut walked_call = WalkedCall {
            follows: (!of_no_class).then_some(after),
            verdict: Some(verdict.clone()),
        };
        let allowance = match &verdict {
            Verdict::Refused(refusal) => {
                self.refuse(refusal, false);
                return Ok((Cur::Dead, walked_call));
            }
            Verdict::Allowed(allowance) => allowance,
        };
        // What the walk does not know of the fields may be `Binary`, which Polars panics on as it
        // writes it, or a dtype that an `Array` is cut or interpolated in the wrong way, so the
        // walk cannot tell the call. The builder of the call judges what Polars' planned dtype
        // shows of them.
        if let Cur::Value {
            dtype: Some(class), ..
        } = cur
            && class.holds_a_struct()
            && rule_reads_the_fields(method, class)
        {
            let holds_binary = fields_followed.as_ref().and_then(Fields::holds_binary);
            if holds_binary.is_none() {
                self.blind(format!(
                    "the dtype of a field before `{}` is not known",
                    entry.id().as_str()
                ));
            }
        }
        // Arrays that are cast to a supertype and give an array, or that one is looked up in, or
        // that are joined into a list or multiplied, are of one width, which is known: Polars
        // refuses a sum of arrays of two widths or to look one up in the other, and gives a list
        // where it fills one with the other. What an array is partitioned or sorted by is not cast
        // to a supertype with it.
        // An array of only nulls that `concat` joins as an operand is a null for each of its
        // elements, whatever its width, which Polars takes beside an array of any width. As the
        // array the call follows it is the width it is: Polars refuses it beside an array of
        // another.
        let joins_nulls = |dtype: Option<Representative>| {
            entry.id().as_str() == "Expr.list.concat"
                && dtype == Some(Representative::Array(Inner::Null))
        };
        if (matches!(
            allowance.result().and_then(ResultDtype::class),
            Some(Representative::Array(_))
        ) || matches!(
            entry.id().as_str(),
            "Expr.is_in" | "Expr.list.concat" | "Expr.arr.dot"
        )) && matches!(
            &cur,
            Cur::Value {
                dtype: Some(Representative::Array(_)),
                ..
            }
        ) {
            let supertyped_pair: Vec<(&str, Option<usize>)> = arguments
                .iter()
                .filter(|(name, operand)| {
                    matches!(operand.dtype, Some(Representative::Array(_)))
                        && !joins_nulls(operand.dtype)
                        && is_an_operand_of_the_receiver(entry, name)
                })
                .map(|(name, operand)| (name.as_str(), operand.width))
                .collect();
            // The receiver's width is in the case's dtype; the operand's that differs is not.
            if let Some((name, other)) = supertyped_pair
                .iter()
                .find(|(_, other)| width.is_none() || *other != width)
            {
                let refusal = match other {
                    Some(other) => rule_refusal_because(
                        Rule::ArraysMeetAtOneWidth,
                        &format!("`{name}` has width {other}"),
                    ),
                    None => rule_refusal_because(
                        Rule::ArraysMeetAtOneWidth,
                        &format!("the width of `{name}` is not known"),
                    ),
                };
                self.refuse(&refusal, false);
                return Ok((
                    Cur::Dead,
                    WalkedCall {
                        follows: walked_call.follows,
                        verdict: Some(Verdict::Refused(refusal)),
                    },
                ));
            }
        }
        // An append that is told not to upcast joins columns of one dtype, which the class, the
        // unit and the precision the walk follows say apart, and a numeric literal without
        // an explicit dtype is none of them. Arrays of two widths are refused above, by the
        // rule of widths.
        if entry.id().as_str() == "Expr.append"
            && matches!(method.argument("upcast"), Some(Value::Boolean(Some(false))))
            && let Cur::Value { dtype, .. } = &cur
            && let Some(words) = arguments.iter().find_map(|(name, other)| {
                if name != "other" {
                    return None;
                }
                words_of_another_dtype(
                    *dtype,
                    (unit, decimal),
                    other,
                    self.dtype_given(other).as_ref(),
                )
            })
        {
            let refusal = rule_refusal_because(Rule::AppendWithoutUpcastMeetsOneDtype, &words);
            self.refuse(&refusal, false);
            return Ok((
                Cur::Dead,
                WalkedCall {
                    follows: walked_call.follows,
                    verdict: Some(Verdict::Refused(refusal)),
                },
            ));
        }
        // Polars refuses the rows of a replacement given values of other numbers than it takes,
        // which the shapes of the arguments say.
        if let Cur::Value { result_length, .. } = &cur
            && !branches_are_one
            && gives_other_numbers_of_values(entry, arguments, *result_length)
            && self.a_length_may_refuse()
        {
            let refusal = rule_refusal(Rule::ReplacementValuesMatchInNumber);
            self.refuse(&refusal, false);
            return Ok((
                Cur::Dead,
                WalkedCall {
                    follows: walked_call.follows,
                    verdict: Some(Verdict::Refused(refusal)),
                },
            ));
        }
        *last_end = Some(allowance.can_end().clone());
        // What a body of an unknown dtype gives is not known, and whether a predicate of one is a
        // `Boolean`.
        if body.is_some()
            && of_the_body
                .as_ref()
                .and_then(ResultDtype::dtype)
                .is_some_and(|dtype| !is_known_in_full(dtype))
            || body.is_some() && of_the_body.is_none()
            || body.is_some_and(|body| {
                body.gives == BodyGives::Filtered && self.is_a_boolean(&body).is_none()
            })
        {
            self.blind(format!(
                "the dtype of the body of `{}` is not known",
                entry.id().as_str()
            ));
            *last_end = None;
        }
        // How many values the call gives is what the shape of the call and the counts of what it
        // follows and is given make of it, which the tables, measured with columns, do not say.
        // Where it is not the shape that was offered, the expression may end where it does
        // by the one it is.
        let receiver = match &cur {
            Cur::Value {
                result_length,
                count,
                ..
            } => (*result_length, *count),
            _ => (ResultLength::FrameLength, Count::NotKnown),
        };
        // The values a replacement lists and the default it gives are as many as their other
        // operand, or one, where one of them is a count too.
        if matches!(cur, Cur::Value { .. })
            && !branches_are_one
            && replaces_by_another_count(entry, arguments, receiver)
            && self.a_length_may_refuse()
        {
            let refusal = rule_refusal(Rule::ValuesMeetInCount);
            let refusal = if involves_a_list {
                refusal_of_a_connected_list(&refusal)
            } else {
                refusal
            };
            self.refuse(&refusal, false);
            return Ok((
                Cur::Dead,
                WalkedCall {
                    follows: walked_call.follows,
                    verdict: Some(Verdict::Refused(refusal)),
                },
            ));
        }
        // The key of a rolling window, of `ewm_mean_by`, of `ewm_sum_by` and of `interpolate_by`
        // is as long as the values it follows, which Polars does not broadcast either way.
        if matches!(cur, Cur::Value { .. })
            && !branches_are_one
            && differs_from_the_receiver_in_number(entry, arguments, receiver)
            && self.a_length_may_refuse()
        {
            let refusal = rule_refusal(key_count_rule(entry.id().as_str()));
            self.refuse(&refusal, false);
            return Ok((
                Cur::Dead,
                WalkedCall {
                    follows: walked_call.follows,
                    verdict: Some(Verdict::Refused(refusal)),
                },
            ));
        }
        // A parameter that Polars reads as a scalar is given one: not the rows, not a count, and,
        // where it must be one that Polars can tell is a scalar, not one that a method took of
        // a scalar.
        if matches!(cur, Cur::Value { .. })
            && let Some((parameter, given)) = given_other_than_a_scalar(entry, arguments)
            && let Err(refusal) =
                rule_forbids_a_parameter_given_more_than_one_value(parameter, given)
            && self.a_length_may_refuse()
        {
            self.refuse(&refusal, false);
            return Ok((
                Cur::Dead,
                WalkedCall {
                    follows: walked_call.follows,
                    verdict: Some(Verdict::Refused(refusal)),
                },
            ));
        }
        let receiver_taken = match &cur {
            Cur::Value { taken, .. } => *taken,
            _ => Taken::default(),
        };
        let next = match (entry.applies(), cur) {
            (Applies::Expression, _) => {
                let counted = match after {
                    After::Value {
                        dtype: receiver_dtype,
                        ..
                    } => self.counted_after(
                        method,
                        receiver,
                        receiver_dtype,
                        arguments,
                        allowance,
                        matches!(
                            insertion_point.context().outer(),
                            Outer::Aggregate | Outer::Having
                        ),
                    ),
                    // The offers refuse a method of an expression after a condition before it is
                    // asked, so no count is given of it.
                    _ => Ok((ResultLength::FrameLength, Count::NotKnown)),
                };
                let (result_length, count) = match counted {
                    // What a key drops of the values it reads is how many the data decide, as what
                    // a filter keeps is, where a group by coerces it with the other keys and the
                    // rows.
                    Ok(_)
                        if insertion_point.context() == Context::step(Outer::GroupKey)
                            && matches!(
                                entry.id().as_str(),
                                "Expr.drop_nulls" | "Expr.drop_nans"
                            ) =>
                    {
                        (ResultLength::Counted, Count::NotKnown)
                    }
                    Ok(found) => found,
                    Err(_) if !self.a_length_may_refuse() => {
                        (ResultLength::FrameLength, Count::NotKnown)
                    }
                    Err(refusal) => {
                        let refusal = if involves_a_list {
                            refusal_of_a_connected_list(&refusal)
                        } else {
                            refusal
                        };
                        self.refuse(&refusal, false);
                        return Ok((
                            Cur::Dead,
                            WalkedCall {
                                follows: walked_call.follows,
                                verdict: Some(Verdict::Refused(refusal)),
                            },
                        ));
                    }
                };
                // A body that reads a column gives a value for each row, after a literal or a
                // scalar too.
                let (result_length, count) =
                    if body.is_some_and(|body| body.outermost && body.reads_a_column) {
                        (ResultLength::FrameLength, Count::NotKnown)
                    } else {
                        (result_length, count)
                    };
                if result_length != allowance.result_length() {
                    let again = allowed::offer(
                        entry,
                        &insertion_point,
                        &chosen.giving_result_length(result_length),
                        self.questions,
                    )?;
                    if let Verdict::Allowed(refreshed) = &again {
                        *last_end = Some(refreshed.can_end().clone());
                    }
                    walked_call.verdict = Some(with_the_dtype(again));
                }
                Cur::Value {
                    dtype: allowance.result().and_then(ResultDtype::class),
                    result_length,
                    count,
                    taken: taken_after(method, receiver_taken, arguments, result_length),
                }
            }
            (
                Applies::Condition,
                Cur::Condition {
                    mut values,
                    mut zones,
                    mut widths,
                    mut structs,
                    mut read,
                    scalar,
                    values_scalar,
                    known,
                    broadcast_length,
                    taken,
                    ..
                },
            ) => {
                let taken = arguments
                    .iter()
                    .filter(|(name, _)| matches!(name.as_str(), "predicates" | "statement"))
                    .fold(taken, |all, (_, operand)| all.or(operand.taken));
                // The predicates and the values a condition is given are as many as one another,
                // unless the values are one expression, whose predicates Polars drops.
                let mut broadcast_length = broadcast_length;
                if !branches_are_one {
                    let parts = arguments
                        .iter()
                        .filter(|(name, operand)| {
                            matches!(name.as_str(), "predicates" | "statement")
                                && operand.known
                                && operand.reliable
                        })
                        .map(|(name, operand)| (name, (operand.result_length, operand.count)));
                    for (name, part) in parts {
                        match broadcast_pair(broadcast_length, part) {
                            Some(next) => broadcast_length = next,
                            None if !self.a_length_may_refuse() => {}
                            None => {
                                // The case is the condition; the parameter that does not broadcast
                                // is what it does not show.
                                let refusal = rule_refusal_because(
                                    Rule::ValuesMeetInCount,
                                    &format!("`{name}`"),
                                );
                                let refusal = if involves_a_list {
                                    refusal_of_a_connected_list(&refusal)
                                } else {
                                    refusal
                                };
                                self.refuse(&refusal, false);
                                return Ok((
                                    Cur::Dead,
                                    WalkedCall {
                                        follows: walked_call.follows,
                                        verdict: Some(Verdict::Refused(refusal)),
                                    },
                                ));
                            }
                        }
                    }
                }
                let scalar = scalar && given_scalar;
                let values_scalar = values_scalar && given_values_scalar;
                let mut known = known && given_known;
                let state = match entry.id().as_str() {
                    "When.then" => {
                        values.push(statement_class);
                        zones.push(statement.and_then(|operand| operand.zone));
                        widths.push(statement.and_then(|operand| operand.width));
                        structs.push(self.fields_of(statement.as_ref()));
                        read.push(statement_read);
                        ConditionState::Then
                    }
                    "ChainedWhen.then" => {
                        values.push(statement_class);
                        zones.push(statement.and_then(|operand| operand.zone));
                        widths.push(statement.and_then(|operand| operand.width));
                        structs.push(self.fields_of(statement.as_ref()));
                        read.push(statement_read);
                        ConditionState::ChainedThen
                    }
                    "Then.when" | "ChainedThen.when" => ConditionState::ChainedWhen,
                    _ => {
                        values.push(statement_class);
                        widths.push(statement.and_then(|operand| operand.width));
                        structs.push(self.fields_of(statement.as_ref()));
                        read.push(statement_read);
                        // Structs of other fields that are the values of a condition are cast to
                        // their supertype, which Polars refuses or not by what the fields are.
                        if structs_of_other_fields(&values, &structs) {
                            known = false;
                            *last_end =
                                Some(Ending::NotKnown(Unknown::SupertypeOfStructsWithOtherFields));
                        }
                        // Arrays that are the values of a condition are an array where they are
                        // of one width, which is known, and a list where they are not.
                        if arrays_of_other_widths(&values, &widths) {
                            let refusal = rule_refusal_because(
                                Rule::ArraysMeetAtOneWidth,
                                &array_widths(&values, &widths),
                            );
                            self.refuse(&refusal, false);
                            return Ok((
                                Cur::Dead,
                                WalkedCall {
                                    follows: walked_call.follows,
                                    verdict: Some(Verdict::Refused(refusal)),
                                },
                            ));
                        }
                        if !known {
                            self.without_dtype.push(self.here());
                        }
                        let folded = self.folded(&values, &read, &structs, true);
                        if let Some(Err((rule, said))) = &folded {
                            let refusal = rule_refusal_because(*rule, said);
                            self.refuse(&refusal, false);
                            return Ok((
                                Cur::Dead,
                                WalkedCall {
                                    follows: walked_call.follows,
                                    verdict: Some(Verdict::Refused(refusal)),
                                },
                            ));
                        }
                        let dtype = match folded {
                            Some(Ok((class, held))) if known => {
                                self.condition_categories =
                                    held.and_then(|held| self.hold_categories(&held));
                                // What a condition of dtypes that the walk knows no supertype of
                                // gives, or whether Polars finds one, is not known.
                                if class.is_none() {
                                    *last_end = Some(Ending::NotKnown(Unknown::TheResultsDtype));
                                }
                                class
                            }
                            _ if known => unify(&values),
                            _ => None,
                        };
                        let (result_length, count) = if broadcast_length.0 == ResultLength::Counted
                        {
                            broadcast_length
                        } else if (branches_are_one && values_scalar)
                            || (!branches_are_one && scalar)
                        {
                            (ResultLength::Scalar, Count::NotKnown)
                        } else {
                            // Where the values are one expression the predicates are dropped,
                            // and the values give the shape.
                            (ResultLength::FrameLength, Count::NotKnown)
                        };
                        // What the condition gives is not the shape that its last method was
                        // offered with: a count may not end where the rows do.
                        if result_length != allowance.result_length() {
                            let again = allowed::offer(
                                entry,
                                &insertion_point,
                                &chosen.giving_result_length(result_length),
                                self.questions,
                            )?;
                            if let Verdict::Allowed(refreshed) = &again {
                                *last_end = Some(refreshed.can_end().clone());
                            }
                            walked_call.verdict = Some(again);
                        }
                        // A numeric literal without an explicit dtype beside a value of another
                        // dtype, for which Polars may find no supertype.
                        if dtype.is_none()
                            && values.iter().any(|(_, literal)| literal.is_some())
                            && !matches!(last_end, Some(Ending::Refused(_)))
                        {
                            *last_end = Some(Ending::NotKnown(Unknown::TheResultsDtype));
                        }
                        return Ok((
                            Cur::Value {
                                dtype,
                                result_length,
                                count,
                                taken: taken.if_one(result_length),
                            },
                            walked_call,
                        ));
                    }
                };
                // Where a group or a key of a window grouping evaluates it, a condition whose
                // predicates and values are each a scalar is a scalar where it ends, with no
                // `otherwise` to say so.
                if matches!(
                    entry.id().as_str(),
                    "When.then" | "ChainedWhen.then" | "Then.when" | "ChainedThen.when"
                ) && self.a_scalar_condition_stays_scalar(insertion_point.context())
                    && scalar
                    && values_scalar
                    && broadcast_length.0 != ResultLength::Counted
                    && allowance.result_length() != ResultLength::Scalar
                {
                    let again = allowed::offer(
                        entry,
                        &insertion_point,
                        &chosen.giving_result_length(ResultLength::Scalar),
                        self.questions,
                    )?;
                    if let Verdict::Allowed(refreshed) = &again {
                        *last_end = Some(refreshed.can_end().clone());
                    }
                    walked_call.verdict = Some(again);
                }
                Cur::Condition {
                    state,
                    values,
                    broadcast_length,
                    taken,
                    zones,
                    widths,
                    structs,
                    read,
                    scalar,
                    values_scalar,
                    known,
                }
            }
            _ => Cur::Dead,
        };
        Ok((next, walked_call))
    }
}

/// What an `exclude` that is part of a selection gives the walk.
struct Excluded {
    walked_call: WalkedCall,
    /// The columns it leaves, where the walk knows them.
    names: Option<Vec<String>>,
    /// The dtype of the column it leaves, where it leaves one the walk knows.
    dtype: Option<Dtype>,
    /// Whether it leaves no column, so that the expression gives no expression.
    none: bool,
}

impl Walker<'_> {
    /// Judges an `exclude` that leaves the columns of `selection`: what follows it follows the
    /// column it leaves, as it follows a root that reads one.
    fn excluded(
        &mut self,
        selection: Option<Picked>,
        context: Context,
        cur: &mut Cur,
        last_end: &mut Option<Ending>,
    ) -> Result<Excluded, EngineError> {
        // In a body over the elements, a column gives the value of the row.
        let result_length = if self.in_a_body_of_elements() {
            ResultLength::Scalar
        } else {
            ResultLength::FrameLength
        };
        let value = |dtype| Cur::Value {
            dtype,
            result_length,
            count: Count::NotKnown,
            taken: Taken::default(),
        };
        let unasked = |names, none| Excluded {
            walked_call: WalkedCall::not_asked(),
            names,
            dtype: None,
            none,
        };
        let refused = match selection {
            Some(Picked::Columns(names)) => {
                if names.is_empty() {
                    *cur = Cur::Dead;
                    *last_end = None;
                    return Ok(unasked(Some(names), true));
                }
                let dtype = match names.as_slice() {
                    [name] => self
                        .read_against()
                        .and_then(|schema| schema.get(name))
                        .cloned(),
                    _ => None,
                };
                let Some(class) = dtype.as_ref().and_then(Representative::of) else {
                    *cur = value(None);
                    *last_end = Some(Ending::NotKnown(Unknown::TheFunctionsDtype));
                    return Ok(Excluded {
                        dtype,
                        ..unasked(Some(names), false)
                    });
                };
                let Some(entry) = dageist_catalog::entry("Expr.exclude") else {
                    return Ok(unasked(Some(names), false));
                };
                let after = After::Value {
                    dtype: class,
                    result_length: ResultLength::FrameLength,
                };
                let mut verdict = allowed::offer(
                    entry,
                    &InsertionPoint::new(context, after),
                    &Chosen::default(),
                    self.questions,
                )?;
                if let Verdict::Allowed(allowance) = &verdict
                    && let Some(exact) = &dtype
                {
                    verdict = Verdict::Allowed(
                        allowance
                            .clone()
                            .with_result_dtype(ResultDtype::of_dtype(exact.clone())),
                    );
                }
                match &verdict {
                    Verdict::Allowed(allowance) => {
                        *last_end = Some(allowance.can_end().clone());
                        *cur = value(Some(class));
                    }
                    Verdict::Refused(refusal) => {
                        self.refuse(refusal, false);
                        *last_end = None;
                        *cur = Cur::Dead;
                    }
                }
                return Ok(Excluded {
                    walked_call: WalkedCall {
                        follows: Some(after),
                        verdict: Some(verdict),
                    },
                    names: Some(names),
                    dtype,
                    none: false,
                });
            }
            Some(Picked::Refused(refusal)) => refusal,
            Some(Picked::Element | Picked::ReadsAColumn) => {
                match rule_forbids_a_column_read_in_a_pivot() {
                    Err(refusal) => refusal,
                    Ok(()) => return Ok(unasked(None, false)),
                }
            }
            Some(Picked::Unknown) | None => {
                self.blind("the columns that `exclude` leaves are not known");
                *cur = value(None);
                *last_end = Some(Ending::NotKnown(Unknown::TheFunctionsDtype));
                return Ok(unasked(None, false));
            }
        };
        self.refuse(&refused, false);
        *cur = Cur::Dead;
        *last_end = None;
        Ok(Excluded {
            walked_call: WalkedCall {
                follows: None,
                verdict: Some(Verdict::Refused(refused)),
            },
            ..unasked(None, false)
        })
    }
}

/// Whether a rule reads the dtypes of the fields of what `method`, which follows a value of the
/// class `class` that holds a `Struct`, is applied to: `struct.json_encode` panics on a field that
/// holds `Binary`, and a slice of an `Array` with `as_array` and a linear `interpolate` of an
/// `Array` give a field that is stored as another dtype with the wrong dtype.
fn rule_reads_the_fields(method: &Call, class: Representative) -> bool {
    match method.entry_id() {
        "Expr.struct.json_encode" => true,
        "Expr.arr.head" | "Expr.arr.tail" | "Expr.arr.slice" => {
            matches!(
                method.argument("as_array"),
                Some(Value::Boolean(Some(true)))
            )
        }
        "Expr.interpolate" => {
            matches!(class, Representative::Array(_))
                && !matches!(method.argument("method"), Some(Value::Choice(word)) if word == "nearest")
        }
        _ => false,
    }
}

/// Whether a root function from expressions gives a scalar whatever it is
/// given: a correlation or a covariance of two columns is a scalar.
fn is_an_aggregating_function(function: &str) -> bool {
    matches!(function, "polars.corr" | "polars.cov")
}

/// Whether a dtype holds an array at some depth of its lists, whose width the class does not say.
fn holds_an_array(dtype: &Dtype) -> bool {
    match dtype {
        Dtype::Array(..) => true,
        Dtype::List(element) => holds_an_array(element),
        _ => false,
    }
}

/// Whether the method joins two lists, or treats their elements as sets, and gives a list whose
/// inner dtype is the supertype of theirs: `list.concat` and the four set methods of lists.
fn combines_lists(entry: &str) -> bool {
    matches!(
        entry,
        "Expr.list.concat"
            | "Expr.list.set_union"
            | "Expr.list.set_difference"
            | "Expr.list.set_intersection"
            | "Expr.list.set_symmetric_difference"
    )
}

/// Whether a root function from two expressions coerces them in a count: they
/// are as many values as one another, or one of them is a scalar.
fn broadcasts_its_inputs(function: &str) -> bool {
    matches!(
        function,
        "polars.arctan2"
            | "polars.arg_sort_by"
            | "polars.business_day_count"
            | "polars.concat_arr"
            | "polars.concat_list"
            | "polars.corr"
            | "polars.cov"
            | "polars.date_diff"
            | "polars.format"
            | "polars.list"
            | "polars.rolling_corr"
            | "polars.rolling_cov"
    ) || gives_a_range_for_each_row(function)
}

/// Whether a function gives a range for each row, a list of the values from the row's `start` to
/// its `end`, which broadcasts its arguments as `concat_list` does.
fn gives_a_range_for_each_row(function: &str) -> bool {
    matches!(
        function,
        "polars.date_ranges"
            | "polars.datetime_ranges"
            | "polars.int_ranges"
            | "polars.linear_spaces"
            | "polars.time_ranges"
    )
}

/// Whether a function gives a position for each row of the table whatever its keys are: the
/// positions that sort a scalar key are those of the table's rows.
fn ranks_every_row(function: &str) -> bool {
    function == "polars.arg_sort_by"
}

/// Whether a function gives the one dtype whatever it is given, which its table line says: the
/// positions of rows, a string, and the numbers of business days or of unit boundaries between two
/// values.
fn gives_one_dtype(function: &str) -> bool {
    matches!(
        function,
        "polars.arg_sort_by"
            | "polars.arg_where"
            | "polars.business_day_count"
            | "polars.date_diff"
            | "polars.format"
    )
}

/// Whether `root` is `polars.list` of numeric literals without an explicit dtype alone, which
/// Polars collects into a list of the dynamic dtype: the list of a set that `is_in` cannot make of
/// a value of literals.
fn lists_dynamic_literals(root: &Root, arguments: &[(String, Operand)]) -> bool {
    matches!(root, Root::Call(call) if call.entry_id() == "polars.list")
        && !arguments.is_empty()
        && arguments
            .iter()
            .all(|(_, operand)| operand.dynamic || operand.literal_without_dtype.is_some())
}

/// Whether two of the values a call gathers are known to be of other dtypes than one another, by
/// what the class does not say: a unit, a precision, or a numeric literal without an explicit dtype
/// beside what is not one of the same type, which no dtype is.
fn gathers_other_dtypes(arguments: &[(String, Operand)]) -> bool {
    let known: Vec<&Operand> = arguments
        .iter()
        .map(|(_, operand)| operand)
        .filter(|operand| operand.known)
        .collect();
    // A numeric literal without an explicit dtype is of no dtype that another value has, and is of
    // the dtype of another such literal only where it is of the same type.
    known.iter().enumerate().any(|(at, first)| {
        first.dynamic
            && known.iter().enumerate().any(|(other, second)| {
                at != other && (!second.dynamic || second.dtype != first.dtype)
            })
    }) || known.iter().enumerate().any(|(at, first)| {
            known[at + 1..].iter().any(|second| {
                first.dtype.is_some()
                    && first.dtype == second.dtype
                    && (matches!((first.unit, second.unit), (Some(one), Some(other)) if one != other)
                        || matches!((first.decimal, second.decimal), (Some(one), Some(other)) if one != other))
            })
        })
}

/// What a clause says of the dtype of `other` where it is known to be of another dtype than the
/// value that is followed, which is of the class `dtype`, counted in `unit`, of the precision and
/// the scale `decimal`: the classes differ, a part of the dtype that both have differs, or `other`
/// is a numeric literal without an explicit dtype, which no dtype is. `None` where it is not known
/// to be, or is not. The expression's dtype is the case's, so only the operand's is named: a class
/// that differs as the dtype `given` where the walk follows every part of it, and as the class
/// alone where it does not; of one class, the first part that differs, the time unit or the
/// precision and the scale. The zones of two `Datetime` values are not asked:
/// `moments-share-a-zone` refuses two that differ before this is. The widths of two arrays are not
/// asked either: `arrays-meet-at-one-width` refuses two that differ before this is.
fn words_of_another_dtype(
    dtype: Option<Representative>,
    (unit, decimal): (Option<TimeUnit>, Option<(usize, usize)>),
    other: &Operand,
    given: Option<&Dtype>,
) -> Option<String> {
    if !other.known {
        return None;
    }
    if other.dynamic {
        return Some("`other` is a literal without an explicit dtype".to_owned());
    }
    match (dtype, other.dtype) {
        (Some(held), Some(class)) if held != class => Some(format!(
            "`other` `{}`",
            given.map_or_else(|| class.class_name(), dtype_name)
        )),
        (Some(_), Some(_)) => {
            if let (Some(held), Some(other)) = (unit, other.unit)
                && held != other
            {
                return Some(format!("`other` has time unit `{}`", other.to_ascii()));
            }
            match (decimal, other.decimal) {
                (Some(held), Some((precision, scale))) if held != (precision, scale) => {
                    Some(format!("`other` `Decimal({precision}, {scale})`"))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether a rule refused the verdict: its words are the reason there, and no other rule's replace
/// them, where the tables' own refusal, which only says what Polars said, is replaced by the rule
/// that names the cause.
fn refused_by_a_rule(verdict: &Verdict) -> bool {
    matches!(
        verdict,
        Verdict::Refused(refusal) if matches!(refusal.source(), dageist_engine_contract::RefusalSource::Rule(_))
    )
}

/// What gives no expression: a function that picks no column, an unnest of a struct of no field, a
/// call given one of them as an argument, and what follows any of these. Polars makes a call again
/// for each column an input expands into, so an input of no column makes none of it, where no other
/// input expands to several columns. Where Polars takes the columns of all a call's inputs as its
/// inputs it leaves such an input out instead, and the walk does so for the arguments of the
/// functions that flatten their inputs, where an argument, or the receiver of `list.concat`, gives
/// an expression, and for the predicates and the constraints of a condition or a filter where they
/// are more than one, which Python joins with `all_horizontal`. One predicate alone, with no
/// constraint, is the condition itself, and one that gives no expression makes the call give none.
/// A root function that flattens its inputs and is given only inputs that give
/// none gives none for the walk too, where Polars answers function by function. Polars flattens the
/// keys of a window's order where they are more than one, and the receiver of `list.concat`, as
/// well, and there the walk still gives none.
fn gives_none_given(call: &Call, operands: &[(String, Operand)], is_method: bool) -> bool {
    // An item of a struct body that gives no expression is left out of the struct that the call
    // gives.
    if admitted_entry(call).takes_struct_items() {
        return false;
    }
    let joined = |name: &str| matches!(name, "predicates" | "constraints");
    let none_beside_the_joined = operands
        .iter()
        .any(|(name, operand)| operand.gives_none && !(joins_its_predicates(call) && joined(name)));
    if none_beside_the_joined {
        // What a method that flattens its inputs follows is one of them, and it picks a column.
        return !flattens_its_inputs(call.entry_id())
            || (!is_method && operands.iter().all(|(_, operand)| operand.gives_none));
    }
    // Only what is joined gives none: one predicate alone, no constraint, is the condition itself.
    joins_its_predicates(call)
        && operands.iter().any(|(_, operand)| operand.gives_none)
        && members_joined(call) == 1
}

/// The operands of the call that it does not leave out, each as it stands in the call: one that is
/// left out moves none of the others, but for the functions that take a first expression as `exprs`
/// and the others as `more_exprs`, where the first that is left stands as the first, as Python's
/// own call takes its inputs.
fn without_what_is_left_out(
    call: &Call,
    operands: Vec<(String, Operand)>,
) -> Vec<(String, Operand)> {
    let mut kept: Vec<(String, Operand)> = operands
        .into_iter()
        .filter(|(_, operand)| !operand.gives_none)
        .collect();
    if flattens_its_inputs(call.entry_id())
        && !kept.iter().any(|(name, _)| name == "exprs")
        && let Some((name, _)) = kept.iter_mut().find(|(name, _)| name == "more_exprs")
    {
        "exprs".clone_into(name);
    }
    kept
}

/// Whether the call leaves out what gives no expression of the arguments it takes as its
/// predicates: it joins them, and is given more than one.
pub(super) fn leaves_none_out(call: &Call) -> bool {
    joins_its_predicates(call) && members_joined(call) > 1
}

/// Whether the call takes predicates and constraints, which Python joins with `all_horizontal`.
fn joins_its_predicates(call: &Call) -> bool {
    let parameters = admitted_entry(call).parameters();
    parameters
        .iter()
        .any(|parameter| parameter.name() == "predicates")
        && parameters
            .iter()
            .any(|parameter| parameter.name() == "constraints")
}

/// How many predicates and constraints the call is given.
fn members_joined(call: &Call) -> usize {
    let predicates = match call.argument("predicates") {
        Some(Value::List(items)) => items.len(),
        Some(_) => 1,
        None => 0,
    };
    let constraints = match call.argument("constraints") {
        Some(Value::Pairs(pairs)) => pairs.len(),
        Some(Value::List(items)) => items.len(),
        Some(_) => 1,
        None => 0,
    };
    predicates + constraints
}

#[cfg(test)]
mod tests {
    use dageist_catalog::allowed::{Count, Inner, Representative, ResultLength};
    use dageist_engine_contract::{Dtype, TimeUnit};

    use super::{Operand, words_of_another_dtype};
    use crate::document::walk::Taken;

    /// An operand that is known to be of `dtype`, of no other part that the walk follows.
    fn operand(dtype: Representative) -> Operand {
        Operand {
            dtype: Some(dtype),
            literal_without_dtype: None,
            adapts_as: None,
            dynamic: false,
            dynamic_in_supertype: false,
            gathered_dynamic: false,
            result_length: ResultLength::FrameLength,
            scalar_at_schema_resolution: false,
            literal: false,
            count: Count::NotKnown,
            taken: Taken::default(),
            known: true,
            reliable: true,
            zone: None,
            unit: None,
            width: None,
            decimal: None,
            fields: None,
            full: None,
            exact: None,
            categories: None,
            string: None,
            carried: None,
            name: None,
            gives_none: false,
        }
    }

    #[test]
    fn the_words_of_two_arrays_of_datetimes_that_differ_in_width_only_are_none() {
        // The rule of widths refuses them first, so no word of this refusal says the width.
        let held = Some(Representative::Array(Inner::Datetime));
        let microseconds = Some(TimeUnit::Microseconds);
        let other = Operand {
            unit: microseconds,
            width: Some(3),
            ..operand(Representative::Array(Inner::Datetime))
        };
        assert_eq!(
            words_of_another_dtype(held, (microseconds, None), &other, None),
            None
        );
    }

    #[test]
    fn the_words_of_two_datetimes_of_two_time_units_name_the_unit_given() {
        let other = Operand {
            unit: Some(TimeUnit::Nanoseconds),
            ..operand(Representative::Datetime)
        };
        assert_eq!(
            words_of_another_dtype(
                Some(Representative::Datetime),
                (Some(TimeUnit::Microseconds), None),
                &other,
                None
            )
            .as_deref(),
            Some("`other` has time unit `ns`")
        );
    }

    #[test]
    fn the_words_of_a_class_that_differs_name_the_dtype_given_or_the_class_alone() {
        let held = Some(Representative::Int64);
        let other = operand(Representative::DatetimeZoned);
        let zoned = Dtype::Datetime(TimeUnit::Nanoseconds, Some("Asia/Tokyo".to_owned()));
        assert_eq!(
            words_of_another_dtype(held, (None, None), &other, Some(&zoned)).as_deref(),
            Some("`other` `Datetime(ns, Asia/Tokyo)`")
        );
        assert_eq!(
            words_of_another_dtype(held, (None, None), &other, None).as_deref(),
            Some("`other` `Datetime`")
        );
        let other = operand(Representative::Struct);
        assert_eq!(
            words_of_another_dtype(held, (None, None), &other, None).as_deref(),
            Some("`other` `Struct`")
        );
    }

    #[test]
    fn the_words_of_two_decimals_that_differ_name_the_precision_and_the_scale_given() {
        let held = Some(Representative::Decimal);
        let other = Operand {
            decimal: Some((38, 10)),
            ..operand(Representative::Decimal)
        };
        assert_eq!(
            words_of_another_dtype(held, (None, Some((10, 2))), &other, None).as_deref(),
            Some("`other` `Decimal(38, 10)`")
        );
        assert_eq!(
            words_of_another_dtype(held, (None, Some((38, 10))), &other, None),
            None
        );
    }

    #[test]
    fn the_words_of_a_literal_without_an_explicit_dtype_say_so() {
        let other = Operand {
            dynamic: true,
            dtype: None,
            ..operand(Representative::Int64)
        };
        assert_eq!(
            words_of_another_dtype(Some(Representative::Int64), (None, None), &other, None)
                .as_deref(),
            Some("`other` is a literal without an explicit dtype")
        );
    }

    #[test]
    fn there_are_no_words_for_an_operand_that_is_not_known_or_is_of_the_dtype_that_is_followed() {
        let unknown = Operand {
            known: false,
            ..operand(Representative::String)
        };
        assert_eq!(
            words_of_another_dtype(Some(Representative::Int64), (None, None), &unknown, None),
            None
        );
        assert_eq!(
            words_of_another_dtype(
                Some(Representative::Int64),
                (None, None),
                &operand(Representative::Int64),
                None
            ),
            None
        );
    }
}
