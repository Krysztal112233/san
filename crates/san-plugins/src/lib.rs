use std::path::PathBuf;

use san_core::Provider;

pub fn discover(extra_search_path: &[PathBuf]) -> Vec<Box<dyn Provider>> {
    tracing::debug!(
        search_path = ?extra_search_path,
        "plugin discovery not implemented yet"
    );
    Vec::new()
}
