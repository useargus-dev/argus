//! Relay OS-captured TCP streams to Argus bucket transparent port.

mod relay;
mod server;

pub use server::{
    elevation_notice, has_capture_privileges, start_linux_redirector, start_macos_redirector,
    start_windows_redirector, RedirectorHandle,
};

use std::path::Path;

#[cfg(target_os = "macos")]
use argus_paths::ensure_macos_redirector_installed;
#[cfg(target_os = "linux")]
use argus_paths::linux_redirector_path;
#[cfg(windows)]
use argus_paths::windows_redirector_path;

pub fn intercept_spec_for_pids(pids: &[u32]) -> String {
    pids.iter()
        .map(|p| p.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

pub async fn start_redirector(
    target_port: u16,
    redirector_override: Option<&Path>,
    relay_secret: Option<[u8; 32]>,
) -> anyhow::Result<RedirectorHandle> {
    #[cfg(target_os = "linux")]
    {
        let path = redirector_override
            .map(Path::to_path_buf)
            .unwrap_or_else(linux_redirector_path);
        start_linux_redirector(path, target_port, relay_secret).await
    }

    #[cfg(windows)]
    {
        let path = redirector_override
            .map(Path::to_path_buf)
            .unwrap_or_else(windows_redirector_path);
        start_windows_redirector(path, target_port, relay_secret).await
    }

    #[cfg(target_os = "macos")]
    {
        let path = if let Some(p) = redirector_override {
            p.to_path_buf()
        } else {
            ensure_macos_redirector_installed()?
        };
        start_macos_redirector(path, target_port, relay_secret).await
    }

    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        let _ = (target_port, redirector_override, relay_secret);
        anyhow::bail!("argus run is not supported on this platform")
    }
}
