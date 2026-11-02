mod cert;
mod cloud_sync;
mod commands;
mod deepseek;
mod enhanced_capture;
mod har;
mod pcas_server;
mod proxy;
mod rules;
mod state;
mod store;
mod sys_proxy;
mod token_generator;
mod workspace;
mod workspace_commands;

pub use enhanced_capture::run_helper as run_enhanced_helper;
pub use sys_proxy::run_helper as run_system_proxy_helper;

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
            let state = Arc::new(AppState::new(app_dir, ca).map_err(|e| e.to_string())?);
            let (pcas_shutdown_tx, pcas_shutdown_rx) = tokio::sync::watch::channel(false);
            *state.pcas_shutdown_tx.lock() = Some(pcas_shutdown_tx);
            let pcas_state = state.clone();
            let pcas_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = pcas_server::run(pcas_state, pcas_app, pcas_shutdown_rx).await {
                    tracing::error!("PCAS 导入服务启动失败: {error:#}");
                }
            });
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
            commands::enable_enhanced_capture,
            commands::disable_enhanced_capture,
            commands::restore_enhanced_capture_safe,
            commands::list_sessions,
            commands::get_session,
            commands::get_ws_frames,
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
            commands::reveal_app_dir,
            commands::get_lan_info,
            commands::copy_as_curl,
            commands::get_rules,
            commands::save_rules,
            commands::export_har,
            commands::export_har_text,
            commands::export_session_content,
            commands::diagnose_capture,
            generate_user_tokens,
            deepseek::deepseek_get_settings,
            deepseek::deepseek_save_api_key,
            deepseek::deepseek_save_model,
            deepseek::deepseek_generate_json_mock,
            cloud_sync::cloud_get_settings,
            cloud_sync::cloud_save_settings,
            cloud_sync::cloud_login,
            cloud_sync::cloud_logout,
            cloud_sync::cloud_push,
            cloud_sync::cloud_pull,
            workspace_commands::ws_get_tree,
            workspace_commands::ws_search_workspace,
            workspace_commands::ws_replace_workspace,
            workspace_commands::ws_export_workspace_backup,
            workspace_commands::ws_import_workspace_backup,
            workspace_commands::ws_start_mock_server,
            workspace_commands::ws_stop_mock_server,
            workspace_commands::ws_get_mock_status,
            workspace_commands::ws_list_mock_logs,
            workspace_commands::ws_clear_mock_logs,
            workspace_commands::ws_export_collection_docs,
            workspace_commands::ws_import_content,
            workspace_commands::ws_import_curl,
            workspace_commands::ws_export_collection,
            workspace_commands::ws_export_request,
            workspace_commands::ws_generate_code_snippets,
            workspace_commands::ws_sessions_to_requests,
            workspace_commands::ws_match_session_to_api,
            workspace_commands::ws_get_api,
            workspace_commands::ws_create_project,
            workspace_commands::ws_rename_project,
            workspace_commands::ws_delete_project,
            workspace_commands::ws_save_script,
            workspace_commands::ws_delete_script,
            workspace_commands::ws_reorder_scripts,
            workspace_commands::ws_set_pre_request_script,
            workspace_commands::ws_set_pre_request_operations,
            workspace_commands::ws_create_collection,
            workspace_commands::ws_rename_collection,
            workspace_commands::ws_save_collection,
            workspace_commands::ws_delete_collection,
            workspace_commands::ws_move_collection,
            workspace_commands::ws_create_folder,
            workspace_commands::ws_rename_folder,
            workspace_commands::ws_delete_folder,
            workspace_commands::ws_create_api,
            workspace_commands::ws_save_api,
            workspace_commands::ws_delete_apis,
            workspace_commands::ws_move_api,
            workspace_commands::ws_move_folder,
            workspace_commands::ws_duplicate_api,
            workspace_commands::ws_duplicate_folder,
            workspace_commands::ws_duplicate_collection,
            workspace_commands::ws_save_environment,
            workspace_commands::ws_delete_environment,
            workspace_commands::ws_set_active_env,
            workspace_commands::ws_save_globals,
            workspace_commands::ws_resolve_vars,
            workspace_commands::ws_list_history,
            workspace_commands::ws_clear_history,
            workspace_commands::ws_list_cookies,
            workspace_commands::ws_save_cookie,
            workspace_commands::ws_delete_cookie,
            workspace_commands::ws_clear_cookies,
            workspace_commands::ws_get_pcas_config,
            workspace_commands::ws_preview_pcas_import,
            workspace_commands::ws_apply_pcas_import,
            workspace_commands::ws_open_source,
            workspace_commands::ws_send_request,
            workspace_commands::ws_oauth2_authorize,
            workspace_commands::ws_oauth2_acquire,
            workspace_commands::ws_oauth2_refresh,
            workspace_commands::ws_oauth2_cancel,
            workspace_commands::ws_cancel_request,
            workspace_commands::ws_cancel_all_requests,
            workspace_commands::ws_run_collection,
            workspace_commands::ws_cancel_runner,
            workspace_commands::ws_export_runner_report,
            workspace_commands::ws_runner_cli_command,
            workspace_commands::ws_protocol_websocket,
            workspace_commands::ws_protocol_sse,
            workspace_commands::ws_protocol_mqtt,
            workspace_commands::ws_protocol_grpc,
            workspace_commands::ws_grpc_import_proto,
            workspace_commands::ws_grpc_reflect,
        ])
        .build(tauri::generate_context!())
        .expect("error while building PulseCap")
        .run(|app_handle, event| {
            // 热重载 / 关窗口 / 崩溃前的退出路径都尽量恢复系统代理，避免整机断网
            let should_restore = matches!(event, RunEvent::Exit | RunEvent::ExitRequested { .. });
            if should_restore {
                if let Some(state) = app_handle.try_state::<Arc<AppState>>() {
                    // 用 force，不依赖内存 enabled（热重载后标志可能已乱）
                    if let Some(mut sp) = state.sys_proxy.try_lock() {
                        sp.force_restore_on_exit();
                    } else {
                        // 锁被占用时再试一次阻塞锁
                        state.sys_proxy.lock().force_restore_on_exit();
                    }
                    state.enhanced_capture.lock().request_stop();
                    if let Some(tx) = state.shutdown_tx.lock().take() {
                        let _ = tx.send(true);
                    }
                    if let Some(tx) = state.pcas_shutdown_tx.lock().take() {
                        let _ = tx.send(true);
                    }
                    let mock_registry = state.mock_registry.clone();
                    tauri::async_runtime::spawn(async move {
                        mock_registry.stop().await;
                    });
                    state
                        .running
                        .store(false, std::sync::atomic::Ordering::SeqCst);
                }
            }
        });
}

#[tauri::command]
async fn generate_user_tokens(
    state: tauri::State<'_, Arc<AppState>>,
    uid: String,
) -> Result<token_generator::TokenGenerationResult, String> {
    token_generator::generate(&state.app_dir, &uid).await
}

/// 无 UI 的 Collection Runner 入口，供 `pulsecap-runner` 二进制调用。
pub fn run_runner_cli() -> i32 {
    match run_runner_cli_inner() {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("PulseCap Runner 执行失败: {error:#}");
            1
        }
    }
}

fn run_runner_cli_inner() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let config = if let Some(path) = option_value(&args, "--config-file") {
        serde_json::from_str(&std::fs::read_to_string(path)?)?
    } else if let Some(encoded) = option_value(&args, "--config") {
        workspace::runner::decode_cli_config(encoded)?
    } else {
        anyhow::bail!("缺少 --config-file 或 --config 参数");
    };
    let app_dir = option_value(&args, "--data-dir")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("PULSECAP_DATA_DIR").map(std::path::PathBuf::from))
        .or_else(|| dirs::data_dir().map(|path| path.join("com.pulsecap.app")))
        .ok_or_else(|| anyhow::anyhow!("无法确定 PulseCap 数据目录"))?;
    fs::create_dir_all(&app_dir)?;
    let _ = rustls::crypto::ring::default_provider().install_default();
    let ca = CertAuthority::load_or_create(&app_dir)?;
    let state = Arc::new(AppState::new(app_dir, ca)?);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let report = runtime.block_on(workspace_commands::run_collection_internal(
        state, config, None,
    ))?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    if report.failed_requests > 0 || report.cancelled {
        anyhow::bail!("Runner 存在失败请求");
    }
    Ok(())
}

fn option_value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].as_str())
}

/// 启动系统外部工具（macOS `open` / Windows `explorer`）后立即在后台回收子进程，
/// 避免长期运行时僵尸进程堆积。
///
/// @author duanwei
pub(crate) fn spawn_and_reap(mut command: std::process::Command) {
    std::thread::spawn(move || {
        if let Ok(mut child) = command.spawn() {
            let _ = child.wait();
        }
    });
}
