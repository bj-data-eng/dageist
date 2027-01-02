//! The scope of a body, an expression that a call evaluates over the elements of a value: what
//! Polars resolves a part of the body against, so that its dtype is known.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dageist_catalog::{Body, Entry, GroupValues};
use dageist_engine_contract::{Call, Value};
use polars::prelude::{
    DataFrame, DataType, Expr, Field, IntoLazy, LazyFrame, Literal, PlSmallStr, PlanCallback,
    PolarsResult, Scalar, Schema, SchemaRef, col,
};
use polars_plan::plans::visitor::TreeWalker;

/// `part` with a name of its own for each column that it gives, `prefix` and a number. Polars
/// refuses two columns of one name in a `select`, an `agg` and a `Struct`, and takes a part that
/// gives them where a later call names them again or takes them as its arguments. So a lookup of
/// the dtypes of a part names each column apart.
pub(crate) fn named_apart(part: Expr, prefix: &str) -> Expr {
    let (prefix, count) = (prefix.to_owned(), AtomicUsize::new(0));
    part.name().map(PlanCallback::new(move |_: PlSmallStr| {
        let number = count.fetch_add(1, Ordering::Relaxed);
        Ok(format!("{prefix}{number}").into())
    }))
}

/// `expr`, an aggregate of a `pivot`, with `values`, the column of a value under its name, in the
/// place of `element()` and of `len()`, as Polars' `replace_pivot_values` puts it there: outside
/// the body of an `eval`, whose `element()` is its own.
fn over_the_values(expr: Expr, values: &Expr) -> PolarsResult<Expr> {
    Ok(match expr {
        Expr::Element => values.clone(),
        Expr::Len => values.clone().len(),
        Expr::Eval {
            expr,
            evaluation,
            variant,
        } => Expr::Eval {
            expr: Arc::new(over_the_values(Arc::unwrap_or_clone(expr), values)?),
            evaluation,
            variant,
        },
        other => other.map_children(&mut |child, ()| over_the_values(child, values), &mut ())?,
    })
}

/// What `element()` stands for in a body, and what else a part of the body reads.
pub struct ElementScope {
    /// The values that `element()` stands for, one for each column of values that the body is
    /// evaluated over: the dtype of each, and the name that a `pivot` gives it in the aggregate.
    /// The element of a sub-list, a sub-array or a prefix has no name.
    values: Vec<(PlSmallStr, DataType)>,
    /// The table of which the body reads columns, as a body over the elements of a sub-list, a
    /// sub-array or a prefix does. `None` where it reads none, as the aggregate of a `pivot` does
    /// not.
    table: Option<SchemaRef>,
}

impl ElementScope {
    /// The scope of the body that the call `call` of `entry` evaluates over the values of its
    /// groups, as `pivot` does, on a table of the schema `table`: `None` where the call hands the
    /// values of no group to an expression.
    #[must_use]
    pub fn of_the_groups(entry: &Entry, call: &Call, table: &Schema) -> Option<Self> {
        if !matches!(GroupValues::of(entry), Some(GroupValues::Hands)) {
            return None;
        }
        let named = |parameter: &str| match call.argument(parameter) {
            Some(Value::Columns(names)) => Some(names.clone()),
            _ => None,
        };
        let (on, index, values) = (named("on"), named("index"), named("values"));
        let values = table
            .iter()
            .filter(|(name, _)| match &values {
                Some(values) => values.iter().any(|value| value.as_str() == name.as_str()),
                None => {
                    let held = |names: &Option<Vec<String>>| {
                        names
                            .iter()
                            .flatten()
                            .any(|held| held.as_str() == name.as_str())
                    };
                    !held(&on) && !held(&index)
                }
            })
            .map(|(name, dtype)| (name.clone(), dtype.clone()))
            .collect();
        Some(Self {
            values,
            table: None,
        })
    }

    /// The scope of a body over `body`, the elements of each sub-list, sub-array or prefix, after
    /// a value of one of the dtypes `receivers`, which stands on a table of the schema `table`: the
    /// elements have the inner dtype of each `List` among them, or of each `Array`, or for a prefix
    /// the dtype of each receiver, and the body reads the columns of `table` too. A receiver of
    /// another dtype, which Polars refuses, gives no element.
    #[must_use]
    pub fn of_the_elements(body: Body, receivers: &[DataType], table: SchemaRef) -> Self {
        let values = receivers
            .iter()
            .filter_map(|dtype| match (body, dtype) {
                (Body::ListElements, DataType::List(inner))
                | (Body::ArrayElements, DataType::Array(inner, _)) => Some((**inner).clone()),
                (Body::PrefixElements, dtype) => Some(dtype.clone()),
                _ => None,
            })
            .map(|dtype| (PlSmallStr::EMPTY, dtype))
            .collect();
        Self {
            values,
            table: Some(table),
        }
    }

    /// The dtypes Polars resolves `part`, a part of a struct body, to: that of each column it
    /// gives, over a `Struct` of the dtype `fields`, inside a body of the elements of `elements`
    /// where one stands around, and on the table of `probe` otherwise. `None` where Polars refuses
    /// the part.
    #[must_use]
    pub fn over_a_struct(
        elements: Option<&Self>,
        probe: &LazyFrame,
        fields: &DataType,
        part: &Expr,
    ) -> Option<Vec<DataType>> {
        let over_the_struct = Scalar::null(fields.clone())
            .lit()
            .struct_()
            .eval(vec![named_apart(part.clone(), "")]);
        let given = match elements {
            Some(scope) => scope.resolved(&over_the_struct)?,
            None => {
                let mut frame = probe.clone().select([over_the_struct]);
                let schema = frame.collect_schema().ok()?;
                schema.iter().map(|(_, dtype)| dtype.clone()).collect()
            }
        };
        let mut dtypes: Vec<DataType> = Vec::new();
        for held in given {
            let DataType::Struct(fields) = held else {
                return None;
            };
            dtypes.extend(fields.iter().map(|field| field.dtype().clone()));
        }
        dtypes.dedup();
        Some(dtypes)
    }

    /// Whether the scope holds no column of values, so that it looks no part up.
    #[must_use]
    pub(crate) fn holds_no_values(&self) -> bool {
        self.values.is_empty()
    }

    /// The dtypes Polars resolves `part` of the body to over the values of the scope: one where
    /// the values of each column give the same, and one for each run of columns that differs
    /// where they do not, none where the part gives no column. `None` where the scope holds no
    /// column of values, or Polars refuses the part for one of them.
    #[must_use]
    pub fn resolved(&self, part: &Expr) -> Option<Vec<DataType>> {
        if self.holds_no_values() {
            return None;
        }
        let mut dtypes = self
            .dtypes_of(part)
            .into_iter()
            .collect::<Option<Vec<_>>>()?;
        dtypes.dedup();
        Some(dtypes)
    }

    /// The dtype Polars resolves for `prefix`, a part of the body from its root, over the values of
    /// each column, in the order of the columns, one for each column that the part gives there:
    /// `None` where it refuses.
    #[must_use]
    pub fn dtypes_of(&self, prefix: &Expr) -> Vec<Option<DataType>> {
        self.values
            .iter()
            .flat_map(|(name, dtype)| {
                self.dtypes_over(name, dtype, prefix)
                    .unwrap_or_else(|| vec![None])
            })
            .collect()
    }

    /// The dtype of each column that Polars resolves `prefix` to over values of the dtype
    /// `dtype`, which a `pivot` names `name`, and `None` where it refuses `prefix`.
    fn dtypes_over(
        &self,
        name: &PlSmallStr,
        dtype: &DataType,
        prefix: &Expr,
    ) -> Option<Vec<Option<DataType>>> {
        let Some(table) = &self.table else {
            // A pivot evaluates the aggregate against the values of a group, which stand in it
            // in the place of `element()`, under the name of their column.
            let schema: Schema = [Field::new(name.clone(), dtype.clone())]
                .into_iter()
                .collect();
            let part = over_the_values(prefix.clone(), &col(name.clone())).ok()?;
            let mut frame = DataFrame::empty_with_schema(&schema)
                .lazy()
                .select([named_apart(part, "given")]);
            let schema = frame.collect_schema().ok()?;
            return Some(schema.iter_values().cloned().map(Some).collect());
        };
        // The elements come of a literal list, which adds no column to the table that the body
        // reads.
        let lists = Scalar::null(DataType::List(Box::new(dtype.clone()))).lit();
        let mut frame = DataFrame::empty_with_schema(table)
            .lazy()
            .select([named_apart(lists.list().eval(prefix.clone()), "given")]);
        let schema = frame.collect_schema().ok()?;
        Some(
            schema
                .iter_values()
                .map(|given| match given {
                    DataType::List(inner) => Some((**inner).clone()),
                    _ => None,
                })
                .collect(),
        )
    }
}
