//! Native rendering of the first few values in a column or connected list.

use dageist_engine_contract::{FIRST_VALUES, FirstValues};
use polars::prelude::{AnyValue, Column, PolarsError, Series};

use crate::strings::str_value;

pub(super) fn first_values_of_column(column: &Column) -> Result<FirstValues, PolarsError> {
    first_values(column.len(), |index| column.get(index))
}

pub(super) fn first_values_of_series(series: &Series) -> Result<FirstValues, PolarsError> {
    first_values(series.len(), |index| series.get(index))
}

fn first_values<'a>(
    length: usize,
    get: impl Fn(usize) -> Result<AnyValue<'a>, PolarsError>,
) -> Result<FirstValues, PolarsError> {
    let shown = (0..length.min(FIRST_VALUES))
        .map(|index| get(index).map(|value| str_value(&value)))
        .collect::<Result<_, _>>()?;
    Ok(FirstValues::new(shown, length.saturating_sub(FIRST_VALUES)))
}
