//! OAuth login Tauri commands

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;

use crate::auth::oauth_server::{start_oauth_login, wait_for_oauth_login, OAuthLoginResult};
use crate::auth::{add_account, load_accounts, AUTH_OPERATION_LOCK};
use crate::types::{AccountInfo, OAuthLoginInfo};

type LoginResult = Result<AccountInfo, String>;

struct PendingOAuth {
    rx: Option<oneshot::Receiver<anyhow::Result<OAuthLoginResult>>>,
    cancelled: Arc<AtomicBool>,
}

// Do not let two starts bind their listeners at the same time or let an
// early cancel slip through the gap between binding and registration.
static LOGIN_START: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static PENDING_OAUTH: Mutex<Option<PendingOAuth>> = Mutex::new(None);

/// Start the OAuth login flow
#[tauri::command]
pub async fn start_login(account_name: String) -> Result<OAuthLoginInfo, String> {
    let _start = LOGIN_START.lock().await;
    // Cancel any previous pending flow so it does not keep the callback port occupied.
    if let Some(previous) = {
        let mut pending = PENDING_OAUTH.lock().unwrap();
        pending.take()
    } {
        previous.cancelled.store(true, Ordering::Relaxed);
    }

    let (info, rx, cancelled) = start_oauth_login(account_name.trim().to_string())
        .await
        .map_err(|e| e.to_string())?;

    // Store the receiver for later
    {
        let mut pending = PENDING_OAUTH.lock().unwrap();
        *pending = Some(PendingOAuth {
            rx: Some(rx),
            cancelled,
        });
    }

    Ok(info)
}

/// Wait for the OAuth login to complete and add the account
#[tauri::command]
pub async fn complete_login() -> Result<AccountInfo, String> {
    claim_login()?.await
}

/// Reserve the receiver synchronously before dispatching a web request.
/// The cancellation handle stays reachable until this exact flow finishes.
pub(crate) fn claim_login() -> Result<impl Future<Output = LoginResult> + Send, String> {
    let (rx, cancelled) = {
        let mut slot = PENDING_OAUTH.lock().unwrap();
        let pending = slot.as_mut().ok_or("No pending OAuth login")?;
        let rx = pending.rx.take().ok_or("Already waiting for OAuth login")?;
        (rx, Arc::clone(&pending.cancelled))
    };
    Ok(async move {
        let result = wait_for_oauth_login(rx).await;
        let _auth_guard = AUTH_OPERATION_LOCK.lock().await;
        let mut slot = PENDING_OAUTH.lock().unwrap();
        // Cancel or a newer login wins even if a successful response was
        // already in flight. Never clear another login's receiver.
        if !slot
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(&p.cancelled, &cancelled))
        {
            return Err("OAuth login cancelled".into());
        }
        slot.take();
        let account = result.map_err(|e| e.to_string())?;
        let stored = add_account(account).map_err(|e| e.to_string())?;
        let store = load_accounts().map_err(|e| e.to_string())?;
        Ok(AccountInfo::from_stored(
            &stored,
            store.active_account_id.as_deref(),
        ))
    })
}

/// Cancel a pending OAuth login
#[tauri::command]
pub async fn cancel_login() -> Result<(), String> {
    let _start = LOGIN_START.lock().await;
    let mut pending = PENDING_OAUTH.lock().unwrap();
    if let Some(pending_oauth) = pending.take() {
        pending_oauth.cancelled.store(true, Ordering::Relaxed);
    }
    Ok(())
}

#[cfg(test)]
#[path = "oauth_tests.rs"]
mod tests;
