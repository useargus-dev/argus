//! Stable process identity (survives PID reuse) and liveness probes.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProcessIdError {
    #[error("invalid pid")]
    InvalidPid,
    #[error("could not read process identity for pid {0}")]
    Unavailable(u32),
}

/// Stable process identity for the lifetime of a process (survives PID reuse).
pub fn process_boot_id(pid: u32) -> Result<String, ProcessIdError> {
    if pid == 0 {
        return Err(ProcessIdError::InvalidPid);
    }
    read_boot_id(pid).ok_or(ProcessIdError::Unavailable(pid))
}

pub fn process_is_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    probe_alive(pid)
}

#[cfg(target_os = "linux")]
mod boot_id_linux;
#[cfg(target_os = "linux")]
use boot_id_linux::{probe_alive, read_boot_id};

#[cfg(windows)]
mod boot_id_windows;
#[cfg(windows)]
use boot_id_windows::{probe_alive, read_boot_id};

#[cfg(target_os = "macos")]
mod boot_id_macos;
#[cfg(target_os = "macos")]
use boot_id_macos::{probe_alive, read_boot_id};

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn read_boot_id(_pid: u32) -> Option<String> {
    None
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
fn probe_alive(_pid: u32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_process_has_boot_id_and_is_alive() {
        let pid = std::process::id();
        #[cfg(any(target_os = "linux", windows, target_os = "macos"))]
        {
            let boot = process_boot_id(pid).expect("boot id for self");
            assert!(!boot.is_empty());
            assert!(process_is_alive(pid));
        }
        #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
        {
            let _ = process_boot_id(pid);
        }
    }

    #[test]
    fn pid_zero_is_invalid() {
        assert!(matches!(
            process_boot_id(0),
            Err(ProcessIdError::InvalidPid)
        ));
        assert!(!process_is_alive(0));
    }
}
