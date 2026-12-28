//! Cross-platform command resolution for `argus run` child processes.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{Context, Result};
use tokio::process::{Child, Command};

/// Build a child process command: resolve the program, inherit cwd, merge sandbox env.
pub fn build_run_command(
    argv: &[String],
    sandbox_env: &HashMap<String, String>,
) -> Result<Command> {
    Ok(base_command(argv, sandbox_env)?)
}

/// Child spawned paused until intercept + PID registration complete.
pub struct PausedSpawn {
    #[cfg(unix)]
    pub(crate) pid: u32,
    #[cfg(windows)]
    pub(crate) child: Child,
    pub(crate) gate: Option<SpawnGate>,
}

impl PausedSpawn {
    pub fn id(&self) -> u32 {
        #[cfg(unix)]
        {
            self.pid
        }
        #[cfg(windows)]
        {
            self.child.id().unwrap_or(0)
        }
        #[cfg(not(any(unix, windows)))]
        {
            0
        }
    }
}

impl Drop for PausedSpawn {
    fn drop(&mut self) {
        if self.gate.take().is_none() {
            return;
        }
        // Still paused — kill so early `?` failures cannot leave a stopped child.
        #[cfg(unix)]
        {
            let pid = nix::unistd::Pid::from_raw(self.pid as i32);
            let _ = nix::sys::signal::kill(pid, nix::sys::signal::Signal::SIGKILL);
            let _ = nix::sys::wait::waitpid(pid, None);
        }
        #[cfg(windows)]
        {
            let _ = self.child.start_kill();
            // Best-effort reap without an async runtime in Drop.
            for _ in 0..50 {
                match self.child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
                    Err(_) => break,
                }
            }
        }
    }
}

pub(crate) enum SpawnGate {
    #[cfg(unix)]
    UnixStopped,
    #[cfg(windows)]
    WindowsSuspended,
}

/// Spawn the child paused until intercept + PID registration complete.
pub fn spawn_paused(
    argv: &[String],
    sandbox_env: &HashMap<String, String>,
) -> Result<PausedSpawn> {
    #[cfg(unix)]
    {
        return unix::spawn_paused_unix(argv, sandbox_env);
    }
    #[cfg(windows)]
    {
        return windows::spawn_paused_windows(argv, sandbox_env);
    }
    #[cfg(not(any(unix, windows)))]
    {
        anyhow::bail!("paused spawn is not supported on this platform")
    }
}

pub fn release_paused_child(paused: &mut PausedSpawn) -> Result<()> {
    match paused.gate.take() {
        #[cfg(unix)]
        Some(SpawnGate::UnixStopped) => unix::continue_paused(paused.pid),
        #[cfg(windows)]
        Some(SpawnGate::WindowsSuspended) => {
            let pid = paused
                .child
                .id()
                .context("paused child has no pid")?;
            windows::resume_suspended_process(pid)
        }
        None => Ok(()),
    }
}

/// Wait for a previously paused (then released) child; forwards SIGINT/SIGTERM on Unix.
pub async fn wait_paused_child(paused: &mut PausedSpawn) -> Result<i32> {
    #[cfg(unix)]
    {
        unix::wait_unix_pid(paused.pid).await
    }
    #[cfg(windows)]
    {
        windows::wait_with_signals_child(&mut paused.child).await
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = paused;
        anyhow::bail!("wait_paused_child unsupported")
    }
}

/// Wait for a normal (non-paused) tokio child with signal forwarding.
pub async fn wait_with_signals_child(child: &mut Child) -> Result<i32> {
    #[cfg(unix)]
    {
        unix::wait_with_signals_child(child).await
    }
    #[cfg(windows)]
    {
        windows::wait_with_signals_child(child).await
    }
    #[cfg(not(any(unix, windows)))]
    {
        Ok(child.wait().await?.code().unwrap_or(1))
    }
}

pub(crate) fn base_command(argv: &[String], sandbox_env: &HashMap<String, String>) -> Result<Command> {
    let program = argv.first().context("empty command")?;
    let resolved = resolve_program(program).with_context(|| {
        format!(
            "could not resolve program `{program}` (use an absolute path or ensure it is on PATH)"
        )
    })?;

    let cwd = std::env::current_dir().context("could not read current working directory")?;

    let mut cmd = Command::new(&resolved);
    cmd.args(&argv[1..]);
    cmd.current_dir(&cwd);
    for (key, value) in sandbox_env {
        if key.contains('\0') || value.contains('\0') {
            continue;
        }
        cmd.env(key, value);
    }
    cmd.stdin(Stdio::inherit());
    cmd.stdout(Stdio::inherit());
    cmd.stderr(Stdio::inherit());

    #[cfg(unix)]
    {
        cmd.process_group(0);
    }

    Ok(cmd)
}

/// Resolve an executable: absolute/relative paths first, then PATH (+ PATHEXT on Windows).
pub fn resolve_program(program: &str) -> Result<PathBuf> {
    let path = Path::new(program);

    if path.is_absolute() || looks_like_path(program) {
        return resolve_existing_file(path);
    }

    if path.is_file() {
        return Ok(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()));
    }

    search_path(program)
}

fn looks_like_path(program: &str) -> bool {
    program.contains('/') || program.contains('\\') || program.starts_with('.')
}

fn resolve_existing_file(path: &Path) -> Result<PathBuf> {
    if path.is_file() {
        return Ok(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()));
    }

    #[cfg(windows)]
    if path.extension().is_none() {
        for ext in windows::windows_pathext() {
            let ext_clean = ext.trim_start_matches('.');
            let candidate = path.with_extension(ext_clean);
            if candidate.is_file() {
                return Ok(candidate
                    .canonicalize()
                    .unwrap_or_else(|_| candidate.to_path_buf()));
            }
        }
    }

    anyhow::bail!("executable not found: {}", path.display())
}

fn search_path(program: &str) -> Result<PathBuf> {
    let path_var = std::env::var("PATH").unwrap_or_default();

    #[cfg(windows)]
    let extensions = windows::windows_search_extensions(program);
    #[cfg(not(windows))]
    let extensions = vec![String::new()];

    #[cfg(windows)]
    let sep = ';';
    #[cfg(not(windows))]
    let sep = ':';

    for dir in path_var.split(sep).filter(|d| !d.is_empty()) {
        let dir = Path::new(dir.trim_matches('"'));
        for ext in &extensions {
            let candidate = if ext.is_empty() {
                dir.join(program)
            } else {
                dir.join(format!("{program}{ext}"))
            };
            if candidate.is_file() {
                return Ok(candidate
                    .canonicalize()
                    .unwrap_or_else(|_| candidate.to_path_buf()));
            }
        }
    }

    anyhow::bail!("program not found: {program}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_absolute_existing_file() {
        #[cfg(windows)]
        let p = PathBuf::from(r"C:\Windows\System32\cmd.exe");
        #[cfg(not(windows))]
        let p = PathBuf::from("/bin/sh");
        if p.is_file() {
            let resolved = resolve_program(p.to_str().unwrap()).unwrap();
            assert!(resolved.is_file());
        }
    }

    #[test]
    fn bare_name_searches_path() {
        #[cfg(windows)]
        let name = "cmd.exe";
        #[cfg(not(windows))]
        let name = "sh";
        if resolve_program(name).is_ok() {
            assert!(resolve_program(name).unwrap().is_file());
        }
    }

    #[cfg(unix)]
    #[test]
    fn paused_spawn_release_runs_true() {
        let env = HashMap::new();
        let true_bin = if Path::new("/bin/true").is_file() {
            "/bin/true"
        } else {
            "/usr/bin/true"
        };
        let mut paused = spawn_paused(&[true_bin.into()], &env).expect("spawn paused");
        assert!(paused.id() > 0);
        release_paused_child(&mut paused).expect("release");
        let status = nix::sys::wait::waitpid(
            nix::unistd::Pid::from_raw(paused.id() as i32),
            None,
        )
        .expect("wait");
        match status {
            nix::sys::wait::WaitStatus::Exited(_, 0) => {}
            other => panic!("unexpected status: {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn paused_spawn_drop_without_release_kills_child() {
        let env = HashMap::new();
        let sleep_bin = if Path::new("/bin/sleep").is_file() {
            "/bin/sleep"
        } else {
            "/usr/bin/sleep"
        };
        let paused = spawn_paused(&[sleep_bin.into(), "60".into()], &env).expect("spawn paused");
        let pid = paused.id();
        assert!(pid > 0);
        drop(paused);
        // Give the kernel a moment to reap; child must not remain stoppable forever.
        std::thread::sleep(std::time::Duration::from_millis(50));
        let alive = nix::sys::signal::kill(
            nix::unistd::Pid::from_raw(pid as i32),
            None,
        )
        .is_ok();
        assert!(!alive, "paused child pid={pid} should be dead after Drop");
    }
}
