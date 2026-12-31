//! The scope of a body, an expression that a call evaluates over the elements of a value: what
//! Polars resolves a part of the body against, so that its dtype is known.

use dageist_catalog::{Body, Entry, GroupValues};
use dageist_engine_contract::{Call, Value};
use polars::prelude::{
    DataFrame, DataType, Expr, Field, IntoLazy, LazyFrame, Literal, Scalar, Schema, SchemaRef, col,
};

/// What `element()` stands for in a body, and what else a part of the body reads.
pub struct ElementScope {
    /// The dtypes of the values that `element()` stands for, one for each column of values that
    /// the body is evaluated over.
    values: Vec<DataType>,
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
        let dtypes = table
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
            .map(|(_, dtype)| dtype.clone())
            .collect();
        Some(Self {
            values: dtypes,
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
            .eval(vec![part.clone()]);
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
        (!dtypes.is_empty()).then_some(dtypes)
    }

    /// The dtypes Polars resolves `part` of the body to over the values of the scope: one where
    /// the values of each column give the same, and one for each run of columns that differs
    /// where they do not. `None` where the scope holds no column, or Polars refuses the part for
    /// one of them.
    #[must_use]
    pub fn resolved(&self, part: &Expr) -> Option<Vec<DataType>> {
        let mut dtypes = self
            .dtypes_of(part)
            .into_iter()
            .collect::<Option<Vec<_>>>()?;
        dtypes.dedup();
        (!dtypes.is_empty()).then_some(dtypes)
    }

    /// The dtype Polars resolves for `prefix`, a part of the body from its root, over the values of
    /// each column, in the order of the columns: `None` where it refuses.
    #[must_use]
    pub fn dtypes_of(&self, prefix: &Expr) -> Vec<Option<DataType>> {
        // A pivot evaluates the aggregate against the values of a group, as a list of them is
        // evaluated: what it gives is a list of the dtype it has.
        self.values
            .iter()
            .map(|dtype| {
                let (frame, lists) = match &self.table {
                    // The elements come of a literal list, which adds no column to the table that
                    // the body reads.
                    Some(table) => (
                        DataFrame::empty_with_schema(table),
                        Scalar::null(DataType::List(Box::new(dtype.clone()))).lit(),
                    ),
                    None => {
                        let schema: Schema = [Field::new("values".into(), dtype.clone())]
                            .into_iter()
                            .collect();
                        (
                            DataFrame::empty_with_schema(&schema),
                            col("values").implode(true),
                        )
                    }
                };
                let mut frame = frame
                    .lazy()
                    .select([lists.list().eval(prefix.clone()).alias("given")]);
                match frame.collect_schema().ok()?.get("given")? {
                    DataType::List(inner) => Some((**inner).clone()),
                    _ => None,
                }
            })
            .collect()
    }
}
