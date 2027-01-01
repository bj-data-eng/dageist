//! The axes the catalogue and the tables of allowed combinations give, so that no grid lists a
//! method, a parameter or a call by hand: what a grid leaves out of one is named on the axis, with
//! why. Beside them are the axes of a step on a table that several grid files cross: Polars'
//! engines, the rows of the table and the Booleans given for each key.

use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_catalog::{Applies, EXPR_ROLLING, Entry, Kind, Parameter, Role, ValueType};
use dageist_editor::allowed::{self, After, Chosen, InsertionPoint};
use dageist_engine_contract::DocumentDtype;
use dageist_fuzz::grid::{Choices, Scale};
use dageist_polars::polars_types::from_polars_dtype;
use polars::prelude::{DataFrame, Engine, Series};
use serde_json::{Value, json};

use crate::doc;
use crate::lists::Listed;
use crate::literals::{Literal, Written};
use crate::with_questions;
use crate::world::Column;

/// Every entry of the catalogue that applies as `applies`, labelled by its identifier.
#[must_use]
pub fn entries(name: &'static str, applies: Applies) -> Choices<&'static Entry> {
    Choices::of(
        name,
        dageist_catalog::entries()
            .iter()
            .filter(|entry| entry.applies() == applies)
            .map(|entry| (entry.id().as_str(), entry)),
    )
}

/// A parameter of an entry.
#[derive(Debug, Clone, Copy)]
pub struct Param {
    pub entry: &'static Entry,
    pub parameter: &'static Parameter,
}

impl Param {
    /// The label of the parameter: `Expr.add(other)`.
    #[must_use]
    pub fn label(&self) -> String {
        format!("{}({})", self.entry.id().as_str(), self.parameter.name())
    }

    #[must_use]
    pub fn method(&self) -> &'static str {
        self.entry.id().as_str()
    }

    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.parameter.name()
    }

    #[must_use]
    pub const fn role(&self) -> Role {
        self.parameter.role()
    }
}

/// Every parameter of a method of an expression that holds an expression, as an axis named
/// `name`.
#[must_use]
pub fn expression_parameters(name: &'static str) -> Choices<Param> {
    let mut axis = Choices::new(name);
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Expression)
    {
        for parameter in entry.parameters() {
            if matches!(parameter.kind(), Kind::Expression(_)) {
                let param = Param { entry, parameter };
                axis = axis.with(param.label(), param);
            }
        }
    }
    axis.keep_unless(|_, param| {
        param.parameter.body().map(|_| {
            "its expression is a body, which is no operand: `list_bodies.rs` crosses its forms"
                .to_owned()
        })
    })
}

/// The parameters of a method of an expression that the walk reads a literal of by the role it
/// stands in, which is every expression parameter whose role is not plain: what a numeric value is
/// added to, divided by, raised to, a logarithm is taken to, a bound it is clipped to, a share, a
/// count or a length, a value that fills, the values a replacement lists; and the other expression
/// parameters of the same methods, which are operands beside the literal, as the new values and the
/// default of a strict replacement are. The rest are left out, each with why.
#[must_use]
pub fn literal_parameters(name: &'static str) -> Choices<Param> {
    let reads = |entry: &Entry| {
        entry.parameters().iter().any(|parameter| {
            matches!(parameter.kind(), Kind::Expression(_)) && parameter.role() != Role::Plain
        })
    };
    expression_parameters(name).keep_unless(|_, param| {
        if takes_only_nested(param.entry) {
            return Some(
                "its receiver is a list or an array, which the columns these grids cross are not: \
                 `lists.rs` crosses the literals each of these methods reads, \
                 as the framework's axes of the values and the dtypes give them"
                    .to_owned(),
            );
        }
        (!reads(param.entry))
            .then(|| "its method reads no literal by the role of a parameter".to_owned())
    })
}

/// Every expression parameter of a method of the `list` and `arr` namespaces, as an axis named
/// `name`: what [`literal_parameters`] leaves out, which the grids of the literals that are the
/// receiver of such a method cross.
#[must_use]
pub fn nested_expression_parameters(name: &'static str) -> Choices<Param> {
    expression_parameters(name).keep_unless(|_, param| {
        (!takes_only_nested(param.entry)).then(|| {
            "its receiver is a column of any class, which the grids of the literals by their \
             role cross"
                .to_owned()
        })
    })
}

/// Whether the method is given a list or an array and no other dtype, as the methods of the `list`
/// and `arr` namespaces are.
#[must_use]
pub fn takes_only_nested(entry: &Entry) -> bool {
    use dageist_catalog::Dtypes;
    !entry.accepts().is_empty()
        && entry
            .accepts()
            .iter()
            .all(|dtypes| matches!(dtypes, Dtypes::List | Dtypes::Array))
}

/// The dtype group of a class a quick run keeps one of: [`dtype_group_of_class`], with each
/// temporal class a group of its own, since a `Date`, a `Time`, a naive `Datetime`, a
/// time-zone-aware `Datetime` and a `Duration` are not one family to Polars.
#[must_use]
pub fn dtype_group_of_run(class: Representative) -> &'static str {
    use Representative as R;
    match class {
        R::Date => "Date",
        R::Time => "Time",
        R::Datetime => "naive Datetime",
        R::DatetimeZoned => "time-zone-aware Datetime",
        R::Duration => "Duration",
        other => dtype_group_of_class(other),
    }
}

/// The dtype group of a class: signed and unsigned integers, floats, Booleans, strings, binaries,
/// temporal dtypes and the rest, `Date`, `Time` and `Duration` among the temporal dtypes.
#[must_use]
pub fn dtype_group_of_class(class: Representative) -> &'static str {
    use Representative as R;
    match class {
        R::Int8 | R::Int16 | R::Int32 | R::Int64 | R::Int128 => "signed integer",
        R::UInt8 | R::UInt16 | R::UInt32 | R::UInt64 | R::UInt128 => "unsigned integer",
        R::Float16 | R::Float32 | R::Float64 => "float",
        R::Boolean => "Boolean",
        R::String => "string",
        R::Binary => "binary",
        R::Categorical | R::Enum => "categorical",
        R::Date | R::Datetime | R::DatetimeZoned | R::Time | R::Duration => "temporal",
        R::Decimal => "decimal",
        R::Null => "null",
        R::Struct | R::List(_) | R::Array(_) => "nested",
    }
}

/// What the needed parameter `param` of `entry` is given where a grid does not vary it, so that the
/// one a grid varies is the only one that differs from cell to cell: what [`of_the_method`] gives
/// where the method takes a form of its own, else for an expression, a literal of the dtype
/// of the column it follows; for a typed value, one of its type; the first word of a choice; a
/// Boolean set to `true`; the column's own dtype. A list is a list of one.
///
/// # Errors
///
/// The words of why, for a parameter of a kind no grid gives a value of: a path, a table, pairs.
pub fn filler(entry: &Entry, param: &Parameter, column: Option<&Column>) -> Result<Value, String> {
    if let Some(value) = of_the_method(entry, param, column) {
        return Ok(value);
    }
    // A body is given the elements as they are, the predicate of `list.filter`, which is a
    // `Boolean`, a test that each dtype takes, and the body of `cumulative_eval`, which is a
    // scalar, the last value of the prefix.
    if param
        .body()
        .is_some_and(dageist_catalog::Body::is_over_elements)
    {
        let of_each_element =
            |name: &str| doc::then(doc::element(), [doc::call(name, serde_json::json!({}))]);
        return Ok(match param.body_gives() {
            dageist_catalog::BodyGives::Filtered => of_each_element("Expr.is_not_null"),
            dageist_catalog::BodyGives::ValuePerPrefix => of_each_element("Expr.last"),
            _ => doc::element(),
        });
    }
    let one = match param.kind() {
        Kind::Expression(_) => {
            // A count, or the offset a string is sliced from, is an integer whatever the column is.
            if param.role().is_a_count() || param.name() == "offset" {
                Written::Integer(0).expression(None)
            } else if param.role() == Role::Share {
                Written::Float(0.5).expression(None)
            } else {
                companion(column).expression(None)
            }
        }
        Kind::Value(ValueType::Integer) => doc::integer(1),
        Kind::Value(ValueType::Float) => doc::float(0.5),
        Kind::Value(ValueType::String | ValueType::Any | ValueType::AnyOrList) => doc::string("a"),
        Kind::Value(ValueType::Date) => doc::string("2020-01-01"),
        Kind::Choice(words) => doc::choice(words.first().ok_or("a choice of no word")?),
        Kind::Boolean => doc::boolean(true),
        Kind::Pattern => doc::pattern("a"),
        Kind::Duration => serde_json::json!({ "duration": "1d" }),
        Kind::TimeZone => serde_json::json!({ "time_zone": "UTC" }),
        Kind::Dtype => match column {
            Some(column) => doc::dtype(
                &DocumentDtype::new(from_polars_dtype(&column.dtype), crate::asked_policy())
                    .map_err(|error| error.to_string())?
                    .to_string(),
            ),
            None => doc::dtype("Int64"),
        },
        Kind::Column => doc::columns(&[column.map_or("n", |column| column.name.as_str())]),
        Kind::Field => serde_json::json!({ "field": "x" }),
        Kind::Table | Kind::Path | Kind::Pairs(..) | Kind::ColumnDtypes | Kind::Held(_) => {
            return Err(format!(
                "{} is of a kind no grid gives a value of",
                param.name()
            ));
        }
    };
    Ok(match param.shape() {
        dageist_catalog::Shape::Many => doc::many(vec![one]),
        dageist_catalog::Shape::One | dageist_catalog::Shape::PerItem(_) => one,
    })
}

/// Whether `param` of `entry` is a list of strings that a `str` method matches many of at once: the
/// patterns, and what `replace_many` replaces them by, which are one list for the whole column and
/// not a string for each row.
fn takes_a_list_of_strings(entry: &Entry, param: &Parameter) -> bool {
    matches!(
        (entry.id().as_str(), param.name()),
        (
            "Expr.str.contains_any"
                | "Expr.str.extract_many"
                | "Expr.str.find_many"
                | "Expr.bin.find_many"
                | "Expr.str.replace_many",
            "patterns"
        ) | ("Expr.str.replace_many", "replace_with")
    )
}

/// The index column of the world that a call of `Expr.rolling` is given where a grid does not
/// vary it: the helper `m`, integers all different, sorted and with no null.
pub const ROLLING_INDEX: &str = "m";

/// The categories of the `Enum` that `cat.to` is given. A value is taken as the code of a
/// category, and the numbers of the world's columns and helpers are all below 6. A `Categorical`
/// stands for no such set: which of its codes is a category depends on what the process holds.
const CODES: &str = "Enum(categories=['0', '1', '2', '3', '4', '5'])";

/// What the needed parameter `param` of `entry` is given where the method takes a form that the
/// common value of the parameter's kind is not, and `None` for every other parameter:
///
/// - `Expr.rolling`: the sorted integer column [`ROLLING_INDEX`] as the index, whatever the
///   expression follows, and a window of two of its integers;
/// - `bin.reinterpret`: a numeric dtype of one byte;
/// - `cat.to`: an `Enum`, of the categories [`CODES`];
/// - `bin_intervals`: a list of one breakpoint, the companion literal of the column;
///   `bin_quantiles` and `bin_ranks`: a list of one fraction; `labels` of each: `False`.
fn of_the_method(entry: &Entry, param: &Parameter, column: Option<&Column>) -> Option<Value> {
    Some(match (entry.id().as_str(), param.name()) {
        (EXPR_ROLLING, _) => match param.kind() {
            Kind::Column => doc::columns(&[ROLLING_INDEX]),
            Kind::Duration => json!({ "duration": "2i" }),
            _ => return None,
        },
        ("Expr.bin.reinterpret", "dtype") => doc::dtype("UInt8"),
        ("Expr.cat.to", "dtype") => doc::dtype(CODES),
        ("Expr.bin_intervals", "intervals") => doc::many(vec![companion(column).json()]),
        ("Expr.bin_quantiles", "quantiles") | ("Expr.bin_ranks", "ranks") => {
            doc::many(vec![doc::float(0.5)])
        }
        ("Expr.bin_intervals" | "Expr.bin_quantiles" | "Expr.bin_ranks", "labels") => {
            doc::boolean(false)
        }
        _ => return None,
    })
}

/// What `entry`'s needed parameter is given, as [`filler`] gives it, except that a method of the
/// `list` and `arr` namespaces is given a literal of the column's inner dtype.
///
/// # Errors
///
/// As [`filler`].
pub fn filler_of(
    entry: &Entry,
    param: &Parameter,
    column: Option<&Column>,
) -> Result<Value, String> {
    if param.body().is_some() {
        return filler(entry, param, column);
    }
    let nested_value = takes_only_nested(entry)
        && matches!(param.kind(), Kind::Expression(_))
        && !param.role().is_a_count()
        && param.name() != "offset"
        && param.role() != Role::Share;
    if takes_a_list_of_strings(entry, param) {
        let one = Listed::of(vec![Written::String("a".to_owned())]).expression(None);
        return Ok(one);
    }
    if !nested_value {
        return filler(entry, param, column);
    }
    let one = companion_of_element(column).expression(None);
    Ok(match param.shape() {
        dageist_catalog::Shape::Many => doc::many(vec![one]),
        dageist_catalog::Shape::One | dageist_catalog::Shape::PerItem(_) => one,
    })
}

/// The arguments of `param`'s method where the parameter is given `varied`: each other expression
/// parameter of the method is given a literal of the dtype of the column, and each other needed
/// parameter what [`filler`] gives it.
///
/// # Errors
///
/// When a needed parameter is of a kind no grid gives a value of.
pub fn arguments(param: &Param, varied: &Value, column: &Column) -> Result<Value, String> {
    let mut arguments = serde_json::Map::new();
    let varied_parameter = param
        .entry
        .parameters()
        .iter()
        .find(|parameter| parameter.name() == param.name());
    let varied_in_place_of = varied_parameter.and_then(|parameter| parameter.in_place_of());
    let varied_is_an_expression =
        varied_parameter.is_some_and(|parameter| matches!(parameter.kind(), Kind::Expression(_)));
    for parameter in param.entry.parameters() {
        // An expression that Python takes in place of the varied expression, or that the varied one
        // is taken in place of, is not given beside it: a call that gives both is refused whatever
        // they are, and every cell would say so.
        if varied_is_an_expression
            && matches!(parameter.kind(), Kind::Expression(_))
            && parameter.name() != param.name()
            && (parameter.in_place_of() == Some(param.name())
                || varied_in_place_of == Some(parameter.name()))
        {
            continue;
        }
        let value = if parameter.name() == param.name() {
            match parameter.shape() {
                dageist_catalog::Shape::Many => doc::many(vec![varied.clone()]),
                dageist_catalog::Shape::One | dageist_catalog::Shape::PerItem(_) => varied.clone(),
            }
        } else if matches!(parameter.kind(), Kind::Expression(_)) || parameter.is_needed() {
            filler_of(param.entry, parameter, Some(column))?
        } else {
            continue;
        };
        arguments.insert(parameter.name().to_owned(), value);
    }
    Ok(Value::Object(arguments))
}

/// The expression of `param`'s method given `literal`: with the column first, the method following
/// the column and given the literal as the parameter; or with the literal first, the method
/// following the literal and given the column.
///
/// # Errors
///
/// When a needed parameter is of a kind no grid gives a value of, and for a string padded to a
/// length of 2^24 characters or more, which Polars does not end making within a cell's deadline.
pub fn method_given(
    param: &Param,
    literal: &Literal,
    column: &Column,
    literal_first: bool,
) -> Result<Value, String> {
    // A string padded to millions of characters for each row takes Polars longer than a cell may.
    if param.role() == Role::Length
        && param.entry.family() == dageist_catalog::Family::Strings
        && literal.written().is_at_least(f64::from(1_u32 << 24))
    {
        return Err("Polars never ends: it pads a string to the length it is given".to_owned());
    }
    Ok(if literal_first {
        doc::expression_from(
            literal.call(),
            vec![doc::call(
                param.method(),
                arguments(param, &doc::column(&column.name), column)?,
            )],
        )
    } else {
        doc::column_then(
            &column.name,
            vec![doc::call(
                param.method(),
                arguments(param, &literal.expression(), column)?,
            )],
        )
    })
}

/// A literal of the dtype of the values of `column`: a Boolean for Booleans, a numeric string for
/// strings, for `Binary`, which a document writes no literal of, and for `Categorical` and `Enum`,
/// a float for floats, and an integer for the rest.
#[must_use]
pub fn companion(column: Option<&Column>) -> Written {
    use polars::prelude::DataType;
    match column.map(|column| &column.dtype) {
        Some(DataType::Boolean) => Written::Boolean(true),
        Some(
            DataType::String | DataType::Binary | DataType::Categorical(..) | DataType::Enum(..),
        ) => Written::String("1".to_owned()),
        Some(DataType::Float16 | DataType::Float32 | DataType::Float64) => Written::Float(1.0),
        _ => Written::Integer(1),
    }
}

/// A literal of the inner dtype of a list or an array, an operand for a method of the `list` and
/// `arr` namespaces: the string a list of strings is joined with, the Boolean a list of
/// Booleans is asked for.
#[must_use]
pub fn companion_of_element(column: Option<&Column>) -> Written {
    use polars::prelude::DataType;
    let mut dtype = column.map(|column| &column.dtype);
    while let Some(DataType::List(inner) | DataType::Array(inner, _)) = dtype {
        dtype = Some(&**inner);
    }
    let held = dtype.map(|dtype| Column {
        dtype: dtype.clone(),
        ..column.expect("a column").clone()
    });
    companion(held.as_ref())
}

/// The two orders of a literal operand and a column operand: the column first, the method following
/// it and given the literal; or the literal first, the method following it and given the column.
#[must_use]
pub fn orders(name: &'static str) -> Choices<bool> {
    Choices::of(
        name,
        [("the column first", false), ("the literal first", true)],
    )
}

/// What the tables say a call does with the values of a class it follows, in a select.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Effect {
    /// It gives back the dtype it follows, and as many values.
    Keeps,
    /// It gives back the dtype it follows, and a scalar.
    Aggregates,
    /// It gives another dtype, and as many values.
    Changes,
    /// It gives another dtype, and a scalar.
    ChangesToOne,
    /// It gives another number of values than one or as many.
    Counts,
    /// The tables refuse it.
    Refused,
    /// The tables cannot tell what it gives.
    NotKnown,
}

/// The class the tables say `entry` gives after a column of `class` in a select, where they allow
/// it and know it.
#[must_use]
pub fn gives_after(entry: &'static Entry, class: Representative) -> Option<Representative> {
    let insertion_point = InsertionPoint::new(
        Context::step(Outer::Select),
        After::Value {
            dtype: class,
            result_length: ResultLength::FrameLength,
        },
    );
    match with_questions(|questions| {
        allowed::offer(entry, &insertion_point, &Chosen::default(), questions)
    })
    .expect("the in-process offer")
    {
        allowed::Verdict::Allowed(allowance) => allowance
            .result()
            .and_then(dageist_catalog::allowed::ResultDtype::class),
        allowed::Verdict::Refused(_) => None,
    }
}

/// The family of `entry` and what the tables say it does after a column of each measured class:
/// two calls of one family that the tables measured alike stand for each other in a quick run.
#[must_use]
pub fn behaviour(entry: &'static Entry) -> String {
    let effects: Vec<Effect> = Representative::MEASURED
        .iter()
        .map(|class| effect(entry, *class))
        .collect();
    format!("{:?} {effects:?}", entry.family())
}

/// Thins a composed axis in a quick run to one call of each behaviour within each form.
/// Choices that do not stand for a call keep their own labels.
#[must_use]
pub fn calls_of_run<V, F: Ord>(
    choices: Choices<V>,
    call_in: impl Fn(&V) -> Option<(F, &'static Entry)>,
) -> Choices<V> {
    choices.one_of_each(
        Scale::of_run(),
        "call family and table behaviour within each form",
        |label, value| match call_in(value) {
            Some((form, entry)) => Ok((form, behaviour(entry))),
            None => Err(label.to_owned()),
        },
    )
}

/// What the tables say `entry`, given what [`filler`] gives its needed parameters, does after a
/// column of `class` in a select.
#[must_use]
pub fn effect(entry: &'static Entry, class: Representative) -> Effect {
    let insertion_point = InsertionPoint::new(
        Context::step(Outer::Select),
        After::Value {
            dtype: class,
            result_length: ResultLength::FrameLength,
        },
    );
    match with_questions(|questions| {
        allowed::offer(entry, &insertion_point, &Chosen::default(), questions)
    })
    .expect("the in-process offer")
    {
        allowed::Verdict::Allowed(allowance) => {
            let given = allowance
                .result()
                .and_then(dageist_catalog::allowed::ResultDtype::class);
            match (given, allowance.result_length()) {
                (None, _) => Effect::NotKnown,
                (Some(given), ResultLength::FrameLength) if given == class => Effect::Keeps,
                (Some(given), ResultLength::Scalar) if given == class => Effect::Aggregates,
                (Some(_), ResultLength::FrameLength) => Effect::Changes,
                (Some(_), ResultLength::Scalar) => Effect::ChangesToOne,
                (Some(_), ResultLength::Counted) => Effect::Counts,
            }
        }
        allowed::Verdict::Refused(_) => Effect::Refused,
    }
}

/// The methods of an expression, which an expression may follow a value with, each with what the
/// tables say it does after `class`, as an axis named `name`. A method that needs a parameter of a
/// kind [`filler`] gives no value of is left out.
#[must_use]
pub fn calls_on(name: &'static str, class: Representative) -> Choices<(&'static Entry, Effect)> {
    entries(name, Applies::Expression)
        .keep_unless(|_, entry| call_of(entry, None).err())
        .map(|entry| (entry, effect(entry, class)))
}

/// The call of `entry`, each needed parameter given what [`filler`] gives it beside `column`.
///
/// # Errors
///
/// When a needed parameter is of a kind no grid gives a value of.
pub fn call_of(entry: &'static Entry, column: Option<&Column>) -> Result<Value, String> {
    let mut arguments = serde_json::Map::new();
    for parameter in entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.is_needed())
    {
        arguments.insert(
            parameter.name().to_owned(),
            filler_of(entry, parameter, column)?,
        );
    }
    Ok(doc::call(entry.id().as_str(), Value::Object(arguments)))
}

/// The calls of [`calls_on`] whose effect after each of `classes` is `wanted`, as an axis named
/// `name`, with each that does otherwise after one of them left out with what it does.
#[must_use]
pub fn calls_that(
    name: &'static str,
    wanted: Effect,
    classes: &[Representative],
) -> Choices<&'static Entry> {
    let first = classes.first().copied().unwrap_or(Representative::Int64);
    calls_on(name, first)
        .keep_unless(|_, (entry, _)| {
            classes.iter().find_map(|class| {
                let does = effect(entry, *class);
                (does != wanted).then(|| format!("after {class} the tables say it {does:?}"))
            })
        })
        .map(|(entry, _)| entry)
}

/// What the tables say a call given no arguments does with a numeric value of each of a few
/// classes, as a grid of a numeric literal without an explicit dtype crosses the calls by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Does {
    /// It gives back the class it follows, for each of them, and as many values: a call through
    /// which Polars may keep a numeric literal without an explicit dtype.
    Keeps,
    /// It gives back the class it follows, for each of them, and a scalar.
    Aggregates,
    /// It gives back the class it follows for some of them and another numeric dtype for the rest,
    /// and as many values, as a logarithm turns integers into floats.
    KeepsSome,
    /// It gives another numeric dtype for each of them.
    Changes,
}

/// Whether `class` is a signed integer or a float, which a call that keeps the class it follows can
/// follow in turn.
const fn is_signed_numeric(class: Representative) -> bool {
    matches!(
        class,
        Representative::Int8
            | Representative::Int16
            | Representative::Int32
            | Representative::Int64
            | Representative::Int128
            | Representative::Float16
            | Representative::Float32
            | Representative::Float64
    )
}

/// What the tables say `entry`, given no arguments, does after each of `classes` in a select, or
/// why it is none of the four: a class refuses it, or it gives a dtype that is not a signed numeric
/// dtype.
///
/// # Errors
///
/// The words of why the call does none of the four.
pub fn does(entry: &'static Entry, classes: &[Representative]) -> Result<Does, String> {
    let mut seen = Vec::with_capacity(classes.len());
    for class in classes {
        let insertion_point = InsertionPoint::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: *class,
                result_length: ResultLength::FrameLength,
            },
        );
        match with_questions(|questions| {
            allowed::offer(entry, &insertion_point, &Chosen::default(), questions)
        })
        .expect("the in-process offer")
        {
            allowed::Verdict::Allowed(allowance) => {
                let given = allowance
                    .result()
                    .and_then(dageist_catalog::allowed::ResultDtype::class);
                seen.push((
                    given == Some(*class),
                    allowance.result_length() == ResultLength::Scalar,
                    given.is_some_and(is_signed_numeric),
                ));
            }
            allowed::Verdict::Refused(_) => {
                return Err(format!("the tables refuse it after {class}"));
            }
        }
    }
    let one = seen.iter().all(|(_, one, _)| *one);
    let keeps = seen.iter().all(|(keeps, _, _)| *keeps);
    let some = seen.iter().any(|(keeps, _, _)| *keeps);
    let numbers = seen.iter().all(|(_, _, number)| *number);
    match (keeps, some, numbers) {
        (true, _, _) if one => Ok(Does::Aggregates),
        (true, _, _) => Ok(Does::Keeps),
        (false, true, true) if !one => Ok(Does::KeepsSome),
        (_, _, true) => Ok(Does::Changes),
        _ => Err("it gives a dtype that is not a signed numeric dtype".to_owned()),
    }
}

/// The methods of an expression that need no arguments and that [`does`] says do `wanted` after
/// each of `classes`, as an axis named `name`, with every other method left out and why.
#[must_use]
pub fn calls_that_do(
    name: &'static str,
    wanted: Does,
    classes: &[Representative],
) -> Choices<&'static Entry> {
    entries(name, Applies::Expression).keep_unless(|_, entry| {
        if let Some(parameter) = entry
            .parameters()
            .iter()
            .find(|parameter| parameter.is_needed())
        {
            return Some(format!(
                "it needs {}, for which a plain call has no argument",
                parameter.name()
            ));
        }
        match does(entry, classes) {
            Ok(done) if done == wanted => None,
            Ok(done) => Some(format!("it {done:?}")),
            Err(why) => Some(why),
        }
    })
}

/// The methods of an expression that aggregate, as an axis named `name`: the catalogue's family of
/// aggregates, and every other method the tables say gives a scalar after some class they
/// measure, as the first and the last values do. The others are left out.
#[must_use]
pub fn aggregates(name: &'static str) -> Choices<&'static Entry> {
    entries(name, Applies::Expression).keep_unless(|_, entry| {
        let one = entry.family() == dageist_catalog::Family::Aggregate
            || Representative::MEASURED.iter().any(|class| {
                matches!(
                    effect(entry, *class),
                    Effect::Aggregates | Effect::ChangesToOne
                )
            });
        (!one).then(|| {
            "it is in a family other than the aggregates, and the tables say it gives a scalar \
                 after no class"
                .to_owned()
        })
    })
}

/// The methods of an expression that give as many values as they follow, or a count the data
/// decide, after `class`, as an axis named `name`. The others are left out with what they do.
#[must_use]
pub fn not_aggregating(name: &'static str, class: Representative) -> Choices<&'static Entry> {
    calls_on(name, class)
        .keep_unless(|_, (_, effect)| {
            (!matches!(effect, Effect::Keeps | Effect::Changes | Effect::Counts))
                .then(|| format!("after {class} the tables say it {effect:?}"))
        })
        .map(|(entry, _)| entry)
}

/// The values a parameter is given where a grid crosses its options: a Boolean set each way, every
/// word of a choice, integers and floats at every edge, of which a quick run keeps one in four, and
/// a name that is new and one a column of the world has. A parameter of another kind has none.
#[must_use]
fn option_values(parameter: &Parameter) -> Vec<(String, Value, Option<usize>)> {
    let edges = |values: Choices<Written>, write: fn(&Written) -> Value| {
        values
            .iter()
            .enumerate()
            .map(|(index, (label, written))| (label.to_owned(), write(written), Some(index / 4)))
            .collect()
    };
    let fixed = match parameter.kind() {
        Kind::Boolean => vec![
            ("true".to_owned(), doc::boolean(true)),
            ("false".to_owned(), doc::boolean(false)),
        ],
        Kind::Choice(words) => words
            .iter()
            .map(|word| ((*word).to_owned(), doc::choice(word)))
            .collect(),
        Kind::Value(ValueType::Integer) => {
            return edges(crate::literals::edge_integers(), Written::json);
        }
        Kind::Value(ValueType::Float) => {
            return edges(crate::literals::edge_floats(), Written::json);
        }
        Kind::Expression(_) if parameter.role() == Role::Share => {
            return edges(crate::literals::edge_floats(), |written| {
                written.expression(None)
            });
        }
        Kind::Value(ValueType::String | ValueType::Any | ValueType::AnyOrList) => vec![
            ("a new name".to_owned(), doc::string("rows")),
            ("the name of a column".to_owned(), doc::string("n")),
        ],
        _ => Vec::new(),
    };
    fixed
        .into_iter()
        .map(|(label, value)| (label, value, None))
        .collect()
}

/// One setting of a call's arguments.
#[derive(Debug)]
pub struct Setting {
    pub label: String,
    pub arguments: Value,
    /// The parameter and consecutive group of four numeric edge values, when applicable.
    pub edge_group: Option<(&'static str, usize)>,
}

/// Every setting of the options of `entry`: its needed parameters given what [`filler`] gives
/// them, and each other parameter left to its default or given each of its option values, one
/// parameter at a time. Labelled by the options given.
///
/// # Errors
///
/// When a needed parameter is of a kind no grid gives a value of.
pub fn settings(entry: &'static Entry, column: Option<&Column>) -> Result<Vec<Setting>, String> {
    let mut base = serde_json::Map::new();
    for parameter in entry
        .parameters()
        .iter()
        .filter(|parameter| parameter.is_needed())
    {
        let value = filler(entry, parameter, column)?;
        base.insert(parameter.name().to_owned(), value);
    }
    let mut settings = vec![Setting {
        label: "defaults".to_owned(),
        arguments: Value::Object(base.clone()),
        edge_group: None,
    }];
    for parameter in entry.parameters() {
        for (label, value, edge_group) in option_values(parameter) {
            let mut given = base.clone();
            given.insert(parameter.name().to_owned(), value);
            settings.push(Setting {
                label: format!("{} {label}", parameter.name()),
                arguments: Value::Object(given),
                edge_group: edge_group.map(|group| (parameter.name(), group)),
            });
        }
    }
    Ok(settings)
}

/// The class a method is first said to accept, which a grid gives it a receiver of: the class that
/// stands for the first group of dtypes [`Entry::accepts`] lists, an `Int64` for any numeric dtype
/// or any dtype.
#[must_use]
pub fn accepted_class(entry: &Entry) -> Representative {
    use dageist_catalog::Dtypes;
    use dageist_catalog::allowed::Inner;
    match entry.accepts().first() {
        Some(Dtypes::Temporal | Dtypes::Date) => Representative::Date,
        Some(Dtypes::Datetime) => Representative::Datetime,
        Some(Dtypes::Time) => Representative::Time,
        Some(Dtypes::Duration) => Representative::Duration,
        Some(Dtypes::String) => Representative::String,
        Some(Dtypes::Binary) => Representative::Binary,
        Some(Dtypes::Categorical) => Representative::Categorical,
        Some(Dtypes::Boolean) => Representative::Boolean,
        Some(Dtypes::List) => Representative::List(Inner::Int64),
        Some(Dtypes::Array) => Representative::Array(Inner::Int64),
        Some(Dtypes::Struct) => Representative::Struct,
        Some(Dtypes::Any | Dtypes::Numeric | Dtypes::Integer) | None => Representative::Int64,
    }
}

/// Polars' engines a step is executed by: the one Polars picks for the plan, and each of the two.
#[must_use]
pub fn engines() -> Choices<Engine> {
    Choices::of(
        "engine",
        [
            ("the one Polars picks", Engine::Auto),
            ("in memory", Engine::InMemory),
            ("streaming", Engine::Streaming),
        ],
    )
}

/// The rows of the table a cell runs on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TableRows {
    #[default]
    AsTheyAre,
    None,
    AllNull,
}

/// The rows a table of three rows with a null among them is given: as they are, none and all null.
#[must_use]
pub fn table_rows() -> Choices<TableRows> {
    Choices::of(
        "table",
        [
            ("three rows, a null among them", TableRows::AsTheyAre),
            ("no rows", TableRows::None),
            ("every column all null", TableRows::AllNull),
        ],
    )
}

/// `frame` with the rows `rows` says, of the same columns.
///
/// # Panics
///
/// Never for a frame, whose columns have one height.
#[must_use]
pub fn shaped(frame: &DataFrame, rows: TableRows) -> DataFrame {
    match rows {
        TableRows::AsTheyAre => frame.clone(),
        TableRows::None => frame.clear(),
        TableRows::AllNull => {
            let nulls: Vec<_> = frame
                .columns()
                .iter()
                .map(|held| Series::full_null(held.name().clone(), held.len(), held.dtype()).into())
                .collect();
            DataFrame::new(frame.height(), nulls).expect("columns of one height")
        }
    }
}

/// What a cell gives one Boolean parameter that takes one Boolean for each key: no value, one
/// Boolean, or a list of Booleans with their own length, which may hold an unset one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum BooleansPerKey {
    #[default]
    Omitted,
    One(bool),
    Listed(Vec<Option<bool>>),
}

impl BooleansPerKey {
    /// The argument as the document writes it, `None` where it is omitted.
    #[must_use]
    pub fn json(&self) -> Option<Value> {
        match self {
            Self::Omitted => None,
            Self::One(set) => Some(doc::boolean(*set)),
            Self::Listed(items) => Some(doc::many(
                items
                    .iter()
                    .map(|item| item.map_or_else(|| json!({ "boolean": null }), doc::boolean))
                    .collect(),
            )),
        }
    }
}

/// The settings a parameter of Booleans is crossed with, beside `keys` keys: omitted, one Boolean
/// each way, and a list of each length from zero to one more than the keys, of Booleans that
/// alternate from true and from false, with the list of the right length once more with its first
/// Boolean unset and once with its last.
///
/// # Panics
///
/// Where `keys` is zero, which leaves no list to unset a Boolean of.
#[must_use]
pub fn booleans_per_key(name: &'static str, keys: usize) -> Choices<BooleansPerKey> {
    let mut axis = Choices::new(name)
        .with("omitted", BooleansPerKey::Omitted)
        .with("one Boolean, true", BooleansPerKey::One(true))
        .with("one Boolean, false", BooleansPerKey::One(false));
    for length in 0..=keys + 1 {
        for root in [true, false] {
            let items: Vec<Option<bool>> =
                (0..length).map(|at| Some((at % 2 == 0) == root)).collect();
            axis = axis.with(
                format!("a list of {length} from {root}"),
                BooleansPerKey::Listed(items),
            );
        }
    }
    let mut first_unset: Vec<Option<bool>> = vec![Some(true); keys];
    first_unset[0] = None;
    let mut last_unset: Vec<Option<bool>> = vec![Some(false); keys];
    last_unset[keys - 1] = None;
    axis.with(
        format!("a list of {keys} with the first unset"),
        BooleansPerKey::Listed(first_unset),
    )
    .with(
        format!("a list of {keys} with the last unset"),
        BooleansPerKey::Listed(last_unset),
    )
}
