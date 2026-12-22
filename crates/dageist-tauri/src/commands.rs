//! The commands the application registers with Tauri, in one list.
//!
//! The list gives the invoke handler the application runs on and the commands' names, which the
//! tests hold the bridge's commands and the scheduling of the engine's work against.

/// Declares the commands of the application: the invoke handler that serves them all, and their
/// names, by the name the view invokes each by.
macro_rules! registered {
    ($($module:ident::$command:ident),+ $(,)?) => {
        /// The invoke handler that serves every command of the application. The dialogs are
        /// commands of the application's own windows, so it serves no other runtime's.
        pub fn handler() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
            tauri::generate_handler![$($crate::$module::$command),+]
        }

        /// The name of each command of the application, by the name the view invokes it by.
        #[cfg(test)]
        pub const NAMES: &[&str] = &[$(stringify!($command)),+];
    };
}

registered! {
    identity::core_identity,
    catalogue::operation_catalogue,
    graph::graph,
    startup::retry_engine,
    memory::engine_memory,
    graph::edit_graph,
    graph::set_node_bounds,
    graph::open_workspace,
    dialog::choose_file,
    dialog::choose_folder,
    node::node_inputs,
    node::node_document,
    node::edit_document,
    node::rows_after_step,
    offers::offers_at,
    offers::wraps_at,
    offers::candidate_fits,
    offers::read_literal,
    offers::option_offers,
    offers::step_entries,
    sample_table::open_sample_working_window,
    sample_table::open_sample_result,
    sample_table::table_block,
    windows::open_view_window,
}

#[cfg(test)]
mod tests;
