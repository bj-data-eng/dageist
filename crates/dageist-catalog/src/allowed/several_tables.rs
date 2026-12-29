//! What `concat` and `union` refuse of the columns of the tables they put together.
//!
//! The walk asks these rules of the schemas of the tables, the table of the step first. A `how`
//! that no rule reads, and a step of one table, which Python gives back as it is, ask none.

use super::categories::clash_in_order;
use super::rules::string_supertype;
use super::table::dtype_name;
use dageist_engine_contract::{Dtype, Field, Rule, Schema, TimeUnit};

/// What a rule of `concat` or `union` refuses, and of which table and column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConcatRefusal {
    /// The table at fault: 0 is the table of the step, and the tables of `items` follow it.
    pub table: usize,
    /// The column at fault, where the rule is about one.
    pub column: Option<String>,
    /// The rule, and what is the matter.
    pub refused: (Rule, String),
}

/// What the rules refuse of `how`, on tables of the schemas `tables`, the table of the step first.
/// Polars refuses other schemas itself at schema resolution, such as a column of two dtypes that no
/// cast joins in `vertical`, and names that differ in `vertical_relaxed`.
#[must_use]
pub fn forbids_concat(how: &str, tables: &[&Schema]) -> Option<ConcatRefusal> {
    if tables.len() < 2 {
        return None;
    }
    match how {
        "vertical" => other_columns(tables).or_else(|| other_decimals(tables)),
        "diagonal" => other_decimals(tables),
        "vertical_relaxed" if other_columns(tables).is_none() => {
            other_categories(tables).or_else(|| uncastable(tables))
        }
        "diagonal_relaxed" => other_categories(tables).or_else(|| uncastable(tables)),
        "align" | "align_full" | "align_inner" | "align_left" | "align_right" => {
            no_common_column(tables).or_else(|| a_shared_column_that_is_no_key(tables))
        }
        _ => None,
    }
}

fn names(table: &Schema) -> impl Iterator<Item = &str> {
    table.iter().map(Field::name)
}

/// A table whose column names, or their order, are not those of the table of the step.
fn other_columns(tables: &[&Schema]) -> Option<ConcatRefusal> {
    let first = tables.first()?;
    let (table, other) = tables
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, table)| !names(table).eq(names(first)))?;
    let listed = |table: &Schema| {
        let quoted: Vec<String> = names(table).map(|name| format!("\"{name}\"")).collect();
        format!("[{}]", quoted.join(", "))
    };
    Some(ConcatRefusal {
        table,
        column: None,
        refused: (
            Rule::VerticalConcatColumnsMatch,
            format!(
                "the columns are {} in the first table and {} here",
                listed(first),
                listed(other)
            ),
        ),
    })
}

/// Tables that have no column in common, which an `align` word aligns their rows by.
fn no_common_column(tables: &[&Schema]) -> Option<ConcatRefusal> {
    let common = all_names(tables)
        .into_iter()
        .any(|name| tables.iter().all(|table| table.get(name).is_some()));
    (!common).then(|| ConcatRefusal {
        table: 0,
        column: None,
        refused: (
            Rule::AlignTakesACommonColumn,
            "no column is in every table".to_owned(),
        ),
    })
}

/// A column that two tables or more have and some table lacks: it is no key of the alignment, and
/// is refused at the second table that has it.
fn a_shared_column_that_is_no_key(tables: &[&Schema]) -> Option<ConcatRefusal> {
    all_names(tables).into_iter().find_map(|name| {
        let held: Vec<usize> = tables
            .iter()
            .enumerate()
            .filter_map(|(at, table)| table.get(name).map(|_| at))
            .collect();
        let &[_, second, ..] = held.as_slice() else {
            return None;
        };
        (held.len() < tables.len()).then(|| ConcatRefusal {
            table: second,
            column: Some(name.to_owned()),
            refused: (
                Rule::AlignSharedColumnsAreKeys,
                format!("column \"{name}\" is in some tables and not in all"),
            ),
        })
    })
}

/// Each column name of the tables once, in the order of its first appearance.
fn all_names<'a>(tables: &[&'a Schema]) -> Vec<&'a str> {
    let mut all: Vec<&str> = Vec::new();
    for table in tables {
        for name in names(table) {
            if !all.contains(&name) {
                all.push(name);
            }
        }
    }
    all
}

/// A column that is a `Decimal`, at any depth, of another precision or scale than in the first
/// table that has it. Polars casts it to that precision and scale with no error, and can round a
/// value or give a null.
fn other_decimals(tables: &[&Schema]) -> Option<ConcatRefusal> {
    all_names(tables).into_iter().find_map(|name| {
        let mut held = tables
            .iter()
            .enumerate()
            .filter_map(|(at, table)| Some((at, table.get(name)?)));
        let (_, first) = held.next()?;
        let (table, first, other) = held.find_map(|(at, dtype)| {
            decimals_that_differ(first, dtype).map(|(first, other)| (at, first, other))
        })?;
        Some(ConcatRefusal {
            table,
            column: Some(name.to_owned()),
            refused: (
                Rule::ConcatDecimalsAreOneDtype,
                format!(
                    "column \"{name}\" is `{}` in an earlier table and `{}` here",
                    dtype_name(first),
                    dtype_name(other)
                ),
            ),
        })
    })
}

/// The first two `Decimal` dtypes of other precisions or scales that stand at the same place of
/// `first` and `other`.
fn decimals_that_differ<'a>(first: &'a Dtype, other: &'a Dtype) -> Option<(&'a Dtype, &'a Dtype)> {
    match (first, other) {
        (Dtype::Decimal(..), Dtype::Decimal(..)) => (first != other).then_some((first, other)),
        (Dtype::List(one), Dtype::List(two)) | (Dtype::Array(one, _), Dtype::Array(two, _)) => {
            decimals_that_differ(one, two)
        }
        (Dtype::Struct(one), Dtype::Struct(two)) => one.iter().zip(two).find_map(|(one, two)| {
            (one.name() == two.name())
                .then(|| decimals_that_differ(one.dtype(), two.dtype()))
                .flatten()
        }),
        _ => None,
    }
}

/// A column of two tables that holds `Categorical` or `Enum` dtypes of other categories, which
/// have no supertype.
fn other_categories(tables: &[&Schema]) -> Option<ConcatRefusal> {
    all_names(tables).into_iter().find_map(|name| {
        let (places, dtypes): (Vec<usize>, Vec<&Dtype>) = tables
            .iter()
            .enumerate()
            .filter_map(|(at, table)| Some((at, table.get(name)?)))
            .unzip();
        clash_in_order(dtypes).map(|(at, refused)| ConcatRefusal {
            table: places[at],
            column: Some(name.to_owned()),
            refused,
        })
    })
}

/// A column of a table that does not cast to the supertype of the column in all the tables. Polars
/// finds that supertype first, taking the tables one after another, and then casts each table to
/// it. A table that lacks the column gives nulls of the dtype of the first table that has it, and a
/// table of no columns is left out. Where Polars finds no supertype, or the walk cannot tell it,
/// the column is left to Polars.
fn uncastable(tables: &[&Schema]) -> Option<ConcatRefusal> {
    all_names(tables).into_iter().find_map(|name| {
        let first = tables.iter().find_map(|table| table.get(name))?;
        let mut taken = tables
            .iter()
            .filter(|table| !table.is_empty())
            .map(|table| table.get(name).unwrap_or(first));
        let start = taken.next()?.clone();
        let supertype = taken.try_fold(start, |held, next| supertype(&held, next))?;
        tables.iter().enumerate().find_map(|(table, schema)| {
            let dtype = schema.get(name)?;
            (!casts(dtype, &supertype)).then(|| ConcatRefusal {
                table,
                column: Some(name.to_owned()),
                refused: (
                    Rule::ConcatCastsToTheSupertype,
                    format!(
                        "column \"{name}\" is `{}` here, and its supertype in the tables is `{}`",
                        dtype_name(dtype),
                        dtype_name(&supertype)
                    ),
                ),
            })
        })
    })
}

/// The supertype Polars finds for two dtypes, as `get_supertype` of `polars-core` does, or `None`
/// where it finds none or the walk cannot tell, as for a dtype that has no class and no rule.
#[must_use]
pub fn supertype(first: &Dtype, second: &Dtype) -> Option<Dtype> {
    // The rule that would name a refusal is not read: no supertype is Polars' to refuse.
    if let Some(found) = string_supertype(Rule::ConcatCastsToTheSupertype, first, second) {
        return found.ok();
    }
    if first == second {
        return Some(first.clone());
    }
    match (first, second) {
        (Dtype::Unclassified { .. }, _) | (_, Dtype::Unclassified { .. }) => None,
        (Dtype::Struct(one), Dtype::Struct(two)) => struct_supertype(one, two),
        (Dtype::Struct(fields), other) | (other, Dtype::Struct(fields)) if is_number(other) => {
            fields
                .iter()
                .map(|field| Some(Field::new(field.name(), supertype(field.dtype(), other)?)))
                .collect::<Option<Vec<_>>>()
                .map(Dtype::Struct)
        }
        (Dtype::String, _) | (_, Dtype::String) => Some(Dtype::String),
        (Dtype::Array(one, width), Dtype::Array(two, other_width)) if width == other_width => {
            Some(Dtype::Array(Box::new(supertype(one, two)?), *width))
        }
        (Dtype::List(one) | Dtype::Array(one, _), Dtype::List(two) | Dtype::Array(two, _)) => {
            Some(Dtype::List(Box::new(supertype(one, two)?)))
        }
        _ => scalar_supertype(first, second).or_else(|| scalar_supertype(second, first)),
    }
}

/// The supertype of two `Struct`s: field by field where the two have the same names in the same
/// order, and the union of the fields otherwise, in the order of the one with more fields.
fn struct_supertype(one: &[Field], two: &[Field]) -> Option<Dtype> {
    let (longest, shortest) = if one.len() >= two.len() {
        (one, two)
    } else {
        (two, one)
    };
    let mut fields: Vec<(&str, Dtype)> = longest
        .iter()
        .map(|field| (field.name(), field.dtype().clone()))
        .collect();
    for field in shortest {
        match fields.iter_mut().find(|(name, _)| *name == field.name()) {
            Some((_, held)) => *held = supertype(field.dtype(), held)?,
            None => fields.push((field.name(), field.dtype().clone())),
        }
    }
    Some(Dtype::Struct(
        fields
            .into_iter()
            .map(|(name, dtype)| Field::new(name, dtype))
            .collect(),
    ))
}

/// An integer's sign and bits.
const fn integer(dtype: &Dtype) -> Option<(bool, u32)> {
    Some(match dtype {
        Dtype::Int8 => (true, 8),
        Dtype::Int16 => (true, 16),
        Dtype::Int32 => (true, 32),
        Dtype::Int64 => (true, 64),
        Dtype::Int128 => (true, 128),
        Dtype::UInt8 => (false, 8),
        Dtype::UInt16 => (false, 16),
        Dtype::UInt32 => (false, 32),
        Dtype::UInt64 => (false, 64),
        Dtype::UInt128 => (false, 128),
        _ => return None,
    })
}

const fn signed(bits: u32) -> Dtype {
    match bits {
        8 => Dtype::Int8,
        16 => Dtype::Int16,
        32 => Dtype::Int32,
        64 => Dtype::Int64,
        _ => Dtype::Int128,
    }
}

const fn is_float(dtype: &Dtype) -> bool {
    matches!(dtype, Dtype::Float16 | Dtype::Float32 | Dtype::Float64)
}

/// An integer or a float.
const fn is_number(dtype: &Dtype) -> bool {
    integer(dtype).is_some() || is_float(dtype)
}

const fn coarser(first: TimeUnit, second: TimeUnit) -> TimeUnit {
    match (first, second) {
        (TimeUnit::Milliseconds, _) | (_, TimeUnit::Milliseconds) => TimeUnit::Milliseconds,
        (TimeUnit::Microseconds, _) | (_, TimeUnit::Microseconds) => TimeUnit::Microseconds,
        (TimeUnit::Nanoseconds, TimeUnit::Nanoseconds) => TimeUnit::Nanoseconds,
    }
}

/// The supertype of two scalar dtypes that differ, in this order of the two.
fn scalar_supertype(first: &Dtype, second: &Dtype) -> Option<Dtype> {
    use Dtype::{
        Boolean, Date, Datetime, Decimal, Duration, Float16, Float32, Float64, Int32, Int64, Time,
    };
    if let (Some((one_signed, one)), Some((two_signed, two))) = (integer(first), integer(second)) {
        return Some(match (one_signed, two_signed) {
            (true, true) => signed(one.max(two)),
            (false, false) if one >= two => first.clone(),
            (false, false) => second.clone(),
            // A signed integer of more bits holds the unsigned one; otherwise twice its bits do,
            // up to 128.
            (true, false) if two < one => first.clone(),
            (true, false) => signed((two * 2).min(128)),
            (false, true) => return None,
        });
    }
    Some(match (first, second) {
        (Float16, Float32) => Float32,
        (Float16 | Float32, Float64) => Float64,
        (Float16, number) if matches!(integer(number), Some((_, 8))) => Float16,
        (Float16, number) if matches!(integer(number), Some((_, 16))) => Float32,
        (Float32, number) if matches!(integer(number), Some((_, 8 | 16))) => Float32,
        (Float16 | Float32 | Float64, number) if integer(number).is_some() => Float64,
        (number, Boolean) if is_number(number) => number.clone(),
        (Date, Datetime(unit, zone)) => Datetime(*unit, zone.clone()),
        (Date, Int32) => Int32,
        (Date, Int64 | Dtype::UInt32 | Dtype::UInt64) => Int64,
        (Date, Float16 | Float32) => Float32,
        (Date, Float64) => Float64,
        (Datetime(..) | Duration(_), Int32 | Int64 | Dtype::UInt32 | Dtype::UInt64) => Int64,
        (Time, Int32 | Int64) => Int64,
        (Datetime(..) | Duration(_) | Time, float) if is_float(float) => Float64,
        (Duration(one), Duration(two)) => Duration(coarser(*one, *two)),
        (Duration(one), Datetime(two, zone)) => Datetime(coarser(*one, *two), zone.clone()),
        (Duration(_), Date) => Date,
        (Datetime(one, zone), Datetime(two, other_zone)) if zone == other_zone => {
            Datetime(coarser(*one, *two), zone.clone())
        }
        (Decimal(precision, scale), Decimal(other_precision, other_scale)) => {
            let scale_of_both = (*scale).max(*other_scale);
            let whole = (precision - scale).max(other_precision - other_scale);
            Decimal((whole + scale_of_both).min(38), scale_of_both)
        }
        (Decimal(..), float) if is_float(float) => Float64,
        (Decimal(precision, scale), number) => {
            let (is_signed, bits) = integer(number)?;
            let greatest = u128::MAX >> (128 - (bits - u32::from(is_signed)));
            let whole = u32::try_from(precision - scale).ok()?;
            // A decimal of 38 digits takes an integer that the decimal of the column may not hold.
            let fits = bits < 128 && 10_u128.checked_pow(whole).is_none_or(|end| greatest < end);
            Decimal(if fits { *precision } else { 38 }, *scale)
        }
        _ => return None,
    })
}

/// Whether Polars casts a value of `from` to `to`, the supertype of `from` and others.
fn casts(from: &Dtype, to: &Dtype) -> bool {
    if from == to || *from == Dtype::Null {
        return true;
    }
    match to {
        Dtype::String => !matches!(from, Dtype::Duration(_) | Dtype::List(_) | Dtype::Array(..)),
        Dtype::Date | Dtype::Datetime(..) => !matches!(from, Dtype::Duration(_)),
        // A temporal value casts to numbers, and not to a `Decimal`.
        Dtype::Decimal(..) => !matches!(
            from,
            Dtype::Boolean | Dtype::Date | Dtype::Time | Dtype::Datetime(..) | Dtype::Duration(_)
        ),
        // A supertype that is a `List` or an `Array` comes of lists and arrays alone, beside
        // columns of the `Null` dtype.
        Dtype::List(inner) | Dtype::Array(inner, _) => {
            matches!(from, Dtype::List(held) | Dtype::Array(held, _) if casts(held, inner))
        }
        Dtype::Struct(fields) => match from {
            Dtype::Struct(held) => held.iter().all(|field| {
                fields
                    .iter()
                    .find(|target| target.name() == field.name())
                    .is_none_or(|target| casts(field.dtype(), target.dtype()))
            }),
            // Polars casts a number, a `Boolean`, a string or a binary to a struct of one field,
            // as that field, where the field is no `Struct`. It casts no temporal or decimal value
            // to any struct.
            Dtype::Date
            | Dtype::Time
            | Dtype::Datetime(..)
            | Dtype::Duration(_)
            | Dtype::Decimal(..) => false,
            _ => matches!(
                fields.as_slice(),
                [field] if !matches!(field.dtype(), Dtype::Struct(_)) && casts(from, field.dtype())
            ),
        },
        Dtype::Binary => {
            !matches!(
                from,
                Dtype::Date
                    | Dtype::Time
                    | Dtype::Datetime(..)
                    | Dtype::Duration(_)
                    | Dtype::Decimal(..)
                    | Dtype::List(_)
                    | Dtype::Array(..)
                    | Dtype::Struct(_)
            ) && !matches!(from, Dtype::Categorical(_) | Dtype::Enum(_))
        }
        _ => true,
    }
}
