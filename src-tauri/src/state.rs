#![allow(dead_code)]
use crate::cert::CertAuthority;
use crate::rules::RuleEngine;
use crate::store::SessionStore;
use crate::sys_proxy::SystemProxyController;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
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
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyStatus {
    pub running: bool,
    pub port: u16,
    pub listen_addr: String,
    pub system_proxy: bool,
    pub session_count: usize,
    pub capturing: bool,
    pub cert_ready: bool,
    pub lan_ips: Vec<String>,
    pub host_rule_count: usize,
    pub rewrite_rule_count: usize,
}

pub struct AppState {
    pub settings: Mutex<AppSettings>,
    pub store: Arc<SessionStore>,
    pub ca: Arc<CertAuthority>,
    pub rules: Arc<RuleEngine>,
    pub sys_proxy: Mutex<SystemProxyController>,
    pub running: AtomicBool,
    pub capturing: AtomicBool,
    pub proxy_handle: Mutex<Option<JoinHandle<()>>>,
    pub shutdown_tx: Mutex<Option<watch::Sender<bool>>>,
    pub app_dir: PathBuf,
    pub settings_path: PathBuf,
}

impl AppState {
    pub fn new(app_dir: PathBuf, ca: CertAuthority) -> Self {
        let settings_path = app_dir.join("settings.json");
        let rules_path = app_dir.join("rules.json");
        let settings = load_settings(&settings_path).unwrap_or_default();
        let store = SessionStore::new(settings.max_sessions, settings.body_limit_bytes);
        let rules = RuleEngine::load_or_default(rules_path);
        Self {
            settings: Mutex::new(settings),
            store: Arc::new(store),
            ca: Arc::new(ca),
            rules: Arc::new(rules),
            sys_proxy: Mutex::new(SystemProxyController::with_app_dir(&app_dir)),
            running: AtomicBool::new(false),
            capturing: AtomicBool::new(true),
            proxy_handle: Mutex::new(None),
            shutdown_tx: Mutex::new(None),
            app_dir,
            settings_path,
        }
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
        ProxyStatus {
            running: self.is_running(),
            port: settings.port,
            listen_addr: settings.listen_addr,
            system_proxy: self.sys_proxy.lock().is_enabled(),
            session_count: self.store.len(),
            capturing: self.is_capturing(),
            cert_ready: true,
            lan_ips: list_lan_ips(),
            host_rule_count: rules.hosts.iter().filter(|h| h.enabled).count(),
            rewrite_rule_count: rules.rewrites.iter().filter(|r| r.enabled).count(),
        }
    }

    pub fn save_settings(&self) -> anyhow::Result<()> {
        let s = self.settings.lock().clone();
        let text = serde_json::to_string_pretty(&s)?;
        std::fs::write(&self.settings_path, text)?;
        self.store
            .set_limits(s.max_sessions, s.body_limit_bytes);
        Ok(())
    }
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
