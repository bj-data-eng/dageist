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

use super::selection::{Picked, is_a_selection, leading_excludes, picked};
use super::{CategoriesAt, Cur, ElementScope, FieldsAt, Operand, Walker, Zone};
use crate::document::model::admitted_entry;
use crate::document::walk::counts::{is_an_aggregation, is_counting, operands};
use crate::document::walk::gathered::Parts;
use crate::document::walk::windows::is_rolling;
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
    /// The dtype in full that the walk carries through the calls before.
    pub(super) carried: Option<&'a Dtype>,
    pub(super) unit: Option<TimeUnit>,
    pub(super) zone: Option<Zone>,
    pub(super) decimal: Option<(usize, usize)>,
    pub(super) width: Option<usize>,
    pub(super) fields: Option<FieldsAt>,
    pub(super) categories: Option<CategoriesAt>,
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

    /// The scope of the body of `list.eval` after the value `followed`, on an expression whose
    /// root is `root`: the dtype of an element is the inner dtype of that value.
    pub(super) fn scope_of_the_elements(
        &self,
        root: &Root,
        followed: Followed<'_>,
    ) -> ElementScope {
        // A connected list or value is of the dtype it has in full, as a column is.
        let connected = match (root, followed.received) {
            (Root::Input(name), None) => self.inputs.literal(name).map(|literal| match literal {
                InputLiteral::Value(dtype) | InputLiteral::List(dtype) => dtype,
            }),
            _ => None,
        };
        let received = followed
            .received
            .or(connected.filter(|_| followed.carried.is_none()));
        // The dtype of a class is built of the parts that the walk follows beside it: a dtype it
        // carries through a call of the tables is the one they measured, which may have another
        // unit.
        let full = received.cloned().or_else(|| match followed.class {
            Some(class) => self.dtype_of_parts(
                class,
                Parts {
                    unit: followed.unit,
                    zone: followed.zone,
                    decimal: followed.decimal,
                    width: followed.width,
                    fields: followed.fields,
                    categories: followed.categories,
                },
            ),
            None => followed.carried.cloned(),
        });
        let dtype = match full {
            Some(Dtype::List(element)) => Some(*element),
            _ => None,
        };
        let class = dtype
            .as_ref()
            .and_then(Representative::of)
            .or_else(|| match followed.class {
                Some(Representative::List(inner)) => Some(inner.class()),
                _ => None,
            });
        ElementScope {
            body: Body::ListElements,
            dtype: dtype.filter(|dtype| is_known_in_full(dtype)),
            class,
            depth: Some(self.context_positions.len()),
        }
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

    /// Whether `root` is an `arg_sort_by` in a body whose first key Polars takes no name from.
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
        first.is_some_and(|key| !is_named_in_a_body(key))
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
        // A body in a body reads the value of the row whatever it follows, and the aggregate of a
        // `pivot` reads no column.
        if !(body.reads_a_column && body.outermost) || self.in_a_pivot_aggregate() {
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
            match result_length {
                ResultLength::FrameLength => false,
                ResultLength::Scalar => !body.receiver_is_a_literal,
                ResultLength::Counted => true,
            }
        } else {
            // Polars broadcasts one value to the rows, and no other number of them is the rows.
            *result_length == ResultLength::Counted && count.most().is_none_or(|most| most > 1)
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

    /// Whether the first `upto` methods of `expression` and its root are a literal to Polars
    /// where a group or a window evaluates them, so that a body after them may read a column: no
    /// column, no aggregation and no call that takes some of the values is part of them. A literal
    /// that is cast or gathered into a list first is folded into a literal.
    pub(super) fn is_a_literal_to_a_body(&self, expression: &Expression, upto: usize) -> bool {
        let methods = &expression.methods()[..upto.min(expression.methods().len())];
        let of_literals = |call: &Call| {
            operands(call)
                .into_iter()
                .all(|inside| self.is_a_literal_to_a_body(inside, inside.methods().len()))
        };
        let (root, folded) = match expression.root() {
            Root::Call(root) if root.entry_id() == "polars.lit" => {
                let folded = methods
                    .iter()
                    .take_while(|method| matches!(method.entry_id(), "Expr.cast" | "Expr.implode"))
                    .count();
                (true, folded)
            }
            Root::Call(root) => {
                let entry = admitted_entry(root);
                let made = entry.applies() == Applies::Condition
                    || super::counts::takes_expressions(entry) && !is_an_aggregation(root);
                (made && of_literals(root), 0)
            }
            Root::Input(name) => (!self.is_input_list(name), 0),
            Root::Hole => (false, 0),
        };
        root && methods.iter().skip(folded).all(|method| {
            !is_an_aggregation(method)
                && !is_counting(method)
                && !is_rolling(method)
                && of_literals(method)
        })
    }
}

/// Whether the dtype has no part that the walk does not know, which it writes `?`.
pub(super) fn is_known_in_full(dtype: &Dtype) -> bool {
    !dageist_catalog::allowed::dtype_name(dtype).contains('?') && *dtype != unknown_dtype()
}

/// The body that `call` is given, where it has one and it is one expression.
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

/// Whether the body `body` of a list reads a column of the table, at any depth.
pub(super) fn reads_a_column_of_the_table(body: &Expression) -> bool {
    let reads = |call: &Call| {
        operands(call).into_iter().any(reads_a_column_of_the_table)
            || body_of(call).is_some_and(reads_a_column_of_the_table)
    };
    let root = match body.root() {
        Root::Call(root) if is_a_selection(root) => {
            // An `exclude` after the element reads the column that the element is read from.
            !is_the_element_of_a_body(root) || !leading_excludes(body.methods()).is_empty()
        }
        Root::Call(root) => reads(root),
        Root::Input(_) | Root::Hole => false,
    };
    root || body.methods().iter().any(reads)
}

/// Whether Polars can name what `expression`, of the body of a list, gives: it holds a column, a
/// literal or an `alias`, apart from the element alone.
pub(super) fn is_named_in_a_body(expression: &Expression) -> bool {
    let names = |call: &Call| operands(call).into_iter().any(is_named_in_a_body);
    let root = match expression.root() {
        Root::Call(root) if is_the_element_of_a_body(root) => false,
        Root::Call(root) => operands(root).is_empty() && body_of(root).is_none() || names(root),
        Root::Input(_) | Root::Hole => true,
    };
    root || expression.methods().iter().any(|method| {
        matches!(method.entry_id(), "Expr.alias")
            // The keys of a window name nothing of what it gives.
            || method.entry_id() != "Expr.over" && names(method)
    })
}
