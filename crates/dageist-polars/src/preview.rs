//! Rendering a native result as displayed rows.

use dageist_catalog::allowed::describe_columns;
use dageist_engine_contract::Preview;
use polars::prelude::{DataFrame, PolarsError};

use crate::polars_types::from_polars_schema;
use crate::strings::str_value;

pub(crate) fn preview_rows(frame: &DataFrame) -> Result<Preview, PolarsError> {
    let mut rows = Vec::with_capacity(frame.height());
    for index in 0..frame.height() {
        let mut cells = Vec::with_capacity(frame.width());
        for column in frame.columns() {
            cells.push(str_value(&column.get(index)?));
        }
        rows.push(cells);
    }
    let columns = describe_columns(&from_polars_schema(frame.schema()));
    Ok(Preview::new(columns, rows))
}
