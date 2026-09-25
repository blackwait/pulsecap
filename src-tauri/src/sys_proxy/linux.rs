//! Linux 系统代理：GNOME / Ubuntu 使用 gsettings（org.gnome.system.proxy）。

use super::{is_our_proxy, looks_like_pulsecap, port_is_listening, ProxySnapshot};
use anyhow::{anyhow, Context, Result};
use std::process::Command;

const SCHEMA: &str = "org.gnome.system.proxy";
const SCHEMA_HTTP: &str = "org.gnome.system.proxy.http";
const SCHEMA_HTTPS: &str = "org.gnome.system.proxy.https";

pub fn ensure_supported() -> Result<()> {
    which_gsettings()?;
    // 探测 schema 是否可用（非 GNOME 桌面会失败）
    gsettings_get(SCHEMA, "mode").context(
        "当前桌面不支持 GNOME 系统代理（需要 gsettings / org.gnome.system.proxy）。\
请手动将 HTTP/HTTPS 代理设为 127.0.0.1:端口",
    )?;
    Ok(())
}

pub fn read_snapshot() -> Result<ProxySnapshot> {
    ensure_supported()?;
    let mode = parse_gsettings_string(&gsettings_get(SCHEMA, "mode")?);
    let http_enabled = parse_gsettings_bool(&gsettings_get(SCHEMA_HTTP, "enabled")?);
    let http_host = parse_gsettings_string(&gsettings_get(SCHEMA_HTTP, "host")?);
    let http_port = gsettings_get(SCHEMA_HTTP, "port")?;
    let https_host = parse_gsettings_string(&gsettings_get(SCHEMA_HTTPS, "host")?);
    let https_port = gsettings_get(SCHEMA_HTTPS, "port")?;
    let bypass = parse_ignore_hosts(&gsettings_get(SCHEMA, "ignore-hosts")?);

    Ok(ProxySnapshot {
        service: "GNOME".into(),
        proxy_mode: mode,
        web_enabled: http_enabled,
        web_server: http_host,
        web_port: http_port,
        secure_enabled: true, // HTTPS 子 schema 无独立 enabled，跟 mode=manual 一起生效
        secure_server: https_host,
        secure_port: https_port,
        bypass_domains: bypass,
        additional_services: Vec::new(),
        owned_host: String::new(),
        owned_port: 0,
        env_backup: Vec::new(),
    })
}

pub fn set_proxy(host: &str, port: u16, bypass: &[String]) -> Result<()> {
    ensure_supported()?;
    let port_s = port.to_string();

    gsettings_set_string(SCHEMA_HTTP, "host", host)?;
    gsettings_set(SCHEMA_HTTP, "port", &port_s)?;
    gsettings_set(SCHEMA_HTTP, "enabled", "true")?;

    gsettings_set_string(SCHEMA_HTTPS, "host", host)?;
    gsettings_set(SCHEMA_HTTPS, "port", &port_s)?;

    // 分别配置 http/https，避免 use-same-proxy 覆盖 https 端口差异
    gsettings_set(SCHEMA, "use-same-proxy", "false")?;
    set_ignore_hosts(bypass)?;
    gsettings_set_string(SCHEMA, "mode", "manual")?;

    if !proxy_matches(host, port)? {
        return Err(anyhow!(
            "Linux 系统代理写入后未生效（gsettings mode/host/port 校验失败）"
        ));
    }
    Ok(())
}

pub fn restore_snapshot(snap: &ProxySnapshot) -> Result<()> {
    ensure_supported()?;

    let mode = if snap.proxy_mode.is_empty() {
        if snap.web_enabled {
            "manual"
        } else {
            "none"
        }
    } else {
        snap.proxy_mode.as_str()
    };

    // 若快照指向我们自己占用的代理，恢复时关掉，避免再次自环断网
    let restore_ourself = !snap.owned_host.is_empty()
        && snap.owned_port != 0
        && ((snap.web_server == snap.owned_host && snap.web_port == snap.owned_port.to_string())
            || (snap.secure_server == snap.owned_host
                && snap.secure_port == snap.owned_port.to_string()));

    if restore_ourself || (!snap.web_enabled && mode != "manual" && mode != "auto") {
        gsettings_set(SCHEMA_HTTP, "enabled", "false")?;
        gsettings_set_string(SCHEMA_HTTP, "host", "")?;
        gsettings_set(SCHEMA_HTTP, "port", "0")?;
        gsettings_set_string(SCHEMA_HTTPS, "host", "")?;
        gsettings_set(SCHEMA_HTTPS, "port", "0")?;
        set_ignore_hosts(&default_linux_bypass())?;
        gsettings_set_string(SCHEMA, "mode", "none")?;
        return Ok(());
    }

    gsettings_set_string(SCHEMA_HTTP, "host", &snap.web_server)?;
    gsettings_set(
        SCHEMA_HTTP,
        "port",
        if snap.web_port.is_empty() {
            "0"
        } else {
            &snap.web_port
        },
    )?;
    gsettings_set(
        SCHEMA_HTTP,
        "enabled",
        if snap.web_enabled { "true" } else { "false" },
    )?;

    gsettings_set_string(SCHEMA_HTTPS, "host", &snap.secure_server)?;
    gsettings_set(
        SCHEMA_HTTPS,
        "port",
        if snap.secure_port.is_empty() {
            "0"
        } else {
            &snap.secure_port
        },
    )?;

    let bypass = if snap.bypass_domains.is_empty() {
        default_linux_bypass()
    } else {
        snap.bypass_domains.clone()
    };
    set_ignore_hosts(&bypass)?;
    gsettings_set_string(SCHEMA, "mode", mode)?;
    Ok(())
}

pub fn proxy_matches(host: &str, port: u16) -> Result<bool> {
    let mode = parse_gsettings_string(&gsettings_get(SCHEMA, "mode")?);
    if mode != "manual" {
        return Ok(false);
    }
    let http_enabled = parse_gsettings_bool(&gsettings_get(SCHEMA_HTTP, "enabled")?);
    let http_host = parse_gsettings_string(&gsettings_get(SCHEMA_HTTP, "host")?);
    let http_port = gsettings_get(SCHEMA_HTTP, "port")?;
    let https_host = parse_gsettings_string(&gsettings_get(SCHEMA_HTTPS, "host")?);
    let https_port = gsettings_get(SCHEMA_HTTPS, "port")?;
    let port_s = port.to_string();
    Ok(http_enabled
        && http_host == host
        && http_port == port_s
        && https_host == host
        && https_port == port_s)
}

pub fn force_off_orphan(owned_host: &str, owned_port: u16) -> Result<()> {
    let Ok(current) = read_snapshot() else {
        return Ok(());
    };
    let orphan = is_our_proxy(&current, owned_host, owned_port)
        || (looks_like_pulsecap(&current)
            && !port_is_listening(current.web_port.parse().unwrap_or(0)));
    if orphan {
        gsettings_set(SCHEMA_HTTP, "enabled", "false")?;
        gsettings_set_string(SCHEMA, "mode", "none")?;
    }
    Ok(())
}

pub fn capture_bypass_domains(domains: &[String]) -> Vec<String> {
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
    // 抓包期间不能继承上游代理的域名白名单；关闭时会从快照恢复。
    filtered.sort_by_key(|domain| domain.to_ascii_lowercase());
    filtered.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
    // Linux 桌面组件通常需要保留本机回环绕过。
    for essential in ["localhost", "127.0.0.0/8", "::1"] {
        if !filtered
            .iter()
            .any(|domain| domain.eq_ignore_ascii_case(essential))
        {
            filtered.push(essential.to_string());
        }
    }
    filtered
}

fn default_linux_bypass() -> Vec<String> {
    ["localhost", "127.0.0.0/8", "::1"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn which_gsettings() -> Result<()> {
    Command::new("gsettings")
        .arg("--version")
        .output()
        .context("未找到 gsettings，无法设置 Linux 系统代理")?;
    Ok(())
}

fn gsettings_get(schema: &str, key: &str) -> Result<String> {
    let out = Command::new("gsettings")
        .args(["get", schema, key])
        .output()
        .with_context(|| format!("gsettings get {schema} {key}"))?;
    if !out.status.success() {
        return Err(anyhow!(
            "gsettings get {schema} {key} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn gsettings_set(schema: &str, key: &str, value: &str) -> Result<()> {
    let out = Command::new("gsettings")
        .args(["set", schema, key, value])
        .output()
        .with_context(|| format!("gsettings set {schema} {key}"))?;
    if !out.status.success() {
        return Err(anyhow!(
            "gsettings set {schema} {key} {value} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

fn gsettings_set_string(schema: &str, key: &str, value: &str) -> Result<()> {
    // gsettings 字符串值需要单引号；内部单引号按 GVariant 规则转义
    let escaped = value.replace('\\', "\\\\").replace('\'', "\\'");
    gsettings_set(schema, key, &format!("'{escaped}'"))
}

fn set_ignore_hosts(domains: &[String]) -> Result<()> {
    let items = domains
        .iter()
        .map(|domain| format!("'{}'", domain.replace('\\', "\\\\").replace('\'', "\\'")))
        .collect::<Vec<_>>()
        .join(", ");
    gsettings_set(SCHEMA, "ignore-hosts", &format!("[{items}]"))
}

fn parse_gsettings_string(raw: &str) -> String {
    let raw = raw.trim();
    if raw == "''" || raw == "\"\"" {
        return String::new();
    }
    if let Some(inner) = raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        return inner.replace("\\'", "'").replace("\\\\", "\\");
    }
    if let Some(inner) = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return inner.to_string();
    }
    raw.to_string()
}

fn parse_gsettings_bool(raw: &str) -> bool {
    raw.trim().eq_ignore_ascii_case("true")
}

fn parse_ignore_hosts(raw: &str) -> Vec<String> {
    let raw = raw.trim();
    let inner = raw
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(raw);
    if inner.trim().is_empty() {
        return Vec::new();
    }
    inner
        .split(',')
        .map(|part| parse_gsettings_string(part.trim()))
        .filter(|s| !s.is_empty())
        .collect()
}
