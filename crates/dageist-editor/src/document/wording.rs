//! How the engine writes a literal and the names in a step's summary: a
//! numeric literal as Python writes it, so that an integral float keeps its fractional
//! part; a string quoted and escaped; a Boolean as `True`, `False` or `None`; a dtype as the
//! attribute of `pl` that Python Polars names it by.
//!
//! These are the words of [`Step::summary`](super::Step::summary), of
//! [`value_python`] and, for a numeric literal, of
//! [`Literal::shown`](crate::allowed::Literal::shown).

use std::fmt::Write as _;

use dageist_engine_contract::Dtype;

use dageist_engine_contract::{Expression, Root, Value};

/// `value` as Python writes it where it is not made of other values or an
/// expression, or `None` where it is. A table is its own name.
pub fn value_python(value: &Value) -> Option<String> {
    Some(match value {
        Value::Columns(names) => match names.as_slice() {
            [only] => string(only),
            _ => format!(
                "[{}]",
                names
                    .iter()
                    .map(|name| string(name))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        },
        Value::Field(name) => string(name),
        Value::Integer(integer) => integer.to_string(),
        Value::Float(float) => dageist_engine_contract::format_float(*float),
        Value::String(held)
        | Value::Choice(held)
        | Value::Duration(held)
        | Value::Pattern(held)
        | Value::Path(held) => string(held),
        Value::Boolean(Some(true)) => "True".to_owned(),
        Value::Boolean(Some(false)) => "False".to_owned(),
        Value::Boolean(None) => "None".to_owned(),
        Value::TimeZone(Some(zone)) => string(zone),
        Value::TimeZone(None) | Value::None => "None".to_owned(),
        // A dtype of a document is one `dtype_python` writes.
        Value::Dtype(dtype) => dtype_python(dtype.as_dtype()).unwrap_or_default(),
        Value::Table(name) => name.clone(),
        Value::Expression(_) | Value::Pairs(_) | Value::List(_) => return None,
    })
}

/// The name of the column `expression` is, when it is a column alone.
pub(super) fn column_alone(expression: &Expression) -> Option<&str> {
    let Root::Call(root) = expression.root() else {
        return None;
    };
    if root.entry_id() != "polars.col" || !expression.methods().is_empty() {
        return None;
    }
    let Some(Value::Columns(names)) = root.argument("name") else {
        return None;
    };
    // `more_names` makes it several columns.
    match (names.as_slice(), root.argument("more_names")) {
        ([only], None) => Some(only),
        ([only], Some(Value::List(more))) if more.is_empty() => Some(only),
        _ => None,
    }
}

/// `value` as a Python string literal in double quotes.
fn string(value: &str) -> String {
    let mut written = String::with_capacity(value.len() + 2);
    written.push('"');
    for character in value.chars() {
        match character {
            '"' => written.push_str("\\\""),
            '\\' => written.push_str("\\\\"),
            '\n' => written.push_str("\\n"),
            '\r' => written.push_str("\\r"),
            '\t' => written.push_str("\\t"),
            control if control.is_control() => {
                let _ = write!(written, "\\x{:02x}", u32::from(control));
            }
            other => written.push(other),
        }
    }
    written.push('"');
    written
}

/// `dtype` as Python Polars names it, written from its structure: each dtype is an
/// attribute of `pl`, and a parameter is by name, as in
/// `pl.Datetime(time_unit='us', time_zone=None)` and `pl.List(pl.Int64)`. It is
/// `None` for a dtype Python Polars has no one name for, such as a decimal or a
/// struct. It names each dtype that a document writes.
fn dtype_python(dtype: &Dtype) -> Option<String> {
    let simple = match dtype {
        Dtype::Boolean => "Boolean",
        Dtype::Date => "Date",
        Dtype::Time => "Time",
        Dtype::Null => "Null",
        Dtype::String => "String",
        Dtype::Binary => "Binary",
        Dtype::Float16 => "Float16",
        Dtype::Float32 => "Float32",
        Dtype::Float64 => "Float64",
        Dtype::Int8 => "Int8",
        Dtype::Int16 => "Int16",
        Dtype::Int32 => "Int32",
        Dtype::Int64 => "Int64",
        Dtype::Int128 => "Int128",
        Dtype::UInt8 => "UInt8",
        Dtype::UInt16 => "UInt16",
        Dtype::UInt32 => "UInt32",
        Dtype::UInt64 => "UInt64",
        Dtype::UInt128 => "UInt128",
        Dtype::Datetime(unit, zone) => {
            let zone = zone.as_ref().map_or_else(
                || "None".to_owned(),
                |zone| {
                    format!(
                        "'{}'",
                        zone.to_string().replace('\\', "\\\\").replace('\'', "\\'")
                    )
                },
            );
            return Some(format!(
                "pl.Datetime(time_unit='{}', time_zone={zone})",
                unit.to_ascii()
            ));
        }
        Dtype::Duration(unit) => {
            return Some(format!("pl.Duration(time_unit='{}')", unit.to_ascii()));
        }
        Dtype::List(inner) => return Some(format!("pl.List({})", dtype_python(inner)?)),
        Dtype::Categorical(categories) if categories.is_global() => "Categorical",
        Dtype::Enum(categories) => {
            let written: Vec<String> = categories
                .listed()?
                .iter()
                .map(|category| string(category))
                .collect();
            return Some(format!("pl.Enum(categories=[{}])", written.join(", ")));
        }
        _ => return None,
    };
    Some(format!("pl.{simple}"))
}
