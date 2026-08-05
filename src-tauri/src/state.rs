#![allow(dead_code)]
use crate::cert::CertAuthority;
use crate::enhanced_capture::EnhancedCaptureController;
use crate::rules::RuleEngine;
use crate::store::SessionStore;
use crate::sys_proxy::SystemProxyController;
use crate::workspace::http_client::ExecRegistry;
use crate::workspace::mock_server::MockServerRegistry;
use crate::workspace::runner::RunnerRegistry;
use crate::workspace::store::WorkspaceStore;
use parking_lot::{Mutex, RwLock};
use reqwest::cookie::Jar;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU16, AtomicU32};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::watch;
use tokio::task::JoinHandle;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub port: u16,
    pub listen_addr: String,
    pub max_sessions: usize,
    pub body_limit_bytes: usize,
    pub auto_scroll: bool,
    pub theme: String,
    #[serde(default = "default_true")]
    pub ssl_enabled: bool,
    #[serde(default)]
    pub ssl_bypass_hosts: Vec<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            port: 9080,
            listen_addr: "0.0.0.0".into(),
            max_sessions: 5000,
            body_limit_bytes: 2 * 1024 * 1024,
            auto_scroll: true,
            theme: "dark".into(),
            ssl_enabled: true,
            ssl_bypass_hosts: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyStatus {
    pub running: bool,
    pub port: u16,
    pub listen_addr: String,
    pub system_proxy: bool,
    pub system_proxy_pending: bool,
    pub enhanced_capture: bool,
    pub enhanced_capture_pending: bool,
    pub enhanced_capture_supported: bool,
    pub enhanced_capture_message: Option<String>,
    pub session_count: usize,
    pub capturing: bool,
    pub cert_ready: bool,
    pub lan_ips: Vec<String>,
    pub host_rule_count: usize,
    pub rewrite_rule_count: usize,
    pub ssl_enabled: bool,
}

pub struct AppState {
    pub settings: Mutex<AppSettings>,
    pub store: Arc<SessionStore>,
    pub ca: Arc<CertAuthority>,
    pub rules: Arc<RuleEngine>,
    pub sys_proxy: Mutex<SystemProxyController>,
    pub enhanced_capture: Mutex<EnhancedCaptureController>,
    /// 增强抓包启动前的默认接口索引；代理上游绑定该接口以避免再次进入 TUN。
    pub upstream_interface_index: AtomicU32,
    /// 代理进程为增强抓包分配的本机 SOCKS 接入端口，0 表示代理尚未就绪。
    pub enhanced_capture_port: AtomicU16,
    pub running: AtomicBool,
    pub capturing: AtomicBool,
    pub proxy_handle: Mutex<Option<JoinHandle<()>>>,
    pub shutdown_tx: Mutex<Option<watch::Sender<bool>>>,
    pub app_dir: PathBuf,
    pub settings_path: PathBuf,
    /// 工作台（Postman 能力）数据
    pub workspace: Arc<WorkspaceStore>,
    /// 在跑的工作台请求，支撑取消
    pub exec_registry: Arc<ExecRegistry>,
    /// Collection Runner 的执行状态与当前子请求。
    pub runner_registry: Arc<RunnerRegistry>,
    /// 本地集合 Mock Server 与请求日志。
    pub mock_registry: Arc<MockServerRegistry>,
    /// 工作台请求共享的 Cookie 罐子，实现登录态跨请求保持
    pub cookie_jar: RwLock<Arc<Jar>>,
    /// IDEA 插件配对 token，仅存本机应用数据目录。
    pub pcas_token: String,
    pub pcas_shutdown_tx: Mutex<Option<watch::Sender<bool>>>,
}

impl AppState {
    pub fn new(app_dir: PathBuf, ca: CertAuthority) -> anyhow::Result<Self> {
        let settings_path = app_dir.join("settings.json");
        let rules_path = app_dir.join("rules.json");
        let workspace_path = app_dir.join("workspace.json");
        let settings = load_settings(&settings_path).unwrap_or_default();
        let store = SessionStore::new(settings.max_sessions, settings.body_limit_bytes);
        let rules = RuleEngine::load_or_default(rules_path);
        let workspace = WorkspaceStore::load_or_default(workspace_path)?;
        let cookie_jar = build_cookie_jar(&workspace.list_cookies()?)?;
        let pcas_token = crate::pcas_server::load_or_create_token(&app_dir)?;
        Ok(Self {
            settings: Mutex::new(settings),
            store: Arc::new(store),
            ca: Arc::new(ca),
            rules: Arc::new(rules),
            sys_proxy: Mutex::new(SystemProxyController::with_app_dir(&app_dir)),
            enhanced_capture: Mutex::new(EnhancedCaptureController::with_app_dir(&app_dir)),
            upstream_interface_index: AtomicU32::new(0),
            enhanced_capture_port: AtomicU16::new(0),
            running: AtomicBool::new(false),
            capturing: AtomicBool::new(true),
            proxy_handle: Mutex::new(None),
            shutdown_tx: Mutex::new(None),
            app_dir,
            settings_path,
            workspace: Arc::new(workspace),
            exec_registry: Arc::new(ExecRegistry::default()),
            runner_registry: Arc::new(RunnerRegistry::default()),
            mock_registry: Arc::new(MockServerRegistry::default()),
            cookie_jar: RwLock::new(cookie_jar),
            pcas_token,
            pcas_shutdown_tx: Mutex::new(None),
        })
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn is_capturing(&self) -> bool {
        self.capturing.load(Ordering::SeqCst)
    }

    pub fn status(&self) -> ProxyStatus {
        let settings = self.settings.lock().clone();
        let rules = self.rules.snapshot();
        let system_proxy = self.sys_proxy.lock();
        let mut enhanced_capture = self.enhanced_capture.lock();
        enhanced_capture.refresh();
        ProxyStatus {
            running: self.is_running(),
            port: settings.port,
            listen_addr: settings.listen_addr,
            system_proxy: system_proxy.is_enabled(),
            system_proxy_pending: system_proxy.is_pending(),
            enhanced_capture: enhanced_capture.is_enabled(),
            enhanced_capture_pending: enhanced_capture.is_pending(),
            enhanced_capture_supported: enhanced_capture.is_supported(),
            enhanced_capture_message: enhanced_capture.message(),
            session_count: self.store.len(),
            capturing: self.is_capturing(),
            cert_ready: true,
            lan_ips: list_lan_ips(),
            host_rule_count: rules.hosts.iter().filter(|h| h.enabled).count(),
            rewrite_rule_count: rules.rewrites.iter().filter(|r| r.enabled).count(),
            ssl_enabled: settings.ssl_enabled,
        }
    }

    pub fn save_settings(&self) -> anyhow::Result<()> {
        let s = self.settings.lock().clone();
        let text = serde_json::to_string_pretty(&s)?;
        std::fs::write(&self.settings_path, text)?;
        self.store.set_limits(s.max_sessions, s.body_limit_bytes);
        Ok(())
    }

    pub fn refresh_cookie_jar(&self) -> anyhow::Result<()> {
        *self.cookie_jar.write() = build_cookie_jar(&self.workspace.list_cookies()?)?;
        Ok(())
    }
}

fn default_true() -> bool {
    true
}

fn build_cookie_jar(cookies: &[crate::workspace::model::StoredCookie]) -> anyhow::Result<Arc<Jar>> {
    let jar = Jar::default();
    for cookie in cookies.iter().filter(|cookie| cookie.enabled) {
        let scheme = if cookie.secure { "https" } else { "http" };
        let url = url::Url::parse(&format!(
            "{scheme}://{}{}",
            cookie.domain.trim_start_matches('.'),
            cookie.path
        ))?;
        let mut text = format!("{}={}; Path={}", cookie.name, cookie.value, cookie.path);
        if !cookie.host_only {
            text.push_str(&format!("; Domain={}", cookie.domain));
        }
        if let Some(expires) = cookie.expires.as_deref().filter(|value| !value.is_empty()) {
            if expires.to_ascii_lowercase().starts_with("max-age=") {
                text.push_str(&format!("; {expires}"));
            } else {
                text.push_str(&format!("; Expires={expires}"));
            }
        }
        if cookie.http_only {
            text.push_str("; HttpOnly");
        }
        if cookie.secure {
            text.push_str("; Secure");
        }
        jar.add_cookie_str(&text, &url);
    }
    Ok(Arc::new(jar))
}

fn load_settings(path: &PathBuf) -> Option<AppSettings> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn list_lan_ips() -> Vec<String> {
    let mut ips = Vec::new();
    if let Ok(ip) = local_ip_address::local_ip() {
        ips.push(ip.to_string());
    }
    if let Ok(list) = local_ip_address::list_afinet_netifas() {
        for (_name, ip) in list {
            if let std::net::IpAddr::V4(v4) = ip {
                if !v4.is_loopback() {
                    let s = v4.to_string();
                    if !ips.contains(&s) {
                        ips.push(s);
                    }
                }
            }
        }
    }
    ips
}
