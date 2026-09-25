//! 系统代理控制（按平台分开）：
//! - macOS: networksetup (+ 可选 overlay)
//! - Windows: WinINET 注册表
//! - Linux: GNOME gsettings（Ubuntu 等）
//! 痛点：tauri dev 热重载会直接杀进程，内存状态丢失，必须落盘 marker。
#[cfg(target_os = "macos")]
mod macos_overlay;
#[cfg(target_os = "linux")]
mod linux;

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(target_os = "windows")]
use crate::process_utils::std_command;
#[cfg(target_os = "macos")]
use anyhow::Context;
#[cfg(target_os = "macos")]
use std::process::Command;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ServiceProxySnapshot {
    pub service: String,
    pub web_enabled: bool,
    pub web_server: String,
    pub web_port: String,
    pub secure_enabled: bool,
    pub secure_server: String,
    pub secure_port: String,
    #[serde(default)]
    pub bypass_domains: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProxySnapshot {
    pub service: String,
    pub web_enabled: bool,
    pub web_server: String,
    pub web_port: String,
    pub secure_enabled: bool,
    pub secure_server: String,
    pub secure_port: String,
    #[serde(default = "default_bypass_domains")]
    pub bypass_domains: Vec<String>,
    /// 抓包期间可能切换 Wi-Fi/有线网络，因此同时保存其他已启用服务的原配置。
    #[serde(default)]
    pub additional_services: Vec<ServiceProxySnapshot>,
    /// Linux gsettings: none / manual / auto
    #[serde(default)]
    pub proxy_mode: String,
    /// 我们开启时使用的目标，便于识别“残留是我们设的”
    pub owned_host: String,
    pub owned_port: u16,
    /// 开启前用户已有的代理环境变量（key -> value），关闭时按原样还原；
    /// 不在列表中的 key 表示原本未设置，关闭时 unset。
    #[serde(default)]
    pub env_backup: Vec<(String, String)>,
}

#[derive(Default)]
pub struct SystemProxyController {
    snapshot: Option<ProxySnapshot>,
    enabled: bool,
    /// 用户已选择开启，但代理监听器还没有准备好时暂存请求。
    pending: bool,
    marker_path: Option<PathBuf>,
    #[cfg(target_os = "macos")]
    overlay_control_dir: Option<PathBuf>,
}

impl SystemProxyController {
    pub fn with_app_dir(app_dir: &Path) -> Self {
        let mut c = Self::default();
        c.marker_path = Some(app_dir.join("sys_proxy_marker.json"));
        #[cfg(target_os = "macos")]
        {
            c.overlay_control_dir = Some(app_dir.join("system-proxy-overlay"));
        }
        // 启动自愈：上次异常退出留下的系统代理
        if let Err(e) = c.heal_on_startup() {
            tracing::warn!("sys proxy heal on startup failed: {e:#}");
        }
        c
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn is_pending(&self) -> bool {
        self.pending
    }

    pub fn request_enable(&mut self) {
        self.pending = true;
    }

    pub fn apply_pending(&mut self, host: &str, port: u16) -> Result<()> {
        if self.pending {
            self.enable(host, port)?;
        }
        Ok(())
    }

    pub fn enable(&mut self, host: &str, port: u16) -> Result<()> {
        if let Err(error) = self.enable_inner(host, port) {
            let restore_error = self.disable().err();
            return match restore_error {
                Some(restore_error) => {
                    Err(anyhow!("{error:#}; 回滚系统代理失败: {restore_error:#}"))
                }
                None => Err(error),
            };
        }
        Ok(())
    }

    fn enable_inner(&mut self, host: &str, port: u16) -> Result<()> {
        #[cfg(target_os = "windows")]
        {
            return self.enable_windows_inner(host, port);
        }
        #[cfg(target_os = "macos")]
        {
            return self.enable_macos_inner(host, port);
        }
        #[cfg(target_os = "linux")]
        {
            return self.enable_linux_inner(host, port);
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            let _ = (host, port);
            Err(anyhow!("当前平台暂不支持一键系统代理"))
        }
    }

    #[cfg(target_os = "macos")]
    fn enable_macos_inner(&mut self, host: &str, port: u16) -> Result<()> {
        let service = primary_network_service()?;
        // 只在第一次开启时拍快照，避免覆盖用户原始配置
        if self.snapshot.is_none() {
            let mut snap = read_snapshot(&service)?;
            snap.env_backup = capture_proxy_env();
            // 若当前已经是我们自己的端口，不要把“自己”当原始快照
            if is_our_proxy(&snap, host, port) {
                // 尝试读 marker 里的旧快照
                if let Some(prev) = self.load_marker() {
                    snap = prev;
                    // 清空 owned 字段作为“用户原始”
                    snap.owned_host.clear();
                    snap.owned_port = 0;
                } else {
                    // 没有历史：恢复时直接 off
                    snap.web_enabled = false;
                    snap.secure_enabled = false;
                }
            }
            snap.additional_services = enabled_network_services()?
                .into_iter()
                .filter(|candidate| candidate != &service)
                .filter_map(|candidate| match read_service_snapshot(&candidate) {
                    Ok(snapshot) => Some(snapshot),
                    Err(error) => {
                        tracing::warn!("读取网络服务 {candidate} 代理失败: {error:#}");
                        None
                    }
                })
                .collect();
            snap.owned_host = host.to_string();
            snap.owned_port = port;
            self.snapshot = Some(snap);
        } else if let Some(snap) = self.snapshot.as_mut() {
            snap.owned_host = host.to_string();
            snap.owned_port = port;
        }

        // 修改系统设置前先保存快照，进程在 networksetup 中途退出时也能在下次启动恢复。
        self.persist_marker()?;

        let service_bypasses = self
            .snapshot
            .as_ref()
            .map(|snapshot| {
                let mut values = vec![(service.clone(), snapshot.bypass_domains.clone())];
                values.extend(snapshot.additional_services.iter().map(|additional| {
                    (
                        additional.service.clone(),
                        additional.bypass_domains.clone(),
                    )
                }));
                values
            })
            .unwrap_or_default();
        for (service, bypass_domains) in service_bypasses {
            set_service_proxy(
                &service,
                host,
                port,
                &capture_bypass_domains(&bypass_domains),
            )?;
        }

        // configd 合并服务配置有短暂延迟；Edge 只认这里的非 scoped 顶层状态。
        let mut effective = false;
        for _ in 0..20 {
            if dynamic_global_matches(host, port) {
                effective = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if !effective {
            let control_dir = self
                .overlay_control_dir
                .as_deref()
                .ok_or_else(|| anyhow!("macOS 全局代理辅助目录未初始化"))?;
            let bypass_domains = self
                .snapshot
                .as_ref()
                .map(|snapshot| capture_bypass_domains(&snapshot.bypass_domains))
                .unwrap_or_default();
            macos_overlay::start(control_dir, host, port, &bypass_domains)?;
            effective = dynamic_global_matches(host, port);
        }
        if !effective {
            return Err(anyhow!(
                "macOS 全局代理未生效，系统仍未把 Edge 流量切换到 {host}:{port}"
            ));
        }

        // 系统代理只影响读取 System Configuration 的应用（CFNetwork/Chromium 网络栈）；
        // AI 工具内置 CLI（Rust/Go/Python 等）不读系统代理，只认 HTTP_PROXY 类环境变量，
        // 因此向 GUI 会话注入环境变量，让之后启动的进程也经过 PulseCap。
        apply_env_proxy(host, port);

        self.enabled = true;
        self.pending = false;
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn enable_linux_inner(&mut self, host: &str, port: u16) -> Result<()> {
        linux::ensure_supported()?;
        if self.snapshot.is_none() {
            let mut snap = linux::read_snapshot()?;
            if is_our_proxy(&snap, host, port) {
                if let Some(prev) = self.load_marker() {
                    snap = prev;
                    snap.owned_host.clear();
                    snap.owned_port = 0;
                } else {
                    snap.web_enabled = false;
                    snap.secure_enabled = false;
                    snap.proxy_mode = "none".into();
                }
            }
            snap.owned_host = host.to_string();
            snap.owned_port = port;
            self.snapshot = Some(snap);
        } else if let Some(snap) = self.snapshot.as_mut() {
            snap.owned_host = host.to_string();
            snap.owned_port = port;
        }

        self.persist_marker()?;
        let bypass = self
            .snapshot
            .as_ref()
            .map(|snapshot| linux::capture_bypass_domains(&snapshot.bypass_domains))
            .unwrap_or_else(|| linux::capture_bypass_domains(&[]));
        linux::set_proxy(host, port, &bypass)?;
        self.enabled = true;
        self.pending = false;
        Ok(())
    }

    pub fn disable(&mut self) -> Result<()> {
        #[cfg(target_os = "windows")]
        {
            return self.disable_windows();
        }
        #[cfg(target_os = "macos")]
        {
            return self.disable_macos();
        }
        #[cfg(target_os = "linux")]
        {
            return self.disable_linux();
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            self.enabled = false;
            self.pending = false;
            self.snapshot = None;
            self.clear_marker();
            Ok(())
        }
    }

    #[cfg(target_os = "macos")]
    fn disable_macos(&mut self) -> Result<()> {
        let overlay_result = self
            .overlay_control_dir
            .as_deref()
            .map(macos_overlay::stop)
            .unwrap_or(Ok(()));

        // 优先用内存快照，其次 marker，最后强制 off 我们的端口
        let snap = self
            .snapshot
            .clone()
            .or_else(|| self.load_marker())
            .unwrap_or_else(|| {
                let service = primary_network_service().unwrap_or_else(|_| "Wi-Fi".into());
                ProxySnapshot {
                    service,
                    ..Default::default()
                }
            });

        // 仅当我们当前确实占用了系统代理，或 marker 表明我们占用时才恢复
        let current = read_snapshot(&snap.service).ok();
        let should_restore = self.enabled
            || current
                .as_ref()
                .map(|c| {
                    is_our_proxy(c, &snap.owned_host, snap.owned_port)
                        || (snap.owned_port != 0
                            && (c.web_port == snap.owned_port.to_string()
                                || c.secure_port == snap.owned_port.to_string()))
                            || looks_like_pulsecap_on(c, snap.owned_port)
                })
                .unwrap_or(self.enabled);

        if should_restore || self.enabled {
            restore_snapshot(&snap)?;
            restore_proxy_env(&snap.env_backup);
        }

        self.enabled = false;
        self.pending = false;
        self.snapshot = None;
        self.clear_marker();
        overlay_result?;
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn disable_linux(&mut self) -> Result<()> {
        let snap = self.snapshot.clone().or_else(|| self.load_marker());
        if let Some(snap) = snap {
            let current = linux::read_snapshot().ok();
            let should_restore = self.enabled
                || current
                    .as_ref()
                    .map(|c| {
                        is_our_proxy(c, &snap.owned_host, snap.owned_port)
                            || (snap.owned_port != 0
                                && (c.web_port == snap.owned_port.to_string()
                                    || c.secure_port == snap.owned_port.to_string()))
                            || looks_like_pulsecap_on(c, snap.owned_port)
                    })
                    .unwrap_or(self.enabled);
            if should_restore || self.enabled {
                linux::restore_snapshot(&snap)?;
            }
        } else if self.enabled {
            let _ = linux::force_off_orphan("", 0);
        }

        self.enabled = false;
        self.pending = false;
        self.snapshot = None;
        self.clear_marker();
        Ok(())
    }

    /// 进程退出时尽力恢复（不依赖 enabled 内存标志）
    pub fn force_restore_on_exit(&mut self) {
        #[cfg(target_os = "windows")]
        {
            let _ = self.disable_windows();
            return;
        }
        #[cfg(target_os = "macos")]
        {
            self.pending = false;
            // 先取 owned_port，disable() 会清空 snapshot
            let owned_port = self
                .snapshot
                .as_ref()
                .map(|s| s.owned_port)
                .or_else(|| self.load_marker().map(|m| m.owned_port))
                .unwrap_or(0);
            let _ = self.disable();
            // 再扫一遍：若 Wi-Fi 仍指向常见抓包端口且无监听，强制 off
            if let Ok(service) = primary_network_service() {
                if let Ok(cur) = read_snapshot(&service) {
                    if looks_like_pulsecap_on(&cur, owned_port)
                        && !port_is_listening(cur.web_port.parse().unwrap_or(0))
                    {
                        let _ = run_networksetup(&["-setwebproxystate", &service, "off"]);
                        let _ = run_networksetup(&["-setsecurewebproxystate", &service, "off"]);
                    }
                }
            }
            return;
        }
        #[cfg(target_os = "linux")]
        {
            self.pending = false;
            let owned = self
                .snapshot
                .as_ref()
                .map(|s| (s.owned_host.clone(), s.owned_port))
                .or_else(|| {
                    self.load_marker()
                        .map(|s| (s.owned_host.clone(), s.owned_port))
                });
            let _ = self.disable();
            if let Some((host, port)) = owned {
                let _ = linux::force_off_orphan(&host, port);
            } else {
                let _ = linux::force_off_orphan("127.0.0.1", 9080);
            }
            return;
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            self.pending = false;
            self.enabled = false;
            self.snapshot = None;
            self.clear_marker();
        }
    }

    fn heal_on_startup(&mut self) -> Result<()> {
        #[cfg(target_os = "windows")]
        {
            return self.heal_windows_on_startup();
        }
        #[cfg(target_os = "macos")]
        {
            return self.heal_macos_on_startup();
        }
        #[cfg(target_os = "linux")]
        {
            return self.heal_linux_on_startup();
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            Ok(())
        }
    }

    #[cfg(target_os = "macos")]
    fn heal_macos_on_startup(&mut self) -> Result<()> {
        if let Some(control_dir) = self.overlay_control_dir.as_deref() {
            if let Err(error) = macos_overlay::stop(control_dir) {
                tracing::warn!("恢复上次 macOS 全局代理覆盖失败: {error:#}");
            }
        }
        let marker = self.load_marker();
        let service = primary_network_service().unwrap_or_else(|_| "Wi-Fi".into());
        let current = read_snapshot(&service).ok();

        let orphan = if let Some(ref m) = marker {
            current
                .as_ref()
                .map(|c| {
                    is_our_proxy(c, &m.owned_host, m.owned_port)
                        || looks_like_pulsecap_on(c, m.owned_port)
                })
                .unwrap_or(true)
        } else {
            current
                .as_ref()
                .map(|c| {
                    looks_like_pulsecap(c)
                        && !port_is_listening(c.web_port.parse().unwrap_or(0))
                })
                .unwrap_or(false)
        };

        if orphan {
            if let Some(m) = marker {
                restore_snapshot(&m)?;
                restore_proxy_env(&m.env_backup);
            } else if let Some(c) = current {
                // 无快照：直接关掉 HTTP/HTTPS 代理，避免整机断网
                if looks_like_pulsecap(&c) {
                    let _ = run_networksetup(&["-setwebproxystate", &c.service, "off"]);
                    let _ = run_networksetup(&["-setsecurewebproxystate", &c.service, "off"]);
                    // 无快照时只清理指向本代理的环境变量，
                    // 避免误删用户为其他代理工具设置的变量
                    clear_env_proxy_to(&c.web_server, c.web_port.parse().unwrap_or(0));
                }
            }
            self.clear_marker();
            self.enabled = false;
            self.pending = false;
            self.snapshot = None;
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn heal_linux_on_startup(&mut self) -> Result<()> {
        let marker = self.load_marker();
        let current = linux::read_snapshot().ok();

        let orphan = if let Some(ref m) = marker {
            current
                .as_ref()
                .map(|c| {
                    is_our_proxy(c, &m.owned_host, m.owned_port)
                        || looks_like_pulsecap_on(c, m.owned_port)
                })
                .unwrap_or(true)
        } else {
            current
                .as_ref()
                .map(|c| {
                    looks_like_pulsecap(c)
                        && !port_is_listening(c.web_port.parse().unwrap_or(0))
                })
                .unwrap_or(false)
        };

        if orphan {
            if let Some(m) = marker {
                linux::restore_snapshot(&m)?;
            } else if let Some(c) = current {
                if looks_like_pulsecap(&c) {
                    let _ = linux::force_off_orphan(&c.web_server, c.web_port.parse().unwrap_or(9080));
                }
            }
            self.clear_marker();
            self.enabled = false;
            self.pending = false;
            self.snapshot = None;
        }
        Ok(())
    }

    #[cfg(target_os = "windows")]
    fn enable_windows_inner(&mut self, host: &str, port: u16) -> Result<()> {
        if self.snapshot.is_none() {
            let mut snapshot = read_windows_snapshot()?;
            snapshot.owned_host = host.to_string();
            snapshot.owned_port = port;
            self.snapshot = Some(snapshot);
        }
        self.persist_marker()?;
        set_windows_proxy(host, port)?;
        if !windows_proxy_matches(host, port)? {
            return Err(anyhow!("Windows 系统代理写入后未生效"));
        }
        self.enabled = true;
        self.pending = false;
        Ok(())
    }

    #[cfg(target_os = "windows")]
    fn disable_windows(&mut self) -> Result<()> {
        self.pending = false;
        let snapshot = self.snapshot.clone().or_else(|| self.load_marker());
        if let Some(snapshot) = snapshot {
            if self.enabled
                || windows_proxy_matches(&snapshot.owned_host, snapshot.owned_port).unwrap_or(false)
            {
                restore_windows_snapshot(&snapshot)?;
            }
        }
        self.enabled = false;
        self.snapshot = None;
        self.clear_marker();
        Ok(())
    }

    #[cfg(target_os = "windows")]
    fn heal_windows_on_startup(&mut self) -> Result<()> {
        if let Some(snapshot) = self.load_marker() {
            if windows_proxy_matches(&snapshot.owned_host, snapshot.owned_port).unwrap_or(false) {
                restore_windows_snapshot(&snapshot)?;
            }
            self.clear_marker();
        }
        self.enabled = false;
        self.pending = false;
        self.snapshot = None;
        Ok(())
    }

    fn persist_marker(&self) -> Result<()> {
        let Some(path) = &self.marker_path else {
            return Ok(());
        };
        let Some(snap) = &self.snapshot else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(snap)?;
        fs::write(path, text)?;
        Ok(())
    }

    fn load_marker(&self) -> Option<ProxySnapshot> {
        let path = self.marker_path.as_ref()?;
        let text = fs::read_to_string(path).ok()?;
        serde_json::from_str(&text).ok()
    }

    fn clear_marker(&self) {
        if let Some(path) = &self.marker_path {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(target_os = "macos")]
pub fn run_helper() -> i32 {
    macos_overlay::run_helper()
}

#[cfg(not(target_os = "macos"))]
pub fn run_helper() -> i32 {
    eprintln!("PulseCap system proxy helper is only available on macOS");
    1
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn is_our_proxy(snap: &ProxySnapshot, host: &str, port: u16) -> bool {
    if host.is_empty() || port == 0 {
        return looks_like_pulsecap(snap);
    }
    let port_s = port.to_string();
    (snap.web_enabled && snap.web_server == host && snap.web_port == port_s)
        || (snap.secure_enabled && snap.secure_server == host && snap.secure_port == port_s)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn looks_like_pulsecap(snap: &ProxySnapshot) -> bool {
    looks_like_pulsecap_on(snap, 0)
}

/// owned_port 为快照里记录的「我们开启时使用的端口」；
/// 用户改过端口后仍要能识别残留，不能只认默认 9080。
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn looks_like_pulsecap_on(snap: &ProxySnapshot, owned_port: u16) -> bool {
    let is_loopback = |s: &str| s == "127.0.0.1" || s == "localhost" || s.is_empty();
    let owned = owned_port.to_string();
    let our_port =
        |p: &str| p == "9080" || (owned_port != 0 && p == owned.as_str());
    let web = snap.web_enabled && is_loopback(&snap.web_server) && our_port(&snap.web_port);
    let secure =
        snap.secure_enabled && is_loopback(&snap.secure_server) && our_port(&snap.secure_port);
    web || secure
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn port_is_listening(port: u16) -> bool {
    if port == 0 {
        return false;
    }
    // 轻量探测：绑定会失败则说明有人在听；用 lsof 更准但依赖外部命令
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        std::time::Duration::from_millis(80),
    )
    .is_ok()
}

#[cfg(target_os = "macos")]
fn primary_network_service() -> Result<String> {
    let services = enabled_network_services()?;

    // networksetup 的服务顺序不等于当前出网网卡，优先跟随默认路由，
    // 否则接入有线网/USB 网卡时可能把代理写到未使用的 Wi-Fi 服务上。
    if let Some(interface) = default_route_interface() {
        if let Some(service) = service_for_interface(&interface) {
            if services.iter().any(|candidate| candidate == &service) {
                return Ok(service);
            }
        }
    }

    for pref in ["Wi-Fi", "Ethernet", "USB 10/100/1000 LAN"] {
        if services.iter().any(|s| s == pref) {
            return Ok(pref.to_string());
        }
    }
    services
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("no network service"))
}

#[cfg(target_os = "macos")]
fn enabled_network_services() -> Result<Vec<String>> {
    let out = Command::new("networksetup")
        .args(["-listallnetworkservices"])
        .output()
        .context("networksetup listallnetworkservices")?;
    if !out.status.success() {
        return Err(anyhow!("networksetup failed"));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let services = text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with("An asterisk") && !l.starts_with('*'))
        .map(|s| s.trim_start_matches('*').to_string())
        .collect::<Vec<_>>();
    if services.is_empty() {
        return Err(anyhow!("no enabled network service"));
    }
    Ok(services)
}

#[cfg(target_os = "macos")]
fn default_route_interface() -> Option<String> {
    let out = Command::new("route")
        .args(["-n", "get", "default"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|line| {
            let mut fields = line.split_whitespace();
            (fields.next() == Some("interface:")).then(|| fields.next().unwrap_or_default())
        })
        .filter(|interface| !interface.is_empty())
        .map(str::to_owned)
}

#[cfg(target_os = "macos")]
fn service_for_interface(interface: &str) -> Option<String> {
    let out = Command::new("networksetup")
        .args(["-listnetworkserviceorder"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }

    let mut service = None;
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let line = line.trim();
        let is_service_line = line
            .strip_prefix('(')
            .and_then(|rest| rest.chars().next())
            .map(|first| first.is_ascii_digit())
            .unwrap_or(false);
        if is_service_line && line.contains(')') {
            service = line
                .split_once(')')
                .map(|(_, name)| name.trim().trim_start_matches('*').to_string());
            continue;
        }
        let Some((_, device)) = line.split_once("Device:") else {
            continue;
        };
        let device = device.trim().trim_end_matches(')').trim();
        if device == interface {
            return service;
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn read_snapshot(service: &str) -> Result<ProxySnapshot> {
    let web = run_networksetup_capture(&["-getwebproxy", service])?;
    let secure = run_networksetup_capture(&["-getsecurewebproxy", service])?;
    let bypass = run_networksetup_capture(&["-getproxybypassdomains", service])?;
    Ok(ProxySnapshot {
        service: service.to_string(),
        web_enabled: parse_enabled(&web),
        web_server: parse_field(&web, "Server:"),
        web_port: parse_field(&web, "Port:"),
        secure_enabled: parse_enabled(&secure),
        secure_server: parse_field(&secure, "Server:"),
        secure_port: parse_field(&secure, "Port:"),
        bypass_domains: parse_bypass_domains(&bypass),
        additional_services: Vec::new(),
        proxy_mode: String::new(),
        owned_host: String::new(),
        owned_port: 0,
        env_backup: Vec::new(),
    })
}

#[cfg(target_os = "macos")]
fn restore_snapshot(snap: &ProxySnapshot) -> Result<()> {
    let service = if snap.service.is_empty() {
        primary_network_service()?
    } else {
        snap.service.clone()
    };

    if snap.web_enabled && !snap.web_server.is_empty() && !snap.web_port.is_empty() {
        // 不要恢复成我们自己的端口（防止自愈后再次断网）
        if snap.web_server == snap.owned_host && snap.web_port == snap.owned_port.to_string() {
            run_networksetup(&["-setwebproxystate", &service, "off"])?;
        } else {
            run_networksetup(&["-setwebproxy", &service, &snap.web_server, &snap.web_port])?;
            run_networksetup(&["-setwebproxystate", &service, "on"])?;
        }
    } else {
        run_networksetup(&["-setwebproxystate", &service, "off"])?;
    }

    if snap.secure_enabled && !snap.secure_server.is_empty() && !snap.secure_port.is_empty() {
        if snap.secure_server == snap.owned_host && snap.secure_port == snap.owned_port.to_string()
        {
            run_networksetup(&["-setsecurewebproxystate", &service, "off"])?;
        } else {
            run_networksetup(&[
                "-setsecurewebproxy",
                &service,
                &snap.secure_server,
                &snap.secure_port,
            ])?;
            run_networksetup(&["-setsecurewebproxystate", &service, "on"])?;
        }
    } else {
        run_networksetup(&["-setsecurewebproxystate", &service, "off"])?;
    }
    set_bypass_domains(&service, &snap.bypass_domains)?;
    for additional in &snap.additional_services {
        restore_service_snapshot(additional)?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn restore_service_snapshot(snap: &ServiceProxySnapshot) -> Result<()> {
    if snap.web_enabled && !snap.web_server.is_empty() && !snap.web_port.is_empty() {
        run_networksetup(&[
            "-setwebproxy",
            &snap.service,
            &snap.web_server,
            &snap.web_port,
        ])?;
        run_networksetup(&["-setwebproxystate", &snap.service, "on"])?;
    } else {
        run_networksetup(&["-setwebproxystate", &snap.service, "off"])?;
    }
    if snap.secure_enabled && !snap.secure_server.is_empty() && !snap.secure_port.is_empty() {
        run_networksetup(&[
            "-setsecurewebproxy",
            &snap.service,
            &snap.secure_server,
            &snap.secure_port,
        ])?;
        run_networksetup(&["-setsecurewebproxystate", &snap.service, "on"])?;
    } else {
        run_networksetup(&["-setsecurewebproxystate", &snap.service, "off"])?;
    }
    set_bypass_domains(&snap.service, &snap.bypass_domains)
}

#[cfg(target_os = "macos")]
fn capture_bypass_domains(domains: &[String]) -> Vec<String> {
    let mut filtered = domains
        .iter()
        .filter(|domain| {
            let domain = domain.trim().to_ascii_lowercase();
            matches!(
                domain.as_str(),
                "*.local"
                    | "169.254.0.0/16"
                    | "10.0.0.0/8"
                    | "172.16.0.0/12"
                    | "192.168.0.0/16"
            )
        })
        .cloned()
        .collect::<Vec<_>>();
    // 抓包期间不能继承 Clash/VPN 的域名白名单，否则目标业务请求会绕过 PulseCap。
    filtered.sort_by_key(|domain| domain.to_ascii_lowercase());
    filtered.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
    // Chromium/Edge 默认强制绕过回环地址；该特殊规则用于撤销隐式绕过。
    if !filtered
        .iter()
        .any(|domain| domain.eq_ignore_ascii_case("<-loopback>"))
    {
        filtered.push("<-loopback>".to_string());
    }
    filtered
}

#[cfg(target_os = "macos")]
fn set_bypass_domains(service: &str, domains: &[String]) -> Result<()> {
    let mut args = vec!["-setproxybypassdomains".to_string(), service.to_string()];
    if domains.is_empty() {
        args.push("Empty".to_string());
    } else {
        args.extend(domains.iter().cloned());
    }
    let refs = args.iter().map(String::as_str).collect::<Vec<_>>();
    run_networksetup(&refs)
}

#[cfg(target_os = "macos")]
fn set_service_proxy(service: &str, host: &str, port: u16, bypass: &[String]) -> Result<()> {
    let port = port.to_string();
    run_networksetup(&["-setwebproxy", service, host, &port])?;
    run_networksetup(&["-setwebproxystate", service, "on"])?;
    run_networksetup(&["-setsecurewebproxy", service, host, &port])?;
    run_networksetup(&["-setsecurewebproxystate", service, "on"])?;
    set_bypass_domains(service, bypass)
}

#[cfg(target_os = "macos")]
fn read_service_snapshot(service: &str) -> Result<ServiceProxySnapshot> {
    let web = run_networksetup_capture(&["-getwebproxy", service])?;
    let secure = run_networksetup_capture(&["-getsecurewebproxy", service])?;
    let bypass = run_networksetup_capture(&["-getproxybypassdomains", service])?;
    Ok(ServiceProxySnapshot {
        service: service.to_string(),
        web_enabled: parse_enabled(&web),
        web_server: parse_field(&web, "Server:"),
        web_port: parse_field(&web, "Port:"),
        secure_enabled: parse_enabled(&secure),
        secure_server: parse_field(&secure, "Server:"),
        secure_port: parse_field(&secure, "Port:"),
        bypass_domains: parse_bypass_domains(&bypass),
    })
}

#[cfg(target_os = "macos")]
fn dynamic_global_matches(host: &str, port: u16) -> bool {
    let Ok(output) = Command::new("scutil").arg("--proxy").output() else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let top_level = text.split("__SCOPED__").next().unwrap_or(&text);
    parse_scutil_field(top_level, "HTTPEnable") == "1"
        && parse_scutil_field(top_level, "HTTPSEnable") == "1"
        && parse_scutil_field(top_level, "HTTPProxy") == host
        && parse_scutil_field(top_level, "HTTPSProxy") == host
        && parse_scutil_field(top_level, "HTTPPort") == port.to_string()
        && parse_scutil_field(top_level, "HTTPSPort") == port.to_string()
}

#[cfg(target_os = "macos")]
fn parse_scutil_field(text: &str, key: &str) -> String {
    text.lines()
        .map(str::trim)
        .find_map(|line| {
            let (candidate, value) = line.split_once(" : ")?;
            (candidate == key).then(|| value.trim().to_string())
        })
        .unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn run_networksetup(args: &[&str]) -> Result<()> {
    let out = Command::new("networksetup").args(args).output()?;
    if !out.status.success() {
        return Err(anyhow!(
            "networksetup {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

/// 需要注入/还原的代理环境变量（大小写两套，不同工具约定不同）。
#[cfg(target_os = "macos")]
const PROXY_ENV_KEYS: [&str; 8] = [
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
];

#[cfg(target_os = "macos")]
fn env_get(key: &str) -> Option<String> {
    let out = Command::new("launchctl").args(["getenv", key]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!value.is_empty()).then_some(value)
}

#[cfg(target_os = "macos")]
fn env_set(key: &str, value: &str) {
    let result = Command::new("launchctl")
        .args(["setenv", key, value])
        .output();
    match result {
        Ok(out) if out.status.success() => {}
        Ok(out) => tracing::warn!(
            "launchctl setenv {key} 失败: {}",
            String::from_utf8_lossy(&out.stderr)
        ),
        Err(error) => tracing::warn!("launchctl setenv {key} 失败: {error}"),
    }
}

#[cfg(target_os = "macos")]
fn env_unset(key: &str) {
    let result = Command::new("launchctl").args(["unsetenv", key]).output();
    match result {
        Ok(out) if out.status.success() => {}
        Ok(out) => tracing::warn!(
            "launchctl unsetenv {key} 失败: {}",
            String::from_utf8_lossy(&out.stderr)
        ),
        Err(error) => tracing::warn!("launchctl unsetenv {key} 失败: {error}"),
    }
}

/// 拍下开启前用户已有的代理环境变量，供关闭时还原。
#[cfg(target_os = "macos")]
fn capture_proxy_env() -> Vec<(String, String)> {
    PROXY_ENV_KEYS
        .iter()
        .filter_map(|key| env_get(key).map(|value| (key.to_string(), value)))
        .collect()
}

/// 向 GUI 会话注入代理环境变量（仅对注入后新启动的进程生效）。
/// NO_PROXY 与系统代理 bypass 保持一致，避免 CLI 工具访问本机/内网时断网。
#[cfg(target_os = "macos")]
fn apply_env_proxy(host: &str, port: u16) {
    let proxy = format!("http://{host}:{port}");
    let mut no_proxy = "localhost,127.0.0.1,::1,*.local,169.254.0.0/16,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16"
        .to_string();
    // 保留用户原有 NO_PROXY 的自定义排除项
    if let Some(existing) = env_get("NO_PROXY").or_else(|| env_get("no_proxy")) {
        no_proxy = format!("{existing},{no_proxy}");
    }
    for key in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
        env_set(key, &proxy);
    }
    for key in ["http_proxy", "https_proxy", "all_proxy"] {
        env_set(key, &proxy);
    }
    env_set("NO_PROXY", &no_proxy);
    env_set("no_proxy", &no_proxy);
}

/// 仅清理指向指定 host:port 的代理环境变量。
/// 用于无备份快照时清理我们自己的残留，不会动用户为其他代理工具设置的变量。
#[cfg(target_os = "macos")]
fn clear_env_proxy_to(host: &str, port: u16) {
    if port == 0 {
        return;
    }
    for key in PROXY_ENV_KEYS {
        let Some(value) = env_get(key) else {
            continue;
        };
        if env_value_points_to(&value, host, port) {
            env_unset(key);
        }
    }
}

/// 判断代理环境变量值是否指向指定的 host:port，
/// 兼容 "http://h:p"、"h:p"、"socks5://h:p" 等写法。
#[cfg(target_os = "macos")]
fn env_value_points_to(value: &str, host: &str, port: u16) -> bool {
    let value = value.trim();
    if value.is_empty() {
        return false;
    }
    let normalized = if value.contains("://") {
        value.to_string()
    } else {
        format!("http://{value}")
    };
    let Ok(url) = url::Url::parse(&normalized) else {
        return false;
    };
    url.host_str()
        .map(|h| h.eq_ignore_ascii_case(host))
        .unwrap_or(false)
        && url.port_or_known_default() == Some(port)
}

/// 按开启前的备份还原代理环境变量；备份里没有的 key 直接 unset。
#[cfg(target_os = "macos")]
fn restore_proxy_env(backup: &[(String, String)]) {
    for key in PROXY_ENV_KEYS {
        match backup.iter().find(|(k, _)| k == key) {
            Some((_, value)) => env_set(key, value),
            None => env_unset(key),
        }
    }
}

#[cfg(target_os = "macos")]
fn run_networksetup_capture(args: &[&str]) -> Result<String> {
    let out = Command::new("networksetup").args(args).output()?;
    if !out.status.success() {
        return Err(anyhow!("networksetup {:?} failed", args));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

#[cfg(target_os = "macos")]
fn parse_enabled(text: &str) -> bool {
    text.lines()
        .find(|l| l.starts_with("Enabled:"))
        .map(|l| l.contains("Yes"))
        .unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn parse_field(text: &str, prefix: &str) -> String {
    text.lines()
        .find(|l| l.starts_with(prefix))
        .map(|l| l[prefix.len()..].trim().to_string())
        .unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn parse_bypass_domains(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line
                    .to_ascii_lowercase()
                    .starts_with("there aren't any bypass domains set on ")
        })
        .map(str::to_owned)
        .collect()
}

fn default_bypass_domains() -> Vec<String> {
    ["127.0.0.1", "localhost", "*.local", "169.254.0.0/16"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[cfg(target_os = "windows")]
const WINDOWS_INTERNET_SETTINGS: &str =
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";

#[cfg(target_os = "windows")]
fn read_windows_snapshot() -> Result<ProxySnapshot> {
    let enabled = reg_query_value("ProxyEnable")
        .map(|value| value.eq_ignore_ascii_case("0x1") || value == "1")
        .unwrap_or(false);
    let server = reg_query_value("ProxyServer").unwrap_or_default();
    let bypass = reg_query_value("ProxyOverride")
        .unwrap_or_default()
        .split(';')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect();
    Ok(ProxySnapshot {
        service: "WinINET".into(),
        web_enabled: enabled,
        web_server: server,
        web_port: String::new(),
        secure_enabled: enabled,
        secure_server: String::new(),
        secure_port: String::new(),
        bypass_domains: bypass,
        additional_services: Vec::new(),
        proxy_mode: String::new(),
        owned_host: String::new(),
        owned_port: 0,
        env_backup: Vec::new(),
    })
}

#[cfg(target_os = "windows")]
fn set_windows_proxy(host: &str, port: u16) -> Result<()> {
    reg_set_string("ProxyServer", &format!("{host}:{port}"))?;
    // 不写 localhost/<local> 绕过，确保 Edge 的回环请求也能进入 PulseCap。
    reg_set_string("ProxyOverride", "")?;
    reg_set_dword("ProxyEnable", 1)?;
    notify_windows_proxy_changed()?;
    Ok(())
}

#[cfg(target_os = "windows")]
fn restore_windows_snapshot(snapshot: &ProxySnapshot) -> Result<()> {
    if snapshot.web_server.is_empty() {
        reg_delete_value("ProxyServer")?;
    } else {
        reg_set_string("ProxyServer", &snapshot.web_server)?;
    }
    let bypass = snapshot.bypass_domains.join(";");
    if bypass.is_empty() {
        reg_delete_value("ProxyOverride")?;
    } else {
        reg_set_string("ProxyOverride", &bypass)?;
    }
    reg_set_dword("ProxyEnable", u32::from(snapshot.web_enabled))?;
    notify_windows_proxy_changed()?;
    Ok(())
}

#[cfg(target_os = "windows")]
fn windows_proxy_matches(host: &str, port: u16) -> Result<bool> {
    if host.is_empty() || port == 0 {
        return Ok(false);
    }
    let enabled = reg_query_value("ProxyEnable")
        .map(|value| value.eq_ignore_ascii_case("0x1") || value == "1")
        .unwrap_or(false);
    let expected = format!("{host}:{port}");
    Ok(enabled && reg_query_value("ProxyServer").as_deref() == Some(expected.as_str()))
}

#[cfg(target_os = "windows")]
fn reg_query_value(name: &str) -> Option<String> {
    let output = std_command("reg.exe")
        .args(["query", WINDOWS_INTERNET_SETTINGS, "/v", name])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find(|line| line.contains(name))
        .and_then(|line| {
            let fields = line.split_whitespace().collect::<Vec<_>>();
            let type_index = fields.iter().position(|field| field.starts_with("REG_"))?;
            Some(fields.get(type_index + 1..)?.join(" "))
        })
}

#[cfg(target_os = "windows")]
fn reg_set_string(name: &str, value: &str) -> Result<()> {
    run_reg(&[
        "add",
        WINDOWS_INTERNET_SETTINGS,
        "/v",
        name,
        "/t",
        "REG_SZ",
        "/d",
        value,
        "/f",
    ])
}

#[cfg(target_os = "windows")]
fn reg_set_dword(name: &str, value: u32) -> Result<()> {
    let value = value.to_string();
    run_reg(&[
        "add",
        WINDOWS_INTERNET_SETTINGS,
        "/v",
        name,
        "/t",
        "REG_DWORD",
        "/d",
        &value,
        "/f",
    ])
}

#[cfg(target_os = "windows")]
fn reg_delete_value(name: &str) -> Result<()> {
    let output = std_command("reg.exe")
        .args(["delete", WINDOWS_INTERNET_SETTINGS, "/v", name, "/f"])
        .output()?;
    // 值原本不存在也属于恢复成功。
    if output.status.success() || reg_query_value(name).is_none() {
        Ok(())
    } else {
        Err(anyhow!(
            "reg.exe 删除 {name} 失败: {}",
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

#[cfg(target_os = "windows")]
fn run_reg(args: &[&str]) -> Result<()> {
    let output = std_command("reg.exe").args(args).output()?;
    if !output.status.success() {
        return Err(anyhow!(
            "reg.exe {:?} 失败: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn notify_windows_proxy_changed() -> Result<()> {
    use windows_sys::Win32::Networking::WinInet::{
        InternetSetOptionW, INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED,
    };
    let changed = unsafe {
        InternetSetOptionW(
            std::ptr::null(),
            INTERNET_OPTION_SETTINGS_CHANGED,
            std::ptr::null(),
            0,
        )
    };
    let refreshed = unsafe {
        InternetSetOptionW(
            std::ptr::null_mut(),
            INTERNET_OPTION_REFRESH,
            std::ptr::null_mut(),
            0,
        )
    };
    if changed == 0 || refreshed == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
