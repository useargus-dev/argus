//! Install-home, runtime data dir, and redirector path resolution shared by CLI and desktop.

mod data;
mod home;
mod redirector;

#[cfg(windows)]
mod registry_windows;

pub use data::{argus_data_dir, validate_argus_data_dir};
pub use home::{
    argus_home, argus_home_from_sidecar_exe, install_home_for_peer_exe,
    is_allowed_standalone_peer_home, path_is_under, path_is_under_windows_style,
    peer_exe_is_trusted_file, validate_argus_home,
};
pub use redirector::{
    ensure_macos_redirector_installed, linux_redirector_path, macos_redirector_app_path,
    macos_redirector_app_tar_path, macos_redirector_executable_path, redirector_dir,
    resolve_sidecar_binary, windows_redirector_path,
};
