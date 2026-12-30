//! The bodies of the calls that evaluate an expression over the parts of a value: what
//! `element()` is in one, what a body reads of the table, what its call gives and the rules that
//! know it.
//!
//! A body is a scope and no context. The walk holds the scope of the innermost body in
//! `Walker::element`, saves it around a body in a body, and reads the scope of the body before it
//! walks the arguments of the call that holds it. The catalogue says which parameter is a body and
//! what it is evaluated over ([`Body`]).
//!
//! The body of `list.eval` runs once for each sub-list, as an aggregate runs on the rows of a
//! group, so its expressions are judged in the aggregation context. It reads the element and, of
//! the columns of the table, the value of the row, which is one value: a column there is a scalar.

use super::selection::{Picked, is_a_selection, leading_excludes, names_one_column, picked};
use super::{CategoriesAt, Cur, ElementScope, FieldsAt, Operand, Walker, Zone};
use crate::document::model::admitted_entry;
use crate::document::walk::counts::{holds_a_constraint, operands, reads_a_column_in_its_body};
use crate::document::walk::gathered::Parts;
use crate::document::walk::structs::cast_dtype;
use dageist_catalog::allowed::{
    Context, Inner, Outer, Representative, ResultDtype, ResultLength, unknown_dtype,
};
use dageist_catalog::{Applies, Body};
use dageist_engine_contract::{Call, Dtype, Expression, InputLiteral, Root, Rule, TimeUnit, Value};

/// What the walk knows of the value that a call with a body follows.
#[derive(Clone, Copy)]
pub(super) struct Followed<'a> {
    pub(super) class: Option<Representative>,
    /// The dtype in full, where the root of the expression decides it and the call follows it.
    pub(super) received: Option<&'a Dtype>,
    /// The dtype in full that the walk carries through the calls before, where it is exact.
    pub(super) carried: Option<&'a Dtype>,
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
    /// Whether it reads a column of the table, at any depth.
    pub(super) reads_a_column: bool,
    /// Whether it gives more than one column.
    pub(super) gives_several: bool,
    /// Whether no body holds the call, so that the columns of the table are read from its rows.
    pub(super) outermost: bool,
    /// Whether the value the method follows stays a literal to Polars where a group or a window
    /// evaluates it.
    pub(super) receiver_is_a_literal: bool,
    /// Whether the root of the value the call follows reads a column of the table.
    pub(super) receiver_reads_a_column: bool,
}

impl Walker<'_> {
    /// Whether the expression being walked stands in a body of the elements of a list, at any
    /// depth, and in no body over the values of a group inside that one.
    pub(super) fn in_a_list_body(&self) -> bool {
        self.element
            .as_ref()
            .is_some_and(|scope| scope.body == Body::ListElements)
    }

    /// Whether `root`, the root of an expression whose leading `exclude` calls are `excludes`, is
    /// the element of the body of a list that it stands in: `element()`, `first()`, `nth(0)` or
    /// `col("")`, with no `exclude` after it, which reads columns instead.
    pub(super) fn is_the_element_of_a_list(&self, root: &Call, excludes: usize) -> bool {
        self.in_a_list_body()
            && (root.entry_id() == "polars.element"
                || excludes == 0 && picked(root, self.against()) == Some(Picked::Element))
    }

    /// Whether `root`, in the body of a list, reads columns of the table, each of which gives the
    /// value of the row: a selection that is not the element.
    pub(super) fn reads_the_value_of_a_row(&self, root: &Call, excludes: usize) -> bool {
        self.in_a_list_body()
            && is_a_selection(root)
            && !self.is_the_element_of_a_list(root, excludes)
    }

    /// The scope of the body of `list.eval` after the value `followed`: the dtype of an element is
    /// the inner dtype of that value.
    pub(super) fn scope_of_the_elements(&self, followed: Followed<'_>) -> ElementScope {
        let class_of_the_value = followed.class.filter(|_| !followed.holds_a_nested_cast);
        // The dtype of a class is otherwise built of the parts that the walk follows beside it.
        let full = followed.received.or(followed.carried).cloned().or_else(|| {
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
        let dtype = match full {
            Some(Dtype::List(element)) => Some(*element),
            _ => None,
        };
        let class =
            dtype
                .as_ref()
                .and_then(Representative::of)
                .or_else(|| match class_of_the_value {
                    Some(Representative::List(inner)) => Some(inner.class()),
                    _ => None,
                });
        ElementScope {
            body: Body::ListElements,
            dtype: dtype.filter(is_known_in_full),
            class,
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

    /// The dtype of `element()` as a root in a body of a list: its dtype in full where the walk
    /// knows it, and its class alone where it does not.
    pub(super) fn element_result(&self) -> Option<ResultDtype> {
        let scope = self.element.as_ref()?;
        match &scope.dtype {
            Some(dtype) => Some(ResultDtype::of_dtype(dtype.clone())),
            None => scope.class.map(ResultDtype::of_class_alone),
        }
    }

    /// Whether `root` is an `arg_sort_by` in a body whose first key is one that the rule does not
    /// know the name of: see [`is_a_named_key`].
    pub(super) fn sorts_by_an_unnamed_key(&self, root: &Call) -> bool {
        if root.entry_id() != "polars.arg_sort_by" || !self.in_a_list_body() {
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

    /// Takes the body of `method` out of `arguments`, what it is given, and says what the walk
    /// knows of it, where `method` is the method `at` of `expression`. `None` where no body was
    /// walked.
    pub(super) fn take_the_body(
        &mut self,
        method: &Call,
        arguments: &mut Vec<(String, Operand)>,
        expression: &Expression,
        at: usize,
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
        Some(BodyGiven {
            operand,
            reads_a_column: reads_a_column_of_the_table(body),
            gives_several,
            outermost: !self.in_a_list_body(),
            receiver_is_a_literal: self.is_a_literal_to_a_body(expression, at),
            receiver_reads_a_column: has_a_root_that_reads_a_column(expression),
        })
    }

    /// The rule that refuses the call whose body is `body` after `cur`, in `context`, if one
    /// does.
    pub(super) fn body_refused(
        &mut self,
        body: &BodyGiven,
        cur: &Cur,
        context: Context,
    ) -> Option<Rule> {
        if body.gives_several {
            return Some(Rule::BodyGivesOneColumn);
        }
        if !body.reads_a_column {
            return None;
        }
        // The aggregate of a `pivot` reads no column, in a body of a list in it either.
        if self.in_a_pivot_aggregate() {
            return Some(Rule::PivotAggregateReadsNoColumn);
        }
        // A body in a body reads the value of the row whatever it follows.
        if !body.outermost {
            return None;
        }
        // Polars refuses a receiver that is no `List` at schema resolution, before the lengths.
        let Cur::Value {
            dtype: None | Some(Representative::List(_)),
            result_length,
            count,
            ..
        } = cur
        else {
            return None;
        };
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

    /// What `list.eval` gives whose body gave `body`: a `List` of it. `None` where the walk does
    /// not know the dtype of the body, nor a class that says it.
    pub(super) fn listed_result(&self, body: &Operand) -> Option<ResultDtype> {
        let full = body
            .carried
            .map(|at| self.fulls[at.0].clone())
            .or_else(|| self.dtype_given(body));
        match full {
            Some(dtype) => Some(ResultDtype::of_dtype(Dtype::List(Box::new(dtype)))),
            None => body
                .dtype
                .and_then(Inner::of_class)
                .map(|inner| ResultDtype::of_class_alone(Representative::List(inner))),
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

/// Whether the root of an expression of the body of a list is the element: `element()`,
/// `first()`, `nth(0)` or `col("")`.
fn is_the_element_of_a_body(root: &Call) -> bool {
    root.entry_id() == "polars.element"
        || is_a_selection(root) && super::selection::is_read_as_the_element_of_a_list(root)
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
