use std::sync::Arc;

use base64::Engine;
use tauri::AppHandle;

use crate::error::AppError;
use crate::infra::db::{buckets, client_grants};
use crate::ipc::peer::VerifiedClient;
use crate::ipc::protocol::{
    SandboxCreateRequest, SandboxListRequest, SandboxRegisterPidsRequest, SandboxRevokeRequest,
    SandboxSessionInfo, IpcResponse,
};
use crate::messages;
use crate::proxy::ProxyRuntime;
use crate::sandbox::approval::{request_client_grant, GrantInsertDetails, GrantRequest};
use crate::sandbox::db::with_session_db;
use crate::sandbox::service::{
    create_sandbox_session, list_active_sessions, register_session_pids, revoke_sandbox_session,
};
use crate::sessions::PendingApprovalStore;
use crate::state::AppState;

use super::touch_activity;

pub(super) async fn process_sandbox_create(
    app: &AppHandle,
    pending_store: &Arc<PendingApprovalStore>,
    state: &tauri::State<'_, AppState>,
    peer: &VerifiedClient,
    req: SandboxCreateRequest,
) -> Result<IpcResponse, AppError> {
    let request_id = req.request_id.clone();
    let fingerprint = peer.fingerprint.clone();
    let _token_hash = buckets::hash_token(&req.client_token);
    let no_proxy = req.no_proxy;

    let proxy_check = with_session_db(state, |conn, _| {
        let meta = buckets::verify_client_token(conn, &req.bucket_id, &req.client_token)?;
        if no_proxy {
            return Ok((
                meta.name.clone(),
                meta.access_ttl_minutes,
                meta.proxy_port.unwrap_or(0),
                false,
            ));
        }
        if !meta.proxy_enabled {
            return Err(AppError::message(
                "PROXY_DISABLED",
                messages::proxy_disabled(&meta.name),
            ));
        }
        let port = meta.proxy_port.ok_or_else(|| {
            AppError::message("PROXY_DISABLED", messages::proxy_port_missing(&meta.name))
        })?;
        Ok((meta.name.clone(), meta.access_ttl_minutes, port, true))
    })?;

    let (bucket_name, access_ttl, proxy_port, start_proxy) = proxy_check;

    let grant_id = request_client_grant(
        app,
        pending_store,
        state,
        GrantRequest {
            request_id: &request_id,
            bucket_id: &req.bucket_id,
            bucket_name: &bucket_name,
            client_token: &req.client_token,
            fingerprint: &fingerprint,
            access_ttl,
            peer,
            client_label: Some("argus run"),
            grant_details: GrantInsertDetails {
                cwd: Some(peer.cwd.clone()),
                exe_path: Some(peer.exe_path.clone()),
                git_remote: peer.git_remote.clone(),
                run_args: req.command_preview.clone(),
            },
        },
    )
    .await?;

    let (session, env, ca_bundle_path, relay_secret) = with_session_db(state, |conn, value_key| {
        let ttl = client_grants::access_ttl_minutes(conn, access_ttl)?;
        create_sandbox_session(
            conn,
            value_key,
            &req.bucket_id,
            &grant_id,
            &fingerprint,
            req.command_preview.as_deref(),
            ttl,
            proxy_port,
            &req.client_token,
            no_proxy,
        )
    })?;

    let relay_secret_b64 = base64::engine::general_purpose::STANDARD.encode(relay_secret);

    if start_proxy && proxy_port > 0 {
        let _ = ProxyRuntime::ensure_bucket_running(app, &req.bucket_id, proxy_port);
    }
    touch_activity(state);

    Ok(IpcResponse::Ok {
        request_id,
        session_id: Some(session.id),
        proxy_port: if start_proxy { Some(proxy_port) } else { None },
        expires_at: Some(session.expires_at),
        env,
        ca_bundle_path: Some(ca_bundle_path),
        proxy: None,
        sessions: None,
        relay_secret: if no_proxy {
            None
        } else {
            Some(relay_secret_b64)
        },
    })
}

pub(super) async fn process_sandbox_register_pids(
    state: &tauri::State<'_, AppState>,
    peer: &VerifiedClient,
    req: SandboxRegisterPidsRequest,
) -> Result<IpcResponse, AppError> {
    with_session_db(state, |conn, _| {
        register_session_pids(conn, &peer.fingerprint, &req.session_id, &req.pids)
    })?;
    Ok(IpcResponse::Ok {
        request_id: req.request_id,
        env: Default::default(),
        proxy: None,
        session_id: None,
        proxy_port: None,
        expires_at: None,
        ca_bundle_path: None,
        sessions: None,
        relay_secret: None,
    })
}

pub(super) async fn process_sandbox_revoke(
    state: &tauri::State<'_, AppState>,
    peer: &VerifiedClient,
    req: SandboxRevokeRequest,
) -> Result<IpcResponse, AppError> {
    with_session_db(state, |conn, _| {
        revoke_sandbox_session(conn, &peer.fingerprint, &req.session_id)
    })?;
    Ok(IpcResponse::Ok {
        request_id: req.request_id,
        env: Default::default(),
        proxy: None,
        session_id: None,
        proxy_port: None,
        expires_at: None,
        ca_bundle_path: None,
        sessions: None,
        relay_secret: None,
    })
}

pub(super) async fn process_sandbox_list(
    state: &tauri::State<'_, AppState>,
    peer: &VerifiedClient,
    req: SandboxListRequest,
) -> Result<IpcResponse, AppError> {
    let sessions = with_session_db(state, |conn, _| {
        list_active_sessions(conn, &peer.fingerprint)
    })?;
    let sessions = sessions
        .into_iter()
        .map(|s| SandboxSessionInfo {
            session_id: s.session_id,
            bucket_id: s.bucket_id,
            command_preview: s.command_preview,
            expires_at: s.expires_at,
            pids: s.pids,
        })
        .collect();
    Ok(IpcResponse::Ok {
        request_id: req.request_id,
        env: Default::default(),
        proxy: None,
        session_id: None,
        proxy_port: None,
        expires_at: None,
        ca_bundle_path: None,
        sessions: Some(sessions),
        relay_secret: None,
    })
}
