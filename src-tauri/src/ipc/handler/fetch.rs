use std::sync::Arc;

use tauri::AppHandle;

use crate::error::AppError;
use crate::infra::db::{buckets, client_grants, ipc_env};
use crate::ipc::peer::VerifiedClient;
use crate::ipc::protocol::{IpcRequest, IpcResponse};
use crate::sandbox::approval::{request_client_grant, GrantInsertDetails, GrantRequest};
use crate::sandbox::db::with_session_db;
use crate::sandbox::gate;
use crate::sessions::PendingApprovalStore;
use crate::state::AppState;

use super::{proxy_payload, touch_activity};

pub(super) async fn process_fetch_env(
    app: &AppHandle,
    pending_store: &Arc<PendingApprovalStore>,
    state: &tauri::State<'_, AppState>,
    peer: &VerifiedClient,
    req: IpcRequest,
) -> Result<IpcResponse, AppError> {
    let request_id = req.request_id.clone();
    let fingerprint = &peer.fingerprint;
    let token_hash = buckets::hash_token(&req.client_token);

    let (bucket_name, access_ttl, existing_env) = with_session_db(state, |conn, value_key| {
        let meta = buckets::verify_client_token(conn, &req.bucket_id, &req.client_token)?;

        if gate::verify_registered_pid(conn, &req.bucket_id, peer.pid).is_ok() {
            let env = ipc_env::resolve_bucket_env(conn, &req.bucket_id, value_key)?;
            return Ok((meta.name, meta.access_ttl_minutes, Some(env)));
        }

        let ttl = client_grants::access_ttl_minutes(conn, meta.access_ttl_minutes)?;

        if let Some(grant) =
            client_grants::find_active_grant(conn, &req.bucket_id, fingerprint, &token_hash)?
        {
            client_grants::touch_grant(conn, &grant.id)?;
            let env = ipc_env::resolve_bucket_env(conn, &req.bucket_id, value_key)?;
            return Ok((meta.name, ttl, Some(env)));
        }
        Ok((meta.name, ttl, None))
    })?;

    if let Some(env) = existing_env {
        touch_activity(state);
        let proxy = proxy_payload(state, &req.bucket_id, &req.client_token)?;
        return Ok(IpcResponse::Ok {
            request_id,
            env,
            proxy,
            session_id: None,
            proxy_port: None,
            expires_at: None,
            ca_bundle_path: None,
            sessions: None,
            relay_secret: None,
        });
    }

    request_client_grant(
        app,
        pending_store,
        state,
        GrantRequest {
            request_id: &request_id,
            bucket_id: &req.bucket_id,
            bucket_name: &bucket_name,
            client_token: &req.client_token,
            fingerprint,
            access_ttl,
            peer,
            client_label: None,
            grant_details: GrantInsertDetails {
                cwd: Some(peer.cwd.clone()),
                exe_path: Some(peer.exe_path.clone()),
                git_remote: peer.git_remote.clone(),
                run_args: Some(peer.run_args.clone()),
            },
        },
    )
    .await?;

    let env = with_session_db(state, |conn, value_key| {
        ipc_env::resolve_bucket_env(conn, &req.bucket_id, value_key)
    })?;
    touch_activity(state);
    let proxy = proxy_payload(state, &req.bucket_id, &req.client_token)?;
    Ok(IpcResponse::Ok {
        request_id,
        env,
        proxy,
        session_id: None,
        proxy_port: None,
        expires_at: None,
        ca_bundle_path: None,
        sessions: None,
        relay_secret: None,
    })
}
