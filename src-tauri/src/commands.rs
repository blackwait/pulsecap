use crate::har;
use crate::proxy;
use crate::rules::RuleSet;
use crate::state::{list_lan_ips, AppSettings, AppState, ProxyStatus};
use crate::store::SessionDetail;
use serde::Serialize;
use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::oneshot;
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
    // “开始抓包”同时恢复抓包写入状态，避免此前点击暂停后再次启动仍然不入列表。
    state.capturing.store(true, Ordering::SeqCst);

    if state.is_running() {
        apply_pending_system_proxy(state.inner())?;
        let status = state.status();
        let _ = app.emit("proxy://status", status.clone());
        return Ok(status);
    }

    let (tx, rx) = watch::channel(false);
    let (startup_tx, startup_rx) = oneshot::channel();
    let state_arc = state.inner().clone();
    let app2 = app.clone();
    let handle = tokio::spawn(async move {
        let result =
            proxy::start_proxy_server(state_arc.clone(), app2.clone(), rx, startup_tx).await;
        if let Err(e) = result {
            let _ = app2.emit("proxy://error", format!("proxy stopped: {e:#}"));
        }
        state_arc.running.store(false, Ordering::SeqCst);
        let _ = app2.emit("proxy://status", state_arc.status());
    });

    *state.shutdown_tx.lock() = Some(tx);
    *state.proxy_handle.lock() = Some(handle);
    match tokio::time::timeout(std::time::Duration::from_secs(2), startup_rx).await {
        Ok(Ok(Ok(()))) => {}
        Ok(Ok(Err(message))) => {
            state.shutdown_tx.lock().take();
            state.proxy_handle.lock().take();
            return Err(message);
        }
        Ok(Err(_)) => {
            state.shutdown_tx.lock().take();
            state.proxy_handle.lock().take();
            return Err("代理进程在监听端口前意外退出".into());
        }
        Err(_) => {
            if let Some(tx) = state.shutdown_tx.lock().take() {
                let _ = tx.send(true);
            }
            if let Some(handle) = state.proxy_handle.lock().take() {
                handle.abort();
            }
            return Err("代理启动超时（2 秒内未监听端口）".into());
        }
    }

    // 只有端口确认监听后，才把系统流量切到 PulseCap，避免启动期间整机网络失败。
    apply_pending_system_proxy(state.inner())?;
    let status = state.status();
    let _ = app.emit("proxy://status", status.clone());
    Ok(status)
}

#[tauri::command]
pub async fn stop_proxy(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ProxyStatus, String> {
    // 停止抓包时无条件恢复，避免 UI 状态不同步导致代理残留。
    state.sys_proxy.lock().force_restore_on_exit();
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
    if state.is_running() {
        let port = state.settings.lock().port;
        state
            .sys_proxy
            .lock()
            .enable("127.0.0.1", port)
            .map_err(|e| format!("开启系统代理失败: {e:#}"))?;
    } else {
        // 仅记录意图，等 start_proxy 确认监听成功后再按平台写入系统代理。
        state.sys_proxy.lock().request_enable();
    }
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
        .ok_or_else(|| "session not found".to_string())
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
    app: AppHandle,
    state: State<Arc<AppState>>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    // 运行中修改监听地址/端口，监听器仍在旧地址上；
    // 若此时开启系统代理会指向死端口导致整机断网，因此自动热重启监听器。
    let old = std::mem::replace(&mut *state.settings.lock(), settings.clone());
    state.save_settings().map_err(|e| e.to_string())?;
    let need_restart = state.is_running()
        && (old.port != settings.port || old.listen_addr != settings.listen_addr);
    if need_restart {
        let state_arc = state.inner().clone();
        let app2 = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(error) = restart_proxy_listener(state_arc, app2.clone()).await {
                let _ = app2.emit("proxy://error", format!("监听地址切换失败: {error}"));
            }
        });
    }
    Ok(settings)
}

/// 后台重启代理监听器；若系统代理处于开启态，把它重指到新端口。
async fn restart_proxy_listener(state: Arc<AppState>, app: AppHandle) -> Result<(), String> {
    // 锁守卫必须先落到具名绑定再 await，parking_lot 的 MutexGuard 非 Send
    let shutdown = state.shutdown_tx.lock().take();
    if let Some(tx) = shutdown {
        let _ = tx.send(true);
    }
    let old_handle = state.proxy_handle.lock().take();
    if let Some(handle) = old_handle {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        handle.abort();
    }

    let (tx, rx) = watch::channel(false);
    let (startup_tx, startup_rx) = oneshot::channel();
    let state2 = state.clone();
    let app2 = app.clone();
    let handle = tokio::spawn(async move {
        let result =
            proxy::start_proxy_server(state2.clone(), app2.clone(), rx, startup_tx).await;
        if let Err(e) = result {
            let _ = app2.emit("proxy://error", format!("proxy stopped: {e:#}"));
        }
        state2.running.store(false, Ordering::SeqCst);
        let _ = app2.emit("proxy://status", state2.status());
    });
    *state.shutdown_tx.lock() = Some(tx);
    *state.proxy_handle.lock() = Some(handle);

    match tokio::time::timeout(std::time::Duration::from_secs(3), startup_rx).await {
        Ok(Ok(Ok(()))) => {}
        Ok(Ok(Err(message))) => return Err(message),
        _ => return Err("代理重启超时".into()),
    }

    // 系统代理若仍指向旧端口，重新写到新端口，保证抓包不中断
    if state.sys_proxy.lock().is_enabled() {
        let port = state.settings.lock().port;
        state
            .sys_proxy
            .lock()
            .enable("127.0.0.1", port)
            .map_err(|e| format!("系统代理重定向到新端口失败: {e:#}"))?;
    }
    let _ = app.emit("proxy://status", state.status());
    Ok(())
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
    reveal_directory(&state.ca.cert_dir)?;
    Ok(dir)
}

#[tauri::command]
pub fn reveal_app_dir(state: State<Arc<AppState>>) -> Result<String, String> {
    let dir = state.app_dir.display().to_string();
    reveal_directory(&state.app_dir)?;
    Ok(dir)
}

fn reveal_directory(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = std::process::Command::new("explorer.exe");

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        command
            .arg(path)
            .spawn()
            .map_err(|error| format!("打开目录失败: {error}"))?;
        return Ok(());
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    Err("当前平台暂不支持打开目录".into())
}

fn reveal_file(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg("-R");
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = std::process::Command::new("explorer.exe");
        command.arg(format!("/select,{}", path.display()));
        command
    };

    #[cfg(target_os = "macos")]
    command.arg(path);
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        command
            .spawn()
            .map_err(|error| format!("定位导出文件失败: {error}"))?;
        return Ok(());
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    Err("当前平台暂不支持定位导出文件".into())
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
    // URL 同样要转义单引号，否则含 ' 的 URL 会生成语法损坏的 cURL
    let mut cmd = format!(
        "curl -X {} '{}'",
        detail.method,
        detail.url.replace('\'', "'\\''")
    );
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
    reveal_file(&path)?;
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
pub fn export_session_content(
    state: State<Arc<AppState>>,
    ids: Vec<String>,
    kind: String,
) -> Result<String, String> {
    let sessions = ids
        .iter()
        .filter_map(|id| state.store.get(id))
        .collect::<Vec<_>>();
    if sessions.is_empty() {
        return Err("没有可导出的会话".into());
    }

    let (extension, content) = match kind.as_str() {
        "request" => (
            "request.txt",
            sessions
                .iter()
                .map(|session| {
                    let headers = session
                        .req_headers
                        .iter()
                        .map(|header| format!("{}: {}", header.name, header.value))
                        .collect::<Vec<_>>()
                        .join("\n");
                    format!(
                        "{} {}\n{}{}",
                        session.method,
                        session.url,
                        headers,
                        session
                            .req_body_text
                            .as_deref()
                            .filter(|body| !body.is_empty())
                            .map(|body| format!("\n\n{body}"))
                            .unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n\n---\n\n"),
        ),
        "response" => (
            "response.txt",
            sessions
                .iter()
                .map(|session| {
                    let headers = session
                        .res_headers
                        .iter()
                        .map(|header| format!("{}: {}", header.name, header.value))
                        .collect::<Vec<_>>()
                        .join("\n");
                    format!(
                        "HTTP {}\n{}{}",
                        session.status.unwrap_or(0),
                        headers,
                        session
                            .res_body_text
                            .as_deref()
                            .filter(|body| !body.is_empty())
                            .map(|body| format!("\n\n{body}"))
                            .unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n\n---\n\n"),
        ),
        "csv" => {
            let mut lines = vec![
                "index,method,status,protocol,host,path,url,request_bytes,response_bytes,total_ms,error"
                    .to_string(),
            ];
            lines.extend(sessions.iter().map(|session| {
                [
                    session.index.to_string(),
                    csv_cell(&session.method),
                    session
                        .status
                        .map(|value| value.to_string())
                        .unwrap_or_default(),
                    csv_cell(&session.protocol),
                    csv_cell(&session.host),
                    csv_cell(&session.path),
                    csv_cell(&session.url),
                    session.req_size.to_string(),
                    session.res_size.to_string(),
                    session
                        .timings
                        .total_ms
                        .map(|value| format!("{value:.2}"))
                        .unwrap_or_default(),
                    csv_cell(session.error.as_deref().unwrap_or_default()),
                ]
                .join(",")
            }));
            ("sessions.csv", lines.join("\n"))
        }
        _ => return Err("导出类型仅支持 request、response 或 csv".into()),
    };

    let path = state
        .app_dir
        .join(format!("export-{}-{extension}", chrono_like_stamp()));
    fs::write(&path, content).map_err(|error| error.to_string())?;
    reveal_file(&path)?;
    Ok(path.display().to_string())
}

fn csv_cell(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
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
        "system_proxy_pending": status.system_proxy_pending,
        "session_count": status.session_count,
        "capturing": status.capturing,
        "cert_ready": status.cert_ready,
        "cert_fingerprint": state.ca.fingerprint_sha256,
        "lan_ips": ips,
        "tips": [
            "本机 HTTP/HTTPS：可先选择系统代理，再点击开始抓包；只有状态显示 ON 才表示系统代理真实生效",
            "微信小程序：开启系统代理后重新打开小程序；PulseCap 会临时清除域名绕过项，关闭系统代理时恢复原配置",
            "访问 localhost/127.0.0.1：PulseCap 会移除系统绕过项；部分 Chromium/Electron 客户端仍会强制绕过回环代理，需要在客户端显式指定 127.0.0.1:端口",
            "Android：Wi‑Fi 代理指向电脑 IP:端口，安装 /cert；Android7+ App 需信任用户 CA",
            "iOS：Safari 打开 /ios 安装证书，并在「证书信任设置」启用完全信任",
            "Java、Node.js 及部分桌面 App 不读取系统代理，需要在客户端显式设置 HTTP/HTTPS 代理 127.0.0.1:端口",
            "证书钉扎 App 无法解密",
            "端口冲突时请在设置中修改端口后重启抓包"
        ]
    }))
}

fn apply_pending_system_proxy(state: &AppState) -> Result<(), String> {
    let port = state.settings.lock().port;
    state
        .sys_proxy
        .lock()
        .apply_pending("127.0.0.1", port)
        .map_err(|e| format!("代理已启动，但系统代理未生效: {e:#}"))
}

fn chrono_like_stamp() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{ms}")
}
