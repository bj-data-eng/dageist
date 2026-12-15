//! The editor's request for a through-step preview.

use dageist_engine_contract::polars::QueryError;
use dageist_engine_contract::{
    DocumentRuns, EngineContext, Inputs, Preview, Previews, StepId, WorkingRows,
};

use super::model::Document;
use super::run::RowsError;

impl Document {
    /// The rows of the table the step `through` gives, at most `limit` of
    /// them, written as strings, with the steps up to it executed on `working`: a
    /// table held in memory. It is [`Document::rows`] with every cell
    /// formatted.
    ///
    /// # Errors
    ///
    /// When the document has no such step, a step up to it is refused, or
    /// Polars cannot collect or read the rows.
    /// An engine question failure returns [`RowsError::Engine`].
    pub fn preview(
        &self,
        inputs: &Inputs,
        working: &WorkingRows,
        through: &StepId,
        limit: usize,
        engine: EngineContext<'_, impl DocumentRuns + Previews + ?Sized>,
    ) -> Result<Preview, RowsError> {
        let rows = self.rows(inputs, working, through, limit, engine)?;
        engine
            .engine
            .render_preview(engine.request, &rows)
            .map_err(|error| match error {
                QueryError::Rejected(error) => RowsError::Collecting(error),
                QueryError::Engine(error) => RowsError::Engine(error),
            })
    }
}
