//! Tier 1 attestation for loopback relay connections to the bucket proxy.
//!
//! The intercept relay in `argus-cli` opens TCP to `127.0.0.1:{proxy_port}`; the OS
//! redirector forwards captured packets over IPC and does not connect to the proxy directly.
//! Redirector basenames remain allowlisted as defense-in-depth if a future path connects.

use std::path::Path;

use argus_paths::{
    argus_home, install_home_for_peer_exe, is_allowed_standalone_peer_home, path_is_under,
    peer_exe_is_trusted_file, redirector_dir, validate_argus_home,
};
use sysinfo::{Pid, ProcessesToUpdate, System};

pub fn is_trusted_relay_peer(pid: u32) -> bool {
    evaluate_relay_peer_trust(pid).0
}

/// Human-readable trust outcome for capture diagnostics (`ARGUS_CAPTURE_LOG=1`).
pub fn diagnose_relay_peer(pid: u32) -> String {
    evaluate_relay_peer_trust(pid).1
}

fn evaluate_relay_peer_trust(pid: u32) -> (bool, String) {
    if pid == 0 {
        return (false, "relay peer pid=0".into());
    }
    let mut system = System::new();
    let sys_pid = Pid::from_u32(pid);
    system.refresh_processes(ProcessesToUpdate::Some(&[sys_pid]), true);
    let Some(proc) = system.process(sys_pid) else {
        return (false, format!("relay peer pid={pid}: process not found"));
    };
    let Some(exe) = proc.exe() else {
        return (false, format!("relay peer pid={pid}: exe path unavailable"));
    };
    evaluate_relay_exe_trust(&exe.to_string_lossy())
}

pub fn is_trusted_relay_exe_path(exe_path: &str) -> bool {
    evaluate_relay_exe_trust(exe_path).0
}

fn evaluate_relay_exe_trust(exe_path: &str) -> (bool, String) {
    let path = Path::new(exe_path);
    let file_name = relay_exe_basename(exe_path);

    if is_dev_build_path(path) {
        if is_known_relay_exe_name(file_name) {
            return (
                true,
                format!("relay exe trusted (dev build): {}", path.display()),
            );
        }
        return (
            false,
            format!(
                "relay exe not a known sidecar: {} (basename={file_name:?})",
                path.display()
            ),
        );
    }

    if !is_known_relay_exe_name(file_name) {
        return (
            false,
            format!(
                "relay exe not a known sidecar: {} (basename={file_name:?})",
                path.display()
            ),
        );
    }

    let is_redirector = matches!(
        file_name,
        Some("argus-redirector-linux") | Some("argus-redirector-windows.exe")
    );

    let desktop_home = argus_home();
    let desktop_base = if is_redirector {
        redirector_dir()
    } else {
        desktop_home.clone()
    };
    if path_is_under(&desktop_base, path) {
        return (
            true,
            format!(
                "relay exe trusted under {}: {}",
                desktop_base.display(),
                path.display()
            ),
        );
    }

    // Standalone CLI install under the user profile (e.g. ~/.local or %LOCALAPPDATA%\Argus).
    // Redirectors are not trusted from arbitrary prefixes — only desktop redirector_dir above.
    if !is_redirector {
        if let Some(peer_home) = install_home_for_peer_exe(path) {
            if validate_argus_home(&peer_home).is_ok()
                && is_allowed_standalone_peer_home(&peer_home)
                && path_is_under(&peer_home, path)
                && peer_exe_is_trusted_file(path)
            {
                return (
                    true,
                    format!(
                        "relay exe trusted under peer install layout {}: {}",
                        peer_home.display(),
                        path.display()
                    ),
                );
            }
        }
    }

    (
        false,
        format!(
            "relay exe outside install tree: exe={} expected_under={} (ARGUS_HOME={})",
            path.display(),
            desktop_base.display(),
            desktop_home.display()
        ),
    )
}

fn relay_exe_basename(exe_path: &str) -> Option<&str> {
    exe_path
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
}

fn is_known_relay_exe_name(file_name: Option<&str>) -> bool {
    matches!(
        file_name,
        Some("argus")
            | Some("argus-cli")
            | Some("argus-cli.exe")
            | Some("argus.exe")
            // Defense-in-depth: redirectors do not open the proxy TCP today.
            | Some("argus-redirector-linux")
            | Some("argus-redirector-windows.exe")
    )
}

/// Dev builds: parent dir must be `debug` or `release`, grandparent must be `target`.
fn is_dev_build_path(path: &Path) -> bool {
    // Normalize Windows separators so string paths round-trip in unix unit tests.
    let normalized = path.to_string_lossy().replace('\\', "/");
    let path = Path::new(&normalized);
    let parent = match path.parent() {
        Some(p) => p,
        None => return false,
    };
    let profile = match parent.file_name().and_then(|n| n.to_str()) {
        Some(n) => n,
        None => return false,
    };
    if profile != "debug" && profile != "release" {
        return false;
    }
    let grand = match parent.parent() {
        Some(p) => p,
        None => return false,
    };
    grand
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("target"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use argus_paths::path_is_under_windows_style;
    use std::path::PathBuf;
    use std::sync::Mutex;

    static ARGUS_HOME_TEST_LOCK: Mutex<()> = Mutex::new(());

    /// Test install home: under the crate `target/` tree (writable in CI/sandbox, and
    /// typically under `$HOME` so standalone peer-home allowlisting works).
    fn test_install_home(label: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("argus-test-homes")
            .join(format!("{label}-{}", std::process::id()))
    }

    fn with_argus_home<F: FnOnce()>(home: &Path, f: F) {
        let _guard = ARGUS_HOME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = std::fs::create_dir_all(home);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = std::fs::metadata(home) {
                let mut perms = meta.permissions();
                perms.set_mode(0o700);
                let _ = std::fs::set_permissions(home, perms);
            }
        }
        // Force env home so layout/registry cannot win over the test temp tree.
        std::env::set_var("ARGUS_FORCE_HOME", "1");
        std::env::set_var("ARGUS_HOME", home.as_os_str());
        f();
        std::env::remove_var("ARGUS_HOME");
        std::env::remove_var("ARGUS_FORCE_HOME");
    }

    #[test]
    fn accepts_install_paths() {
        let home = test_install_home("trust-test");
        let lib = home.join("lib").join("argus");
        let _ = std::fs::create_dir_all(&lib);
        let cli = lib.join("argus-cli.exe");
        let redirector = lib.join("argus-redirector-windows.exe");
        with_argus_home(&home, || {
            assert!(is_trusted_relay_exe_path(cli.to_string_lossy().as_ref()));
            assert!(is_trusted_relay_exe_path(
                redirector.to_string_lossy().as_ref()
            ));
        });
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(windows)]
    #[test]
    fn accepts_program_files_argus_casing() {
        let home = test_install_home("pf-trust");
        let _ = std::fs::create_dir_all(home.join("bin"));
        let _ = std::fs::create_dir_all(home.join("lib").join("argus"));
        let cli = home.join("bin").join("argus.exe");
        with_argus_home(&home, || {
            let (ok, detail) = evaluate_relay_exe_trust(&cli.to_string_lossy());
            assert!(ok, "{detail}");
        });
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn accepts_install_path_case_insensitive() {
        assert!(path_is_under_windows_style(
            r"C:\Program Files\Argus",
            r"c:\program files\argus\bin\argus.exe",
        ));
        assert!(!path_is_under_windows_style(
            r"C:\Program Files\Argus",
            r"C:\Program Files\Argus-Evil\argus.exe",
        ));
    }

    #[test]
    fn accepts_dev_build_paths() {
        assert!(is_trusted_relay_exe_path(
            r"E:\Projects\argus-project\argus\target\debug\argus-cli.exe"
        ));
        assert!(is_trusted_relay_exe_path(
            "/Users/dev/argus/target/release/argus-cli"
        ));
        // Nested fake path must not match (parent is not debug/release under target).
        assert!(!is_dev_build_path(Path::new(
            "/tmp/evil/target/debug/nested/argus-cli"
        )));
    }

    #[test]
    fn accepts_standalone_prefix_layout_outside_desktop_home() {
        // Must be under the user profile (sandbox can write under the repo; repo is under $HOME).
        let desktop = test_install_home("desktop-home");
        let standalone = test_install_home("standalone-prefix");
        // Ensure these are allowed standalone homes when under $HOME; otherwise skip.
        if !is_allowed_standalone_peer_home(&standalone) {
            let _ = std::fs::remove_dir_all(&desktop);
            let _ = std::fs::remove_dir_all(&standalone);
            return;
        }
        let lib = standalone.join("lib").join("argus");
        let bin = standalone.join("bin");
        let _ = std::fs::create_dir_all(&lib);
        let _ = std::fs::create_dir_all(&bin);
        let _ = std::fs::create_dir_all(&desktop);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for dir in [&desktop, &standalone] {
                if let Ok(meta) = std::fs::metadata(dir) {
                    let mut perms = meta.permissions();
                    perms.set_mode(0o700);
                    let _ = std::fs::set_permissions(dir, perms);
                }
            }
        }
        let cli = lib.join("argus-cli");
        let path_bin = bin.join("argus");
        std::fs::write(&cli, b"x").expect("write cli");
        std::fs::write(&path_bin, b"x").expect("write bin");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for f in [&cli, &path_bin] {
                let mut perms = std::fs::metadata(f).unwrap().permissions();
                perms.set_mode(0o700);
                std::fs::set_permissions(f, perms).unwrap();
            }
        }
        with_argus_home(&desktop, || {
            let (ok_cli, d1) = evaluate_relay_exe_trust(&cli.to_string_lossy());
            assert!(ok_cli, "{d1}");
            let (ok_bin, d2) = evaluate_relay_exe_trust(&path_bin.to_string_lossy());
            assert!(ok_bin, "{d2}");
        });
        let _ = std::fs::remove_dir_all(&desktop);
        let _ = std::fs::remove_dir_all(&standalone);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_standalone_outside_user_home() {
        let desktop = test_install_home("desktop-tmp");
        let evil = std::env::temp_dir().join(format!("argus-evil-{}", std::process::id()));
        let lib = evil.join("lib").join("argus");
        let _ = std::fs::create_dir_all(&lib);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for dir in [&desktop, &evil] {
                if let Ok(meta) = std::fs::metadata(dir) {
                    let mut perms = meta.permissions();
                    perms.set_mode(0o700);
                    let _ = std::fs::set_permissions(dir, perms);
                }
            }
        }
        let cli = lib.join("argus-cli");
        std::fs::write(&cli, b"x").unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&cli).unwrap().permissions();
            perms.set_mode(0o700);
            std::fs::set_permissions(&cli, perms).unwrap();
        }
        with_argus_home(&desktop, || {
            let (ok, detail) = evaluate_relay_exe_trust(&cli.to_string_lossy());
            assert!(!ok, "temp plant should be rejected: {detail}");
        });
        let _ = std::fs::remove_dir_all(&desktop);
        let _ = std::fs::remove_dir_all(&evil);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn accepts_dmg_resources_lib_argus_cli() {
        let home = test_install_home("dmg-trust");
        let lib = home.join("lib").join("argus");
        let _ = std::fs::create_dir_all(&lib);
        let cli = lib.join("argus-cli");
        with_argus_home(&home, || {
            let (ok, detail) = evaluate_relay_exe_trust(&cli.to_string_lossy());
            assert!(ok, "{detail}");
        });
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn dmg_style_argus_home_from_resources() {
        let tmp = test_install_home("dmg-home");
        let resources = tmp.join("Argus.app").join("Contents").join("Resources");
        let lib = resources.join("lib").join("argus");
        let _ = std::fs::create_dir_all(&lib);
        with_argus_home(&resources, || {
            assert_eq!(argus_home(), resources);
            let cli = lib.join("argus-cli");
            assert!(is_trusted_relay_exe_path(&cli.to_string_lossy()));
        });
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn accepts_unix_bin_argus_under_home() {
        let home = test_install_home("bin-trust");
        let bin = home.join("bin");
        let lib = home.join("lib").join("argus");
        let _ = std::fs::create_dir_all(&bin);
        let _ = std::fs::create_dir_all(&lib);
        let path_bin = bin.join("argus");
        let path_cli = lib.join("argus-cli");
        with_argus_home(&home, || {
            let (ok_bin, detail_bin) = evaluate_relay_exe_trust(&path_bin.to_string_lossy());
            assert!(ok_bin, "{detail_bin}");
            let (ok_cli, detail_cli) = evaluate_relay_exe_trust(&path_cli.to_string_lossy());
            assert!(ok_cli, "{detail_cli}");
        });
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn rejects_wrong_directory_same_basename() {
        assert!(!is_trusted_relay_exe_path(
            r"C:\Windows\System32\argus-cli.exe"
        ));
        assert!(!is_trusted_relay_exe_path(
            r"C:\Users\attacker\argus-cli.exe"
        ));
        assert!(!is_trusted_relay_exe_path(r"C:\Users\attacker\bin\argus"));
        assert!(!is_trusted_relay_exe_path(r"C:\Windows\System32\node.exe"));
    }
}
