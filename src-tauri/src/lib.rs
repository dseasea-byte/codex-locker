//! Codex Locker - Multi-account manager for Codex CLI

pub mod api;
#[cfg(desktop)]
pub mod app_menu;
pub mod auth;
pub mod auto_warmup;
pub mod commands;
pub mod net;
#[cfg(desktop)]
pub mod tray;
pub mod types;
#[cfg(desktop)]
pub mod webview_guard;
pub mod web;

use commands::{
    ack_close_behavior_prompt, add_account_from_file, cancel_codex_session_recovery, cancel_login,
    check_codex_processes, cli_profiles_export, cli_profiles_import, cli_profiles_list,
    cli_profiles_remove, cli_profiles_save, cli_profiles_show, cli_profiles_status,
    cli_profiles_use, complete_close_behavior, complete_login, delete_account,
    export_accounts_full_encrypted_file, export_accounts_slim_text, get_account_reset_credits,
    get_account_usage_stats, get_active_account_info, get_dock_display_mode,
    get_masked_account_ids, get_usage, hide_tray_window, import_accounts_full_encrypted_file,
    import_accounts_slim_text, kill_codex_processes, list_accounts,
    open_codex_recovery_conversation, open_main_window, prepare_codex_session_recovery, quit_app,
    refresh_account_metadata, refresh_all_accounts_usage, rename_account, report_usage,
    report_webview_ready, resume_codex_session_recovery, set_auto_warmup_config,
    set_dock_display_mode, set_masked_account_ids, start_login, switch_account,
    warmup_account, warmup_all_accounts, webview_heartbeat,
};
use tauri::Emitter;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(desktop)]
    webview_guard::init_logger();
    let mut context = tauri::generate_context!();
    // Tauri normally builds configured windows before the setup callback.
    // Forced panel mode must also work if the WebView cannot be created.
    #[cfg(desktop)]
    if webview_guard::force_browser_panel_requested() {
        for window in &mut context.config_mut().app.windows {
            window.create = false;
        }
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            #[cfg(desktop)]
            {
                app.handle()
                    .plugin(tauri_plugin_updater::Builder::new().build())?;
                app_menu::setup(app.handle())?;
                tray::setup(app.handle())?;
                webview_guard::setup(app.handle());
                auto_warmup::spawn_scheduler(app.handle().clone());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            #[cfg(desktop)]
            if webview_guard::is_main_window_label(window.label()) {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    #[cfg(target_os = "macos")]
                    if commands::should_prompt_for_close_behavior() {
                        let payload = commands::window::next_close_behavior_prompt_payload();
                        let app_handle = tauri::Manager::app_handle(window);
                        commands::window::schedule_close_behavior_prompt_fallback(
                            app_handle.clone(),
                            payload.request_id,
                        );
                        let _ =
                            window.emit(commands::window::CLOSE_BEHAVIOR_REQUESTED_EVENT, payload);
                        return;
                    }
                    commands::hide_main_window(&tauri::Manager::app_handle(window));
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_display_settings,
            commands::get_auto_warmup_config,
            commands::set_tray_display_mode,
            commands::open_codex_app,
            commands::get_codex_reopen_info,
            commands::reopen_closed_codex_desktop,
            // Account management
            list_accounts,
            get_active_account_info,
            add_account_from_file,
            switch_account,
            delete_account,
            rename_account,
            export_accounts_slim_text,
            import_accounts_slim_text,
            export_accounts_full_encrypted_file,
            import_accounts_full_encrypted_file,
            // Masked accounts
            get_masked_account_ids,
            set_masked_account_ids,
            // OAuth
            start_login,
            complete_login,
            cancel_login,
            // Usage
            get_usage,
            get_account_usage_stats,
            get_account_reset_credits,
            refresh_account_metadata,
            refresh_all_accounts_usage,
            warmup_account,
            warmup_all_accounts,
            set_auto_warmup_config,
            // Process detection
            check_codex_processes,
            kill_codex_processes,
            prepare_codex_session_recovery,
            cancel_codex_session_recovery,
            resume_codex_session_recovery,
            open_codex_recovery_conversation,
            // Tray window
            hide_tray_window,
            open_main_window,
            quit_app,
            report_usage,
            report_webview_ready,
            webview_heartbeat,
            get_dock_display_mode,
            set_dock_display_mode,
            complete_close_behavior,
            ack_close_behavior_prompt,
            // codex-account CLI bridge
            cli_profiles_status,
            cli_profiles_list,
            cli_profiles_show,
            cli_profiles_save,
            cli_profiles_use,
            cli_profiles_remove,
            cli_profiles_export,
            cli_profiles_import,
        ])
        .build(context)
        .expect("error while building tauri application")
        .run(|_app, _event| {
            // Recovery and forced panel mode can run without a visible WebView.
            // Keep the native tray and the local server alive in that case.
            // Programmatic exits (`AppHandle::exit`) carry a code and are not
            // affected.
            #[cfg(desktop)]
            if let tauri::RunEvent::ExitRequested { api, code, .. } = &_event {
                if code.is_none() && webview_guard::should_prevent_exit() {
                    api.prevent_exit();
                }
            }
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                commands::restore_main_window(_app);
            }
        });
}
