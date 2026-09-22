//! ARGUS_HOME / install-layout resolution.

use std::path::{Path, PathBuf};

/// Resolve Argus install home for redirector/sidecar lookup.
///
/// Prefer the install layout next to the running binary. `ARGUS_HOME` is honored
/// only when no install layout is found, and only if the directory is owned by
/// the current user or root and is not world-writable.
///
/// Set `ARGUS_FORCE_HOME=1` together with a valid `ARGUS_HOME` to force the env
/// path even when an install layout exists (tests and advanced overrides).
pub fn argus_home() -> PathBuf {
    if force_home_from_env() {
        if let Ok(env_home) = std::env::var("ARGUS_HOME") {
            let env_path = PathBuf::from(&env_home);
            match validate_argus_home(&env_path) {
                Ok(()) => return env_path,
                Err(reason) => {
                    log::warn!(
                        "ARGUS_FORCE_HOME set but ARGUS_HOME={}: {reason}",
                        env_path.display()
                    );
                }
            }
        }
    }

    if let Some(from_layout) = resolve_install_layout_home() {
        if let Ok(env_home) = std::env::var("ARGUS_HOME") {
            let env_path = PathBuf::from(&env_home);
            if env_path != from_layout {
                log::debug!(
                    "ARGUS_HOME={} ignored in favor of install layout {}",
                    env_path.display(),
                    from_layout.display()
                );
            }
        }
        return from_layout;
    }

    if let Ok(env_home) = std::env::var("ARGUS_HOME") {
        let env_path = PathBuf::from(&env_home);
        match validate_argus_home(&env_path) {
            Ok(()) => return env_path,
            Err(reason) => {
                log::warn!(
                    "ignoring untrusted ARGUS_HOME={}: {reason}",
                    env_path.display()
                );
            }
        }
    }

    fallback_argus_home()
}

fn force_home_from_env() -> bool {
    std::env::var_os("ARGUS_FORCE_HOME").is_some_and(|v| v == "1" || v == "true")
}

fn resolve_install_layout_home() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Ok(path) = crate::registry_windows::read_install_path_registry() {
            return Some(path);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(home) = argus_home_from_sidecar_exe(&exe) {
            return Some(home);
        }
        if let Some(parent) = exe.parent() {
            for home in install_dir_candidates(parent) {
                if home.join("lib").join("argus").exists() {
                    return Some(home);
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(resources) = exe
                .parent() // MacOS
                .and_then(|p| p.parent()) // Contents
                .map(|c| c.join("Resources"))
            {
                if resources.join("lib").join("argus").exists() {
                    return Some(resources);
                }
            }
        }
    }
    None
}

fn fallback_argus_home() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        return PathBuf::from("/Applications/Argus.app/Contents/Resources");
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for candidate in ["/usr/lib/argus", "/opt/Argus"] {
            let path = PathBuf::from(candidate);
            if path.join("lib").join("argus").exists() {
                return path;
            }
        }
        return PathBuf::from("/usr/lib/argus");
    }

    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            return PathBuf::from(local).join("argus");
        }
        PathBuf::from(r"C:\Program Files\argus")
    }

    #[cfg(not(any(unix, windows)))]
    {
        PathBuf::from(".")
    }
}

/// Reject world-writable / foreign-owned ARGUS_HOME (Unix).
/// On Windows: must exist as a directory after canonicalize, and must not live under TEMP.
pub fn validate_argus_home(path: &Path) -> Result<(), String> {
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
    #[cfg(windows)]
    {
        let canon = path
            .canonicalize()
            .map_err(|e| format!("canonicalize failed: {e}"))?;
        if !canon.is_dir() {
            return Err("path is not a directory".into());
        }
        if let Ok(temp) = std::env::temp_dir().canonicalize() {
            if windows_path_under(&temp.to_string_lossy(), &canon.to_string_lossy()) {
                return Err("ARGUS_HOME must not be under the temp directory".into());
            }
        }
    }
    Ok(())
}

/// True when `candidate` is `base` or a path under `base`.
///
/// Prefers canonical paths so symlink escapes cannot pass a lexical prefix check.
/// If canonicalize fails (missing path), falls back to a lexical comparison.
pub fn path_is_under(base: &Path, candidate: &Path) -> bool {
    match (canonicalize_for_compare(base), canonicalize_for_compare(candidate)) {
        (Some(base), Some(candidate)) => path_is_under_lexical(&base, &candidate),
        _ => path_is_under_lexical(base, candidate),
    }
}

fn canonicalize_for_compare(path: &Path) -> Option<PathBuf> {
    if let Ok(c) = path.canonicalize() {
        return Some(c);
    }
    // File may not exist yet (tests / string paths): canonicalize parent + join name.
    let parent = path.parent()?;
    let name = path.file_name()?;
    Some(parent.canonicalize().ok()?.join(name))
}

fn path_is_under_lexical(base: &Path, candidate: &Path) -> bool {
    #[cfg(windows)]
    {
        path_is_under_windows_style(&base.to_string_lossy(), &candidate.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        candidate.starts_with(base)
    }
}

/// Case-insensitive Windows path prefix check (also used in unit tests on non-Windows).
pub fn path_is_under_windows_style(base: &str, candidate: &str) -> bool {
    let base = base.replace('/', "\\").to_lowercase();
    let candidate = candidate.replace('/', "\\").to_lowercase();
    let base = base.trim_end_matches('\\');
    candidate == base || candidate.starts_with(&format!("{base}\\"))
}

#[cfg(windows)]
fn windows_path_under(base: &str, candidate: &str) -> bool {
    path_is_under_windows_style(base, candidate)
}

/// Resolve install root when the running binary lives under `{home}/lib/argus/`.
pub fn argus_home_from_sidecar_exe(exe: &Path) -> Option<PathBuf> {
    let sidecar_dir = exe.parent()?;
    if sidecar_dir.file_name()?.to_str()? != "argus" {
        return None;
    }
    let lib_dir = sidecar_dir.parent()?;
    if lib_dir.file_name()?.to_str()? != "lib" {
        return None;
    }
    lib_dir.parent().map(PathBuf::from)
}

/// Install home for a peer CLI/redirector path when it lives in a valid layout:
/// `{home}/lib/argus/<sidecar>` or `{home}/bin/<cli>` with `{home}/lib/argus` present.
pub fn install_home_for_peer_exe(exe: &Path) -> Option<PathBuf> {
    if let Some(home) = argus_home_from_sidecar_exe(exe) {
        return Some(home);
    }
    let parent = exe.parent()?;
    if parent.file_name()?.to_str()? != "bin" {
        return None;
    }
    let home = parent.parent()?;
    if home.join("lib").join("argus").is_dir() {
        return Some(home.to_path_buf());
    }
    None
}

/// Standalone peer homes must live under the user's home (or `%LOCALAPPDATA%` on Windows)
/// so a same-UID plant outside the user profile (e.g. `/tmp/evil/lib/argus`) is rejected.
pub fn is_allowed_standalone_peer_home(home: &Path) -> bool {
    if let Some(user_home) = dirs::home_dir() {
        if path_is_under(&user_home, home) {
            return true;
        }
    }
    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            if path_is_under(Path::new(&local), home) {
                return true;
            }
        }
    }
    false
}

/// Reject world-writable / foreign-owned peer binaries (Unix). Missing file → false.
pub fn peer_exe_is_trusted_file(path: &Path) -> bool {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(_) => return false,
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let mode = meta.mode();
        if mode & 0o002 != 0 {
            return false;
        }
        let uid = meta.uid();
        let euid = unsafe { libc::geteuid() };
        if uid != euid && uid != 0 {
            return false;
        }
    }
    true
}

fn install_dir_candidates(exe_parent: &Path) -> Vec<PathBuf> {
    let mut candidates = vec![exe_parent.to_path_buf()];
    if exe_parent.file_name().and_then(|n| n.to_str()) == Some("bin") {
        if let Some(grandparent) = exe_parent.parent() {
            candidates.push(grandparent.to_path_buf());
        }
    }
    candidates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn rejects_world_writable_argus_home() {
        let dir = std::env::temp_dir().join(format!("argus-home-ww-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut perms = std::fs::metadata(&dir).unwrap().permissions();
        use std::os::unix::fs::PermissionsExt;
        perms.set_mode(0o777);
        std::fs::set_permissions(&dir, perms).unwrap();
        let err = validate_argus_home(&dir).unwrap_err();
        assert!(err.contains("world-writable"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn accepts_user_owned_argus_home() {
        let dir = std::env::temp_dir().join(format!("argus-home-ok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut perms = std::fs::metadata(&dir).unwrap().permissions();
        use std::os::unix::fs::PermissionsExt;
        perms.set_mode(0o700);
        std::fs::set_permissions(&dir, perms).unwrap();
        validate_argus_home(&dir).expect("user-owned 0700 should pass");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn rejects_argus_home_under_temp() {
        let temp = std::env::temp_dir();
        let dir = temp.join(format!("argus-home-temp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let err = validate_argus_home(&dir).unwrap_err();
        assert!(
            err.contains("temp directory"),
            "expected temp rejection, got: {err}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_home_from_sidecar_and_bin_layout() {
        let home = std::env::temp_dir().join(format!("argus-peer-home-{}", std::process::id()));
        let lib = home.join("lib").join("argus");
        let bin = home.join("bin");
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        let sidecar = lib.join("argus-cli");
        let path_bin = bin.join("argus");
        assert_eq!(argus_home_from_sidecar_exe(&sidecar).as_ref(), Some(&home));
        assert_eq!(install_home_for_peer_exe(&sidecar).as_ref(), Some(&home));
        assert_eq!(install_home_for_peer_exe(&path_bin).as_ref(), Some(&home));
        assert!(install_home_for_peer_exe(Path::new("/usr/bin/argus")).is_none());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn rejects_standalone_home_outside_user_profile() {
        let evil = std::env::temp_dir().join(format!("argus-not-user-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&evil);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&evil).unwrap().permissions();
            perms.set_mode(0o700);
            std::fs::set_permissions(&evil, perms).unwrap();
        }
        // /tmp/... is typically not under $HOME
        if dirs::home_dir().is_some_and(|h| !path_is_under(&h, &evil)) {
            assert!(!is_allowed_standalone_peer_home(&evil));
        }
        let _ = std::fs::remove_dir_all(&evil);
    }
}
