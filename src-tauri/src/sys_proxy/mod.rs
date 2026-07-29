//! macOS 系统代理控制：开启前快照，关闭/退出/启动自愈时恢复。
//! 关键点：tauri dev 热重载会直接杀进程，内存状态丢失，必须落盘 marker。
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProxySnapshot {
    pub service: String,
    pub web_enabled: bool,
    pub web_server: String,
    pub web_port: String,
    pub secure_enabled: bool,
    pub secure_server: String,
    pub secure_port: String,
    /// 我们开启时使用的目标，便于识别“残留是我们设的”
    pub owned_host: String,
    pub owned_port: u16,
}

#[derive(Default)]
pub struct SystemProxyController {
    snapshot: Option<ProxySnapshot>,
    enabled: bool,
    marker_path: Option<PathBuf>,
}

impl SystemProxyController {
    pub fn with_app_dir(app_dir: &Path) -> Self {
        let mut c = Self::default();
        c.marker_path = Some(app_dir.join("sys_proxy_marker.json"));
        // 启动自愈：上次异常退出留下的系统代理
        if let Err(e) = c.heal_on_startup() {
            tracing::warn!("sys proxy heal on startup failed: {e:#}");
        }
        c
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn enable(&mut self, host: &str, port: u16) -> Result<()> {
        let service = primary_network_service()?;
        // 只在第一次开启时拍快照，避免覆盖用户原始配置
        if self.snapshot.is_none() {
            let mut snap = read_snapshot(&service)?;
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
            snap.owned_host = host.to_string();
            snap.owned_port = port;
            self.snapshot = Some(snap);
        } else if let Some(snap) = self.snapshot.as_mut() {
            snap.owned_host = host.to_string();
            snap.owned_port = port;
        }

        run_networksetup(&["-setwebproxy", &service, host, &port.to_string()])?;
        run_networksetup(&["-setwebproxystate", &service, "on"])?;
        run_networksetup(&["-setsecurewebproxy", &service, host, &port.to_string()])?;
        run_networksetup(&["-setsecurewebproxystate", &service, "on"])?;

        // 本机直连绕过，避免环路
        let _ = run_networksetup(&[
            "-setproxybypassdomains",
            &service,
            "127.0.0.1",
            "localhost",
            "*.local",
            "169.254.0.0/16",
        ]);

        self.enabled = true;
        self.persist_marker()?;
        Ok(())
    }

    pub fn disable(&mut self) -> Result<()> {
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
                        || looks_like_pulsecap(c)
                })
                .unwrap_or(self.enabled);

        if should_restore || self.enabled {
            restore_snapshot(&snap)?;
        }

        self.enabled = false;
        self.snapshot = None;
        self.clear_marker();
        Ok(())
    }

    /// 进程退出时尽力恢复（不依赖 enabled 内存标志）
    pub fn force_restore_on_exit(&mut self) {
        let _ = self.disable();
        // 再扫一遍：若 Wi-Fi 仍指向常见抓包端口且无监听，强制 off
        if let Ok(service) = primary_network_service() {
            if let Ok(cur) = read_snapshot(&service) {
                if looks_like_pulsecap(&cur) && !port_is_listening(cur.web_port.parse().unwrap_or(0))
                {
                    let _ = run_networksetup(&["-setwebproxystate", &service, "off"]);
                    let _ = run_networksetup(&["-setsecurewebproxystate", &service, "off"]);
                }
            }
        }
    }

    fn heal_on_startup(&mut self) -> Result<()> {
        let marker = self.load_marker();
        let service = primary_network_service().unwrap_or_else(|_| "Wi-Fi".into());
        let current = read_snapshot(&service).ok();

        let orphan = if let Some(ref m) = marker {
            current
                .as_ref()
                .map(|c| is_our_proxy(c, &m.owned_host, m.owned_port) || looks_like_pulsecap(c))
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
            } else if let Some(c) = current {
                // 无快照：直接关掉 HTTP/HTTPS 代理，避免整机断网
                if looks_like_pulsecap(&c) {
                    let _ = run_networksetup(&["-setwebproxystate", &c.service, "off"]);
                    let _ = run_networksetup(&["-setsecurewebproxystate", &c.service, "off"]);
                }
            }
            self.clear_marker();
            self.enabled = false;
            self.snapshot = None;
        }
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

fn is_our_proxy(snap: &ProxySnapshot, host: &str, port: u16) -> bool {
    if host.is_empty() || port == 0 {
        return looks_like_pulsecap(snap);
    }
    let port_s = port.to_string();
    (snap.web_enabled && snap.web_server == host && snap.web_port == port_s)
        || (snap.secure_enabled && snap.secure_server == host && snap.secure_port == port_s)
}

fn looks_like_pulsecap(snap: &ProxySnapshot) -> bool {
    // PulseCap 默认 9080；也兼容设置里改过的本机回环代理
    let is_loopback = |s: &str| s == "127.0.0.1" || s == "localhost" || s.is_empty();
    let web = snap.web_enabled && is_loopback(&snap.web_server) && snap.web_port == "9080";
    let secure =
        snap.secure_enabled && is_loopback(&snap.secure_server) && snap.secure_port == "9080";
    web || secure
}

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

fn primary_network_service() -> Result<String> {
    let out = Command::new("networksetup")
        .args(["-listallnetworkservices"])
        .output()
        .context("networksetup listallnetworkservices")?;
    if !out.status.success() {
        return Err(anyhow!("networksetup failed"));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let services: Vec<String> = text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with("An asterisk") && !l.starts_with('*'))
        .map(|s| s.trim_start_matches('*').to_string())
        .collect();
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

fn read_snapshot(service: &str) -> Result<ProxySnapshot> {
    let web = run_networksetup_capture(&["-getwebproxy", service])?;
    let secure = run_networksetup_capture(&["-getsecurewebproxy", service])?;
    Ok(ProxySnapshot {
        service: service.to_string(),
        web_enabled: parse_enabled(&web),
        web_server: parse_field(&web, "Server:"),
        web_port: parse_field(&web, "Port:"),
        secure_enabled: parse_enabled(&secure),
        secure_server: parse_field(&secure, "Server:"),
        secure_port: parse_field(&secure, "Port:"),
        owned_host: String::new(),
        owned_port: 0,
    })
}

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
            run_networksetup(&[
                "-setwebproxy",
                &service,
                &snap.web_server,
                &snap.web_port,
            ])?;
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
    Ok(())
}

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

fn run_networksetup_capture(args: &[&str]) -> Result<String> {
    let out = Command::new("networksetup").args(args).output()?;
    if !out.status.success() {
        return Err(anyhow!("networksetup {:?} failed", args));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn parse_enabled(text: &str) -> bool {
    text.lines()
        .find(|l| l.starts_with("Enabled:"))
        .map(|l| l.contains("Yes"))
        .unwrap_or(false)
}

fn parse_field(text: &str, prefix: &str) -> String {
    text.lines()
        .find(|l| l.starts_with(prefix))
        .map(|l| l[prefix.len()..].trim().to_string())
        .unwrap_or_default()
}
