//! Unix paused-spawn and wait helpers.

use std::collections::HashMap;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;

use anyhow::{Context, Result};
use nix::sys::signal::{kill, raise, Signal};
use nix::sys::wait::{waitpid, WaitPidFlag, WaitStatus};
use nix::unistd::{execvp, fork, ForkResult, Pid};
use tokio::process::Child;
use tokio::signal::unix::{signal, SignalKind};

use super::{resolve_program, PausedSpawn, SpawnGate};

pub(crate) fn continue_paused(pid: u32) -> Result<()> {
    kill(Pid::from_raw(pid as i32), Signal::SIGCONT).context("failed to SIGCONT paused child")?;
    Ok(())
}

pub(crate) async fn wait_unix_pid(pid: u32) -> Result<i32> {
    let nix_pid = Pid::from_raw(pid as i32);
    let mut sigint = signal(SignalKind::interrupt()).ok();
    let mut sigterm = signal(SignalKind::terminate()).ok();

    let wait_fut = tokio::task::spawn_blocking(move || waitpid(nix_pid, Some(WaitPidFlag::empty())));
    tokio::pin!(wait_fut);

    loop {
        tokio::select! {
            status = &mut wait_fut => {
                let status = status.context("waitpid task join")??;
                return Ok(match status {
                    WaitStatus::Exited(_, code) => code,
                    WaitStatus::Signaled(_, sig, _) => 128 + (sig as i32),
                    other => {
                        log::debug!("waitpid unexpected status: {other:?}");
                        1
                    }
                });
            }
            _ = async {
                if let Some(s) = &mut sigint { s.recv().await; }
            }, if sigint.is_some() => {
                let _ = kill(nix_pid, Signal::SIGINT);
            }
            _ = async {
                if let Some(s) = &mut sigterm { s.recv().await; }
            }, if sigterm.is_some() => {
                let _ = kill(nix_pid, Signal::SIGTERM);
            }
        }
    }
}

pub(crate) async fn wait_with_signals_child(child: &mut Child) -> Result<i32> {
    let pid = child.id().map(|id| Pid::from_raw(id as i32));
    let mut sigint = signal(SignalKind::interrupt()).ok();
    let mut sigterm = signal(SignalKind::terminate()).ok();

    loop {
        tokio::select! {
            status = child.wait() => {
                return Ok(status?.code().unwrap_or(1));
            }
            _ = async {
                if let Some(s) = &mut sigint { s.recv().await; }
            }, if sigint.is_some() => {
                if let Some(p) = pid {
                    let _ = kill(p, Signal::SIGINT);
                }
            }
            _ = async {
                if let Some(s) = &mut sigterm { s.recv().await; }
            }, if sigterm.is_some() => {
                if let Some(p) = pid {
                    let _ = kill(p, Signal::SIGTERM);
                }
            }
        }
    }
}

/// Unix pause: fork → child SIGSTOP → parent waitpid(WUNTRACED) → later SIGCONT → exec.
/// Avoids Rust `Command::spawn` + blocking `pre_exec` (deadlocks on the exec status pipe).
pub(crate) fn spawn_paused_unix(
    argv: &[String],
    sandbox_env: &HashMap<String, String>,
) -> Result<PausedSpawn> {
    let program = argv.first().context("empty command")?;
    let resolved = resolve_program(program).with_context(|| {
        format!(
            "could not resolve program `{program}` (use an absolute path or ensure it is on PATH)"
        )
    })?;
    let cwd = std::env::current_dir().context("could not read current working directory")?;

    let mut c_argv: Vec<CString> = Vec::with_capacity(argv.len());
    c_argv.push(CString::new(resolved.as_os_str().as_bytes()).context("program path has NUL")?);
    for arg in &argv[1..] {
        c_argv.push(CString::new(arg.as_str()).context("argument has NUL")?);
    }

    // Merge sandbox env into a list applied in the child after fork (before stop/exec).
    let mut env_pairs: Vec<(CString, CString)> = Vec::new();
    for (key, value) in sandbox_env {
        if key.contains('\0') || value.contains('\0') || key.contains('=') {
            continue;
        }
        env_pairs.push((
            CString::new(key.as_str()).context("env key NUL")?,
            CString::new(value.as_str()).context("env value NUL")?,
        ));
    }
    CString::new(cwd.as_os_str().as_bytes()).context("cwd has NUL")?;

    match unsafe { fork() }.context("fork for paused spawn")? {
        ForkResult::Parent { child } => {
            let status = waitpid(child, Some(WaitPidFlag::WUNTRACED))
                .context("waitpid(WUNTRACED) for paused child")?;
            match status {
                WaitStatus::Stopped(_, Signal::SIGSTOP) => Ok(PausedSpawn {
                    pid: child.as_raw() as u32,
                    gate: Some(SpawnGate::UnixStopped),
                }),
                WaitStatus::Exited(_, code) => {
                    anyhow::bail!("paused child exited early with code {code}")
                }
                WaitStatus::Signaled(_, sig, _) => {
                    anyhow::bail!("paused child signaled early with {sig}")
                }
                other => anyhow::bail!("unexpected wait status after SIGSTOP: {other:?}"),
            }
        }
        ForkResult::Child => {
            // Async-signal-safe-ish path: set cwd/env then stop before exec.
            let _ = nix::unistd::chdir(&cwd);
            for (k, v) in &env_pairs {
                // SAFETY: keys/values are NUL-terminated CStrings we own.
                unsafe {
                    libc::setenv(k.as_ptr(), v.as_ptr(), 1);
                }
            }
            let _ = nix::unistd::setpgid(Pid::from_raw(0), Pid::from_raw(0));
            let _ = raise(Signal::SIGSTOP);
            let err = execvp(&c_argv[0], &c_argv);
            // exec failed
            let _ = err;
            unsafe { libc::_exit(127) };
        }
    }
}
