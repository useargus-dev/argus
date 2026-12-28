//! Walk process trees and watch for new child PIDs.

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProcessTreeError {
    #[error("process tree walk failed: {0}")]
    Walk(String),
}

/// Collect all descendant PIDs of `root` (including root).
pub fn descendants(root: u32) -> Result<Vec<u32>, ProcessTreeError> {
    let mut all = HashSet::new();
    all.insert(root);
    let mut queue = VecDeque::from([root]);
    while let Some(pid) = queue.pop_front() {
        for child in direct_children(pid)? {
            if all.insert(child) {
                queue.push_back(child);
            }
        }
    }
    Ok(all.into_iter().collect())
}

pub struct WatcherHandle {
    stop: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

impl WatcherHandle {
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for WatcherHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Spawn a background watcher; calls `on_new` when new PIDs appear under `root`.
pub fn spawn_watcher<F>(root: u32, mut on_new: F) -> WatcherHandle
where
    F: FnMut(Vec<u32>) + Send + 'static,
{
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();
    let join = thread::spawn(move || {
        // Seed with root only so children already present (or racing at start)
        // are reported via on_new on the first scan.
        let mut known_set: HashSet<u32> = HashSet::from([root]);
        loop {
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }
            let current = descendants(root).unwrap_or_default();
            let fresh: Vec<u32> = current
                .into_iter()
                .filter(|p| known_set.insert(*p))
                .collect();
            if !fresh.is_empty() {
                on_new(fresh);
            }
            thread::sleep(Duration::from_millis(100));
        }
    });
    WatcherHandle {
        stop,
        join: Some(join),
    }
}

#[cfg(target_os = "linux")]
mod tree_linux;
#[cfg(target_os = "linux")]
use tree_linux::direct_children;

#[cfg(target_os = "macos")]
mod tree_macos;
#[cfg(target_os = "macos")]
use tree_macos::direct_children;

#[cfg(windows)]
mod tree_windows;
#[cfg(windows)]
use tree_windows::direct_children;

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn direct_children(_pid: u32) -> Result<Vec<u32>, ProcessTreeError> {
    Ok(vec![])
}

#[cfg(not(any(unix, windows)))]
fn direct_children(_pid: u32) -> Result<Vec<u32>, ProcessTreeError> {
    Ok(vec![])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn sleep_child_appears_in_descendants() {
        let mut child = Command::new("sleep")
            .arg("30")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn sleep");
        let child_pid = child.id();
        std::thread::sleep(Duration::from_millis(50));
        let root = std::process::id();
        let tree = descendants(root).expect("descendants");
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            tree.contains(&child_pid),
            "expected child {child_pid} in descendants of {root}: {tree:?}"
        );
    }
}
