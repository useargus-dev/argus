//! Redirector / sidecar path helpers under `$ARGUS_HOME/lib/argus/`.

use std::path::{Path, PathBuf};

use crate::home::argus_home;

pub fn redirector_dir() -> PathBuf {
    argus_home().join("lib").join("argus")
}

/// Installed sidecar path under `dir` (`.exe` on Windows).
pub fn resolve_sidecar_binary(dir: &Path, base_name: &str) -> PathBuf {
    #[cfg(windows)]
    {
        dir.join(format!("{base_name}.exe"))
    }
    #[cfg(not(windows))]
    {
        dir.join(base_name)
    }
}

pub fn linux_redirector_path() -> PathBuf {
    resolve_sidecar_binary(&redirector_dir(), "argus-redirector-linux")
}

pub fn windows_redirector_path() -> PathBuf {
    resolve_sidecar_binary(&redirector_dir(), "argus-redirector-windows")
}

/// Bundled tar of `Argus Redirector.app` shipped under `$ARGUS_HOME/lib/argus/`.
pub fn macos_redirector_app_tar_path() -> PathBuf {
    redirector_dir().join("Argus Redirector.app.tar")
}

/// Installed helper app (System Extension host) — required under `/Applications`.
pub fn macos_redirector_app_path() -> PathBuf {
    PathBuf::from("/Applications/Argus Redirector.app")
}

/// Mach-O binary inside the helper app.
pub fn macos_redirector_executable_path() -> PathBuf {
    macos_redirector_app_path()
        .join("Contents")
        .join("MacOS")
        .join("Argus Redirector")
}

/// Ensure `/Applications/Argus Redirector.app` matches the bundled tar (mtime).
///
/// Set `ARGUS_KEEP_REDIRECTOR=1` to skip unpack (local Xcode builds).
#[cfg(target_os = "macos")]
pub fn ensure_macos_redirector_installed() -> anyhow::Result<PathBuf> {
    use anyhow::Context;
    use std::fs;
    use std::process::Command;

    if std::env::var_os("ARGUS_KEEP_REDIRECTOR").is_some_and(|x| x == "1") {
        let exe = macos_redirector_executable_path();
        if !exe.is_file() {
            anyhow::bail!(
                "ARGUS_KEEP_REDIRECTOR=1 but redirector missing at {}",
                exe.display()
            );
        }
        log::info!("Using existing Argus Redirector (ARGUS_KEEP_REDIRECTOR=1).");
        return Ok(exe);
    }

    let tar_path = macos_redirector_app_tar_path();
    if !tar_path.is_file() {
        anyhow::bail!(
            "Argus Redirector package not found at {}. Reinstall Argus or build crates/redirectors/macos (scripts/build-macos-redirector.sh).",
            tar_path.display()
        );
    }

    let expected_mtime = fs::metadata(&tar_path)
        .and_then(|m| m.modified())
        .with_context(|| format!("failed to read mtime for {}", tar_path.display()))?;

    let info_plist = macos_redirector_app_path()
        .join("Contents")
        .join("Info.plist");
    if let Ok(actual_mtime) = fs::metadata(&info_plist).and_then(|m| m.modified()) {
        if actual_mtime == expected_mtime {
            log::debug!("Existing Argus Redirector.app is up-to-date.");
            return Ok(macos_redirector_executable_path());
        }
        log::info!("Updating Argus Redirector.app...");
    } else {
        log::info!("Installing Argus Redirector.app...");
    }

    let destination = macos_redirector_app_path();
    if destination.exists() {
        fs::remove_dir_all(&destination)
            .with_context(|| format!("failed to remove {}", destination.display()))?;
    }

    let status = Command::new("tar")
        .args([
            "--extract",
            "--file",
            tar_path.to_str().context("tar path not UTF-8")?,
            "--directory",
            "/Applications",
        ])
        .status()
        .context("failed to run tar to unpack Argus Redirector.app")?;
    if !status.success() {
        anyhow::bail!("tar extract of Argus Redirector.app failed with {status}");
    }

    let exe = macos_redirector_executable_path();
    if !exe.is_file() {
        anyhow::bail!(
            "unpack succeeded but executable missing at {}",
            exe.display()
        );
    }

    if let Ok(f) = fs::File::options().write(true).open(&info_plist) {
        let _ = f.set_modified(expected_mtime);
    }

    Ok(exe)
}

#[cfg(not(target_os = "macos"))]
pub fn ensure_macos_redirector_installed() -> anyhow::Result<PathBuf> {
    anyhow::bail!("macOS redirector install is only available on macOS")
}
