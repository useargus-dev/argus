//! Windows paused-spawn and wait helpers.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use tokio::process::Child;
use tokio::signal::windows::{ctrl_break, ctrl_c};

use super::{base_command, PausedSpawn, SpawnGate};

pub(crate) fn spawn_paused_windows(
    argv: &[String],
    sandbox_env: &HashMap<String, String>,
) -> Result<PausedSpawn> {
    let mut cmd = base_command(argv, sandbox_env)?;
    const CREATE_SUSPENDED: u32 = 0x0000_0004;
    cmd.creation_flags(CREATE_SUSPENDED);
    let child = cmd
        .spawn()
        .with_context(|| format!("failed to spawn `{}`", argv.first().unwrap_or(&"?".into())))?;
    Ok(PausedSpawn {
        child,
        gate: Some(SpawnGate::WindowsSuspended),
    })
}

pub(crate) fn resume_suspended_process(pid: u32) -> Result<()> {
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
    };
    use windows_sys::Win32::System::Threading::{
        OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
    };

    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap == INVALID_HANDLE_VALUE {
            anyhow::bail!("CreateToolhelp32Snapshot failed while resuming pid {pid}");
        }
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut resumed = 0u32;
        if Thread32First(snap, &mut entry) != 0 {
            loop {
                if entry.th32OwnerProcessID == pid {
                    let th = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                    if !th.is_null() {
                        let _ = ResumeThread(th);
                        CloseHandle(th);
                        resumed += 1;
                    }
                }
                if Thread32Next(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
        if resumed == 0 {
            anyhow::bail!("no threads resumed for pid {pid}");
        }
    }
    Ok(())
}

pub(crate) async fn wait_with_signals_child(child: &mut Child) -> Result<i32> {
    let mut sig_c = ctrl_c().ok();
    let mut sig_break = ctrl_break().ok();

    loop {
        tokio::select! {
            status = child.wait() => {
                return Ok(status?.code().unwrap_or(1));
            }
            _ = async {
                if let Some(s) = &mut sig_c { s.recv().await; }
            }, if sig_c.is_some() => {
                let _ = child.start_kill();
            }
            _ = async {
                if let Some(s) = &mut sig_break { s.recv().await; }
            }, if sig_break.is_some() => {
                let _ = child.start_kill();
            }
        }
    }
}

pub(crate) fn windows_search_extensions(program: &str) -> Vec<String> {
    if Path::new(program).extension().is_some() {
        return vec![String::new()];
    }
    windows_pathext()
}

pub(crate) fn windows_pathext() -> Vec<String> {
    std::env::var("PATHEXT")
        .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD;.VBS;.VBE;.JS;.JSE;.WSF;.WSH;.MSC;".into())
        .split(';')
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect()
}
