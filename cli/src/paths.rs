use std::path::PathBuf;

pub use argus_paths::argus_home;

#[cfg(target_os = "linux")]
pub use argus_paths::linux_redirector_path;
#[cfg(target_os = "macos")]
pub use argus_paths::{
    ensure_macos_redirector_installed, macos_redirector_app_tar_path,
    macos_redirector_executable_path,
};
#[cfg(windows)]
pub use argus_paths::windows_redirector_path;

/// Path to the platform redirector binary (or Mach-O) used by `argus run` capture.
pub fn redirector_path() -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        return linux_redirector_path();
    }
    #[cfg(windows)]
    {
        return windows_redirector_path();
    }
    #[cfg(target_os = "macos")]
    {
        let exe = macos_redirector_executable_path();
        if exe.is_file() {
            return exe;
        }
        return macos_redirector_app_tar_path();
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        argus_paths::redirector_dir()
    }
}
