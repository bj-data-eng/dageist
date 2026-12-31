//! What the items of `struct.eval` and `struct.with_fields` may hold, which the walk reads of the
//! structure of an item alone. Five rules need it, and each names a class of items or calls whose
//! outcome the source of Polars 2.2.0 decides.
//!
//! # An item that reads the rows
//!
//! Polars evaluates each item on the table around the call, and `field` alone reads the struct
//! (`polars-expr/src/expressions/field.rs`). A column, `element()`, `len()` and a window so give
//! the rows of the table, the elements or the group, whatever the window is of, and the call then
//! puts them beside the values of the struct: the in-memory engine takes an item as long as the
//! struct or of one value (`structeval.rs`, `evaluate_impl`), and the streaming engine broadcasts a
//! struct of one value to the rows. Where the struct may not have one value for each row, the
//! engines refuse the item or give values that differ. So an item of such a struct [reads no
//! row](reads_the_rows).
//!
//! # An item beside a literal struct in a group or a window
//!
//! `StructEvalExpr::evaluate_on_groups_impl` takes the items together by the state of each. Where
//! the struct is a literal, an item whose state is that of no literal and of no aggregation reaches
//! `apply_elementwise`, which asserts `aggregated == self.is_scalar()` and panics, and the engines
//! differ on an aggregated item. A field of a literal struct is a literal, and an elementwise call
//! whose inputs are literals gives one (`apply.rs`, the path for literals alone). Each other call
//! can give another state: `gather` of a field does. So each item there [stays a
//! literal](stays_a_literal): it is made of fields, literals and the calls of [`LITERAL_CALLS`].
//! The walk takes each value that is one value and reads no column for a literal. This is stricter
//! than Polars, which holds `field("i").first()` and `element().first()` as aggregated values.
//!
//! # A struct body over no group
//!
//! In a group, Polars takes the struct and the items group by group where one of them is one value
//! for each group and another one is several, and, in `rolling` and the time groupings, where the
//! groups overlap and one of them is aggregated as a list beside one that is not
//! (`evaluate_on_groups_impl`, the two calls of `apply_group_aware`). That function collects what
//! each group gives without a dtype, so over no group the call gives `Null` values in place of the
//! planned `Struct`. A window that no group stands around returns before it evaluates an empty
//! table (`window.rs`, `evaluate_impl`), and a window inside a group does not
//! (`evaluate_on_groups_impl`). The windows of an `Expr.rolling` can each be empty on a table
//! with rows (`rolling.rs`), and a window or an `Expr.rolling` in it then has no group, in a
//! window of the table too. A body of a list or an array is not evaluated for a column of no
//! rows, so it has at least one group (`eval.rs`). A window in such a body has no group where
//! each list is empty, so it loses the dtype there.
//!
//! Polars [holds](values_held) a struct as one value for each group where it is an aggregation, or
//! a field of such a struct, followed only by binary operators, casts, output names, tests of
//! nulls, negations, `struct.field` and struct bodies. Each other call can give a list of each
//! group, even of one value: `head` and `slice` do (`slice.rs`), and so do `filter`, `explode` and
//! `repeat_by`. So, in a group, the items beside a struct that Polars does not hold so, and that
//! is no literal, are not one value for each group. In `rolling`, a time grouping and
//! `Expr.rolling`, such a struct and each item are also [made row by row](is_made_row_by_row):
//! of columns, fields, elements, literals, `polars.struct`, binary operators but `pow`, casts,
//! output names, tests of nulls, negations and the calls of structs. This is stricter than Polars,
//! which keeps the dtype for other elementwise calls, such as `abs`, `str.to_uppercase` and a
//! condition: the catalogue says of no call that it is elementwise.
//!
//! # A field of a struct of one value
//!
//! Where a struct is one value for each group, Polars holds its field as one value for each group
//! at execution, and plans the field as no scalar (`field.rs`, `is_scalar`). Two places then read
//! the state of a value against what the plan says of it.
//!
//! - A struct body after such a value reaches the assertion of `apply_elementwise`, and panics. So
//!   in a group or a window, no struct body follows a value that [reads a field](reads_a_field) of
//!   such a struct and that Polars does not plan as a scalar.
//! - A function of several inputs that does not return a scalar (`apply.rs`,
//!   `apply_multiple_elementwise`) asserts the same in a debug build, and in the release takes a
//!   `List` that it gives for the values of the groups (`with_values_and_args`): the result then
//!   holds the elements of the lists in place of the lists, or another dtype. A literal that the
//!   function is given is one of its inputs. So in a group or a window, each item of such a struct
//!   [stays one value](stays_one_value): it is made of fields, literals, aggregations, binary
//!   operators but `pow`, casts, output names, tests of nulls, negations and the calls of structs.
//!   This is stricter than Polars, which computes many other calls of one input.
//!
//! These two rules read a struct that [may be one value](may_give_one_value) for each group, even
//! where Polars can hold it as a list: such a struct satisfies them and the dtype rule.

use dageist_engine_contract::{Call, Expression, Root, Value};

use crate::AGGREGATIONS;
use crate::constant_body::{any_call, constrains, expressions};

/// The methods that keep a literal a literal where the values they are given are literals too: each
/// is elementwise in Polars, and gives one value for each value of what it follows.
pub const LITERAL_CALLS: [&str; 32] = [
    "Expr.add",
    "Expr.alias",
    "Expr.and_",
    "Expr.cast",
    "Expr.eq",
    "Expr.eq_missing",
    "Expr.floordiv",
    "Expr.ge",
    "Expr.gt",
    "Expr.is_not_null",
    "Expr.is_null",
    "Expr.le",
    "Expr.lt",
    "Expr.mod",
    "Expr.mul",
    "Expr.name.prefix",
    "Expr.name.replace",
    "Expr.name.strip_prefix",
    "Expr.name.strip_suffix",
    "Expr.name.suffix",
    "Expr.name.to_lowercase",
    "Expr.name.to_uppercase",
    "Expr.ne",
    "Expr.ne_missing",
    "Expr.neg",
    "Expr.not_",
    "Expr.or_",
    "Expr.pow",
    "Expr.sub",
    "Expr.truediv",
    "Expr.truncdiv",
    "Expr.xor",
];

/// The roots that read the rows of the table around the call, or their number: `arg_sort_by`
/// sorts the indices of those rows, whatever it is given.
const ROOTS_OF_THE_ROWS: [&str; 10] = [
    "polars.all",
    "polars.arg_sort_by",
    "polars.col",
    "polars.element",
    "polars.exclude",
    "polars.first",
    "polars.last",
    "polars.len",
    "polars.nth",
    "polars.row_index",
];

/// The one call of [`LITERAL_CALLS`] that Polars runs as a function of two inputs, not as a binary
/// operator.
const POWER: &str = "Expr.pow";

/// Whether `call` is a binary operator, a cast, a test of nulls, a negation or an output name: the
/// [`LITERAL_CALLS`] but `pow`. Polars runs `neg` as a function of one input, which keeps the
/// state of its value as a binary operator does.
fn is_an_operator(call: &Call) -> bool {
    call.entry_id() != POWER && LITERAL_CALLS.contains(&call.entry_id())
}

/// The calls beside the [`LITERAL_CALLS`] that give a value for each value of what they follow:
/// the field of a struct and the struct bodies, whose items are judged with them.
const CALLS_OF_STRUCTS: [&str; 3] = [
    "Expr.struct.eval",
    "Expr.struct.field",
    "Expr.struct.with_fields",
];

/// Whether `item` reads, at any depth, a column, `element()`, `len()`, a window or another value
/// that the rows of the table around its call decide. `element()` and a window in a body of
/// elements that the item holds are those of its own lists.
#[must_use]
pub fn reads_the_rows(item: &Expression) -> bool {
    reads(item, false)
}

fn reads(expression: &Expression, in_a_body_of_elements: bool) -> bool {
    let root = match expression.root() {
        Root::Call(root) => {
            // `first` of names is no element: it reads the columns that it names.
            let of_the_rows = ROOTS_OF_THE_ROWS.contains(&root.entry_id())
                && !(in_a_body_of_elements
                    && crate::constant_body::is_the_element(root)
                    && !reads_one_value_of_each_named_column(root));
            of_the_rows || call_reads(root, in_a_body_of_elements)
        }
        Root::Input(_) | Root::Hole => false,
    };
    root || expression.methods().iter().any(|method| {
        // A window gives a value for each row of the table, whatever it is of.
        method.entry_id() == "Expr.over" && !in_a_body_of_elements
            || call_reads(method, in_a_body_of_elements)
    })
}

/// Whether what `call` is given reads the rows: a constraint or a name of a column, or an
/// expression that does.
fn call_reads(call: &Call, in_a_body_of_elements: bool) -> bool {
    let entry = crate::entry(call.entry_id());
    constrains(call)
        || call.arguments().iter().any(|argument| {
            let body = entry
                .and_then(|entry| entry.parameter(argument.parameter()))
                .and_then(crate::Parameter::body);
            if matches!(argument.value(), Value::Columns(_)) {
                return true;
            }
            let inside = in_a_body_of_elements || body.is_some_and(crate::Body::is_over_elements);
            let mut held = Vec::new();
            expressions(argument.value(), &mut held);
            held.into_iter().any(|expression| reads(expression, inside))
        })
}

/// Whether `item` is made of fields, literals and the [`LITERAL_CALLS`] alone, so that Polars holds
/// its value as a literal beside a literal struct. `is_a_list` says whether an input that it names
/// is a connected list, which is no literal of one value.
#[must_use]
pub fn stays_a_literal(item: &Expression, is_a_list: &dyn Fn(&str) -> bool) -> bool {
    let root = match item.root() {
        Root::Call(root) => matches!(root.entry_id(), "polars.field" | "polars.lit"),
        Root::Input(name) => !is_a_list(name),
        Root::Hole => true,
    };
    root && item.methods().iter().all(|method| {
        LITERAL_CALLS.contains(&method.entry_id())
            && method.arguments().iter().all(|argument| {
                let mut held = Vec::new();
                expressions(argument.value(), &mut held);
                held.into_iter()
                    .all(|expression| stays_a_literal(expression, is_a_list))
            })
    })
}

/// Whether the root of the expression `root` followed by `methods` is made of columns, fields,
/// elements, literals, arithmetic, comparisons, logic, casts, output names and the calls of structs
/// alone: each of its values then follows from the values of one row, so Polars aggregates no list
/// of it. `is_a_list` says whether an input that it names is a connected list.
#[must_use]
pub fn is_made_row_by_row(root: &Root, methods: &[Call], is_a_list: &dyn Fn(&str) -> bool) -> bool {
    let of_row_by_row = |call: &Call| {
        arguments_of(call).into_iter().all(|expression| {
            is_made_row_by_row(expression.root(), expression.methods(), is_a_list)
        })
    };
    let root = match root {
        Root::Call(root) => match root.entry_id() {
            "polars.col" | "polars.element" | "polars.field" | "polars.lit" => true,
            "polars.struct" => of_row_by_row(root),
            _ => false,
        },
        Root::Input(name) => !is_a_list(name),
        Root::Hole => true,
    };
    root && methods.iter().all(|method| {
        (is_an_operator(method) || CALLS_OF_STRUCTS.contains(&method.entry_id()))
            && of_row_by_row(method)
    })
}

/// Whether Polars holds `item`, an item of a struct that is one value for each group, as one value
/// for each group too, with the values that it plans: it is made of fields, literals, `len()`,
/// aggregations, arithmetic, comparisons, logic, casts, output names and the calls of structs
/// alone, at any depth. `is_a_list` says whether an input that it names is a connected list.
#[must_use]
pub fn stays_one_value(item: &Expression, is_a_list: &dyn Fn(&str) -> bool) -> bool {
    let of_one_value = |call: &Call| {
        arguments_of(call)
            .into_iter()
            .all(|expression| stays_one_value(expression, is_a_list))
    };
    let root = match item.root() {
        Root::Call(root) => {
            (matches!(root.entry_id(), "polars.field" | "polars.lit")
                || AGGREGATIONS.contains(&root.entry_id()))
                && of_one_value(root)
        }
        Root::Input(name) => !is_a_list(name),
        Root::Hole => true,
    };
    root && item.methods().iter().all(|method| {
        (AGGREGATIONS.contains(&method.entry_id())
            || is_an_operator(method)
            || CALLS_OF_STRUCTS.contains(&method.entry_id()))
            && of_one_value(method)
    })
}

/// Whether the root of the expression `root` followed by `methods` gives one value for each group
/// where the groups are of the rows, as far as its calls alone say it: an aggregation gives one, a
/// call on values of rows gives values of rows, and a call on values of groups keeps them. It
/// holds where the walk cannot tell what the expression gives, too. Polars can hold such a value as
/// a list of each group: see [`values_held`].
#[must_use]
pub fn gives_one_value_for_each_group(root: &Root, methods: &[Call]) -> bool {
    shape(root, methods) == Shape::OfGroups
}

/// Whether the calls of the root `root` and `methods` leave open that the value is one value, or
/// one for each group: it follows from no row of the table alone.
#[must_use]
pub fn may_give_one_value(root: &Root, methods: &[Call]) -> bool {
    shape(root, methods) != Shape::OfRows
}

/// What the values of an expression follow from in a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Shape {
    /// From no row.
    Literal,
    /// From the groups.
    OfGroups,
    /// From the rows. A call of values of rows and of groups gives values of rows.
    OfRows,
}

/// Whether `root` reads the first or the last value of each column that it names, or whether each
/// holds a value, which is one value and no column. `first`, `last` and `all` take their names as
/// a list, so the names stand at any depth of an argument.
pub(crate) fn reads_one_value_of_each_named_column(root: &Call) -> bool {
    fn holds_a_name(value: &Value) -> bool {
        match value {
            Value::Columns(names) => !names.is_empty(),
            Value::List(items) => items.iter().any(holds_a_name),
            _ => false,
        }
    }
    matches!(
        root.entry_id(),
        "polars.first" | "polars.last" | "polars.all"
    ) && root
        .arguments()
        .iter()
        .any(|argument| holds_a_name(argument.value()))
}

fn shape(root: &Root, methods: &[Call]) -> Shape {
    let of_arguments = |call: &Call| {
        arguments_of(call)
            .into_iter()
            .map(|expression| shape(expression.root(), expression.methods()))
            .max()
            .unwrap_or(Shape::Literal)
    };
    // A function that is not elementwise gives of literals a value for each group.
    let of_a_function = |values: Shape| values.max(Shape::OfGroups);
    let root = match root {
        Root::Call(root) if reads_one_value_of_each_named_column(root) => Shape::OfGroups,
        Root::Call(root) => match root.entry_id() {
            entry if AGGREGATIONS.contains(&entry) => Shape::OfGroups,
            "polars.lit" => Shape::Literal,
            "polars.all" | "polars.col" | "polars.element" | "polars.exclude" | "polars.field"
            | "polars.first" | "polars.last" | "polars.nth" => Shape::OfRows,
            _ => of_a_function(of_arguments(root)),
        },
        Root::Input(_) | Root::Hole => Shape::Literal,
    };
    methods.iter().fold(root, |before, method| {
        let values = before.max(of_arguments(method));
        if AGGREGATIONS.contains(&method.entry_id()) {
            Shape::OfGroups
        } else if is_an_operator(method) {
            values
        } else {
            of_a_function(values)
        }
    })
}

/// What Polars holds a value as in a group, where its source shows it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ValuesHeld {
    /// A literal.
    Literal,
    /// One value for each group, as an aggregation gives it.
    OneForEachGroup,
    /// Values of rows or a list of each group, or a form that the source does not show.
    #[default]
    NotShown,
}

impl ValuesHeld {
    /// What a binary operator gives of values held so.
    fn beside(self, other: Self) -> Self {
        match (self, other) {
            (Self::NotShown, _) | (_, Self::NotShown) => Self::NotShown,
            (Self::OneForEachGroup, _) | (_, Self::OneForEachGroup) => Self::OneForEachGroup,
            (Self::Literal, Self::Literal) => Self::Literal,
        }
    }
}

/// What Polars holds the value of the root `root` followed by `methods` as, where `field` is what
/// it holds a field there as and `is_a_list` says whether an input it names is a connected list.
///
/// An aggregation gives one value for each group (`aggregation.rs`, and `apply.rs` for a function
/// that returns a scalar). A binary operator, a cast, a name, a test of nulls, a negation,
/// `struct.field` and a struct body keep what they follow, and `polars.struct` combines what it is
/// given as an operator does. Each other call can give another state: a slice of one value for each
/// group gives a list of each (`slice.rs`), as `head`, `tail` and `limit` do.
#[must_use]
pub fn values_held(
    root: &Root,
    methods: &[Call],
    field: ValuesHeld,
    is_a_list: &dyn Fn(&str) -> bool,
) -> ValuesHeld {
    let of_arguments = |held: ValuesHeld, call: &Call| {
        arguments_of(call)
            .into_iter()
            .map(|expression| {
                values_held(expression.root(), expression.methods(), field, is_a_list)
            })
            .fold(held, ValuesHeld::beside)
    };
    let root = match root {
        Root::Call(root) if reads_one_value_of_each_named_column(root) => {
            ValuesHeld::OneForEachGroup
        }
        Root::Call(root) => match root.entry_id() {
            entry if AGGREGATIONS.contains(&entry) => ValuesHeld::OneForEachGroup,
            "polars.lit" => ValuesHeld::Literal,
            "polars.field" => field,
            "polars.struct" => of_arguments(ValuesHeld::Literal, root),
            _ => ValuesHeld::NotShown,
        },
        Root::Input(name) if !is_a_list(name) => ValuesHeld::Literal,
        Root::Input(_) | Root::Hole => ValuesHeld::NotShown,
    };
    methods.iter().fold(root, |before, method| {
        if AGGREGATIONS.contains(&method.entry_id()) {
            ValuesHeld::OneForEachGroup
        } else if is_an_operator(method) {
            of_arguments(before, method)
        } else if CALLS_OF_STRUCTS.contains(&method.entry_id()) {
            before
        } else {
            ValuesHeld::NotShown
        }
    })
}

/// Whether the root of the expression `root` followed by `methods` reads a field, at any depth.
#[must_use]
pub fn reads_a_field(root: &Root, methods: &[Call]) -> bool {
    let is_a_field = |call: &Call| call.entry_id() == "polars.field";
    let holds = |call: &Call| {
        is_a_field(call)
            || arguments_of(call)
                .into_iter()
                .any(|expression| any_call(expression, &|call, _| is_a_field(call)))
    };
    matches!(root, Root::Call(root) if holds(root)) || methods.iter().any(holds)
}

/// The expressions that `call` is given, at any depth of its arguments.
fn arguments_of(call: &Call) -> Vec<&Expression> {
    let mut held = Vec::new();
    for argument in call.arguments() {
        expressions(argument.value(), &mut held);
    }
    held
}

/// The items of `call`, a `struct.eval` or a `struct.with_fields`, each with the place where it is
/// written: the parameter and its index, among `exprs` or among the entries of `named_exprs`.
#[must_use]
pub fn struct_items(call: &Call) -> Vec<(&'static str, usize, &Expression)> {
    let mut items = Vec::new();
    match call.argument("exprs") {
        Some(Value::List(given)) => {
            items.extend(
                given
                    .iter()
                    .enumerate()
                    .filter_map(|(at, value)| match value {
                        Value::Expression(item) => Some(("exprs", at, item)),
                        _ => None,
                    }),
            );
        }
        Some(Value::Expression(item)) => items.push(("exprs", 0, item)),
        _ => {}
    }
    if let Some(Value::Pairs(pairs)) = call.argument("named_exprs") {
        items.extend(
            pairs
                .iter()
                .enumerate()
                .filter_map(|(at, (_, value))| match value {
                    Value::Expression(item) => Some(("named_exprs", at, item)),
                    _ => None,
                }),
        );
    }
    items
}
