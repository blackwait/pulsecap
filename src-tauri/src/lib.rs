mod cert;
mod commands;
mod har;
mod proxy;
mod rules;
mod state;
mod store;
mod sys_proxy;

use crate::cert::CertAuthority;
use crate::state::AppState;
use std::fs;
use std::sync::Arc;
use tauri::Manager;
use tauri::RunEvent;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = rustls::crypto::ring::default_provider().install_default();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let app_dir = app.path().app_data_dir().unwrap_or_else(|_| {
                dirs::data_dir()
                    .unwrap_or_else(|| std::path::PathBuf::from("."))
                    .join("pulsecap")
            });
            fs::create_dir_all(&app_dir)?;
            let ca = CertAuthority::load_or_create(&app_dir).map_err(|e| e.to_string())?;
            let state = Arc::new(AppState::new(app_dir, ca));
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::start_proxy,
            commands::stop_proxy,
            commands::get_proxy_status,
            commands::enable_system_proxy,
            commands::disable_system_proxy,
            commands::restore_system_proxy_safe,
            commands::list_sessions,
            commands::get_session,
            commands::clear_sessions,
            commands::remove_sessions,
            commands::set_capturing,
            commands::get_settings,
            commands::set_settings,
            commands::export_root_cert,
            commands::get_cert_pem,
            commands::get_cert_fingerprint,
            commands::get_cert_install_status,
            commands::install_root_cert,
            commands::uninstall_root_cert,
            commands::open_root_cert_keychain,
            commands::export_root_cert_file,
            commands::reveal_cert_dir,
            commands::get_lan_info,
            commands::copy_as_curl,
            commands::get_rules,
            commands::save_rules,
            commands::export_har,
            commands::export_har_text,
            commands::diagnose_capture,
        ])
        .build(tauri::generate_context!())
        .expect("error while building PulseCap")
        .run(|app_handle, event| {
            // 热重载 / 关窗口 / 崩溃前的退出路径都尽量恢复系统代理，避免整机断网
            let should_restore = matches!(
                event,
                RunEvent::Exit | RunEvent::ExitRequested { .. }
            );
            if should_restore {
                if let Some(state) = app_handle.try_state::<Arc<AppState>>() {
                    // 用 force，不依赖内存 enabled（热重载后标志可能已乱）
                    if let Some(mut sp) = state.sys_proxy.try_lock() {
                        sp.force_restore_on_exit();
                    } else {
                        // 锁被占用时再试一次阻塞锁
                        state.sys_proxy.lock().force_restore_on_exit();
                    }
                    if let Some(tx) = state.shutdown_tx.lock().take() {
                        let _ = tx.send(true);
                    }
                    state
                        .running
                        .store(false, std::sync::atomic::Ordering::SeqCst);
                }
            }
        });
}
