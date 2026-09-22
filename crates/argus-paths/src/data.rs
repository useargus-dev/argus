//! Runtime data directory (`~/.argus` / `ARGUS_DATA_DIR`).

use std::path::{Path, PathBuf};

/// Resolve the Argus runtime data directory (IPC socket, DB, CA bundle).
///
/// Honors a validated `ARGUS_DATA_DIR` when set; otherwise `~/.argus` (or
/// `./.argus` if the home directory cannot be resolved). Shared by desktop and
/// CLI so IPC paths stay aligned.
///
/// Unlike install home, a not-yet-created override is allowed (desktop creates
/// and hardens it). Existing override dirs must pass [`validate_argus_data_dir`].
/// TEMP is allowed here (test harness / `reset_db`); install `ARGUS_HOME` still
/// rejects TEMP on Windows.
pub fn argus_data_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("ARGUS_DATA_DIR") {
        let env_path = PathBuf::from(&override_dir);
        match validate_argus_data_dir(&env_path) {
            Ok(()) => return env_path,
            Err(reason) => {
                log::warn!(
                    "ignoring untrusted ARGUS_DATA_DIR={}: {reason}",
                    env_path.display()
                );
            }
        }
    }
    default_argus_data_dir()
}

fn default_argus_data_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".argus")
}

/// Validate a runtime data directory override.
///
/// - Empty paths are rejected.
/// - If the path does not exist yet, it is accepted (created later with hardened perms).
/// - If it exists: must be a directory; on Unix must not be world-writable and must be
///   owned by the current user or root.
pub fn validate_argus_data_dir(path: &Path) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("path is empty".into());
    }
    if !path.exists() {
        return Ok(());
    }
    if !path.is_dir() {
        return Err("path is not a directory".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
        let mode = meta.mode();
        if mode & 0o002 != 0 {
            return Err("directory is world-writable".into());
        }
        let uid = meta.uid();
        let euid = unsafe { libc::geteuid() };
        if uid != euid && uid != 0 {
            return Err(format!(
                "directory owned by uid {uid}, not current euid {euid} or root"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static DATA_DIR_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn honors_argus_data_dir_env() {
        let _guard = DATA_DIR_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("argus-data-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Not created yet — override must still be accepted.
        std::env::set_var("ARGUS_DATA_DIR", &dir);
        assert_eq!(argus_data_dir(), dir);
        std::env::remove_var("ARGUS_DATA_DIR");
    }

    #[test]
    fn rejects_empty_argus_data_dir() {
        assert!(validate_argus_data_dir(Path::new("")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_world_writable_existing_data_dir() {
        let dir = std::env::temp_dir().join(format!("argus-data-ww-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut perms = std::fs::metadata(&dir).unwrap().permissions();
        use std::os::unix::fs::PermissionsExt;
        perms.set_mode(0o777);
        std::fs::set_permissions(&dir, perms).unwrap();
        let err = validate_argus_data_dir(&dir).unwrap_err();
        assert!(err.contains("world-writable"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
