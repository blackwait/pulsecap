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
    // 串行化启动/停止生命周期，防止双击或并发调用导致句柄互相覆盖
    let _lifecycle = state.lifecycle_lock.lock().await;
    // “开始抓包”同时恢复抓包写入状态，避免此前点击暂停后再次启动仍然不入列表。
    state.capturing.store(true, Ordering::SeqCst);

    if state.is_running() {
        apply_pending_capture_mode(&app, state.inner()).await?;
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
        state_arc.enhanced_capture_port.store(0, Ordering::SeqCst);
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
            state.enhanced_capture_port.store(0, Ordering::SeqCst);
            return Err("代理启动超时（2 秒内未监听端口）".into());
        }
    }

    // 只有端口确认监听后，才把系统流量切到 PulseCap，避免启动期间整机网络失败。
    apply_pending_capture_mode(&app, state.inner()).await?;
    let status = state.status();
    let _ = app.emit("proxy://status", status.clone());
    Ok(status)
}

#[tauri::command]
pub async fn stop_proxy(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ProxyStatus, String> {
    let _lifecycle = state.lifecycle_lock.lock().await;
    {
        // 停止抓包时无条件恢复，避免 UI 状态不同步导致代理残留。
        // 恢复过程会执行 networksetup 等子进程，移出异步 worker 防止阻塞运行时。
        let state_arc = state.inner().clone();
        tokio::task::spawn_blocking(move || {
            state_arc.sys_proxy.lock().force_restore_on_exit();
            state_arc.enhanced_capture.lock().request_stop();
        })
        .await
        .map_err(|error| format!("停止抓包时恢复系统配置失败: {error}"))?;
    }
    if !wait_for_enhanced_stop(state.inner(), std::time::Duration::from_secs(8)).await {
        return Err("增强抓包仍在恢复网络，请稍后重试停止，或使用安全恢复按钮".into());
    }
    state.upstream_interface_index.store(0, Ordering::SeqCst);
    if let Some(tx) = state.shutdown_tx.lock().take() {
        let _ = tx.send(true);
    }
    let handle = state.proxy_handle.lock().take();
    if let Some(handle) = handle {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        handle.abort();
    }
    state.enhanced_capture_port.store(0, Ordering::SeqCst);
    state.running.store(false, Ordering::SeqCst);
    let status = state.status();
    let _ = app.emit("proxy://status", status.clone());
    Ok(status)
}

#[tauri::command]
pub async fn enable_system_proxy(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ProxyStatus, String> {
    // 网络服务枚举与生效轮询会执行多个子进程并 sleep，必须移出主线程/异步 worker
    let _lifecycle = state.lifecycle_lock.lock().await;
    {
        let enhanced = state.enhanced_capture.lock();
        if enhanced.is_enabled() || enhanced.is_pending() {
            return Err("增强抓包与系统代理不能同时开启，请先关闭增强抓包".into());
        }
    }
    if state.is_running() {
        let port = state.settings.lock().port;
        let state_arc = state.inner().clone();
        tokio::task::spawn_blocking(move || {
            state_arc.sys_proxy.lock().enable("127.0.0.1", port)
        })
        .await
        .map_err(|error| format!("开启系统代理失败: {error}"))?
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
pub async fn disable_system_proxy(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ProxyStatus, String> {
    let _lifecycle = state.lifecycle_lock.lock().await;
    let state_arc = state.inner().clone();
    tokio::task::spawn_blocking(move || state_arc.sys_proxy.lock().disable())
        .await
        .map_err(|error| format!("关闭系统代理失败: {error}"))?
        .map_err(|e| format!("关闭系统代理失败: {e:#}"))?;
    let status = state.status();
    let _ = app.emit("proxy://status", status.clone());
    Ok(status)
}

/// 紧急恢复：无论 UI 状态如何，都尝试关掉我们留下的系统代理
#[tauri::command]
pub async fn restore_system_proxy_safe(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ProxyStatus, String> {
    let state_arc = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        state_arc.sys_proxy.lock().force_restore_on_exit()
    })
    .await
    .map_err(|error| format!("恢复系统代理失败: {error}"))?;
    let status = state.status();
    let _ = app.emit("proxy://status", status.clone());
    Ok(status)
}

#[tauri::command]
pub async fn enable_enhanced_capture(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ProxyStatus, String> {
    let _lifecycle = state.lifecycle_lock.lock().await;
    if !state.enhanced_capture.lock().is_supported() {
        return Err("当前平台暂不支持增强抓包".into());
    }
    if !state.is_running() {
        state.enhanced_capture.lock().request_enable();
        let status = state.status();
        let _ = app.emit("proxy://status", status.clone());
        return Ok(status);
    }
    start_enhanced_capture(&app, state.inner()).await?;
    let status = state.status();
    let _ = app.emit("proxy://status", status.clone());
    Ok(status)
}

#[tauri::command]
pub async fn disable_enhanced_capture(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ProxyStatus, String> {
    let _lifecycle = state.lifecycle_lock.lock().await;
    state.enhanced_capture.lock().request_stop();
    if !wait_for_enhanced_stop(state.inner(), std::time::Duration::from_secs(10)).await {
        return Err("增强抓包仍在恢复网络，请稍后重试，或使用安全恢复按钮".into());
    }
    state.upstream_interface_index.store(0, Ordering::SeqCst);
    let status = state.status();
    let _ = app.emit("proxy://status", status.clone());
    Ok(status)
}

#[tauri::command]
pub async fn restore_enhanced_capture_safe(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ProxyStatus, String> {
    let _lifecycle = state.lifecycle_lock.lock().await;
    state.enhanced_capture.lock().request_stop();
    let _ = wait_for_enhanced_stop(state.inner(), std::time::Duration::from_secs(8)).await;
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    state
        .enhanced_capture
        .lock()
        .begin_restore(&executable)
        .map_err(|error| format!("恢复增强抓包网络配置失败: {error:#}"))?;
    state.upstream_interface_index.store(0, Ordering::SeqCst);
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

/// 读取 WebSocket 会话已旁路解析的帧列表（只读，随会话清理释放）。
///
/// @author duanwei
#[tauri::command]
pub fn get_ws_frames(state: State<Arc<AppState>>, id: String) -> Vec<crate::store::WsFrame> {
    state.store.get_ws_frames(&id)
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
    validate_settings(&settings)?;
    *state.settings.lock() = settings.clone();
    state.save_settings().map_err(|e| e.to_string())?;
    Ok(settings)
}

/// 设置硬边界校验：非法值直接拒绝，避免落盘后下次启动才暴雷。
///
/// @author duanwei
fn validate_settings(settings: &AppSettings) -> Result<(), String> {
    if settings.port == 0 {
        return Err("监听端口不能为 0".into());
    }
    if settings
        .listen_addr
        .trim()
        .parse::<std::net::IpAddr>()
        .is_err()
    {
        return Err(format!(
            "监听地址无效: {}（应为 IP 地址，如 0.0.0.0 / 127.0.0.1）",
            settings.listen_addr
        ));
    }
    if settings.max_sessions == 0 || settings.max_sessions > 100_000 {
        return Err("会话上限需在 1 ~ 100000 之间".into());
    }
    if !(16 * 1024..=64 * 1024 * 1024).contains(&settings.body_limit_bytes) {
        return Err("正文缓存上限需在 16KB ~ 64MB 之间".into());
    }
    if settings.theme.trim().is_empty() {
        return Err("主题不能为空".into());
    }
    for host in &settings.ssl_bypass_hosts {
        let trimmed = host.trim();
        if trimmed.is_empty()
            || trimmed.len() > 253
            || trimmed.contains(char::is_whitespace)
            || trimmed.contains(['/', ':'])
        {
            return Err(format!("TLS 跳过主机名无效: {host:?}（应为纯主机名或 IP）"));
        }
    }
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
    #[cfg(target_os = "macos")]
    {
        let mut command = std::process::Command::new("open");
        command.arg(&state.ca.cert_dir);
        crate::spawn_and_reap(command);
    }
    Ok(dir)
}

#[tauri::command]
pub fn reveal_app_dir(state: State<Arc<AppState>>) -> Result<String, String> {
    let dir = state.app_dir.display().to_string();
    #[cfg(target_os = "macos")]
    {
        let mut command = std::process::Command::new("open");
        command.arg(&state.app_dir);
        crate::spawn_and_reap(command);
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
    let mut cmd = format!("curl -X {} '{}'", detail.method, detail.url.replace('\'', "'\\''"));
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
    } else if let Some(b64) = detail.req_body_b64.as_deref() {
        // 二进制正文无法内联进 shell 命令，显式标注避免静默丢失
        let bytes = b64.len() / 4 * 3;
        cmd.push_str(&format!(
            " # 注意：二进制请求体（约 {bytes} 字节）未包含，请在详情页导出后改用 --data-binary '@文件'"
        ));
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
    rules.validate()?;
    state.rules.save(rules.clone()).map_err(|e| e.to_string())?;
    let _ = app.emit("proxy://status", state.status());
    Ok(rules)
}

#[tauri::command]
pub fn export_har(state: State<Arc<AppState>>, ids: Option<Vec<String>>) -> Result<String, String> {
    let har_json = har::export_har(&state.store, ids);
    let text = serde_json::to_string_pretty(&har_json).map_err(|e| e.to_string())?;
    let path = state.app_dir.join(format!("{}.har", export_file_stem()));
    fs::write(&path, &text).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    {
        let mut command = std::process::Command::new("open");
        command.arg("-R").arg(&path);
        crate::spawn_and_reap(command);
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
                        export_body_note(
                            session.req_body_text.as_deref(),
                            session.req_body_b64.as_deref(),
                        )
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
                        export_body_note(
                            session.res_body_text.as_deref(),
                            session.res_body_b64.as_deref(),
                        )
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
        .join(format!("{}-{extension}", export_file_stem()));
    fs::write(&path, content).map_err(|error| error.to_string())?;
    #[cfg(target_os = "macos")]
    {
        let mut command = std::process::Command::new("open");
        command.arg("-R").arg(&path);
        crate::spawn_and_reap(command);
    }
    Ok(path.display().to_string())
}

fn csv_cell(value: &str) -> String {
    let escaped = value.replace('"', "\"\"");
    // 防 CSV 公式注入：以 = + - @ 开头的单元格前加单引号，避免 Excel 打开时执行公式
    if matches!(value.chars().next(), Some('=' | '+' | '-' | '@')) {
        return format!("\"'{escaped}\"");
    }
    format!("\"{escaped}\"")
}

/// 文本正文原样拼接；二进制正文显式标注，避免导出文件静默丢内容。
///
/// @author duanwei
fn export_body_note(text: Option<&str>, b64: Option<&str>) -> String {
    match (text, b64) {
        (Some(body), _) if !body.is_empty() => format!("\n\n{body}"),
        (None, Some(b64)) => {
            format!("\n\n[二进制正文未包含在此导出中，base64 长度 {}]", b64.len())
        }
        _ => String::new(),
    }
}

/// 导出文件名前缀：毫秒时间戳 + 短随机后缀，同一毫秒内多次导出互不覆盖。
///
/// @author duanwei
fn export_file_stem() -> String {
    let stamp = chrono_like_stamp();
    let suffix = &uuid::Uuid::new_v4().simple().to_string()[..8];
    format!("export-{stamp}-{suffix}")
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
        "enhanced_capture": status.enhanced_capture,
        "enhanced_capture_pending": status.enhanced_capture_pending,
        "enhanced_capture_supported": status.enhanced_capture_supported,
        "enhanced_capture_message": status.enhanced_capture_message,
        "session_count": status.session_count,
        "capturing": status.capturing,
        "cert_ready": status.cert_ready,
        "cert_fingerprint": state.ca.fingerprint_sha256,
        "lan_ips": ips,
        "tips": [
            "本机 HTTP/HTTPS：可先选择系统代理，再点击开始抓包；只有状态显示 ON 才表示系统代理真实生效",
            "Edge、微信小程序或 VPN 并存场景：使用增强抓包并通过管理员授权，PulseCap 会创建临时虚拟网卡，停止时恢复路由与 DNS",
            "访问 localhost/127.0.0.1：PulseCap 会移除系统绕过项；部分 Chromium/Electron 客户端仍会强制绕过回环代理，需要在客户端显式指定 127.0.0.1:端口",
            "Android：Wi‑Fi 代理指向电脑 IP:端口，安装 /cert；Android7+ App 需信任用户 CA",
            "iOS：Safari 打开 /ios 安装证书，并在「证书信任设置」启用完全信任",
            "Java、Node.js 及部分桌面 App 不读取系统代理，可改用增强抓包或在客户端显式设置 HTTP/HTTPS 代理 127.0.0.1:端口",
            "增强抓包会阻断 UDP 443/8443 以促使 QUIC/HTTP3 回退 TCP，其他 UDP 仅透明转发、不进入 HTTP 会话详情",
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

async fn apply_pending_capture_mode(app: &AppHandle, state: &Arc<AppState>) -> Result<(), String> {
    if state.enhanced_capture.lock().should_start() {
        start_enhanced_capture(app, state).await?;
    } else {
        // networksetup 子进程与生效轮询属阻塞操作，移出异步 worker
        let state_arc = state.clone();
        tokio::task::spawn_blocking(move || apply_pending_system_proxy(&state_arc))
            .await
            .map_err(|error| format!("应用系统代理失败: {error}"))??;
    }
    Ok(())
}

async fn start_enhanced_capture(app: &AppHandle, state: &Arc<AppState>) -> Result<(), String> {
    // 两种系统接管方式互斥；增强模式覆盖显式 HTTP 系统代理的能力。
    let system_proxy_selected = {
        let controller = state.sys_proxy.lock();
        controller.is_enabled() || controller.is_pending()
    };
    if system_proxy_selected {
        let state_arc = state.clone();
        tokio::task::spawn_blocking(move || state_arc.sys_proxy.lock().disable())
            .await
            .map_err(|error| format!("切换增强抓包前恢复系统代理失败: {error}"))?
            .map_err(|error| format!("切换增强抓包前恢复系统代理失败: {error:#}"))?;
    }
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let socks_port = state.enhanced_capture_port.load(Ordering::SeqCst);
    if socks_port == 0 {
        return Err("增强抓包接入端口尚未就绪，请停止抓包后重新启动".into());
    }
    let interface_index = state
        .enhanced_capture
        .lock()
        .begin_start(&executable, socks_port)
        .map_err(|error| format!("开启增强抓包失败: {error:#}"))?;
    state
        .upstream_interface_index
        .store(interface_index, Ordering::SeqCst);

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let (enabled, pending, message) = {
            let mut controller = state.enhanced_capture.lock();
            controller.refresh();
            (
                controller.is_enabled(),
                controller.is_pending(),
                controller.message(),
            )
        };
        let _ = app.emit("proxy://status", state.status());
        if enabled {
            return Ok(());
        }
        if !pending {
            state.upstream_interface_index.store(0, Ordering::SeqCst);
            return Err(message.unwrap_or_else(|| "增强抓包辅助程序启动失败".into()));
        }
        if tokio::time::Instant::now() >= deadline {
            state.enhanced_capture.lock().request_stop();
            if wait_for_enhanced_stop(state, std::time::Duration::from_secs(8)).await {
                state.upstream_interface_index.store(0, Ordering::SeqCst);
            }
            return Err("等待增强抓包辅助程序超时".into());
        }
    }
}

async fn wait_for_enhanced_stop(state: &Arc<AppState>, timeout: std::time::Duration) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        {
            let mut controller = state.enhanced_capture.lock();
            controller.refresh();
            if !controller.is_enabled() && !controller.is_pending() {
                return true;
            }
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

fn chrono_like_stamp() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{ms}")
}
