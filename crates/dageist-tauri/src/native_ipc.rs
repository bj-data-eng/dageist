//! Offloads synchronous engine work for the native command executor.

use crate::sample_table::ErrorView;

/// Runs the same synchronous command body that the bridge can call from its connection thread.
pub(crate) async fn blocking<T>(
    command: impl FnOnce() -> Result<T, ErrorView> + Send + 'static,
) -> Result<T, ErrorView>
where
    T: Send + 'static,
{
    tauri::async_runtime::spawn_blocking(command)
        .await
        .map_err(|error| ErrorView::new(format!("running a native command: {error}")))?
}
