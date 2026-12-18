//! Running Polars by hand: the expected results of the tests below are what
//! Polars itself does when the calls are made straight on its API, not
//! through the catalogue or the generator's helpers.

use polars::prelude::{DataFrame, DataType, IntoLazy, LazyFrame};

use dageist_engine_contract::Stage;

/// What Polars did with a query plan on the sample tables.
#[derive(Debug, PartialEq)]
pub(crate) enum Seen {
    /// The schema resolved, the rows ran and so did an empty table: the
    /// dtype of the one column.
    Ran(DataType),
    /// Polars refused it at this stage.
    Refused(Stage),
}

/// Runs the query plan `plan` as Polars does: the schema, then three rows, then none. A panic of
/// Polars is its refusing the rows.
pub(crate) fn see(
    rows: &DataFrame,
    empty: &DataFrame,
    plan: impl Fn(LazyFrame) -> LazyFrame,
) -> Seen {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| seen(rows, empty, &plan)))
        .unwrap_or(Seen::Refused(Stage::Execution))
}

fn seen(rows: &DataFrame, empty: &DataFrame, plan: &dyn Fn(LazyFrame) -> LazyFrame) -> Seen {
    let _session = dageist_polars::PolarsSession::start();
    let mut frame = plan(rows.clone().lazy());
    let Ok(schema) = frame.collect_schema() else {
        return Seen::Refused(Stage::SchemaResolution);
    };
    if frame.collect().is_err() {
        return Seen::Refused(Stage::Execution);
    }
    if plan(empty.clone().lazy()).collect().is_err() {
        return Seen::Refused(Stage::EmptyExecution);
    }
    Seen::Ran(
        schema
            .iter()
            .next()
            .map(|(_, dtype)| dtype.clone())
            .expect("a column"),
    )
}
