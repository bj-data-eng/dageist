//! Builders of the steps that apply to a frame.

use super::super::{Argument, Arguments, BuildError, backend_error};
use super::aggregates::{ddof, quantile_method};
use super::functions::literal_without_dtype;
use super::ordering::{ranked_by, shift};
use super::reading::{
    index, join_keys, name_of, optional_boolean, per_item_booleans, positional_and_named,
    predicates_and_constraints, refused, required_columns, unsigned,
};
use super::values::fill_null;
use crate::polars_types::try_to_polars_dtype;
use dageist_catalog::KindName;
use dageist_catalog::allowed::Representative;
use dageist_catalog::choices::{
    BUILD_SIDE, COLUMN_NAMING, EXTRA_COLUMNS, HOW, JOIN_WHERE_HOW, MAINTAIN_ORDER, MISSING_COLUMNS,
    UNIQUE_KEEP, UPCAST, VALIDATE,
};
use dageist_catalog::fill;
use polars::error::PolarsError;
use polars::frame::PivotColumnNaming;
use polars::prelude::{
    AnyValue, Column, DataFrame, DataType, DataTypeSelector, ExplodeOptions, Expr,
    ExtraColumnsPolicy, InterpolationMethod, IntoLazy, JoinBuildSide, JoinCoalesce, JoinType,
    JoinValidation, LazyFrame, MaintainOrderJoin, MatchToSchemaPerColumn, MissingColumnsPolicy,
    MissingColumnsPolicyOrExpr, NamedFrom, PlHashMap, Scalar, Schema, Selector, Series, Slice,
    SortMultipleOptions, UniqueKeepStrategy, UnpivotArgsDSL, UpcastOrForbid, all, all_horizontal,
    by_name, col, cols, element, lit,
};
use polars_plan::plans::{HintIR, Sorted};
use std::sync::Arc;

pub(super) fn filter(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let mut predicates = predicates_and_constraints(arguments)?;
    // Python keeps the table as it is when it is given nothing to filter by.
    Ok(match predicates.len() {
        0 => frame,
        1 => frame.filter(predicates.remove(0)),
        _ => frame.filter(all_horizontal(&predicates).map_err(backend_error)?),
    })
}

/// `remove` as Python builds it: it is `filter` the other way, so a row is removed only when every
/// predicate is true of it, and a row a predicate is false or null of is kept; the predicates are
/// combined as a filter's are, and the table is cleared when it is given nothing to remove by,
/// which is what Python does too.
pub(super) fn remove(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let mut predicates = predicates_and_constraints(arguments)?;
    match predicates.len() {
        0 => frame_clear(frame, &Arguments::new()),
        1 => Ok(frame.remove(predicates.remove(0))),
        _ => Ok(frame.remove(all_horizontal(&predicates).map_err(backend_error)?)),
    }
}

/// The rows at `indices`, as Python builds `gather`: a list of integers is a `Series` of `Int64`,
/// any other indices an expression, which is selected from the table, and Polars takes the rows at
/// the one column that gives.
pub(super) fn gather(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let indices = match arguments.get("indices") {
        None => {
            return Err(BuildError::Missing {
                parameter: "indices".into(),
            });
        }
        Some(Argument::Many(items)) => {
            let integers = items
                .iter()
                .map(|item| match item {
                    Argument::Integer(integer) => Ok(*integer),
                    other => Err(Arguments::wrong("indices", KindName::Integer.name(), other)),
                })
                .collect::<Result<Vec<i64>, _>>()?;
            lit(Series::new("".into(), integers))
        }
        Some(_) => arguments.required_expression("indices")?,
    };
    let null_on_oob = arguments.boolean("null_on_oob", false)?;
    Ok(frame.clone().gather(frame.select([indices]), null_on_oob))
}

pub(super) fn sort(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    if arguments.get("by").is_none() {
        return Err(BuildError::Missing {
            parameter: "by".into(),
        });
    }
    let mut by = arguments.expressions("by")?;
    by.extend(arguments.expressions("more_by")?);
    let options = SortMultipleOptions {
        descending: per_item_booleans(arguments, "descending", by.len(), false)?,
        nulls_last: per_item_booleans(arguments, "nulls_last", by.len(), false)?,
        maintain_order: arguments.boolean("maintain_order", false)?,
        multithreaded: arguments.boolean("multithreaded", true)?,
        limit: None,
    };
    Ok(frame.sort_by_exprs(by, options))
}

/// The rows of the highest keys, as Python builds the step: the number of rows is a `UInt32` in the
/// binding, the keys are a list and each is ranked the other way by its own Boolean, one Boolean
/// being the Boolean of every key.
pub(super) fn frame_top_k(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let k = required_rows(arguments, "k")?;
    let (by, reverse) = ranked_by(arguments)?;
    Ok(frame.top_k(
        k,
        by,
        SortMultipleOptions::new().with_order_descending_multi(reverse),
    ))
}

/// The rows of the lowest keys, as [`frame_top_k`] builds the step.
pub(super) fn frame_bottom_k(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let k = required_rows(arguments, "k")?;
    let (by, reverse) = ranked_by(arguments)?;
    Ok(frame.bottom_k(
        k,
        by,
        SortMultipleOptions::new().with_order_descending_multi(reverse),
    ))
}

/// The number of rows a step must be given, as a `UInt32`.
fn required_rows(arguments: &Arguments, parameter: &'static str) -> Result<u32, BuildError> {
    if arguments.get(parameter).is_none() {
        return Err(BuildError::Missing {
            parameter: parameter.into(),
        });
    }
    unsigned(arguments, parameter, 0)
}

/// The number of rows `tail` takes: Python's binding passes it on as an index, a `UInt32` in the
/// Polars the engine builds, so a negative one and one that is too large are refused.
fn row_count(arguments: &Arguments) -> Result<u32, BuildError> {
    unsigned(arguments, "n", 5)
}

/// `head` and `limit` are a slice of the first rows, which Python gives the number of rows as the
/// length of a slice, an integer of the platform's width: a negative one is refused, and one above
/// 32 bits is not.
pub(super) fn frame_head(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.slice(Slice::head(index(arguments, "n", 5)?)))
}

pub(super) fn frame_tail(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.tail(row_count(arguments)?))
}

pub(super) fn frame_slice(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let offset = match arguments.get("offset") {
        None => {
            return Err(BuildError::Missing {
                parameter: "offset".into(),
            });
        }
        Some(Argument::Integer(offset)) => *offset,
        Some(other) => return Err(Arguments::wrong("offset", KindName::Integer.name(), other)),
    };
    // Python executes a slice that is given no length to the end of the table, and refuses a
    // negative length; a slice of length zero is the table.
    let length = match arguments.get("length") {
        None => None,
        Some(_) => Some(index(arguments, "length", 0)?),
    };
    Ok(match Slice::new(offset, length) {
        Some(slice) => frame.slice(slice),
        None => frame,
    })
}

pub(super) fn frame_first(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.slice(Slice::head(1)))
}

pub(super) fn frame_last(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.tail(1))
}

/// The name of the column Python's `LazyFrame` gives a table for a step that selects over every
/// column, so that a table of no columns keeps its height.
const HEIGHT_COLUMN: &str = "__POLARS_INTERNAL_HEIGHT_COLUMN";

/// As Python's `_height_preserving` runs `operation`: on the table with a column of its own that
/// holds one empty struct for each row, which it drops from what the operation gives. A table of
/// no columns has the height of its rows that way, and an operation that gathers or keeps rows
/// gives it the height it gathers.
fn height_preserving(
    frame: LazyFrame,
    operation: impl FnOnce(LazyFrame) -> LazyFrame,
) -> LazyFrame {
    let height = lit(Scalar::new(
        DataType::Struct(Vec::new()),
        AnyValue::StructOwned(Box::new((Vec::new(), Vec::new()))),
    ))
    .alias(HEIGHT_COLUMN);
    operation(frame.with_columns([height])).drop(by_name([HEIGHT_COLUMN], true, true))
}

/// Python gathers every `n`th row of every column, from the `offset`th, and takes both as unsigned
/// integers. Polars refuses an `n` of zero at execution.
pub(super) fn frame_gather_every(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    if arguments.get("n").is_none() {
        return Err(BuildError::Missing {
            parameter: "n".into(),
        });
    }
    let n = index(arguments, "n", 0)?;
    let offset = index(arguments, "offset", 0)?;
    Ok(height_preserving(frame, |frame| {
        frame.select([col("*").gather_every(n, offset)])
    }))
}

/// As Python's `_height_preserving_select` runs `into_expr` over every column but its own column of
/// height: a select of that column and the expression, on the table with it, so that a table of no
/// columns keeps its rows.
fn height_preserving_select(
    frame: LazyFrame,
    into_expr: impl FnOnce(Expr) -> Result<Expr, BuildError>,
) -> Result<LazyFrame, BuildError> {
    let rest = (all() - by_name([HEIGHT_COLUMN], true, true)).as_expr();
    let expr = into_expr(rest)?;
    Ok(height_preserving(frame, |frame| {
        frame.select([col(HEIGHT_COLUMN), expr])
    }))
}

/// `interpolate` is the linear method of an expression over every column.
pub(super) fn frame_interpolate(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    height_preserving_select(frame, |columns| {
        Ok(columns.interpolate(InterpolationMethod::Linear))
    })
}

/// `shift` executes the method of an expression over every column, with the count and the fill
/// it is given.
pub(super) fn frame_shift(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    height_preserving_select(frame, |columns| shift(columns, arguments))
}

/// The dtypes of the classes that Python's `fill_null` fills where its `value` is the Python
/// `scalar` and `matches_supertype` is `supertype`, as the one catalogue of what it picks lists
/// them.
fn picked_dtypes(scalar: fill::Scalar, supertype: bool) -> Result<DataTypeSelector, BuildError> {
    let mut selector: Option<DataTypeSelector> = None;
    for class in fill::filled_classes(scalar, supertype) {
        let each = if class == Representative::Decimal {
            DataTypeSelector::Decimal
        } else {
            let dtype = try_to_polars_dtype(&class.example_dtype()).map_err(backend_error)?;
            DataTypeSelector::AnyOf([dtype].into())
        };
        selector = Some(match selector {
            None => each,
            Some(held) => held | each,
        });
    }
    selector.ok_or_else(|| {
        refused(
            "`fill_null` must fill the columns of at least one dtype for an integer, float or Boolean `value`.",
        )
    })
}

/// As Python's `fill_null` fills a table: where its value is a numeric or a Boolean literal without
/// an explicit dtype, the columns of the dtypes that Python type lists and the dtype Null, and the
/// rest as they are; where it is any other expression, a literal given a dtype among them, or a
/// strategy, every column, on the table with its column of height.
pub(super) fn frame_fill_null(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let supertype = arguments.boolean("matches_supertype", true)?;
    if let Some(scalar) = arguments.scalar_without_dtype("value") {
        let filled = fill_null(
            picked_dtypes(scalar, supertype)?.as_selector().as_expr(),
            arguments,
        )?;
        return Ok(frame.with_columns([filled]));
    }
    height_preserving_select(frame, |columns| fill_null(columns, arguments))
}

/// As Python's `clear` makes a table of the schema of the one it is given: with no row where `n` is
/// zero, which it takes as `limit(0)`, and otherwise with `n` rows of nulls, each column an empty
/// one of its dtype extended by `n` nulls, and with no row where the table has no column, which the
/// frame it makes of the schema has no height for. Python refuses a negative `n`.
pub(super) fn frame_clear(
    mut frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let n = unsigned(arguments, "n", 0)?;
    if n == 0 {
        return Ok(frame.slice(Slice::head(0)));
    }
    let schema = frame.collect_schema().map_err(backend_error)?;
    if schema.is_empty() {
        return Ok(frame.slice(Slice::head(0)));
    }
    let rows = n as usize;
    let columns = schema
        .iter()
        .map(|(name, dtype)| {
            Column::new_empty(name.clone(), dtype).extend_constant(AnyValue::Null, rows)
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(backend_error)?;
    let table = DataFrame::new(rows, columns).map_err(backend_error)?;
    Ok(table.lazy())
}

/// As Python's `unique` takes its keys: a list of expressions, or `None` for every column, and one
/// of its four words for which of the duplicate rows it keeps.
pub(super) fn frame_unique(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let subset = match arguments.get("subset") {
        None => None,
        Some(_) => Some(arguments.expressions("subset")?),
    };
    // Python reads each key as a column name, a selector or an expression, and refuses a numeric or
    // a Boolean literal written bare before it asks Polars.
    if let Some(scalar) = arguments
        .scalars_without_dtype_in("subset")
        .iter()
        .flatten()
        .next()
    {
        return Err(backend_error(PolarsError::InvalidOperation(
            format!("cannot turn '{}' into selector", scalar.python_type()).into(),
        )));
    }
    let keep = match arguments.choice("keep", UNIQUE_KEEP, "any")? {
        "first" => UniqueKeepStrategy::First,
        "last" => UniqueKeepStrategy::Last,
        "none" => UniqueKeepStrategy::None,
        _ => UniqueKeepStrategy::Any,
    };
    Ok(if arguments.boolean("maintain_order", false)? {
        frame.unique_stable_generic(subset, keep)
    } else {
        frame.unique_generic(subset, keep)
    })
}

/// As Python's `cast` turns what it is given into the native step: pairs of a column and a dtype
/// into `cast`, which casts each column as the method of an expression does, and one dtype into
/// `cast_all`, which casts every column.
pub(super) fn frame_cast(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let strict = arguments.boolean("strict", true)?;
    match arguments.get("dtypes") {
        Some(Argument::Dtype(dtype)) => Ok(frame.cast_all(dtype.clone(), strict)),
        Some(Argument::Pairs(_)) => {
            let mut named = Vec::new();
            for (key, value) in arguments.pairs("dtypes")? {
                let Argument::Dtype(dtype) = value else {
                    return Err(Arguments::wrong("dtypes", KindName::Dtype.name(), &value));
                };
                let Argument::Columns(names) = key else {
                    return Err(Arguments::wrong(
                        "dtypes",
                        KindName::ColumnNames.name(),
                        &key,
                    ));
                };
                for name in names {
                    named.push((name, dtype.clone()));
                }
            }
            let dtypes: PlHashMap<&str, DataType> = named
                .iter()
                .map(|(name, dtype)| (name.as_str(), dtype.clone()))
                .collect();
            Ok(frame.cast(dtypes, strict))
        }
        Some(other) => Err(Arguments::wrong(
            "dtypes",
            KindName::ColumnDtypes.name(),
            other,
        )),
        None => Err(BuildError::Missing {
            parameter: "dtypes".into(),
        }),
    }
}

/// The table matched to `schema`, as Python builds `match_to_schema`: the pairs are one mapping,
/// so that a name given twice keeps its first position and the last dtype, and each policy is given
/// for every column of the schema, as a word given alone is. A policy for one column and an
/// expression for a missing column are not offered, nor are the dtypes of a `Struct`, which the
/// policies on struct fields are for.
pub(super) fn frame_match_to_schema(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    if arguments.get("schema").is_none() {
        return Err(BuildError::Missing {
            parameter: "schema".into(),
        });
    }
    let mut schema = Schema::default();
    for (key, value) in arguments.pairs("schema")? {
        let Argument::Dtype(dtype) = value else {
            return Err(Arguments::wrong("schema", KindName::Dtype.name(), &value));
        };
        schema.insert(name_of("schema", &key)?.into(), dtype.clone());
    }
    let inserted = |parameter| -> Result<bool, BuildError> {
        Ok(arguments.choice(parameter, MISSING_COLUMNS, "raise")? == "insert")
    };
    let extra = |parameter| -> Result<ExtraColumnsPolicy, BuildError> {
        Ok(match arguments.choice(parameter, EXTRA_COLUMNS, "raise")? {
            "ignore" => ExtraColumnsPolicy::Ignore,
            _ => ExtraColumnsPolicy::Raise,
        })
    };
    let cast = |parameter| -> Result<UpcastOrForbid, BuildError> {
        Ok(match arguments.choice(parameter, UPCAST, "forbid")? {
            "upcast" => UpcastOrForbid::Upcast,
            _ => UpcastOrForbid::Forbid,
        })
    };
    let per_column = MatchToSchemaPerColumn {
        missing_columns: if inserted("missing_columns")? {
            MissingColumnsPolicyOrExpr::Insert
        } else {
            MissingColumnsPolicyOrExpr::Raise
        },
        missing_struct_fields: if inserted("missing_struct_fields")? {
            MissingColumnsPolicy::Insert
        } else {
            MissingColumnsPolicy::Raise
        },
        extra_struct_fields: extra("extra_struct_fields")?,
        integer_cast: cast("integer_cast")?,
        float_cast: cast("float_cast")?,
    };
    let extra_columns = extra("extra_columns")?;
    let per_column = vec![per_column; schema.len()];
    Ok(frame.match_to_schema(Arc::new(schema), per_column.into(), extra_columns))
}

/// Python's `set_sorted`: the names of `column`, one or a list, followed by `more_columns`, each a
/// name as it is written, and the claim that the table is sorted by them, which Polars does not
/// check. Each Boolean parameter is one Boolean or a list. As the binding takes them, a list holds
/// one Boolean for each column, or one Boolean alone, which applies to every column, and a list of
/// another length is refused in its words, `descending` before `nulls_last`.
pub(super) fn frame_set_sorted(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    if arguments.get("column").is_none() {
        return Err(BuildError::Missing {
            parameter: "column".into(),
        });
    }
    let mut columns = arguments.columns("column")?;
    columns.extend(arguments.columns("more_columns")?);
    // The binding takes both lists before it compares a length with the count of columns.
    let descending = sorted_booleans(arguments, "descending")?;
    let nulls_last = sorted_booleans(arguments, "nulls_last")?;
    if descending.len() != columns.len() && descending.len() != 1 {
        return Err(refused(
            "`set_sorted` expects the same amount of `columns` as `descending` values.",
        ));
    }
    if nulls_last.len() != columns.len() && nulls_last.len() != 1 {
        return Err(refused(
            "`set_sorted` expects the same amount of `columns` as `nulls_last` values.",
        ));
    }
    let of_column = |booleans: &[bool], at: usize| match booleans {
        [every] => *every,
        each => each[at],
    };
    let sorted: Vec<Sorted> = columns
        .into_iter()
        .enumerate()
        .map(|(at, column)| Sorted {
            column: column.into(),
            descending: Some(of_column(&descending, at)),
            nulls_last: Some(of_column(&nulls_last, at)),
        })
        .collect();
    frame
        .hint(HintIR::Sorted(sorted.into()))
        .map_err(backend_error)
}

/// The Booleans `set_sorted` is given for `parameter`, as Python's wrapper passes them on: one
/// Boolean, `False` where it is not given, as a list of one, and a list as it is, which holds no
/// Boolean that is unset.
fn sorted_booleans(
    arguments: &Arguments,
    parameter: &'static str,
) -> Result<Vec<bool>, BuildError> {
    match arguments.get(parameter) {
        Some(Argument::Many(items)) => items
            .iter()
            .map(|item| match item {
                Argument::Boolean(Some(value)) => Ok(*value),
                Argument::Boolean(None) => Err(refused("'None' is not an instance of 'bool'")),
                other => Err(Arguments::wrong(parameter, KindName::Boolean.name(), other)),
            })
            .collect(),
        _ => Ok(vec![arguments.boolean(parameter, false)?]),
    }
}

/// As Python's `explode` takes its columns, `columns` and `more_columns` by name, each read as a
/// pattern where it is one.
pub(super) fn frame_explode(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    if arguments.get("columns").is_none() {
        return Err(BuildError::Missing {
            parameter: "columns".into(),
        });
    }
    let mut names = arguments.columns("columns")?;
    names.extend(arguments.columns("more_columns")?);
    Ok(frame.explode(
        by_name(names, true, true),
        ExplodeOptions {
            empty_as_null: arguments.boolean("empty_as_null", false)?,
            keep_nulls: arguments.boolean("keep_nulls", true)?,
        },
    ))
}

/// As Python's `unnest` takes its columns: those it is given by name, and every `Struct` column
/// where it is given `None`, with the separator that joins the name of a column to the name of its
/// field.
pub(super) fn frame_unnest(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let mut names = arguments.columns("columns")?;
    names.extend(arguments.columns("more_columns")?);
    let selector = if arguments.get("columns").is_none() && names.is_empty() {
        DataTypeSelector::Struct.as_selector()
    } else {
        by_name(names, true, true)
    };
    Ok(frame.unnest(selector, arguments.string("separator")?.map(Into::into)))
}

/// As Python's `unpivot` takes its columns and names: `on` by name, or every column that is not an
/// index where it is given `None`, `index` by name or `None`, and the names of the two columns it
/// adds.
pub(super) fn frame_unpivot(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let on = arguments
        .get("on")
        .map(|_| {
            arguments
                .columns("on")
                .map(|names| by_name(names, true, true))
        })
        .transpose()?;
    let index = match arguments.get("index") {
        Some(_) => by_name(arguments.columns("index")?, true, true),
        None => DataTypeSelector::Empty.as_selector(),
    };
    Ok(frame.unpivot(UnpivotArgsDSL {
        on,
        index,
        variable_name: arguments.string("variable_name")?.map(Into::into),
        value_name: arguments.string("value_name")?.map(Into::into),
    }))
}

pub(super) fn frame_reverse(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::reverse))
}

/// As Python's `drop` takes its columns: by name, each name read as a pattern where it is one, and
/// a name the table lacks refused where `strict` is true.
pub(super) fn frame_drop(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let names = arguments.columns("columns")?;
    Ok(frame.drop(by_name(names, arguments.boolean("strict", true)?, true)))
}

/// The columns `drop_nulls` and `drop_nans` look at, if the step names them.
fn subset(arguments: &Arguments) -> Result<Option<Selector>, BuildError> {
    arguments
        .get("subset")
        .map(|_| arguments.columns("subset").map(cols))
        .transpose()
}

pub(super) fn frame_drop_nulls(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    Ok(frame.drop_nulls(subset(arguments)?))
}

pub(super) fn frame_drop_nans(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    Ok(frame.drop_nans(subset(arguments)?))
}

/// As Python's `fill_nan` makes a value that is not an expression: a literal, as `lit` makes one
/// without a dtype.
pub(super) fn frame_fill_nan(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let value = arguments.get("value").ok_or(BuildError::Missing {
        parameter: "value".into(),
    })?;
    Ok(frame.fill_nan(literal_without_dtype("value", value)?))
}

pub(super) fn frame_with_row_index(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let name = arguments
        .string("name")?
        .unwrap_or_else(|| "index".to_owned());
    Ok(frame.with_row_index(name, Some(unsigned(arguments, "offset", 0)?)))
}

pub(super) fn select(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.select(positional_and_named(arguments)?))
}

pub(super) fn with_columns(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    Ok(frame.with_columns(positional_and_named(arguments)?))
}

/// `select`, with its expressions executed one after another and not in parallel.
pub(super) fn select_seq(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(frame.select_seq(positional_and_named(arguments)?))
}

/// `with_columns`, with its expressions executed one after another and not in parallel.
pub(super) fn with_columns_seq(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    Ok(frame.with_columns_seq(positional_and_named(arguments)?))
}

pub(super) fn rename(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    if arguments.get("mapping").is_none() {
        return Err(BuildError::Missing {
            parameter: "mapping".into(),
        });
    }
    let (mut existing, mut new) = (Vec::new(), Vec::new());
    for (from, to) in arguments.pairs("mapping")? {
        existing.push(name_of("mapping", &from)?);
        new.push(match to {
            Argument::String(name) => name,
            other => return Err(Arguments::wrong("mapping", KindName::String.name(), &other)),
        });
    }
    Ok(frame.rename(existing, new, arguments.boolean("strict", true)?))
}

/// `join_where` as Python builds it: the native join of the table with `other` on the predicates,
/// which keeps the rows without a match that `how` says, with `suffix` after the name of each
/// column of `other` that the table has too. Polars splits a predicate of `&` and an `is_between`
/// into their parts before it checks them, and keeps no order of the rows.
pub(super) fn join_where(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let other = arguments.table("other")?;
    let predicates = arguments.expressions("predicates")?;
    let how = match arguments.choice("how", JOIN_WHERE_HOW, "inner")? {
        "left" => JoinType::Left,
        "right" => JoinType::Right,
        "full" => JoinType::Full,
        _ => JoinType::Inner,
    };
    let suffix = arguments
        .string("suffix")?
        .unwrap_or_else(|| "_right".to_owned());
    Ok(frame
        .join_builder()
        .with(other)
        .how(how)
        .suffix(suffix)
        .join_where(predicates))
}

pub(super) fn join(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let other = arguments.table("other")?;
    let how = match arguments.choice("how", HOW, "inner")? {
        "left" => JoinType::Left,
        "right" => JoinType::Right,
        "full" => JoinType::Full,
        "semi" => JoinType::Semi,
        "anti" => JoinType::Anti,
        "cross" => JoinType::Cross,
        _ => JoinType::Inner,
    };
    let (on, left_on, right_on) = (
        join_keys(arguments, "on")?,
        join_keys(arguments, "left_on")?,
        join_keys(arguments, "right_on")?,
    );
    let uses_left_right = left_on.is_some() || right_on.is_some();
    if on.is_some() && uses_left_right {
        return Err(refused(
            "cannot use 'on' in conjunction with 'left_on' or 'right_on'",
        ));
    }
    if left_on.is_some() != right_on.is_some() {
        return Err(refused("'left_on' requires corresponding 'right_on'"));
    }
    let coalesce = match optional_boolean(arguments, "coalesce")? {
        None => JoinCoalesce::JoinSpecific,
        Some(true) => JoinCoalesce::CoalesceColumns,
        Some(false) => JoinCoalesce::KeepColumns,
    };
    let (left_on, right_on, coalesce) = if how == JoinType::Cross {
        if on.is_some() || uses_left_right {
            return Err(refused("cross join should not pass join keys"));
        }
        (Vec::new(), Vec::new(), JoinCoalesce::JoinSpecific)
    } else if let Some(on) = on {
        (on.clone(), on, coalesce)
    } else if let (Some(left_on), Some(right_on)) = (left_on, right_on) {
        (left_on, right_on, coalesce)
    } else {
        return Err(refused("must specify `on` OR `left_on` and `right_on`"));
    };
    let validate = match arguments.choice("validate", VALIDATE, "m:m")? {
        "m:1" => JoinValidation::ManyToOne,
        "1:m" => JoinValidation::OneToMany,
        "1:1" => JoinValidation::OneToOne,
        _ => JoinValidation::ManyToMany,
    };
    let maintain_order = match arguments.choice("maintain_order", MAINTAIN_ORDER, "none")? {
        "left" => MaintainOrderJoin::Left,
        "right" => MaintainOrderJoin::Right,
        "left_right" => MaintainOrderJoin::LeftRight,
        "right_left" => MaintainOrderJoin::RightLeft,
        _ => MaintainOrderJoin::None,
    };
    let build_side = match arguments.choice("build_side", BUILD_SIDE, "auto")? {
        "prefer_left" => Some(JoinBuildSide::PreferLeft),
        "prefer_right" => Some(JoinBuildSide::PreferRight),
        "force_left" => Some(JoinBuildSide::ForceLeft),
        "force_right" => Some(JoinBuildSide::ForceRight),
        _ => None,
    };
    let suffix = arguments
        .string("suffix")?
        .unwrap_or_else(|| "_right".to_owned());
    frame
        .join_builder()
        .with(other)
        .left_on(left_on)
        .right_on(right_on)
        .allow_parallel(arguments.boolean("allow_parallel", true)?)
        .force_parallel(arguments.boolean("force_parallel", false)?)
        .join_nulls(arguments.boolean("nulls_equal", false)?)
        .how(how)
        .suffix(suffix)
        .validate(validate)
        .coalesce(coalesce)
        .maintain_order(maintain_order)
        .build_side(build_side)
        .finish()
        .map_err(backend_error)
}

pub(super) fn pivot(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    crate::startup::ensure();
    let on = cols(required_columns(arguments, "on")?);
    // The values the new columns are named for, collected from the table given.
    let on_columns = Arc::new(
        arguments
            .table("on_columns")?
            .collect()
            .map_err(backend_error)?,
    );
    let index = arguments.get("index").map(|_| arguments.columns("index"));
    let values = arguments.get("values").map(|_| arguments.columns("values"));
    let (index, values) = match (index.transpose()?, values.transpose()?) {
        (Some(index), Some(values)) => (cols(index), cols(values)),
        (Some(index), None) => {
            let index = cols(index);
            (index.clone(), all() - on.clone() - index)
        }
        (None, Some(values)) => {
            let values = cols(values);
            (all() - on.clone() - values.clone(), values)
        }
        (None, None) => {
            return Err(refused(
                "`pivot` needs either `index or `values` needs to be specified",
            ));
        }
    };
    let aggregate = match arguments.expression("aggregate_function")? {
        Some(aggregate) => aggregate,
        None => element().item(true),
    };
    let column_naming = match arguments.choice("column_naming", COLUMN_NAMING, "auto")? {
        "combine" => PivotColumnNaming::Combine,
        _ => PivotColumnNaming::Auto,
    };
    let separator = arguments
        .string("separator")?
        .unwrap_or_else(|| "_".to_owned());
    Ok(frame.pivot(
        on,
        on_columns,
        index,
        values,
        aggregate,
        arguments.boolean("maintain_order", false)?,
        separator.into(),
        column_naming,
    ))
}

/// The largest value of each column, which Polars resolves as a null of the dtype for a column it
/// takes no largest of. Each of the ten aggregates is built as Python's `LazyFrame` method builds
/// it, on the table with its column of height (`_height_preserving`), so that a table of no columns
/// gives the one row Python gives it, where the native method gives it as many rows as it had, or
/// none.
pub(super) fn frame_max(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::max))
}

pub(super) fn frame_min(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::min))
}

pub(super) fn frame_mean(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::mean))
}

pub(super) fn frame_median(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::median))
}

pub(super) fn frame_sum(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::sum))
}

pub(super) fn frame_null_count(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::null_count))
}

pub(super) fn frame_count(frame: LazyFrame, _: &Arguments) -> Result<LazyFrame, BuildError> {
    Ok(height_preserving(frame, LazyFrame::count))
}

pub(super) fn frame_std(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let ddof = ddof(arguments)?;
    Ok(height_preserving(frame, |frame| frame.std(ddof)))
}

pub(super) fn frame_var(frame: LazyFrame, arguments: &Arguments) -> Result<LazyFrame, BuildError> {
    let ddof = ddof(arguments)?;
    Ok(height_preserving(frame, |frame| frame.var(ddof)))
}

/// The quantile of each column, whose share is one expression, as Python's `quantile` takes a float
/// or an expression.
pub(super) fn frame_quantile(
    frame: LazyFrame,
    arguments: &Arguments,
) -> Result<LazyFrame, BuildError> {
    let share = arguments.required_expression("quantile")?;
    let method = quantile_method(arguments)?;
    Ok(height_preserving(frame, |frame| {
        frame.quantile(share, method)
    }))
}
