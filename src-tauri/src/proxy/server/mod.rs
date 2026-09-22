mod connect_mitm;

use std::io;
use std::sync::Arc;
use std::thread::JoinHandle;

use rusqlite::Connection;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tauri::Manager;

use crate::error::{AppError, AppResult};
use crate::proxy::peer_tcp::peer_pid_from_stream;
use crate::proxy::relay_auth;
use crate::proxy::transparent;
use crate::state::AppState;
use argus_protocol::capture_log;
use argus_protocol::relay_frame;

pub use connect_mitm::handle_mitm_request;

const TLS_HANDSHAKE: u8 = 0x16;

/// First-byte routing for shared bucket listener (library vs transparent).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncomingRoute {
    TransparentTls,
    MaybeHttp,
    NotImplemented,
}

pub fn route_incoming_first_byte(b: u8) -> IncomingRoute {
    if b == TLS_HANDSHAKE {
        IncomingRoute::TransparentTls
    } else if b == b'C' || b == b'c' {
        IncomingRoute::MaybeHttp
    } else {
        IncomingRoute::NotImplemented
    }
}

pub struct BucketProxyContext {
    pub bucket_id: String,
    pub app: tauri::AppHandle,
}

#[derive(Clone)]
pub struct MitmAuditMeta {
    pub session_id: Option<String>,
    pub capture_mode: &'static str,
    pub pid: Option<u32>,
}

impl Default for MitmAuditMeta {
    fn default() -> Self {
        Self {
            session_id: None,
            capture_mode: "explicit",
            pid: None,
        }
    }
}

pub struct ProxyServerHandle {
    shutdown: watch::Sender<bool>,
    join: Option<JoinHandle<()>>,
}

impl ProxyServerHandle {
    pub fn stop(mut self) {
        let _ = self.shutdown.send(true);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

/// Start a per-bucket proxy on a background thread with its own Tokio runtime.
pub fn start_bucket_proxy(
    app: tauri::AppHandle,
    bucket_id: String,
    port: u16,
) -> AppResult<ProxyServerHandle> {
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let ctx = Arc::new(BucketProxyContext {
        bucket_id: bucket_id.clone(),
        app,
    });

    let thread_name = format!("argus-proxy-{port}");
    let join = std::thread::Builder::new()
        .name(thread_name)
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!("bucket proxy {bucket_id}: failed to create runtime: {e}");
                    return;
                }
            };
            if let Err(e) = rt.block_on(run_listener(port, ctx, shutdown_rx)) {
                eprintln!("bucket proxy {bucket_id} on {port} stopped: {e}");
            }
        })
        .map_err(|e| AppError::message("PROXY_ERROR", e.to_string()))?;

    Ok(ProxyServerHandle {
        shutdown: shutdown_tx,
        join: Some(join),
    })
}

async fn run_listener(
    port: u16,
    ctx: Arc<BucketProxyContext>,
    mut shutdown: watch::Receiver<bool>,
) -> io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    loop {
        tokio::select! {
            _ = shutdown.changed() => {
                if *shutdown.borrow() { break; }
            }
            accept = listener.accept() => {
                let (stream, _) = accept?;
                let c = ctx.clone();
                tokio::spawn(async move {
                    let _ = handle_client(stream, c).await;
                });
            }
        }
    }
    Ok(())
}

async fn handle_client(mut stream: TcpStream, ctx: Arc<BucketProxyContext>) -> io::Result<()> {
    let peer = stream.peer_addr().ok();
    let peer_loopback = peer.map(|a| a.ip().is_loopback()).unwrap_or(false);

    let mut first = [0u8; 1];
    let n = stream.read(&mut first).await?;
    if n == 0 {
        return Ok(());
    }

    capture_log::log(
        "proxy",
        format!(
            "accepted from {:?} first_byte=0x{:02x}",
            peer, first[0]
        ),
    );

    let relay_pid = if peer_loopback && first[0] == relay_frame::first_byte() {
        let peer_pid = match peer_pid_from_stream(&stream) {
            Ok(pid) => pid,
            Err(e) => {
                capture_log::log("proxy", format!("relay peer pid resolve failed: {e}"));
                return Ok(());
            }
        };

        let mut rest = [0u8; relay_frame::HEADER_LEN - 1];
        if stream.read_exact(&mut rest).await.is_err() {
            capture_log::log("proxy", "relay header truncated");
            return Ok(());
        }
        let mut hdr = [0u8; relay_frame::HEADER_LEN];
        hdr[0] = first[0];
        hdr[1..].copy_from_slice(&rest);

        let verified_pid = with_db(&ctx, |conn, _| {
            Ok(relay_auth::verify_relay_header(conn, &ctx.bucket_id, peer_pid, &hdr))
        })
        .ok()
        .flatten();

        match verified_pid {
            Some(pid) => {
                let mut tls_first = [0u8; 1];
                if stream.read_exact(&mut tls_first).await.is_err() {
                    capture_log::log("proxy", "TLS byte missing after relay header");
                    return Ok(());
                }
                first = tls_first;
                capture_log::log("proxy", format!("relay header ok pid={pid}"));
                Some(pid)
            }
            None => {
                capture_log::log(
                    "proxy",
                    format!(
                        "relay authentication failed bucket={} tcp_peer_pid={peer_pid} \
                         (see relay-auth / peer-trust lines above; set ARGUS_CAPTURE_LOG=1 in release)",
                        ctx.bucket_id
                    ),
                );
                return Ok(());
            }
        }
    } else {
        None
    };

    if first[0] == TLS_HANDSHAKE {
        let record = connect_mitm::read_tls_first_record(&mut stream, first[0]).await?;
        capture_log::log(
            "proxy",
            format!(
                "transparent TLS record {} B relay_pid={relay_pid:?}",
                record.len()
            ),
        );
        return transparent::handle_transparent(record, stream, ctx, relay_pid).await;
    }

    if first[0] == b'C' || first[0] == b'c' {
        let headers = connect_mitm::read_http_headers_prefixed(&mut stream, vec![first[0]]).await?;
        if headers.is_empty() {
            return Ok(());
        }
        let method = headers
            .first()
            .map(|l| l.split_whitespace().next().unwrap_or(""))
            .unwrap_or("");
        if method.eq_ignore_ascii_case("CONNECT") {
            return connect_mitm::handle_connect(stream, &headers, ctx).await;
        }
        return connect_mitm::handle_plain_http(stream, &headers, ctx).await;
    }

    stream
        .write_all(b"HTTP/1.1 501 Not Implemented\r\nContent-Length: 0\r\n\r\n")
        .await
}

pub fn with_db<T, F>(ctx: &BucketProxyContext, f: F) -> Result<T, ()>
where
    F: FnOnce(&Connection, &[u8; 32]) -> AppResult<T>,
{
    let state = ctx.app.state::<AppState>();
    let inner = state.0.lock().map_err(|_| ())?;
    let pool = inner.db.as_ref().ok_or(())?;
    let vk = inner.value_key().ok_or(())?;
    let conn = pool.lock().map_err(|_| ())?;
    f(&conn, &vk).map_err(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use argus_protocol::relay_frame;

    #[test]
    fn relay_header_peel_before_tls() {
        let secret = [5u8; 32];
        let pid = 35_096u32;
        let hdr = relay_frame::encode_signed(&secret, pid, 1);
        assert_eq!(hdr[0], relay_frame::first_byte());
        assert_eq!(relay_frame::decode_and_verify(&secret, &hdr), Some((pid, 1)));
        let mut combined = hdr.to_vec();
        combined.push(0x16);
        assert_eq!(
            relay_frame::decode_and_verify(&secret, &combined[..relay_frame::HEADER_LEN]),
            Some((pid, 1))
        );
        assert_eq!(combined[relay_frame::HEADER_LEN], 0x16);
    }

    #[test]
    fn first_byte_routes_connect_and_tls() {
        assert_eq!(
            route_incoming_first_byte(0x16),
            IncomingRoute::TransparentTls
        );
        assert_eq!(route_incoming_first_byte(b'C'), IncomingRoute::MaybeHttp);
        assert_eq!(route_incoming_first_byte(b'G'), IncomingRoute::NotImplemented);
    }
}
