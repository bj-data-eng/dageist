//! The scope of a body, an expression that a call evaluates over the elements of a value: what
//! Polars resolves a part of the body against, so that its dtype is known.

use dageist_catalog::{Entry, GroupValues};
use dageist_engine_contract::{Call, Value};
use polars::prelude::{DataFrame, DataType, Expr, Field, IntoLazy, Schema, col};

/// The dtypes of the values that `element()` stands for in a body, one for each column of values
/// that the body is evaluated over.
pub struct ElementScope(Vec<DataType>);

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
        Some(Self(dtypes))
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
        self.0
            .iter()
            .map(|dtype| {
                let schema: Schema = [Field::new("values".into(), dtype.clone())]
                    .into_iter()
                    .collect();
                let mut frame =
                    DataFrame::empty_with_schema(&schema)
                        .lazy()
                        .select([col("values")
                            .implode(true)
                            .list()
                            .eval(prefix.clone())
                            .alias("given")]);
                match frame.collect_schema().ok()?.get("given")? {
                    DataType::List(inner) => Some((**inner).clone()),
                    _ => None,
                }
            })
            .collect()
    }
}
