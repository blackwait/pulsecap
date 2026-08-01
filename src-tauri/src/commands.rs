use crate::har;
use crate::proxy;
use crate::rules::RuleSet;
use crate::state::{list_lan_ips, AppSettings, AppState, ProxyStatus};
use crate::store::SessionDetail;
use serde::Serialize;
use std::fs;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::watch;

#[tauri::command]
pub fn get_proxy_status(state: State<Arc<AppState>>) -> ProxyStatus {
    state.status()
}

#[tauri::command]
pub async fn start_proxy(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ProxyStatus, String> {
    if state.is_running() {
        return Ok(state.status());
    }

    let (tx, rx) = watch::channel(false);
    let state_arc = state.inner().clone();
    let app2 = app.clone();
    let handle = tokio::spawn(async move {
        if let Err(e) = proxy::start_proxy_server(state_arc.clone(), app2.clone(), rx).await {
            let _ = app2.emit("proxy://error", format!("proxy stopped: {e:#}"));
            state_arc.running.store(false, Ordering::SeqCst);
            let _ = app2.emit("proxy://status", state_arc.status());
        }
    });

    *state.shutdown_tx.lock() = Some(tx);
    *state.proxy_handle.lock() = Some(handle);
    // wait until bind succeeds or fails
    for _ in 0..50 {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        if state.is_running() {
            break;
        }
        // if task finished without running, bind failed
        let finished = state
            .proxy_handle
            .lock()
            .as_ref()
            .map(|h| h.is_finished())
            .unwrap_or(true);
        if finished && !state.is_running() {
            return Err("代理启动失败，请检查端口是否被占用".into());
        }
    }
    if !state.is_running() {
        return Err("代理启动超时/失败，请检查端口".into());
    }
    let status = state.status();
    let _ = app.emit("proxy://status", status.clone());
    Ok(status)
}

#[tauri::command]
pub async fn stop_proxy(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ProxyStatus, String> {
    {
        // 停止抓包时无条件恢复，避免 UI 状态不同步导致代理残留
        state.sys_proxy.lock().force_restore_on_exit();
    }
    if let Some(tx) = state.shutdown_tx.lock().take() {
        let _ = tx.send(true);
    }
    let handle = state.proxy_handle.lock().take();
    if let Some(handle) = handle {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        handle.abort();
    }
    state.running.store(false, Ordering::SeqCst);
    let status = state.status();
    let _ = app.emit("proxy://status", status.clone());
    Ok(status)
}

#[tauri::command]
pub fn enable_system_proxy(
    app: AppHandle,
    state: State<Arc<AppState>>,
) -> Result<ProxyStatus, String> {
    if !state.is_running() {
        return Err("请先开始抓包".into());
    }
    let port = state.settings.lock().port;
    state
        .sys_proxy
        .lock()
        .enable("127.0.0.1", port)
        .map_err(|e| format!("开启系统代理失败: {e:#}"))?;
    let status = state.status();
    let _ = app.emit("proxy://status", status.clone());
    Ok(status)
}

#[tauri::command]
pub fn disable_system_proxy(
    app: AppHandle,
    state: State<Arc<AppState>>,
) -> Result<ProxyStatus, String> {
    state
        .sys_proxy
        .lock()
        .disable()
        .map_err(|e| format!("关闭系统代理失败: {e:#}"))?;
    let status = state.status();
    let _ = app.emit("proxy://status", status.clone());
    Ok(status)
}

/// 紧急恢复：无论 UI 状态如何，都尝试关掉我们留下的系统代理
#[tauri::command]
pub fn restore_system_proxy_safe(
    app: AppHandle,
    state: State<Arc<AppState>>,
) -> Result<ProxyStatus, String> {
    state.sys_proxy.lock().force_restore_on_exit();
    let status = state.status();
    let _ = app.emit("proxy://status", status.clone());
    Ok(status)
}

#[tauri::command]
pub fn list_sessions(state: State<Arc<AppState>>) -> Vec<crate::store::SessionSummary> {
    state.store.list()
}

#[tauri::command]
pub fn get_session(state: State<Arc<AppState>>, id: String) -> Result<SessionDetail, String> {
    state
        .store
        .get(&id)
        .ok_or_else(|| "session not found".into())
}

#[tauri::command]
pub fn clear_sessions(app: AppHandle, state: State<Arc<AppState>>) -> Result<(), String> {
    state.store.clear();
    let _ = app.emit("proxy://status", state.status());
    Ok(())
}

#[tauri::command]
pub fn remove_sessions(
    app: AppHandle,
    state: State<Arc<AppState>>,
    ids: Vec<String>,
) -> Result<usize, String> {
    let n = state.store.remove(&ids);
    let _ = app.emit("proxy://status", state.status());
    Ok(n)
}

#[tauri::command]
pub fn set_capturing(
    app: AppHandle,
    state: State<Arc<AppState>>,
    capturing: bool,
) -> Result<ProxyStatus, String> {
    state.capturing.store(capturing, Ordering::SeqCst);
    let status = state.status();
    let _ = app.emit("proxy://status", status.clone());
    Ok(status)
}

#[tauri::command]
pub fn get_settings(state: State<Arc<AppState>>) -> AppSettings {
    state.settings.lock().clone()
}

#[tauri::command]
pub fn set_settings(
    state: State<Arc<AppState>>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    *state.settings.lock() = settings.clone();
    state.save_settings().map_err(|e| e.to_string())?;
    Ok(settings)
}

#[tauri::command]
pub fn export_root_cert(state: State<Arc<AppState>>) -> Result<String, String> {
    // 仅确保文件存在并返回路径；打开目录请用 reveal_cert_dir
    state.ca.ensure_export_files().map_err(|e| e.to_string())?;
    Ok(state.ca.cert_path.display().to_string())
}

#[tauri::command]
pub fn get_cert_pem(state: State<Arc<AppState>>) -> String {
    state.ca.root_cert_pem.clone()
}

#[tauri::command]
pub fn get_cert_fingerprint(state: State<Arc<AppState>>) -> String {
    state.ca.fingerprint_sha256.clone()
}

#[tauri::command]
pub fn get_cert_install_status(
    state: State<Arc<AppState>>,
) -> Result<crate::cert::install::CertInstallStatus, String> {
    Ok(crate::cert::install::query_status(&state.ca))
}

/// 一键安装并信任本机根 CA（macOS 会弹系统密码框）
#[tauri::command]
pub fn install_root_cert(
    state: State<Arc<AppState>>,
) -> Result<crate::cert::install::CertInstallStatus, String> {
    crate::cert::install::install_and_trust(&state.ca).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn uninstall_root_cert(
    state: State<Arc<AppState>>,
) -> Result<crate::cert::install::CertInstallStatus, String> {
    crate::cert::install::uninstall(&state.ca).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_root_cert_keychain(state: State<Arc<AppState>>) -> Result<String, String> {
    crate::cert::install::open_in_keychain(&state.ca).map_err(|e| e.to_string())
}

/// format: pem | der | cer | crt；dest_dir 为空则写到下载目录
#[tauri::command]
pub fn export_root_cert_file(
    state: State<Arc<AppState>>,
    format: String,
    dest_dir: Option<String>,
) -> Result<String, String> {
    let dir = dest_dir.as_ref().map(std::path::Path::new);
    crate::cert::install::export_cert_file(&state.ca, &format, dir).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reveal_cert_dir(state: State<Arc<AppState>>) -> Result<String, String> {
    state.ca.ensure_export_files().map_err(|e| e.to_string())?;
    let dir = state.ca.cert_dir.display().to_string();
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg(&state.ca.cert_dir)
            .spawn();
    }
    Ok(dir)
}

#[derive(Serialize)]
pub struct LanInfo {
    pub ips: Vec<String>,
    pub port: u16,
    pub cert_url: String,
    pub setup_url: String,
    pub ios_url: String,
    pub android_url: String,
}

#[tauri::command]
pub fn get_lan_info(state: State<Arc<AppState>>) -> LanInfo {
    let ips = list_lan_ips();
    let port = state.settings.lock().port;
    let host = ips.first().cloned().unwrap_or_else(|| "127.0.0.1".into());
    LanInfo {
        cert_url: format!("http://{host}:{port}/cert"),
        setup_url: format!("http://{host}:{port}/setup"),
        ios_url: format!("http://{host}:{port}/ios"),
        android_url: format!("http://{host}:{port}/android"),
        ips,
        port,
    }
}

#[tauri::command]
pub fn copy_as_curl(state: State<Arc<AppState>>, id: String) -> Result<String, String> {
    let detail = state
        .store
        .get(&id)
        .ok_or_else(|| "session not found".to_string())?;
    let mut cmd = format!("curl -X {} '{}'", detail.method, detail.url);
    for h in &detail.req_headers {
        let name = h.name.to_ascii_lowercase();
        if name == "content-length" || name == "host" {
            continue;
        }
        let val = h.value.replace('\'', "'\\''");
        cmd.push_str(&format!(" -H '{}: {}'", h.name, val));
    }
    if let Some(body) = detail.req_body_text {
        if !body.is_empty() {
            let b = body.replace('\'', "'\\''");
            cmd.push_str(&format!(" --data-binary '{}'", b));
        }
    }
    Ok(cmd)
}

#[tauri::command]
pub fn get_rules(state: State<Arc<AppState>>) -> RuleSet {
    state.rules.snapshot()
}

#[tauri::command]
pub fn save_rules(
    app: AppHandle,
    state: State<Arc<AppState>>,
    rules: RuleSet,
) -> Result<RuleSet, String> {
    state.rules.save(rules.clone()).map_err(|e| e.to_string())?;
    let _ = app.emit("proxy://status", state.status());
    Ok(rules)
}

#[tauri::command]
pub fn export_har(state: State<Arc<AppState>>, ids: Option<Vec<String>>) -> Result<String, String> {
    let har_json = har::export_har(&state.store, ids);
    let text = serde_json::to_string_pretty(&har_json).map_err(|e| e.to_string())?;
    let path = state
        .app_dir
        .join(format!("export-{}.har", chrono_like_stamp()));
    fs::write(&path, &text).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(&path)
            .spawn();
    }
    Ok(path.display().to_string())
}

#[tauri::command]
pub fn export_har_text(
    state: State<Arc<AppState>>,
    ids: Option<Vec<String>>,
) -> Result<String, String> {
    let har_json = har::export_har(&state.store, ids);
    serde_json::to_string_pretty(&har_json).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn diagnose_capture(state: State<Arc<AppState>>) -> Result<serde_json::Value, String> {
    let status = state.status();
    let ips = list_lan_ips();
    Ok(serde_json::json!({
        "running": status.running,
        "port": status.port,
        "listen_addr": status.listen_addr,
        "system_proxy": status.system_proxy,
        "cert_ready": status.cert_ready,
        "cert_fingerprint": state.ca.fingerprint_sha256,
        "lan_ips": ips,
        "tips": [
            "本机 HTTPS：开启系统代理，证书页一键安装并信任 PulseCap Root CA",
            "Android：Wi‑Fi 代理指向电脑 IP:端口，安装 /cert；Android7+ App 需信任用户 CA",
            "iOS：Safari 打开 /ios 安装证书，并在「证书信任设置」启用完全信任",
            "证书钉扎 App 无法解密",
            "端口冲突时请在设置中修改端口后重启抓包"
        ]
    }))
}

fn chrono_like_stamp() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{ms}")
}
