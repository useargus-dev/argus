//! OS process identity helpers (boot ID, liveness) — thin adapter over `argus-process`.

use argus_process::{process_boot_id as raw_boot_id, process_is_alive as raw_alive, ProcessIdError};

use crate::error::{AppError, AppResult};

/// Stable process identity for the lifetime of a process (survives PID reuse).
pub fn process_boot_id(pid: u32) -> AppResult<String> {
    raw_boot_id(pid).map_err(|e| match e {
        ProcessIdError::InvalidPid => AppError::message("PROCESS_ID", "invalid pid"),
        ProcessIdError::Unavailable(p) => AppError::message(
            "PROCESS_ID",
            format!("could not read process identity for pid {p}"),
        ),
    })
}

pub fn process_is_alive(pid: u32) -> bool {
    raw_alive(pid)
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
        assert!(process_boot_id(0).is_err());
        assert!(!process_is_alive(0));
    }
}
