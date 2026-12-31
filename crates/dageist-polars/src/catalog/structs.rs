//! The methods that read, name and make structs, built as Python Polars 2.2.0 builds them: the
//! methods of the `struct` namespace, `polars.struct`, the `str` methods and the methods of
//! lists and arrays that give a `Struct`, and `value_counts`.

use dageist_catalog::KindName;
use polars::prelude::{Expr, PlSmallStr, PolarsError, as_struct};

use super::builders::functions::lazily;
use super::builders::reading::{integer, name_of};
use super::refusals::without_binary;
use super::{Argument, Arguments, BuildError, backend_error};

type Built = Result<Expr, BuildError>;

/// The one name of a field given for the required `parameter`.
fn one_field(arguments: &Arguments, parameter: &'static str) -> Result<String, BuildError> {
    let mut names = arguments.fields(parameter)?;
    match (names.pop(), names.is_empty()) {
        (Some(name), true) => Ok(name),
        (None, _) => Err(BuildError::Missing {
            parameter: parameter.into(),
        }),
        (Some(_), false) => Err(BuildError::OutOfRange {
            parameter: parameter.into(),
            expected: format!("{}, not {} of them", KindName::FieldName, KindName::List).into(),
        }),
    }
}

/// The names given for the required list of strings `parameter`.
fn given_names(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Vec<PlSmallStr>, BuildError> {
    arguments
        .strings(parameter)?
        .map(|names| names.into_iter().map(PlSmallStr::from).collect())
        .ok_or(BuildError::Missing {
            parameter: parameter.into(),
        })
}

/// The number of splits given for the required `parameter`, which Python passes on as an unsigned
/// integer.
fn parts(arguments: &Arguments, parameter: &'static str) -> Result<usize, BuildError> {
    match arguments.get(parameter) {
        None => Err(BuildError::Missing {
            parameter: parameter.into(),
        }),
        Some(Argument::Integer(value)) => {
            usize::try_from(*value).map_err(|_| BuildError::OutOfRange {
                parameter: parameter.into(),
                expected: format!("{} `n >= 0`", KindName::Integer).into(),
            })
        }
        Some(other) => Err(Arguments::wrong(parameter, KindName::Integer.name(), other)),
    }
}

pub(super) fn struct_field(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.struct_().field_by_name(&one_field(arguments, "name")?))
}

/// `struct[index]`: the field at the index, counted from the end where it is negative, as Python
/// builds the subscript of an `int`.
pub(super) fn struct_getitem(expr: Expr, arguments: &Arguments) -> Built {
    if arguments.get("item").is_none() {
        return Err(BuildError::Missing {
            parameter: "item".into(),
        });
    }
    Ok(expr
        .struct_()
        .field_by_index(integer(arguments, "item", 0)?))
}

pub(super) fn struct_rename_fields(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .struct_()
        .rename_fields(given_names(arguments, "names")?))
}

pub(super) fn struct_drop(expr: Expr, arguments: &Arguments) -> Built {
    let names = arguments.fields("names")?;
    if arguments.get("names").is_none() {
        return Err(BuildError::Missing {
            parameter: "names".into(),
        });
    }
    Ok(expr
        .struct_()
        .drop(names, arguments.boolean("strict", true)?))
}

/// `struct.json_encode`, of a receiver that [`without_binary`] checks.
pub(super) fn struct_json_encode(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(without_binary(expr).struct_().json_encode())
}

/// `field("*")`, as Python builds `unnest`: a column for each field.
pub(super) fn struct_unnest(expr: Expr, _arguments: &Arguments) -> Built {
    Ok(expr.struct_().field_by_name("*"))
}

pub(super) fn polars_struct(arguments: &Arguments) -> Built {
    if arguments.get("schema").is_some() {
        return Err(backend_error(PolarsError::InvalidOperation(
            "`polars.struct` takes no `schema`, as a step does not cast its `Struct` to a schema. \
             Remove `schema` and cast each of `exprs` and `named_exprs` instead."
                .into(),
        )));
    }
    lazily(arguments)?;
    let exprs = expressions_and_named(arguments)?;
    if exprs.is_empty() {
        return Err(BuildError::Missing {
            parameter: "exprs".into(),
        });
    }
    Ok(as_struct(exprs))
}

/// The expressions of `exprs`, and those of `named_exprs` each under its name, as Python passes
/// both to Polars.
fn expressions_and_named(arguments: &Arguments) -> Result<Vec<Expr>, BuildError> {
    let mut exprs = arguments.expressions("exprs")?;
    for (name, value) in arguments.pairs("named_exprs")? {
        match (name, value) {
            (key, Argument::Expression(expr)) => {
                exprs.push(expr.alias(name_of("named_exprs", &key)?));
            }
            (_, other) => {
                return Err(Arguments::wrong(
                    "named_exprs",
                    KindName::Expression.name(),
                    &other,
                ));
            }
        }
    }
    Ok(exprs)
}

pub(super) fn struct_eval(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr.struct_().eval(expressions_and_named(arguments)?))
}

pub(super) fn struct_with_fields(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .struct_()
        .with_fields(expressions_and_named(arguments)?))
}

/// `field(names)`: the fields of the names, of the struct that a `struct.eval` or a
/// `struct.with_fields` around it follows.
pub(super) fn polars_field(arguments: &Arguments) -> Built {
    if arguments.get("name").is_none() {
        return Err(BuildError::Missing {
            parameter: "name".into(),
        });
    }
    Ok(Expr::Field(
        arguments
            .fields("name")?
            .into_iter()
            .map(PlSmallStr::from)
            .collect(),
    ))
}

pub(super) fn str_split_exact(expr: Expr, arguments: &Arguments) -> Built {
    let by = arguments.required_expression("by")?;
    let n = parts(arguments, "n")?;
    Ok(if arguments.boolean("inclusive", false)? {
        expr.str().split_exact_inclusive(by, n)
    } else {
        expr.str().split_exact(by, n)
    })
}

pub(super) fn str_splitn(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .str()
        .splitn(arguments.required_expression("by")?, parts(arguments, "n")?))
}

pub(super) fn list_to_struct(expr: Expr, arguments: &Arguments) -> Built {
    Ok(expr
        .list()
        .to_struct(given_names(arguments, "fields")?.into()))
}

pub(super) fn arr_to_struct(expr: Expr, arguments: &Arguments) -> Built {
    let fields = arguments
        .strings("fields")?
        .map(|names| names.into_iter().map(PlSmallStr::from).collect::<Vec<_>>());
    Ok(expr.arr().to_struct(fields.map(Into::into)))
}

pub(super) fn value_counts(expr: Expr, arguments: &Arguments) -> Built {
    let normalize = arguments.boolean("normalize", false)?;
    let name = arguments
        .string("name")?
        .unwrap_or_else(|| if normalize { "proportion" } else { "count" }.to_owned());
    Ok(expr.value_counts(
        arguments.boolean("sort", false)?,
        arguments.boolean("parallel", false)?,
        &name,
        normalize,
    ))
}
