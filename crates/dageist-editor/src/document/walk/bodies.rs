//! The bodies of the calls that evaluate an expression over the parts of a value: what
//! `element()` is in one, what a body reads of the table, what its call gives and the rules that
//! know it.
//!
//! A body is a scope and no context. The walk holds the scope of the innermost body in
//! `Walker::element`, saves it around a body in a body, and reads the scope of the body before it
//! walks the arguments of the call that holds it. The catalogue says which parameter is a body and
//! what it is evaluated over ([`Body`]).
//!
//! The body of a method of the `list` or the `arr` namespace runs once for each sub-list or
//! sub-array, as an aggregate runs on the rows of a group, so its expressions are judged in the
//! aggregation context. It reads the element and, of the columns of the table, the value of the
//! row, which is one value: a column there is a scalar. What the call makes of what the body gives,
//! the catalogue says too ([`BodyGives`]): the `List` of `list.eval`, the `Array` or the `List` of
//! `arr.eval`, the value or the `List` of `list.agg` and `arr.agg`, or the elements that the
//! predicate of `list.filter` keeps.
//!
//! The body of `cumulative_eval` runs once for each prefix of the values that the call follows, as
//! on a group, and its expressions are judged in the aggregation context too. The element is a
//! value of the prefix, of the dtype that the call follows, and a column of the table is the value
//! of the last row of the prefix. The call gives the value of the body for each prefix, so the body
//! is a scalar. In a group or a window the body reads no column, and the call follows no scalar.
//!
//! The items of `struct.eval` and `struct.with_fields` are bodies over the fields of the struct
//! that the call follows, and stand in its context. `field` reads a field of the innermost such
//! body where no body of elements stands between, and `element()` reads the nearest body of
//! elements through them: the scopes form one chain. An item gives one value for each value of the
//! struct or one, and what the call gives is the struct of what its items write.
//!
//! A sub-array has as many elements as the width of its `Array`. So a count of values that equals
//! that width, or that the walk does not know at the root of an expression, stands beside the
//! elements, and a count that is known and differs from a known width is refused beside them.

use super::exact::exact_of_the_elements;
use super::selection::{Picked, is_a_selection, leading_excludes, names_one_column, picked};
use super::{
    CategoriesAt, Cur, ElementScope, FieldsAt, FullAt, Operand, StructScope, Walker, Zone,
};
use crate::allowed::{self, Field, Verdict};
use crate::document::model::admitted_entry;
use crate::document::walk::counts::{
    broadcast_pair, holds_a_constraint, operands, reads_a_column_in_its_body,
};
use crate::document::walk::gathered::Parts;
use crate::document::walk::nulls::is_a_null_literal_without_dtype;
use crate::document::walk::structs::cast_dtype;
use dageist_catalog::allowed::{
    Context, Count, Inner, Outer, Representative, ResultDtype, ResultLength, rule_refusal,
    rule_refusal_because, unknown_dtype,
};
use dageist_catalog::{
    Applies, Body, BodyGives, Height, ValuesHeld, gives_one_value_for_each_group,
    is_given_a_constant_body, is_given_as_list, is_made_row_by_row, may_give_one_value,
    planned_height, planned_height_of_the_start, reads_a_field, reads_the_rows, stays_a_literal,
    stays_one_value, struct_items, values_held,
};
use dageist_engine_contract::{
    Call, Dtype, Expression, InputLiteral, Refusal, Root, Rule, Segment, TimeUnit, Value,
};

/// What the walk knows of the value that a call with a body follows.
#[derive(Clone, Copy)]
pub(super) struct Followed<'a> {
    pub(super) class: Option<Representative>,
    /// The dtype in full, where the root of the expression decides it and the call follows it.
    pub(super) received: Option<&'a Dtype>,
    /// The dtype in full that the walk carries through the calls before, where it is exact.
    pub(super) carried: Option<&'a Dtype>,
    /// The dtype in full of the value, where the walk follows it exactly.
    pub(super) exact: Option<&'a Dtype>,
    pub(super) unit: Option<TimeUnit>,
    pub(super) zone: Option<Zone>,
    pub(super) decimal: Option<(usize, usize)>,
    pub(super) width: Option<usize>,
    pub(super) fields: Option<FieldsAt>,
    pub(super) categories: Option<CategoriesAt>,
    /// Whether the value holds a cast to a list, an array or a struct, so that only `carried`,
    /// what such a cast names, says what the value holds: the class and its parts can be those
    /// of the value before the cast.
    pub(super) holds_a_nested_cast: bool,
}

/// The body that a method is given, as the walk found it.
#[derive(Clone, Copy)]
pub(super) struct BodyGiven {
    /// What the body gives.
    pub(super) operand: Operand,
    /// What the call makes of it.
    pub(super) gives: BodyGives,
    /// Whether the body is a null literal that is given no dtype, and no more.
    is_a_null_without_dtype: bool,
    /// What the body is evaluated over.
    pub(super) over: Body,
    /// The `List` of the element, where the walk knows its dtype in full: what `list.filter`
    /// gives.
    followed: Option<FullAt>,
    /// The inner dtype of that value, where the walk knows its class.
    element_class: Option<Representative>,
    /// The width of the `Array` that the call follows, where it follows one and the walk knows it.
    pub(super) width: Option<usize>,
    /// Whether the call is given `as_list=True`.
    pub(super) as_list: bool,
    /// Whether the planned height of the body is that of a column, which `arr.eval` without
    /// `as_list` needs of it.
    keeps_the_height: bool,
    /// Whether it reads a column of the table, at any depth.
    pub(super) reads_a_column: bool,
    /// Whether it gives more than one column.
    pub(super) gives_several: bool,
    /// Whether an `over` in it, at any depth, partitions by a column of the table.
    pub(super) windows_a_column: bool,
    /// Whether it keeps its planned dtype where Polars runs it on no prefix.
    pub(super) keeps_its_dtype: bool,
    /// Whether the call is given `min_samples=0`, so that Polars runs a body on every prefix of
    /// `cumulative_eval`.
    pub(super) runs_every_prefix: bool,
    /// Whether no body holds the call, so that the columns of the table are read from its rows.
    pub(super) outermost: bool,
    /// Whether the value the method follows stays a literal to Polars where a group or a window
    /// evaluates it.
    pub(super) receiver_is_a_literal: bool,
    /// Whether the root of the value the call follows reads a column of the table.
    pub(super) receiver_reads_a_column: bool,
    /// Whether the value that the call follows is made of a field of a `Struct` of one value.
    pub(super) receiver_is_a_field_of_one: bool,
    /// Whether the value the call follows is a condition whose values are one expression, whose
    /// predicates Polars may drop.
    pub(super) branches_are_one: bool,
}

/// How many values the value that a struct body follows has, as far as the walk and its calls
/// say it. Where they leave it open, the rules need opposite answers, so each answer is one of two
/// kinds. A `may_` answer is true wherever the walk or the calls leave it open, and the rules that
/// refuse what such a `Struct` cannot take read it. The other answers are true only where the
/// source of Polars shows them, and they exempt a call from a rule.
#[derive(Debug, Clone, Copy)]
pub(super) struct ReceiverValues {
    /// It may be one value, or one for each group. The rule of operators reads it, and so does
    /// the scope of the items, for the rule of a struct body after a field.
    pub(super) may_be_one: bool,
    /// What Polars holds it as in a group. The dtype rule checks the items where this is not
    /// shown, and the rule of operators exempts a literal. A field of it is held so too.
    pub(super) held: ValuesHeld,
    /// It may be a literal. The rule of literal structs reads it.
    may_be_a_literal: bool,
    /// Polars gives one value of it for each row. Only then do the items read the rows.
    one_for_each_row: bool,
    /// It may be made of a field of a `Struct` that is one value. The rule of a struct body after
    /// a field reads it.
    of_a_field_of_one: bool,
}

/// A call of a struct body as [`Walker::struct_item_refused`] judges it.
pub(super) struct StructBody<'a> {
    pub(super) method: &'a Call,
    /// What each item gives, in the order in which the document writes the arguments.
    pub(super) arguments: &'a [(String, Operand)],
    /// What the call follows.
    pub(super) cur: &'a Cur,
    /// The expression that holds the call, as its method `at`.
    pub(super) expression: &'a Expression,
    pub(super) at: usize,
    /// Whether schema resolution of Polars takes what the call follows for a scalar.
    pub(super) planned_as_a_scalar: bool,
}

impl Walker<'_> {
    /// Whether the expression being walked stands in a body of elements or is an item of a struct
    /// body.
    pub(super) fn is_in_a_body_here(&self) -> bool {
        self.in_a_body_of_elements() || matches!(self.structs, StructScope::Innermost(_))
    }

    /// Whether the expression being walked stands in a body of the elements of a list or an array,
    /// at any depth, and in no body over the values of a group inside that one.
    pub(super) fn in_a_body_of_elements(&self) -> bool {
        self.element
            .as_ref()
            .is_some_and(|scope| scope.body.is_over_elements())
    }

    /// Makes a count of values that stands beside the elements of a sub-array of the body being
    /// walked, if it does, the elements: a count that is its width, and at the root of an
    /// expression, `of_the_root`, a count that the walk does not know or beside a width that it
    /// does not know. A count that is known and is not the width stays one, which is refused beside
    /// the elements.
    pub(super) fn counted_as_the_elements(&self, cur: &mut Cur, of_the_root: bool) {
        let Some(scope) = self
            .element
            .as_ref()
            .filter(|scope| scope.body == Body::ArrayElements)
        else {
            return;
        };
        if let Cur::Value {
            result_length,
            count,
            ..
        } = cur
            && *result_length == ResultLength::Counted
        {
            let as_the_elements = match (scope.width, *count) {
                (Some(width), Count::Exactly(made)) => {
                    u64::try_from(width).is_ok_and(|width| width == made)
                }
                _ => of_the_root,
            };
            if as_the_elements {
                *result_length = ResultLength::FrameLength;
                *count = Count::NotKnown;
            }
        }
    }

    /// Whether `root`, the root of an expression whose leading `exclude` calls are `excludes`, is
    /// the element of the body over the elements that it stands in: `element()`, `first()`,
    /// `nth(0)` or `col("")`, with no `exclude` after it, which reads columns instead.
    pub(super) fn is_the_element_in_a_body(&self, root: &Call, excludes: usize) -> bool {
        self.in_a_body_of_elements()
            && (root.entry_id() == "polars.element"
                || excludes == 0 && picked(root, self.against()) == Some(Picked::Element))
    }

    /// Whether `root`, in a body over the elements, reads columns of the table, each of which
    /// gives the value of the row: a selection that is not the element.
    pub(super) fn reads_the_value_of_a_row(&self, root: &Call, excludes: usize) -> bool {
        self.in_a_body_of_elements()
            && is_a_selection(root)
            && !self.is_the_element_in_a_body(root, excludes)
    }

    /// The scope of a body over `body`, the elements of each sub-list, sub-array or prefix, after
    /// the value `followed`: the dtype of an element is the inner dtype of that value, or its own
    /// for a prefix.
    pub(super) fn scope_of_the_elements(&self, body: Body, followed: Followed<'_>) -> ElementScope {
        let class_of_the_value = followed.class.filter(|_| !followed.holds_a_nested_cast);
        // The dtype of a class is otherwise built of the parts that the walk follows beside it.
        let full = followed.exact.or(followed.received).or(followed.carried);
        let full = full.cloned().or_else(|| {
            self.dtype_of_parts(
                class_of_the_value?,
                Parts {
                    unit: followed.unit,
                    zone: followed.zone,
                    decimal: followed.decimal,
                    width: followed.width,
                    fields: followed.fields,
                    categories: followed.categories,
                },
            )
        });
        let (dtype, width) = match full {
            Some(Dtype::List(element)) if body == Body::ListElements => (Some(*element), None),
            Some(Dtype::Array(element, width)) if body == Body::ArrayElements => {
                (Some(*element), Some(width))
            }
            Some(dtype) if body == Body::PrefixElements => (Some(dtype), None),
            _ => (
                None,
                followed
                    .width
                    .filter(|_| body == Body::ArrayElements && class_of_the_value.is_some()),
            ),
        };
        let class = dtype.as_ref().and_then(Representative::of).or_else(|| {
            match (body, class_of_the_value) {
                (Body::ListElements, Some(Representative::List(inner)))
                | (Body::ArrayElements, Some(Representative::Array(inner))) => Some(inner.class()),
                (Body::PrefixElements, class) => class,
                _ => None,
            }
        });
        ElementScope {
            body,
            exact: exact_of_the_elements(body, followed.exact),
            dtype: dtype.filter(is_known_in_full),
            class,
            width,
            depth: Some(self.context_positions.len()),
        }
    }

    /// The dtype in full of the connected list or value that `root` names, where it names one.
    pub(super) fn input_dtype(&self, root: &Root) -> Option<Dtype> {
        let Root::Input(name) = root else {
            return None;
        };
        self.inputs.literal(name).map(|literal| match literal {
            InputLiteral::Value(dtype) | InputLiteral::List(dtype) => dtype.clone(),
        })
    }

    /// The dtype of `element()` as a root in a body over the elements: its dtype in full where the
    /// walk knows it, and its class alone where it does not.
    pub(super) fn element_result(&self) -> Option<ResultDtype> {
        let scope = self.element.as_ref()?;
        match &scope.dtype {
            Some(dtype) => Some(ResultDtype::of_dtype(dtype.clone())),
            None => scope.class.map(ResultDtype::of_class_alone),
        }
    }

    /// The verdict on `root`, a `field` that stands in a struct body or in a body of elements
    /// inside one: the field of the struct of the innermost body that it names, one value for each
    /// value of the struct.
    pub(super) fn field_verdict(&mut self, root: &Call) -> Verdict {
        let StructScope::Innermost(scope) = &self.structs else {
            return Verdict::Refused(rule_refusal(Rule::FieldStandsInNoElementBody));
        };
        let Some(fields) = scope.fields.clone() else {
            self.blind("the fields of the `Struct` are not known");
            return Verdict::Allowed(allowed::Allowance::of_an_element(None));
        };
        let names = field_names(root);
        if let Some(name) = names.iter().find(|name| fields.get(name).is_none()) {
            return Verdict::Refused(rule_refusal_because(
                Rule::FieldIsOfTheStruct,
                &format!("field {name:?}"),
            ));
        }
        let mut results = names
            .iter()
            .map(|name| fields.get(name).and_then(Field::result_dtype));
        // Several fields of one dtype give it, and fields of several dtypes no one dtype.
        let first = results.next().flatten();
        let result = first.filter(|first| results.all(|other| other.as_ref() == Some(first)));
        Verdict::Allowed(allowed::Allowance::of_an_element(result))
    }

    /// The dtype in full of `root`, a `field` of one name in a struct body, where the walk knows
    /// it.
    pub(super) fn field_dtype(&self, root: &Call) -> Option<&Dtype> {
        let StructScope::Innermost(scope) = &self.structs else {
            return None;
        };
        let [name] = field_names(root)[..] else {
            return None;
        };
        scope
            .fields
            .as_ref()?
            .get(name)
            .filter(|field| !field.is_from_literal_without_dtype())?
            .dtype()
            .filter(|dtype| is_known_in_full(dtype))
    }

    /// Whether the value that `expression` has before the method `at` is made of a field of a
    /// `Struct` that may be one value: Polars then holds it as one value for each group too, and
    /// plans it as no scalar. This is conservative: a call after the field can give several
    /// values.
    pub(super) fn follows_a_field_of_one(&self, expression: &Expression, at: usize) -> bool {
        matches!(&self.structs, StructScope::Innermost(scope) if scope.may_be_one)
            && reads_a_field(expression.root(), &expression.methods()[..at])
    }

    /// How many values the value that `expression` has before the method `at` has, a value that a
    /// struct body follows, where `cur` is what the walk says of it: `None` where the walk refused
    /// it. Each answer is one that its readers take safely, as [`ReceiverValues`] says.
    pub(super) fn receiver_values(
        &self,
        cur: &Cur,
        expression: &Expression,
        at: usize,
    ) -> Option<ReceiverValues> {
        let result_length = match cur {
            Cur::Value { result_length, .. } => *result_length,
            Cur::Condition {
                broadcast_length, ..
            } => broadcast_length.0,
            Cur::Dead => return None,
        };
        let root = expression.root();
        let methods = &expression.methods()[..at];
        let is_a_list = |name: &str| self.is_input_list(name);
        let of_a_field_of_one = self.follows_a_field_of_one(expression, at);
        // A connected list is several values, and no `Struct` is connected as one.
        let of_a_list = matches!(root, Root::Input(name) if is_a_list(name));
        let may_be_one = of_a_field_of_one
            || result_length == ResultLength::Scalar
            || !of_a_list && may_give_one_value(root, methods);
        let of_a_field = match &self.structs {
            StructScope::Innermost(scope) => scope.held,
            StructScope::None | StructScope::OutsideElements => ValuesHeld::NotShown,
        };
        let in_a_body = self
            .element
            .as_ref()
            .is_some_and(|scope| scope.depth.is_some());
        Some(ReceiverValues {
            may_be_one,
            held: values_held(root, methods, of_a_field, &is_a_list),
            may_be_a_literal: may_be_one && !has_a_root_that_reads_a_column(expression),
            one_for_each_row: result_length == ResultLength::FrameLength
                && !of_a_field_of_one
                && planned_height_of_the_start(root, methods, in_a_body, &is_a_list)
                    == Height::Column,
            of_a_field_of_one,
        })
    }

    /// The rule that refuses `body`, a `struct.eval` or a `struct.with_fields` in `context`, if
    /// one does, with the parameter and the place of the item that it refuses, or no place where
    /// it refuses the call.
    ///
    /// The classes of the rules are those of [`dageist_catalog::reads_the_rows`] and the
    /// functions beside it, whose module says what decides each in Polars. The last is the rule of
    /// the values that meet: Polars refuses an item whose planned height is not that of the struct
    /// at schema resolution, and one of another number of values at execution (`structeval.rs`).
    pub(super) fn struct_item_refused(
        &mut self,
        body: StructBody<'_>,
        context: Context,
    ) -> Option<(Option<(&'static str, Segment)>, Rule)> {
        let StructBody {
            method,
            arguments,
            cur,
            expression,
            at,
            planned_as_a_scalar,
        } = body;
        let values = self.receiver_values(cur, expression, at)?;
        // Beside a key that the walk cannot tell the length of, no length refuses.
        if !self.a_length_may_refuse() {
            return None;
        }
        let grouping = matches!(
            context.outer(),
            Outer::Aggregate | Outer::Having | Outer::PivotAggregate
        );
        let grouped = grouping || self.in_a_window || self.element.is_some();
        if grouped && values.of_a_field_of_one && !planned_as_a_scalar {
            return Some((None, Rule::StructBodyFollowsNoFieldOfOneValueInAGroup));
        }
        // Over no group, Polars loses the dtype in a group, in a window inside the group too. A
        // window of the table is no group: Polars evaluates it on no empty table. The windows of
        // an `Expr.rolling` in it can each be empty, so what an `Expr.rolling` in it holds can meet
        // no group. A body of a list or an array that runs holds at least one list, so it
        // has a group. A window in the body has no group where each list is empty.
        let in_a_body_of_lists = self
            .element
            .as_ref()
            .is_some_and(|scope| scope.depth.is_some());
        let may_have_no_group = grouping && (!in_a_body_of_lists || self.in_a_window);
        let over_rolling_groups =
            self.receiver_of_rolling.is_some() || admitted_entry(self.step).groups_by_windows();
        let is_a_list = |name: &str| self.is_input_list(name);
        let receiver_row_by_row =
            is_made_row_by_row(expression.root(), &expression.methods()[..at], &is_a_list);
        // `Walker::arguments` gives the operands in the order of the parameters, the listed ones
        // first.
        let operands = arguments.iter().map(|(_, operand)| operand);
        struct_items(method).into_iter().zip(operands).find_map(
            |((parameter, place, item), operand)| {
                let loses_the_dtype = || {
                    if !may_have_no_group
                        || values.held != ValuesHeld::NotShown
                        || operand.gives_none
                    {
                        return false;
                    }
                    // Polars holds what an aggregation of literals gives as one value for each
                    // group, and a literal as no such value.
                    let one_for_each_group =
                        gives_one_value_for_each_group(item.root(), item.methods())
                            || operand.result_length == ResultLength::Scalar && !operand.literal;
                    one_for_each_group
                        || over_rolling_groups
                            && !(receiver_row_by_row
                                && is_made_row_by_row(item.root(), item.methods(), &is_a_list))
                };
                let rule = if !values.one_for_each_row && reads_the_rows(item) {
                    Rule::StructBodyMeetsTheRows
                } else if values.may_be_a_literal && grouped && !stays_a_literal(item, &is_a_list) {
                    Rule::LiteralStructInAGroupTakesLiterals
                } else if grouped
                    && values.may_be_one
                    && values.held != ValuesHeld::Literal
                    && !operand.gives_none
                    && !stays_one_value(item, &is_a_list)
                {
                    Rule::StructOfOneValueTakesOperatorsInAGroup
                } else if !operand.gives_none
                    && (planned_height(item, &is_a_list) == Height::Unknown
                        || operand.known
                            && operand.reliable
                            && operand.result_length == ResultLength::Counted
                            && operand.count.most() != Some(1))
                {
                    Rule::ValuesMeetInCount
                } else if loses_the_dtype() {
                    Rule::StructBodyKeepsItsDtypeOverNoGroup
                } else {
                    return None;
                };
                let place = match parameter {
                    "exprs" => Segment::Item(place),
                    _ => Segment::Value(place),
                };
                Some((Some((parameter, place)), rule))
            },
        )
    }

    /// Whether `root` is an `arg_sort_by` in a body, an item of a struct body too, whose first key
    /// is one that the rule does not know the name of: see [`is_a_named_key`].
    pub(super) fn sorts_by_an_unnamed_key(&self, root: &Call) -> bool {
        if root.entry_id() != "polars.arg_sort_by" || !self.is_in_a_body_here() {
            return false;
        }
        let first = match root.argument("exprs") {
            Some(Value::Expression(key)) => Some(key),
            Some(Value::List(keys)) => match keys.first() {
                Some(Value::Expression(key)) => Some(key),
                _ => None,
            },
            _ => None,
        };
        first.is_some_and(|key| !is_a_named_key(key))
    }

    /// The rule that refuses `method` whatever the walk knows, where the value of its body is what
    /// it gives for a scalar body and the body may be a constant, which Polars evaluates once for
    /// each element, or gives one value of for the whole column: a rule of memory, which the walk
    /// says before it can tell anything else.
    pub(super) fn constant_body_refused(method: &Call) -> Option<(&'static str, Refusal)> {
        let (parameter, _) = admitted_entry(method).body_parameter()?;
        is_given_a_constant_body(method).then(|| {
            (
                parameter.name(),
                rule_refusal(Rule::AggregatedBodyIsNoConstant),
            )
        })
    }

    /// Takes the body of `method` out of `arguments`, what it is given, and says what the walk
    /// knows of it, where `method` is the method `at` of `expression` and `scope` is that of the
    /// elements it is evaluated over. `None` where no body was walked.
    pub(super) fn take_the_body(
        &mut self,
        method: &Call,
        arguments: &mut Vec<(String, Operand)>,
        expression: &Expression,
        at: usize,
        scope: &ElementScope,
        branches_are_one: bool,
    ) -> Option<BodyGiven> {
        let (parameter, _) = admitted_entry(method).body_parameter()?;
        let held = arguments
            .iter()
            .position(|(name, _)| name == parameter.name())?;
        let (_, operand) = arguments.remove(held);
        let body = body_of(method)?;
        // The body is the expression walked last, after the ones that it holds.
        let gives_several = self
            .walked
            .last()
            .and_then(|walked| walked.names.last())
            .and_then(Option::as_ref)
            .is_some_and(|names| names.len() > 1);
        let followed = scope
            .dtype
            .clone()
            .map(|element| self.hold_full(Dtype::List(Box::new(element))));
        let as_list = is_given_as_list(method);
        let keeps_the_height = parameter.body_gives() != BodyGives::Arrayed
            || as_list
            || planned_height(body, &|name| self.is_input_list(name)) == Height::Column;
        Some(BodyGiven {
            operand,
            gives: parameter.body_gives(),
            is_a_null_without_dtype: is_a_null_literal_without_dtype(body),
            over: scope.body,
            followed,
            element_class: scope.class,
            width: scope.width,
            as_list,
            keeps_the_height,
            reads_a_column: reads_a_column_of_the_table(body),
            gives_several,
            windows_a_column: windows_a_column(body),
            keeps_its_dtype: dageist_catalog::keeps_its_dtype(body, &|name| {
                self.is_input_list(name)
            }),
            runs_every_prefix: matches!(method.argument("min_samples"), Some(Value::Integer(0))),
            outermost: !self.in_a_body_of_elements(),
            receiver_is_a_literal: self.is_a_literal_to_a_body(expression, at),
            receiver_reads_a_column: has_a_root_that_reads_a_column(expression),
            receiver_is_a_field_of_one: self.follows_a_field_of_one(expression, at),
            branches_are_one,
        })
    }

    /// The rule that refuses the call whose body is `body` after `cur`, in `context`, if one
    /// does. `carried` is the dtype that the walk carries for the value the call follows, exact or
    /// not.
    pub(super) fn body_refused(
        &mut self,
        body: &BodyGiven,
        cur: &Cur,
        carried: Option<&Dtype>,
        context: Context,
    ) -> Option<Rule> {
        if body.gives_several {
            return Some(Rule::BodyGivesOneColumn);
        }
        if body.gives == BodyGives::ValuePerPrefix {
            return self.body_of_prefixes_refused(body, cur, context);
        }
        // Polars refuses a `List` that a method of the `arr` namespace follows, and an `Array` that
        // one of the `list` namespace does, as it resolves the schema, which says nothing of the
        // height or of a column of the body. A value of no class is of the kind of the dtype that
        // the walk carries, which says it of one that a call makes too.
        let follows_the_other_kind = carried.is_some_and(|carried| {
            matches!(carried, Dtype::List(_) | Dtype::Array(..))
                && !holds_the_elements_of(body.over, carried)
        });
        // Polars refuses a receiver that is no `Array` before the height of the body.
        if !body.keeps_the_height
            && !follows_the_other_kind
            && matches!(
                cur,
                Cur::Value {
                    dtype: None | Some(Representative::Array(_)),
                    ..
                }
            )
        {
            return Some(Rule::ArrayEvalBodyIsLengthPreserving);
        }
        if body.gives == BodyGives::Filtered {
            if self.is_a_boolean(body) == Some(false) {
                return Some(Rule::ListFilterPredicateIsBoolean);
            }
            // The predicate is one value for each element, or one for all of them.
            let operand = &body.operand;
            if operand.known
                && operand.reliable
                && broadcast_pair(
                    (ResultLength::FrameLength, Count::NotKnown),
                    (operand.result_length, operand.count),
                )
                .is_none()
                && self.a_length_may_refuse()
            {
                return Some(Rule::ValuesMeetInCount);
            }
        }
        if !body.reads_a_column {
            return None;
        }
        // The aggregate of a `pivot` reads no column, in a body over the elements in it either.
        if self.in_a_pivot_aggregate() {
            return Some(Rule::PivotAggregateReadsNoColumn);
        }
        // A body in a body reads the value of the row whatever it follows.
        if !body.outermost {
            return None;
        }
        // Polars refuses a receiver that is no `List`, or no `Array` for a method of the `arr`
        // namespace, at schema resolution, before the lengths.
        let Cur::Value {
            dtype,
            result_length,
            count,
            ..
        } = cur
        else {
            return None;
        };
        let of_the_receiver = matches!(
            (body.over, dtype),
            (_, None)
                | (Body::ListElements, Some(Representative::List(_)))
                | (Body::ArrayElements, Some(Representative::Array(_)))
        );
        if !of_the_receiver || follows_the_other_kind {
            return None;
        }
        let grouped =
            matches!(context.outer(), Outer::Aggregate | Outer::Having) || self.in_a_window;
        let refused = if grouped {
            // A literal is the same for every row, a column is read row by row, and any other
            // value of no column, such as a literal reversed, is neither.
            match result_length {
                ResultLength::Counted => true,
                ResultLength::Scalar => !body.receiver_is_a_literal,
                ResultLength::FrameLength => {
                    !body.receiver_is_a_literal && !body.receiver_reads_a_column
                }
            }
        } else {
            // Polars broadcasts one value to the rows, and neither none nor several of them are
            // the rows of a table that has any. Where the data decide whether there is one, the
            // step is left to Polars.
            *result_length == ResultLength::Counted && count.most() != Some(1)
        };
        (refused && self.a_length_may_refuse()).then_some(Rule::ColumnInABodyMeetsTheRows)
    }

    /// The rule that refuses `cumulative_eval`, whose body is `body`, after `cur` in `context`, if
    /// one does, in the order in which Polars meets the faults: the body at schema resolution, a
    /// column that an `over` in it partitions by at execution, a column of the body in a group or
    /// a window at execution, a call of the body that loses its dtype where no prefix holds
    /// `min_samples` values, and a scalar that the call follows in a group or a window, which
    /// Polars computes wrongly with no error.
    fn body_of_prefixes_refused(
        &mut self,
        body: &BodyGiven,
        cur: &Cur,
        context: Context,
    ) -> Option<Rule> {
        // What Polars takes for a scalar follows from the calls of the body, whatever the walk
        // knows of their dtypes.
        if !body.operand.scalar_at_schema_resolution && !body.operand.gives_none {
            return Some(Rule::CumulativeEvalBodyIsScalar);
        }
        if body.windows_a_column && self.a_length_may_refuse() {
            return Some(Rule::CumulativeEvalWindowReadsNoColumn);
        }
        let grouped = matches!(
            context.outer(),
            Outer::Aggregate | Outer::Having | Outer::PivotAggregate
        ) || self.in_a_window
            || self.element.is_some();
        if grouped && body.reads_a_column {
            // The aggregate of a `pivot` reads no column at all.
            return Some(if self.in_a_pivot_aggregate() {
                Rule::PivotAggregateReadsNoColumn
            } else {
                Rule::CumulativeEvalBodyReadsNoColumnInAGroup
            });
        }
        // In a `select` at `min_samples=0`, Polars runs the body on every prefix. In a group or a
        // window, the walk keeps the rule at each `min_samples`, which is stricter than Polars by
        // design: nothing can be asked there.
        if !body.keeps_its_dtype && (grouped || !body.runs_every_prefix) {
            return Some(Rule::CumulativeEvalBodyKeepsItsDtype);
        }
        if !grouped {
            return None;
        }
        let follows_a_scalar = body.receiver_is_a_field_of_one
            || match cur {
                Cur::Value { result_length, .. } => *result_length == ResultLength::Scalar,
                // Where its values are scalars, a condition is a scalar in a group or a window
                // where its predicates are too, and where Polars may drop them.
                Cur::Condition {
                    broadcast_length,
                    scalar,
                    values_scalar,
                    ..
                } => {
                    broadcast_length.0 != ResultLength::Counted
                        && *values_scalar
                        && (*scalar || body.branches_are_one)
                }
                Cur::Dead => false,
            };
        (follows_a_scalar && self.a_length_may_refuse())
            .then_some(Rule::CumulativeEvalFollowsNoScalarInAGroup)
    }

    /// Whether the predicate of `list.filter` is a `Boolean`, and `None` where the walk does not
    /// know its dtype. A literal of no dtype is one of none: a numeric literal, and a null.
    pub(super) fn is_a_boolean(&self, body: &BodyGiven) -> Option<bool> {
        if body.is_a_null_without_dtype || body.operand.literal_without_dtype.is_some() {
            return Some(false);
        }
        if !body.operand.known || !body.operand.reliable {
            return None;
        }
        match body.operand.dtype {
            Some(class) => Some(class == Representative::Boolean),
            None => self
                .dtype_of_the_body(&body.operand)
                .map(|dtype| dtype == Dtype::Boolean),
        }
    }

    /// The dtype in full of what a body gave, where the walk knows it.
    fn dtype_of_the_body(&self, body: &Operand) -> Option<Dtype> {
        body.carried
            .map(|at| self.fulls[at.0].clone())
            .or_else(|| self.dtype_given(body))
    }

    /// What the call that holds `body` gives: the `List` of what the body gives, its value where
    /// `list.agg` or `arr.agg` is given a scalar, the `Array` of it of the width followed for
    /// `arr.eval` without `as_list`, and the `List` that the call follows where the body is the
    /// predicate of `list.filter`. `None` where the walk knows neither the dtype nor a class
    /// that says it.
    pub(super) fn body_result(&self, body: &BodyGiven) -> Option<ResultDtype> {
        let operand = &body.operand;
        match body.gives {
            BodyGives::Filtered => match body.followed {
                Some(at) => Some(ResultDtype::of_dtype(self.fulls[at.0].clone())),
                None => body
                    .element_class
                    .and_then(Inner::of_class)
                    .map(|inner| ResultDtype::of_class_alone(Representative::List(inner))),
            },
            BodyGives::Aggregated | BodyGives::ValuePerPrefix
                if operand.scalar_at_schema_resolution =>
            {
                match self.dtype_of_the_body(operand) {
                    Some(dtype) => Some(ResultDtype::of_dtype(dtype)),
                    None => operand.dtype.map(ResultDtype::of_class_alone),
                }
            }
            BodyGives::Arrayed if !body.as_list => {
                let dtype = self.dtype_of_the_body(operand);
                match (dtype, body.width) {
                    (Some(dtype), Some(width)) => {
                        Some(ResultDtype::of_dtype(Dtype::Array(Box::new(dtype), width)))
                    }
                    (dtype, _) => dtype
                        .as_ref()
                        .and_then(Representative::of)
                        .or(operand.dtype)
                        .and_then(Inner::of_class)
                        .map(|inner| ResultDtype::of_class_alone(Representative::Array(inner))),
                }
            }
            // A body of prefixes that is no scalar is refused.
            BodyGives::ValuePerPrefix => None,
            BodyGives::Listed | BodyGives::Aggregated | BodyGives::Arrayed => {
                match self.dtype_of_the_body(operand) {
                    Some(dtype) => Some(ResultDtype::of_dtype(Dtype::List(Box::new(dtype)))),
                    None => operand
                        .dtype
                        .and_then(Inner::of_class)
                        .map(|inner| ResultDtype::of_class_alone(Representative::List(inner))),
                }
            }
        }
    }

    /// Whether the value of the first `upto` methods of `expression` is one that the rule knows
    /// Polars to keep as a literal where a group or a window evaluates it, so that a body after it
    /// may read a column: `pl.lit` or a connected value, followed by nothing but casts, aliases and
    /// the `name` methods that rename. Polars keeps more values as literals, which its planner
    /// decides from the whole expression; the walk takes these alone.
    pub(super) fn is_a_literal_to_a_body(&self, expression: &Expression, upto: usize) -> bool {
        let root = match expression.root() {
            Root::Call(root) => root.entry_id() == "polars.lit",
            Root::Input(name) => !self.is_input_list(name),
            Root::Hole => false,
        };
        root && expression.methods().iter().take(upto).all(|method| {
            matches!(
                method.entry_id(),
                "Expr.cast"
                    | "Expr.alias"
                    | "Expr.name.prefix"
                    | "Expr.name.suffix"
                    | "Expr.name.replace"
                    | "Expr.name.strip_prefix"
                    | "Expr.name.strip_suffix"
                    | "Expr.name.to_lowercase"
                    | "Expr.name.to_uppercase"
            )
        })
    }
}

/// Whether the root of `expression`, or one of its first `upto` methods, holds a cast to a list,
/// an array or a struct, in an argument or a body at any depth.
pub(super) fn holds_a_nested_cast(expression: &Expression, upto: usize) -> bool {
    let root = match expression.root() {
        Root::Call(root) => call_holds_a_nested_cast(root),
        Root::Input(_) | Root::Hole => false,
    };
    root || expression
        .methods()
        .iter()
        .take(upto)
        .any(call_holds_a_nested_cast)
}

fn call_holds_a_nested_cast(call: &Call) -> bool {
    matches!(
        cast_dtype(call),
        Some(Dtype::List(_) | Dtype::Array(_, _) | Dtype::Struct(_))
    ) || operands(call)
        .into_iter()
        .chain(body_of(call))
        .any(|held| holds_a_nested_cast(held, held.methods().len()))
}

/// Whether an `over` in `expression`, at any depth, partitions by a column of the table. Polars
/// takes a column in `order_by` there.
fn windows_a_column(expression: &Expression) -> bool {
    let call_windows = |call: &Call| {
        call.entry_id() == "Expr.over"
            && ["partition_by", "more_exprs"]
                .iter()
                .filter_map(|parameter| call.argument(parameter))
                .any(value_reads_a_column)
            || operands(call)
                .into_iter()
                .chain(body_of(call))
                .any(windows_a_column)
    };
    let root = match expression.root() {
        Root::Call(root) => call_windows(root),
        Root::Input(_) | Root::Hole => false,
    };
    root || expression.methods().iter().any(call_windows)
}

/// Whether an expression that `value` holds reads a column of the table.
fn value_reads_a_column(value: &Value) -> bool {
    match value {
        Value::Expression(expression) => reads_a_column_of_the_table(expression),
        Value::List(items) => items.iter().any(value_reads_a_column),
        _ => false,
    }
}

/// Whether a body over `body` is evaluated on the elements of a value of `dtype`: a `List` for a
/// method of the `list` namespace, an `Array` for one of the `arr` namespace and any value for
/// `cumulative_eval`.
pub(super) fn holds_the_elements_of(body: Body, dtype: &Dtype) -> bool {
    matches!(
        (body, dtype),
        (Body::ListElements, Dtype::List(_))
            | (Body::ArrayElements, Dtype::Array(..))
            | (Body::PrefixElements, _)
    )
}

/// Whether the dtype has no part that the walk does not know, which it writes `?`.
pub(super) fn is_known_in_full(dtype: &Dtype) -> bool {
    !dageist_catalog::allowed::dtype_name(dtype).contains('?') && *dtype != unknown_dtype()
}

/// The body that `call` is given, where it has one. Each entry with a body takes one expression
/// for it, which is what this reads.
pub(super) fn body_of(call: &Call) -> Option<&Expression> {
    let (parameter, _) = admitted_entry(call).body_parameter()?;
    match call.argument(parameter.name()) {
        Some(Value::Expression(body)) => Some(body),
        _ => None,
    }
}

/// Whether the root of an expression of a body over the elements is the element: `element()`,
/// `first()`, `nth(0)` or `col("")`.
fn is_the_element_of_a_body(root: &Call) -> bool {
    root.entry_id() == "polars.element"
        || is_a_selection(root) && super::selection::is_read_as_the_element_of_elements(root)
}

/// Whether the root of `expression`, with the whole chain of a condition, reads a column of the
/// table, so that the values of the expression are read row by row where it gives one for each. A
/// column that a call after a literal is given does not say so: Polars refuses a body after a
/// literal that is sorted by a column.
fn has_a_root_that_reads_a_column(expression: &Expression) -> bool {
    let Root::Call(root) = expression.root() else {
        return false;
    };
    let chain = expression
        .methods()
        .iter()
        .take_while(|method| admitted_entry(method).applies() == Applies::Condition);
    is_a_selection(root)
        || std::iter::once(root)
            .chain(chain)
            .any(reads_a_column_in_a_call)
}

/// Whether `call` reads a column of the table: in a constraint, which compares a column with a
/// value, in an argument or in its body, at any depth.
fn reads_a_column_in_a_call(call: &Call) -> bool {
    holds_a_constraint(call)
        || operands(call).into_iter().any(reads_a_column_of_the_table)
        || reads_a_column_in_its_body(call)
}

/// Whether the body `body` of a list reads a column of the table, at any depth.
pub(super) fn reads_a_column_of_the_table(body: &Expression) -> bool {
    let root = match body.root() {
        Root::Call(root) if is_a_selection(root) => {
            // An `exclude` after the element reads the column that the element is read from.
            !is_the_element_of_a_body(root) || !leading_excludes(body.methods()).is_empty()
        }
        Root::Call(root) => reads_a_column_in_a_call(root),
        Root::Input(_) | Root::Hole => false,
    };
    root || body.methods().iter().any(reads_a_column_in_a_call)
}

/// The names that `root`, a `field`, is given.
pub(super) fn field_names(root: &Call) -> Vec<&str> {
    match root.argument("name") {
        Some(Value::List(items)) => items
            .iter()
            .filter_map(|item| match item {
                Value::Field(name) => Some(name.as_str()),
                _ => None,
            })
            .collect(),
        Some(Value::Field(name)) => vec![name.as_str()],
        _ => Vec::new(),
    }
}

/// Whether `key`, the first key of an `arg_sort_by` in a body, ends with an `alias` or is one
/// column of its name with no call after it. Polars takes the name of the result from the key,
/// and reads an `alias` at its end before anything else.
fn is_a_named_key(key: &Expression) -> bool {
    match key.methods().last() {
        Some(method) => method.entry_id() == "Expr.alias",
        None => matches!(
            key.root(),
            Root::Call(root) if root.entry_id() == "polars.col" && names_one_column(root)
        ),
    }
}
