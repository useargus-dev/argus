mod fetch;
mod sandbox;

use std::sync::Arc;

use tauri::{AppHandle, Manager};

use crate::error::AppError;
use crate::infra::db::ipc_env;
use crate::ipc::peer::VerifiedClient;
use crate::ipc::protocol::{
    parse_incoming, IpcResponse, ParsedIpcRequest, ProxyConfigPayload,
};
use crate::messages;
use crate::sandbox::db::with_session_db;
use crate::sessions::PendingApprovalStore;
use crate::state::AppState;

pub async fn handle_request(
    app: &AppHandle,
    pending_store: &Arc<PendingApprovalStore>,
    peer: &VerifiedClient,
    line: &str,
) -> String {
    let parsed = match parse_incoming(line) {
        Ok(p) => p,
        Err(e) => {
            return IpcResponse::Error {
                request_id: String::new(),
                code: "INVALID_REQUEST".into(),
                message: messages::invalid_request_json(&e.to_string()),
            }
            .to_line();
        }
    };

    let request_id = match &parsed {
        ParsedIpcRequest::FetchEnv(r) => r.request_id.clone(),
        ParsedIpcRequest::SandboxCreate(r) => r.request_id.clone(),
        ParsedIpcRequest::SandboxRegisterPids(r) => r.request_id.clone(),
        ParsedIpcRequest::SandboxRevoke(r) => r.request_id.clone(),
        ParsedIpcRequest::SandboxList(r) => r.request_id.clone(),
        ParsedIpcRequest::Unknown { request_id, .. } => request_id.clone(),
    };

    let state = app.state::<AppState>();
    let signed_in = {
        let inner = match state.0.lock() {
            Ok(g) => g,
            Err(_) => {
                return IpcResponse::Error {
                    request_id,
                    code: "LOCK_ERROR".into(),
                    message: "state poisoned".into(),
                }
                .to_line();
            }
        };
        inner.is_signed_in()
    };

    if !signed_in {
        return IpcResponse::Locked {
            request_id,
            message: messages::locked_signed_out().into(),
        }
        .to_line();
    }

    let result = match parsed {
        ParsedIpcRequest::FetchEnv(req) => {
            fetch::process_fetch_env(app, pending_store, &state, peer, req).await
        }
        ParsedIpcRequest::SandboxCreate(req) => {
            sandbox::process_sandbox_create(app, pending_store, &state, peer, req).await
        }
        ParsedIpcRequest::SandboxRegisterPids(req) => {
            sandbox::process_sandbox_register_pids(&state, peer, req).await
        }
        ParsedIpcRequest::SandboxRevoke(req) => {
            sandbox::process_sandbox_revoke(&state, peer, req).await
        }
        ParsedIpcRequest::SandboxList(req) => {
            sandbox::process_sandbox_list(&state, peer, req).await
        }
        ParsedIpcRequest::Unknown { request_id, msg_type } => Ok(IpcResponse::Error {
            request_id,
            code: "INVALID_REQUEST".into(),
            message: format!("unknown IPC type: {msg_type}"),
        }),
    };

    match result {
        Ok(resp) => resp.to_line(),
        Err(e) => {
            let code = e.code().to_string();
            if code == "APPROVAL_DENIED" || code == "APPROVAL_TIMEOUT" {
                IpcResponse::Denied {
                    request_id,
                    code,
                    message: e.to_string(),
                }
                .to_line()
            } else {
                IpcResponse::Error {
                    request_id,
                    code,
                    message: e.to_string(),
                }
                .to_line()
            }
        }
    }
}

pub(super) fn proxy_payload(
    state: &tauri::State<'_, AppState>,
    bucket_id: &str,
    client_token: &str,
) -> Result<Option<ProxyConfigPayload>, AppError> {
    with_session_db(state, |conn, _| {
        let cfg = ipc_env::resolve_proxy_config(conn, bucket_id, client_token)?;
        Ok(cfg.map(|c| ProxyConfigPayload {
            enabled: c.enabled,
            http_proxy: c.http_proxy,
            https_proxy: c.https_proxy,
            no_proxy: c.no_proxy,
            ca_bundle_path: c.ca_bundle_path,
        }))
    })
}

pub(super) fn touch_activity(state: &tauri::State<'_, AppState>) {
    if let Ok(inner) = state.0.lock() {
        inner.touch_activity();
    }
}
