use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use base64::Engine;
use ipc_client::{
    sandbox_create, sandbox_register_pids, sandbox_revoke, DEFAULT_TIMEOUT, IpcClientError,
};
use intercept::{
    elevation_notice, intercept_spec_for_pids, start_redirector,
};
use argus_process::spawn_watcher;
use clap::Args;

use crate::config::resolve_bucket;
use crate::paths::{argus_home, redirector_path};
use crate::spawn::{
    build_run_command, release_paused_child, spawn_paused, wait_paused_child,
    wait_with_signals_child,
};
use argus_protocol::capture_log;

#[cfg(target_os = "macos")]
use crate::paths::ensure_macos_redirector_installed;

#[derive(Args, Debug)]
pub struct RunArgs {
    /// Bucket UUID or display name
    #[arg(long)]
    pub bucket: Option<String>,
    /// Path to .env file
    #[arg(long, default_value = ".env")]
    pub env: PathBuf,
    /// Print intercept plan without executing
    #[arg(long)]
    pub dry_run: bool,
    /// Inject real secrets without OS capture
    #[arg(long)]
    pub no_proxy: bool,
    /// Command and arguments (use `--` when flags precede the command)
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    pub command: Vec<String>,
}

pub async fn run(args: RunArgs) -> Result<()> {
    if args.command.is_empty() {
        anyhow::bail!("usage: argus run [FLAGS] [--] COMMAND [ARGS...]");
    }

    let bucket = resolve_bucket(args.bucket.as_deref(), &args.env)?;
    let command_preview = Some(args.command.join(" "));
    let cwd = std::env::current_dir()
        .ok()
        .map(|p| p.display().to_string());

    if args.dry_run {
        print_dry_run(&bucket.bucket_id, &args)?;
        return Ok(());
    }

    let session = sandbox_create(
        &bucket.bucket_id,
        &bucket.client_token,
        cwd.as_deref(),
        command_preview.as_deref(),
        args.no_proxy,
        DEFAULT_TIMEOUT,
    )
    .map_err(map_ipc_error)?;

    if args.no_proxy {
        println!(
            "✓ Argus connected (bucket: {}, mode: secrets-only --no-proxy)",
            bucket.bucket_id
        );
    } else {
        println!(
            "✓ Argus connected (bucket: {}, proxy: 127.0.0.1:{})",
            bucket.bucket_id, session.proxy_port
        );
    }
    println!(
        "✓ Sandbox session: {} (expires {})",
        session.session_id, session.expires_at
    );

    if args.no_proxy {
        let code =
            run_child(&session.env, &session.ca_bundle_path, &session.session_id, &args.command)
                .await?;
        let _ = sandbox_revoke(&session.session_id, DEFAULT_TIMEOUT);
        std::process::exit(code);
    }

    if let Some(notice) = elevation_notice() {
        eprintln!("⚠ {notice}");
    }

    if capture_log::enabled() {
        eprintln!(
            "ℹ Capture trace on (stderr). Set ARGUS_CAPTURE_LOG=0 to silence. \
             Proxy/redirector logs: Argus desktop terminal + redirector console (debug build)."
        );
    } else {
        eprintln!(
            "ℹ For capture diagnostics in release builds: $env:ARGUS_CAPTURE_LOG='1' \
             (CLI stderr + desktop proxy; also see ~/.argus/capture-trace.log)"
        );
    }

    let home = argus_home();
    #[cfg(target_os = "macos")]
    let redirector_path = ensure_macos_redirector_installed()
        .context("failed to install Argus Redirector.app")?;
    #[cfg(not(target_os = "macos"))]
    let redirector_path = redirector_path();
    capture_log::log(
        "run",
        format!(
            "install_home={} (exists={})",
            home.display(),
            home.is_dir()
        ),
    );
    capture_log::log(
        "run",
        format!(
            "redirector={} (exists={})",
            redirector_path.display(),
            redirector_path.is_file()
        ),
    );
    #[cfg(windows)]
    {
        let windivert_dll = redirector_path.with_file_name("WinDivert.dll");
        let windivert_sys = redirector_path.with_file_name("WinDivert64.sys");
        capture_log::log(
            "run",
            format!(
                "WinDivert.dll exists={} WinDivert64.sys exists={}",
                windivert_dll.is_file(),
                windivert_sys.is_file()
            ),
        );
    }
    if let Ok(exe) = std::env::current_exe() {
        capture_log::log("run", format!("cli exe={}", exe.display()));
    }
    capture_log::log(
        "run",
        format!(
            "starting redirector → 127.0.0.1:{} ({})",
            session.proxy_port,
            redirector_path.display()
        ),
    );
    let relay_secret = decode_relay_secret(&session.relay_secret);

    let redirector = Arc::new(
        start_redirector(session.proxy_port, Some(&redirector_path), relay_secret)
            .await
            .context("failed to start network redirector")?,
    );
    capture_log::log("run", "redirector IPC connected");

    let tracked_pids: Arc<Mutex<HashSet<u32>>> = Arc::new(Mutex::new(HashSet::new()));

    let mut child_env = session.env.clone();
    apply_sandbox_env(&mut child_env, &session.ca_bundle_path, &session.session_id);
    capture_log::log(
        "run",
        format!(
            "sandbox env keys: {}",
            child_env.keys().cloned().collect::<Vec<_>>().join(", ")
        ),
    );
    if !session.ca_bundle_path.is_empty() {
        capture_log::log("run", format!("CA bundle: {}", session.ca_bundle_path));
    }

    if capture_log::enabled() {
        capture_log::log(
            "run",
            format!(
                "spawn: {} (cwd {})",
                args.command.join(" "),
                std::env::current_dir()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| "?".into())
            ),
        );
    }

    // Spawn paused, register intercept, then release — closes the early-network race.
    let mut paused = spawn_paused(&args.command, &child_env)?;
    let root_pid = paused.id();
    capture_log::log("run", format!("spawned paused child pid={root_pid}"));
    capture_log::log(
        "run",
        format!(
            "trace file: {}",
            capture_log::trace_log_hint().unwrap_or_else(|| "(unavailable)".into())
        ),
    );

    sandbox_register_pids(&session.session_id, &[root_pid], DEFAULT_TIMEOUT)
        .map_err(map_ipc_error)?;
    capture_log::log(
        "run",
        format!("registered sandbox pids for session {}", session.session_id),
    );

    {
        let mut pids = tracked_pids.lock().unwrap();
        pids.insert(root_pid);
        redirector
            .set_intercept(&intercept_spec_for_pids(
                &pids.iter().copied().collect::<Vec<_>>(),
            ))
            .context("failed to set intercept spec")?;
        capture_log::log(
            "run",
            format!("redirector intercept spec: Include PID {root_pid}"),
        );
    }

    release_paused_child(&mut paused).context("failed to release paused child")?;
    capture_log::log("run", "child released after PID register + intercept");

    let session_id = session.session_id.clone();
    let pids_for_watcher = tracked_pids.clone();
    let redirector_for_watcher = redirector.clone();
    let watcher = spawn_watcher(root_pid, move |fresh| {
        if let Err(e) = sandbox_register_pids(&session_id, &fresh, DEFAULT_TIMEOUT) {
            capture_log::log(
                "run",
                format!("watcher: sandbox_register_pids failed: {e}"),
            );
        }
        if let Ok(mut pids) = pids_for_watcher.lock() {
            for pid in &fresh {
                pids.insert(*pid);
            }
            let spec = intercept_spec_for_pids(&pids.iter().copied().collect::<Vec<_>>());
            if let Err(e) = redirector_for_watcher.set_intercept(&spec) {
                capture_log::log("run", format!("watcher: set_intercept failed: {e}"));
            }
        }
    });

    let exit_code = wait_paused_child(&mut paused).await?;
    watcher.stop();
    redirector.stop().await;
    let _ = sandbox_revoke(&session.session_id, DEFAULT_TIMEOUT);
    std::process::exit(exit_code);
}

fn decode_relay_secret(raw: &str) -> Option<[u8; 32]> {
    if raw.is_empty() {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw.trim())
        .ok()?;
    if bytes.len() != 32 {
        return None;
    }
    let mut secret = [0u8; 32];
    secret.copy_from_slice(&bytes);
    Some(secret)
}

fn print_dry_run(bucket_id: &str, args: &RunArgs) -> Result<()> {
    println!("Dry run — argus run plan:");
    println!("  Bucket:     {bucket_id}");
    println!("  Env file:   {}", args.env.display());
    println!("  Install home: {}", argus_home().display());
    if let Ok(env) = std::env::var("ARGUS_HOME") {
        if PathBuf::from(&env) != argus_home() {
            println!("  ARGUS_HOME:   {env} (ignored; install layout wins — set ARGUS_FORCE_HOME=1 to override)");
        }
    }
    println!("  Redirector: {}", redirector_path().display());
    if args.no_proxy {
        println!("  Mode:       secrets-only (--no-proxy, no OS capture)");
    } else if let Some(notice) = elevation_notice() {
        println!("  Privilege:  {notice}");
    } else {
        println!("  Privilege:  OK (already elevated)");
    }
    println!("  Command:    {}", args.command.join(" "));
    Ok(())
}

fn apply_sandbox_env(env: &mut HashMap<String, String>, ca: &str, session: &str) {
    env.insert("ARGUS_SANDBOX".into(), "1".into());
    env.insert("ARGUS_SANDBOX_SESSION".into(), session.to_string());
    if !ca.is_empty() {
        env.insert("SSL_CERT_FILE".into(), ca.to_string());
        env.insert("REQUESTS_CA_BUNDLE".into(), ca.to_string());
        env.insert("NODE_EXTRA_CA_CERTS".into(), ca.to_string());
        env.insert("CURL_CA_BUNDLE".into(), ca.to_string());
    }
}

async fn run_child(
    env: &HashMap<String, String>,
    ca: &str,
    session_id: &str,
    command: &[String],
) -> Result<i32> {
    let mut child_env = env.clone();
    apply_sandbox_env(&mut child_env, ca, session_id);
    let mut cmd = build_run_command(command, &child_env)?;
    let mut child = cmd.spawn().with_context(|| {
        format!(
            "failed to spawn `{}`",
            command.first().unwrap_or(&"?".into())
        )
    })?;
    wait_with_signals_child(&mut child).await
}

fn map_ipc_error(err: IpcClientError) -> anyhow::Error {
    match err {
        IpcClientError::SocketNotFound { path, hint } => {
            anyhow::anyhow!("Start Argus and sign in. IPC socket not found at {path}. {hint}")
        }
        IpcClientError::Api { code, message } if code == "PROXY_DISABLED" => {
            anyhow::anyhow!("Enable Argus Proxy on this bucket in the Argus app. {message}")
        }
        other => anyhow::Error::from(other),
    }
}
