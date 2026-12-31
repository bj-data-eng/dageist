//! Whether the body of a call that gives one value or one `List` for each part may be one that
//! Polars evaluates once for each element of the parts instead, or gives one value of for the whole
//! column.
//!
//! Polars evaluates a body that is elementwise, a scalar and reads no column of the table once for
//! each element, as `lit(1)` is. A call that gives the value of a scalar body for each sub-list, as
//! `list.agg` does, then gives one value for each element, and in a group or a window it reads
//! memory that nothing wrote. On such a body of `arr.agg`, and of `arr.eval` with `as_list`, Polars
//! panics where an array is not null. The judge reads the structure of the body alone, so that the
//! walk, which may not know a dtype, and the engine, which builds the step, say the same.
//!
//! `cumulative_eval` evaluates its body on each prefix of the values as on a group. A body that
//! reads nothing of the prefix gives one value for the whole column, which Polars takes for the
//! whole result at `min_samples=0`, and reads past the end of a buffer for on groups. There an
//! aggregation of a constant is one value too, and the partitions of a window order no value of it,
//! so the judge takes an aggregation to vary only where the value that it follows does, and `corr`
//! and `cov` only where an operand does.
//!
//! An item of `struct.eval` or `struct.with_fields` makes no body vary, whatever it reads: Polars
//! computes what such a call gives from the struct that it follows.
//!
//! A body is not constant where a part that Polars evaluates reads the element or `len`, or
//! aggregates, or where the body reads a column. A key that only orders a value is no part of it,
//! as that of `sort_by` is. Polars rewrites some bodies to a constant, which the judge follows:
//!
//! - a selector that leaves no column takes with it each call that it stands in, up to a function
//!   that takes any number of expressions, which is left with the others;
//! - `lower_bound` and `upper_bound` are literals, and drop what they follow;
//! - a comparison of a scalar with a null literal, `eq_missing` and `ne_missing` of a scalar with a
//!   literal that some dtype does not hold, a comparison of a count that no count can fail, an
//!   `is_between` of a count and an `is_between` after a value that does not vary are literals.
//!
//! The judge knows a literal only where Polars holds it as it is written: a float with an integer
//! dtype is truncated, and an integer that its dtype does not hold, or a temporal value past the
//! range of nanoseconds, is null. A comparison of a scalar with a literal that the judge does not
//! know is taken for a literal.
//!
//! The judge reads what is written, and cannot follow each rewrite of Polars. It answers early,
//! in the walk and at the start of a build, with the place in the document. The engine's check of
//! the plan of each step, after it is built, carries the memory safety.
//!
//! # Counts
//!
//! The judge asks where a count can come from, and not through which calls it passes. Polars
//! decides the comparison of a count after it rewrites what stands between: `not_` of `not_`,
//! `sort_by` of no expression and a cast to the dtype that the value has are taken out, and the
//! sum of `is_null` becomes `null_count`. So a scalar that holds one of the [`COUNT_SOURCES`] at
//! any depth may be a count, whatever follows the source.
//!
//! - An ordered comparison, `eq` or `ne` of such a scalar with a literal is decided by the sign of
//!   the literal.
//! - `is_between` with such an operand is a literal, unless the value that it follows varies and
//!   each bound varies or is an integer literal that a count holds, from 0 to 2^32 - 1.
//!
//! Where the judge cannot tell whether a part leaves a column or varies, it takes the body for
//! constant. So it also takes some bodies that Polars evaluates for each part, such as
//! `lit(1).sort()`, a comparison of a sum with a connected value and `sum() / len()` compared
//! with 0.

use dageist_engine_contract::{Call, Dtype, Expression, Root, TimeUnit, Value};

use crate::allowed::is_a_pattern;
use crate::{AGGREGATIONS, BodyGives, Comparison, Kind, entry};

/// What an aggregation of a constant gives in a body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aggregated {
    /// One value for each part, as in a body of a list or an array.
    ForEachPart,
    /// One value for the whole column, as in a body of `cumulative_eval`.
    ForTheColumn,
}

impl Aggregated {
    /// What it gives in the body of `call`.
    fn in_a_body_of(call: &Call) -> Self {
        match entry(call.entry_id()).and_then(crate::Entry::body_parameter) {
            Some((parameter, _)) if parameter.body_gives() == BodyGives::ValuePerPrefix => {
                Self::ForTheColumn
            }
            _ => Self::ForEachPart,
        }
    }
}

/// The calls that a count can come from. Polars decides a comparison of the counts that `len` and
/// `null_count` make, and it makes `null_count` of the sum of `is_null` or `is_not_null`. It makes
/// those two of `eq_missing` and `ne_missing` with a null.
const COUNT_SOURCES: [&str; 6] = [
    "Expr.eq_missing",
    "Expr.is_not_null",
    "Expr.is_null",
    "Expr.len",
    "Expr.ne_missing",
    "Expr.null_count",
];

/// Whether `call` refuses a body that [may be constant](may_be_constant): a call that gives the
/// value of a scalar body for each sub-list or sub-array, as `list.agg` and `arr.agg` do,
/// `arr.eval` with `as_list`, and `cumulative_eval` with `min_samples=0`.
#[must_use]
pub fn refuses_a_constant_body(call: &Call) -> bool {
    let Some((parameter, _)) = entry(call.entry_id()).and_then(crate::Entry::body_parameter) else {
        return false;
    };
    match parameter.body_gives() {
        BodyGives::Aggregated => true,
        BodyGives::Arrayed => is_given_as_list(call),
        BodyGives::ValuePerPrefix => {
            matches!(call.argument("min_samples"), Some(Value::Integer(0)))
        }
        BodyGives::Listed | BodyGives::Filtered => false,
    }
}

/// Whether `call`, of `arr.eval`, is given `as_list=True`.
#[must_use]
pub fn is_given_as_list(call: &Call) -> bool {
    matches!(call.argument("as_list"), Some(Value::Boolean(Some(true))))
}

/// Whether `call` is given a body that it refuses as constant: it [refuses
/// one](refuses_a_constant_body), and its body may give one value where it is to give one for each
/// part, or one for each element where it is to give one for each part: see the [module](self).
#[must_use]
pub fn is_given_a_constant_body(call: &Call) -> bool {
    let body = entry(call.entry_id())
        .and_then(crate::Entry::body_parameter)
        .and_then(|(parameter, _)| call.argument(parameter.name()));
    refuses_a_constant_body(call)
        && matches!(body, Some(Value::Expression(body))
            if is_constant_as(body, Aggregated::in_a_body_of(call)))
}

/// Whether Polars may evaluate `body`, that of a list or an array, once for each element of the
/// parts, and not once for each part: see the [module](self).
#[must_use]
pub fn may_be_constant(body: &Expression) -> bool {
    is_constant_as(body, Aggregated::ForEachPart)
}

/// Whether `body` may be constant where an aggregation of a constant gives `aggregated`.
fn is_constant_as(body: &Expression, aggregated: Aggregated) -> bool {
    may_leave_no_column(body)
        || !(reads_a_column(body, aggregated) || Seen::of(body, aggregated).varies)
}

/// What the judge sees of an expression after one of its calls.
#[derive(Clone, Copy, Default)]
struct Seen<'a> {
    /// Whether a part that Polars evaluates reads the element or `len`, or aggregates.
    varies: bool,
    /// Whether it gives one value for each element of the part, so that a comparison of it is not
    /// one of a scalar.
    per_element: bool,
    /// Whether it holds one of the [`COUNT_SOURCES`] at any depth, so that it may be a count.
    count: bool,
    /// The literal that it is, where it is no more than one and calls that rename it.
    literal: Option<Literal<'a>>,
}

/// A literal that is held as it is written: its value, and the dtype that it is given. A literal
/// that Polars may hold as another value, or as null, is none that the judge knows.
#[derive(Clone, Copy)]
struct Literal<'a> {
    value: &'a Value,
    dtype: Option<&'a Dtype>,
}

impl Literal<'_> {
    /// Whether Polars holds the value as it is written: it is given no dtype, or it is a null, or
    /// its dtype is of its kind and holds it. A temporal value is held where the instant or the
    /// length is in the range of nanoseconds, which Polars compares values in: past it, the value
    /// that Polars compares is null.
    fn is_held_as_written(self) -> bool {
        let Some(dtype) = self.dtype else {
            return true;
        };
        if self.is_null() {
            return true;
        }
        match self.value {
            Value::Integer(value) => holds_the_integer(dtype, *value),
            Value::Float(value) => {
                let largest = match dtype {
                    Dtype::Float16 => 65_504.0,
                    Dtype::Float32 => f64::from(f32::MAX),
                    Dtype::Float64 => f64::MAX,
                    _ => return false,
                };
                value.abs() <= largest
            }
            Value::String(_) => matches!(
                dtype,
                Dtype::String | Dtype::Binary | Dtype::Categorical(_) | Dtype::Enum(_)
            ),
            Value::Boolean(_) => matches!(dtype, Dtype::Boolean),
            _ => false,
        }
    }

    fn is_null(self) -> bool {
        matches!(self.value, Value::Boolean(None) | Value::None)
            || matches!(self.dtype, Some(Dtype::Null))
    }

    /// Whether every dtype that Polars compares the literal with holds its value: a null, which
    /// `eq_missing` and `ne_missing` take as a value, a Boolean, a string, and a numeric value
    /// from 0 to 127 with no fraction.
    fn is_held_by_every_dtype(self) -> bool {
        if self.is_null() {
            return true;
        }
        let numeric = |dtype: Option<&Dtype>| {
            dtype.is_none_or(|dtype| {
                matches!(
                    dtype,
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
                        | Dtype::Float32
                        | Dtype::Float64
                )
            })
        };
        match self.value {
            Value::Boolean(Some(_)) => matches!(self.dtype, None | Some(Dtype::Boolean)),
            Value::String(_) => matches!(self.dtype, None | Some(Dtype::String)),
            Value::Integer(value) => (0..=127).contains(value) && numeric(self.dtype),
            Value::Float(value) => {
                (0.0..=127.0).contains(value) && value.fract() == 0.0 && numeric(self.dtype)
            }
            _ => false,
        }
    }

    /// Whether it is an integer that a count holds, from 0 to 2^32 - 1.
    fn is_held_by_a_count(self) -> bool {
        let integer = self.dtype.is_none_or(|dtype| {
            matches!(
                dtype,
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
        });
        matches!(self.value, Value::Integer(value) if u32::try_from(*value).is_ok()) && integer
    }

    /// The literal against 0, for the comparisons of a count: `False` is 0 and `True` is above it,
    /// as Polars casts a Boolean to a count. Another value that is no number is below it, so that
    /// the comparison is taken for one that Polars may decide.
    fn sign(self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        match self.value {
            Value::Integer(value) => value.cmp(&0),
            Value::Float(value) => value.partial_cmp(&0.0).unwrap_or(Ordering::Less),
            Value::Boolean(Some(value)) => value.cmp(&false),
            _ => Ordering::Less,
        }
    }
}

/// Whether `dtype` holds the integer `value` as it is written.
fn holds_the_integer(dtype: &Dtype, value: i64) -> bool {
    let nanoseconds = |unit: &TimeUnit| match unit {
        TimeUnit::Nanoseconds => 1,
        TimeUnit::Microseconds => 1_000,
        TimeUnit::Milliseconds => 1_000_000,
    };
    let day = 86_400_000_000_000;
    match dtype {
        Dtype::Int8 => i8::try_from(value).is_ok(),
        Dtype::Int16 => i16::try_from(value).is_ok(),
        Dtype::Int32 => i32::try_from(value).is_ok(),
        Dtype::Int64 | Dtype::Int128 => true,
        Dtype::UInt8 => u8::try_from(value).is_ok(),
        Dtype::UInt16 => u16::try_from(value).is_ok(),
        Dtype::UInt32 => u32::try_from(value).is_ok(),
        Dtype::UInt64 | Dtype::UInt128 => value >= 0,
        Dtype::Float16 => value.unsigned_abs() <= 65_504,
        Dtype::Float32 | Dtype::Float64 => true,
        Dtype::Date => value.checked_mul(day).is_some(),
        Dtype::Datetime(unit, _) | Dtype::Duration(unit) => {
            value.checked_mul(nanoseconds(unit)).is_some()
        }
        // The nanoseconds since midnight.
        Dtype::Time => (0..day).contains(&value),
        _ => false,
    }
}

/// The literal that the root `call` of `polars.lit` writes, where it is held as it is written.
fn literal_of(call: &Call) -> Option<Literal<'_>> {
    let dtype = match call.argument("dtype") {
        Some(Value::Dtype(dtype)) => Some(dtype.as_dtype()),
        _ => None,
    };
    let literal = Literal {
        value: call.argument("value")?,
        dtype,
    };
    literal.is_held_as_written().then_some(literal)
}

/// The expressions that `value` holds, alone, in a list or in pairs.
pub(crate) fn expressions<'a>(value: &'a Value, found: &mut Vec<&'a Expression>) {
    match value {
        Value::Expression(expression) => found.push(expression),
        Value::List(items) => items.iter().for_each(|item| expressions(item, found)),
        Value::Pairs(pairs) => pairs.iter().for_each(|(key, entry)| {
            expressions(key, found);
            expressions(entry, found);
        }),
        _ => {}
    }
}

/// The parameters of each call that order a value by expressions. A key is no part of the value:
/// Polars takes out a key of one value as it optimizes the plan, and a `sort_by` whose keys are all
/// of one value leaves the value that it follows.
const ORDER_KEYS: [(&str, &[&str]); 4] = [
    ("Expr.bottom_k_by", &["by"]),
    ("Expr.over", &["order_by"]),
    ("Expr.sort_by", &["by", "more_by"]),
    ("Expr.top_k_by", &["by"]),
];

/// Whether `parameter` of `call` holds keys that only order a value.
fn is_an_order_key(call: &Call, parameter: &str) -> bool {
    ORDER_KEYS
        .iter()
        .any(|(entry, keys)| *entry == call.entry_id() && keys.contains(&parameter))
}

/// What the call is given for each parameter: what Polars sees of each expression, and of each
/// value written alone, which is a literal. A body is left out, as it reads the elements of its
/// own parts, and so are the keys that only order a value, and in a body of `cumulative_eval` the
/// partitions of a window.
fn given(call: &Call, aggregated: Aggregated) -> Vec<(&str, Seen<'_>)> {
    let entry = entry(call.entry_id());
    let mut found = Vec::new();
    for argument in call.arguments() {
        let parameter = entry.and_then(|entry| entry.parameter(argument.parameter()));
        if parameter.is_some_and(|parameter| {
            parameter.body().is_some() || !matches!(parameter.kind(), Kind::Expression(_))
        }) || is_an_order_key(call, argument.parameter())
            || aggregated == Aggregated::ForTheColumn
                && call.entry_id() == "Expr.over"
                && matches!(argument.parameter(), "partition_by" | "more_exprs")
        {
            continue;
        }
        match argument.value() {
            value @ (Value::Integer(_)
            | Value::Float(_)
            | Value::String(_)
            | Value::Boolean(_)
            | Value::None) => {
                let literal = Some(Literal { value, dtype: None });
                found.push((
                    argument.parameter(),
                    Seen {
                        literal,
                        ..Seen::default()
                    },
                ));
            }
            value => {
                let mut held = Vec::new();
                expressions(value, &mut held);
                found
                    .extend(held.into_iter().map(|expression| {
                        (argument.parameter(), Seen::of(expression, aggregated))
                    }));
            }
        }
    }
    found
}

/// The names of columns that `call` is given, at any depth of its lists: `first`, `last` and `all`
/// take theirs in a list, as `col` takes those after its first.
pub(crate) fn names(call: &Call) -> Vec<&str> {
    fn held<'a>(value: &'a Value, found: &mut Vec<&'a str>) {
        match value {
            Value::Columns(names) => found.extend(names.iter().map(String::as_str)),
            Value::List(items) => items.iter().for_each(|item| held(item, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for argument in call.arguments() {
        held(argument.value(), &mut found);
    }
    found
}

/// Whether the root `call` is the element of a body: `element()`, `first()`, `nth(0)` or
/// `col("")`.
pub(crate) fn is_the_element(call: &Call) -> bool {
    match call.entry_id() {
        "polars.element" => true,
        "polars.first" => names(call).is_empty(),
        "polars.nth" => matches!(
            call.argument("indices"),
            Some(Value::List(items)) if matches!(items.as_slice(), [Value::Integer(0)])
        ),
        "polars.col" => names(call) == [""],
        _ => false,
    }
}

/// Whether `call` is a method that Polars makes no node of, or one that it takes out again:
/// `and_` and `or_` of nothing, and `gather_every` of 1.
fn is_taken_out(call: &Call) -> bool {
    match call.entry_id() {
        "Expr.and_" | "Expr.or_" => match call.argument("others") {
            None => true,
            Some(Value::List(items)) => items.is_empty(),
            Some(_) => false,
        },
        "Expr.gather_every" => matches!(call.argument("n"), Some(Value::Integer(1))),
        _ => false,
    }
}

impl<'a> Seen<'a> {
    fn of(expression: &'a Expression, aggregated: Aggregated) -> Self {
        let root = match expression.root() {
            Root::Call(call) => Self::of_the_root(call, aggregated),
            // A connected value or list is a literal of the value it is given.
            Root::Input(_) => Self::default(),
            // A step with a hole is not built.
            Root::Hole => Self {
                varies: true,
                ..Self::default()
            },
        };
        expression
            .methods()
            .iter()
            .fold(root, |seen, method| seen.after(method, aggregated))
    }

    fn of_the_root(call: &'a Call, aggregated: Aggregated) -> Self {
        let element = is_the_element(call);
        // `corr` and `cov` aggregate whatever they are given.
        let aggregates_its_operands = aggregated == Aggregated::ForEachPart
            && matches!(call.entry_id(), "polars.corr" | "polars.cov");
        let varies = element
            || aggregates_its_operands
            || matches!(
                call.entry_id(),
                "polars.col" | "polars.first" | "polars.last" | "polars.len" | "polars.nth"
            )
            || given(call, aggregated).iter().any(|(_, seen)| seen.varies);
        Self {
            varies,
            per_element: element,
            count: holds_a_count_source(call),
            literal: (call.entry_id() == "polars.lit")
                .then(|| literal_of(call))
                .flatten(),
        }
    }

    fn after(self, method: &'a Call, aggregated: Aggregated) -> Self {
        let count = self.count || holds_a_count_source(method);
        Self {
            count,
            ..self.after_call(method, aggregated)
        }
    }

    /// What `method` gives of `self`, apart from whether it may be a count.
    fn after_call(self, method: &'a Call, aggregated: Aggregated) -> Self {
        let id = method.entry_id();
        if is_taken_out(method) {
            return self;
        }
        if id == "Expr.alias" || id.starts_with("Expr.name.") {
            return self;
        }
        if id == "Expr.cast" {
            return Self {
                literal: None,
                ..self
            };
        }
        if matches!(id, "Expr.lower_bound" | "Expr.upper_bound") {
            return Self::default();
        }
        if id == "Expr.struct.field" {
            return Self {
                literal: None,
                ..self
            };
        }
        let given = given(method, aggregated);
        let varies = self.varies || given.iter().any(|(_, seen)| seen.varies);
        // `implode` of a literal is folded into a literal, so it aggregates nothing.
        if AGGREGATIONS.contains(&id) {
            return Self {
                varies: self.varies
                    || aggregated == Aggregated::ForEachPart && id != "Expr.implode",
                ..Self::default()
            };
        }
        let per_element = self.per_element || given.iter().any(|(_, seen)| seen.per_element);
        let ordered = Comparison::of_entry(id);
        if ordered.is_some()
            || matches!(
                id,
                "Expr.eq_missing" | "Expr.ne_missing" | "Expr.is_between"
            )
        {
            let folded = given.iter().any(|(_, other)| match id {
                "Expr.eq_missing" | "Expr.ne_missing" => {
                    is_folded(self, *other, Literal::is_held_by_every_dtype)
                }
                "Expr.is_between" => {
                    !self.per_element && is_unknown(*other, |literal| !literal.is_null())
                }
                _ => {
                    is_folded(self, *other, |literal| !literal.is_null())
                        || ordered.is_some_and(|comparison| {
                            decides_a_count(comparison, self, *other)
                                || decides_a_count(swapped(comparison), *other, self)
                        })
                }
            });
            // The bounds of `is_between` are its operands. After a value that does not vary, a
            // bound that the value cannot reach makes Polars drop the other one with what it
            // reads.
            let may_drop_an_operand = id == "Expr.is_between"
                && (!self.varies
                    || (self.count || given.iter().any(|(_, bound)| bound.count))
                        && !given.iter().all(|(_, bound)| {
                            bound.varies || bound.literal.is_some_and(Literal::is_held_by_a_count)
                        }));
            return if folded || may_drop_an_operand {
                Self::default()
            } else {
                Self {
                    varies,
                    per_element,
                    ..Self::default()
                }
            };
        }
        let keeps_each_element = matches!(
            id,
            "Expr.add"
                | "Expr.and_"
                | "Expr.floordiv"
                | "Expr.is_not_null"
                | "Expr.is_null"
                | "Expr.mod"
                | "Expr.mul"
                | "Expr.not_"
                | "Expr.or_"
                | "Expr.pow"
                | "Expr.sub"
                | "Expr.truediv"
                | "Expr.xor"
        );
        Self {
            varies,
            per_element: keeps_each_element && per_element,
            ..Self::default()
        }
    }
}

/// Whether `seen` is no part that varies and no literal that `holds` takes, so that Polars may
/// make a literal of a comparison with it.
fn is_unknown<'a>(seen: Seen<'a>, holds: impl Fn(Literal<'a>) -> bool) -> bool {
    !seen.varies && !seen.literal.is_some_and(holds)
}

/// Whether Polars may put a literal in the place of a comparison of `first` with `second`, whose
/// other side it may be a scalar.
fn is_folded<'a>(
    first: Seen<'a>,
    second: Seen<'a>,
    holds: impl Fn(Literal<'a>) -> bool + Copy,
) -> bool {
    !first.per_element && is_unknown(second, holds)
        || !second.per_element && is_unknown(first, holds)
}

/// The comparison that the two sides swapped make.
const fn swapped(comparison: Comparison) -> Comparison {
    match comparison {
        Comparison::Greater => Comparison::Less,
        Comparison::AtLeast => Comparison::AtMost,
        Comparison::Less => Comparison::Greater,
        Comparison::AtMost => Comparison::AtLeast,
        Comparison::Equal | Comparison::NotEqual => comparison,
    }
}

/// Whether Polars decides `count comparison literal` whatever the count is, which is no negative
/// number and is one value and not one for each element.
fn decides_a_count(comparison: Comparison, count: Seen<'_>, literal: Seen<'_>) -> bool {
    let Some(literal) = literal
        .literal
        .filter(|_| count.count && !count.per_element)
    else {
        return false;
    };
    let sign = literal.sign();
    match comparison {
        Comparison::AtLeast | Comparison::Less => sign.is_le(),
        Comparison::Equal | Comparison::NotEqual | Comparison::Greater | Comparison::AtMost => {
            sign.is_lt()
        }
    }
}

/// Whether `test` holds for `call` or for a call that one of its arguments holds, a body among
/// them, at any depth.
pub(crate) fn any_call(expression: &Expression, test: &dyn Fn(&Call, bool) -> bool) -> bool {
    let holds = |call: &Call, is_the_root: bool| {
        test(call, is_the_root)
            || call.arguments().iter().any(|argument| {
                let mut held = Vec::new();
                expressions(argument.value(), &mut held);
                held.into_iter()
                    .any(|expression| any_call(expression, test))
            })
    };
    let root = match expression.root() {
        Root::Call(call) => holds(call, true),
        Root::Input(_) | Root::Hole => false,
    };
    root || expression.methods().iter().any(|call| holds(call, false))
}

/// Whether `call`, or a call that one of its arguments holds at any depth, is one of the
/// [`COUNT_SOURCES`].
fn holds_a_count_source(call: &Call) -> bool {
    let is_a_source = |call: &Call| COUNT_SOURCES.contains(&call.entry_id());
    is_a_source(call)
        || call.arguments().iter().any(|argument| {
            let mut held = Vec::new();
            expressions(argument.value(), &mut held);
            held.into_iter()
                .any(|expression| any_call(expression, &|call, _| is_a_source(call)))
        })
}

/// Whether `expression` reads a column of the table, at any depth, which keeps Polars from
/// evaluating a scalar body once for each element, whatever it rewrites the body to.
fn reads_a_column(expression: &Expression, aggregated: Aggregated) -> bool {
    let reads = |call: &Call, is_the_root: bool| {
        constrains(call)
            || is_the_root
                && !is_the_element(call)
                && matches!(
                    call.entry_id(),
                    "polars.col" | "polars.first" | "polars.last" | "polars.nth"
                )
    };
    match aggregated {
        Aggregated::ForEachPart => any_call_outside(expression, &is_an_item, &reads),
        // In a body of `cumulative_eval`, a column that only orders a value or partitions a window
        // makes nothing vary.
        Aggregated::ForTheColumn => {
            let outside = |call: &Call, parameter: &str| {
                is_an_item(call, parameter)
                    || is_an_order_key(call, parameter)
                    || call.entry_id() == "Expr.over"
                        && matches!(parameter, "partition_by" | "more_exprs")
            };
            any_call_outside(expression, &outside, &reads)
        }
    }
}

/// Whether `parameter` of `call` holds the items of a struct body. Polars computes what such a call
/// gives from the struct that it follows, and drops an item that no later call reads, so no column
/// of an item keeps a body from being constant.
fn is_an_item(call: &Call, parameter: &str) -> bool {
    entry(call.entry_id())
        .and_then(|entry| entry.parameter(parameter))
        .and_then(crate::Parameter::body)
        == Some(crate::Body::StructFields)
}

/// [`any_call`], in which the parameters of a call that `outside` names are left out.
fn any_call_outside(
    expression: &Expression,
    outside: &dyn Fn(&Call, &str) -> bool,
    test: &dyn Fn(&Call, bool) -> bool,
) -> bool {
    let holds = |call: &Call, is_the_root: bool| {
        test(call, is_the_root)
            || call.arguments().iter().any(|argument| {
                if outside(call, argument.parameter()) {
                    return false;
                }
                let mut held = Vec::new();
                expressions(argument.value(), &mut held);
                held.into_iter()
                    .any(|expression| any_call_outside(expression, outside, test))
            })
    };
    let root = match expression.root() {
        Root::Call(call) => holds(call, true),
        Root::Input(_) | Root::Hole => false,
    };
    root || expression.methods().iter().any(|call| holds(call, false))
}

/// Whether `call` is given constraints, each of which compares a column of the table.
pub(crate) fn constrains(call: &Call) -> bool {
    matches!(
        call.argument("constraints"),
        Some(Value::Pairs(pairs)) if !pairs.is_empty()
    )
}

/// Whether `expression` holds, at any depth, a selection that can leave no column: `all`,
/// `exclude`, a pattern, `nth` of no index or of an index that it may leave out, and
/// `struct.unnest` and `struct.field` of anything but one name.
fn may_leave_no_column(expression: &Expression) -> bool {
    let pattern = |name: &str| name == "*" || is_a_pattern(name);
    any_call(expression, &|call, _| match call.entry_id() {
        "Expr.exclude" | "Expr.struct.unnest" | "polars.all" | "polars.exclude" => true,
        "polars.nth" => {
            matches!(call.argument("strict"), Some(Value::Boolean(Some(false))))
                || !matches!(
                    call.argument("indices"),
                    Some(Value::List(items)) if !items.is_empty()
                )
        }
        // Several names are several columns, each of which Polars finds or refuses.
        "polars.col" => names(call).is_empty() || names(call).into_iter().any(pattern),
        "Expr.struct.field" => {
            call.argument("more_names").is_some()
                || !matches!(
                    call.argument("name"),
                    Some(Value::Field(name)) if !pattern(name)
                )
        }
        _ => names(call).into_iter().any(pattern),
    })
}

#[cfg(test)]
#[path = "constant_body/tests.rs"]
mod tests;
