//! Process identity (boot ID / liveness) and process-tree walking.

mod boot_id;
mod tree;

pub use boot_id::{process_boot_id, process_is_alive, ProcessIdError};
pub use tree::{descendants, spawn_watcher, ProcessTreeError, WatcherHandle};
