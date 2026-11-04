use super::dynamic_global_matches;
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use system_configuration::core_foundation::{
    array::CFArray, base::TCFType, dictionary::CFDictionary, number::CFNumber,
    propertylist::CFPropertyList, string::CFString,
};
use system_configuration::dynamic_store::{SCDynamicStore, SCDynamicStoreBuilder};

const REQUEST_FILE: &str = "request.json";
const STATUS_FILE: &str = "status.json";
const STOP_FILE: &str = "stop.request";
const GLOBAL_PROXY_KEY: &str = "State:/Network/Global/Proxies";

#[derive(Debug, Serialize, Deserialize)]
struct OverlayRequest {
    host: String,
    port: u16,
    bypass_domains: Vec<String>,
    parent_pid: u32,
}

#[derive(Debug, Serialize, Deserialize)]
struct OverlayStatus {
    state: String,
    pid: u32,
    message: Option<String>,
}

pub(super) fn start(
    control_dir: &Path,
    host: &str,
    port: u16,
    bypass_domains: &[String],
) -> Result<()> {
    fs::create_dir_all(control_dir)?;
    stop(control_dir).context("无法停止旧的 macOS 全局代理辅助程序")?;
    clear_control_files(control_dir);
    let request = OverlayRequest {
        host: host.to_owned(),
        port,
        bypass_domains: bypass_domains.to_vec(),
        parent_pid: std::process::id(),
    };
    fs::write(
        control_dir.join(REQUEST_FILE),
        serde_json::to_vec(&request)?,
    )?;
    launch_elevated(&std::env::current_exe()?, control_dir)?;

    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        if let Some(status) = read_status(control_dir) {
            match status.state.as_str() {
                "active" if dynamic_global_matches(host, port) => return Ok(()),
                "error" => {
                    return Err(anyhow!(
                        "macOS 全局代理辅助程序失败: {}",
                        status.message.unwrap_or_else(|| "未知错误".into())
                    ));
                }
                _ => {}
            }
        }
        if Instant::now() >= deadline {
            let _ = fs::write(control_dir.join(STOP_FILE), b"stop");
            return Err(anyhow!("等待 macOS 全局代理辅助程序生效超时"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub(super) fn stop(control_dir: &Path) -> Result<()> {
    let Some(status) = read_status(control_dir) else {
        clear_control_files(control_dir);
        return Ok(());
    };
    if status.state == "stopped" || status.state == "error" || !process_running(status.pid) {
        clear_control_files(control_dir);
        return Ok(());
    }

    fs::write(control_dir.join(STOP_FILE), b"stop")?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let status = read_status(control_dir);
        if status.as_ref().is_none_or(|value| {
            value.state == "stopped" || value.state == "error" || !process_running(value.pid)
        }) {
            clear_control_files(control_dir);
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(anyhow!("macOS 全局代理辅助程序停止超时"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub(super) fn run_helper() -> i32 {
    match run_helper_inner() {
        Ok(()) => 0,
        Err(error) => {
            if let Some(control_dir) = helper_control_dir() {
                let _ = write_status(&control_dir, "error", Some(&format!("{error:#}")));
            }
            eprintln!("PulseCap system proxy helper failed: {error:#}");
            1
        }
    }
}

fn run_helper_inner() -> Result<()> {
    if unsafe { libc::geteuid() } != 0 {
        return Err(anyhow!("macOS 全局代理辅助程序没有管理员权限"));
    }
    let control_dir = helper_control_dir().ok_or_else(|| anyhow!("缺少 --control-dir"))?;
    let request: OverlayRequest = serde_json::from_str(
        &fs::read_to_string(control_dir.join(REQUEST_FILE)).context("读取代理覆盖请求失败")?,
    )?;
    let _ = fs::remove_file(control_dir.join(STOP_FILE));
    write_status(&control_dir, "starting", Some("正在覆盖 VPN 全局代理状态"))?;

    let store = SCDynamicStoreBuilder::new("PulseCap system proxy overlay")
        .build()
        .ok_or_else(|| anyhow!("无法创建 macOS Dynamic Store 会话"))?;
    let original = store.get(GLOBAL_PROXY_KEY);
    let proxy = proxy_dictionary(&request);
    set_proxy_dictionary(&store, &proxy)?;

    let deadline = Instant::now() + Duration::from_secs(3);
    while !dynamic_global_matches(&request.host, request.port) {
        if Instant::now() >= deadline {
            return Err(anyhow!("Dynamic Store 写入成功，但系统全局代理仍未切换"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    write_status(
        &control_dir,
        "active",
        Some("已接管 Edge 使用的全局代理状态"),
    )?;

    while !control_dir.join(STOP_FILE).exists() && process_running(request.parent_pid) {
        if !dynamic_global_matches(&request.host, request.port) {
            set_proxy_dictionary(&store, &proxy)?;
        }
        std::thread::sleep(Duration::from_millis(200));
    }

    // session key 会在会话关闭时自动删除；若系统尚未重新发布原状态，再显式补回快照。
    drop(store);
    std::thread::sleep(Duration::from_millis(250));
    restore_original_if_needed(original, &request)?;
    write_status(&control_dir, "stopped", Some("VPN 全局代理状态已恢复"))?;
    Ok(())
}

fn proxy_dictionary(request: &OverlayRequest) -> CFDictionary {
    let exceptions = request
        .bypass_domains
        .iter()
        .map(|domain| CFString::from(domain.as_str()))
        .collect::<Vec<_>>();
    let exceptions = CFArray::from_CFTypes(&exceptions);
    let pairs = vec![
        (
            CFString::from("HTTPEnable").as_CFType(),
            CFNumber::from(1).as_CFType(),
        ),
        (
            CFString::from("HTTPProxy").as_CFType(),
            CFString::from(request.host.as_str()).as_CFType(),
        ),
        (
            CFString::from("HTTPPort").as_CFType(),
            CFNumber::from(i32::from(request.port)).as_CFType(),
        ),
        (
            CFString::from("HTTPSEnable").as_CFType(),
            CFNumber::from(1).as_CFType(),
        ),
        (
            CFString::from("HTTPSProxy").as_CFType(),
            CFString::from(request.host.as_str()).as_CFType(),
        ),
        (
            CFString::from("HTTPSPort").as_CFType(),
            CFNumber::from(i32::from(request.port)).as_CFType(),
        ),
        (
            CFString::from("ExceptionsList").as_CFType(),
            exceptions.as_CFType(),
        ),
        (
            CFString::from("ProxyAutoConfigEnable").as_CFType(),
            CFNumber::from(0).as_CFType(),
        ),
        (
            CFString::from("SOCKSEnable").as_CFType(),
            CFNumber::from(0).as_CFType(),
        ),
        (
            CFString::from("FTPPassive").as_CFType(),
            CFNumber::from(1).as_CFType(),
        ),
    ];
    CFDictionary::from_CFType_pairs(&pairs).to_untyped()
}

fn set_proxy_dictionary(store: &SCDynamicStore, proxy: &CFDictionary) -> Result<()> {
    if !store.set::<CFString, CFDictionary>(CFString::from(GLOBAL_PROXY_KEY), proxy.clone()) {
        return Err(anyhow!("写入 State:/Network/Global/Proxies 被 macOS 拒绝"));
    }
    Ok(())
}

fn restore_original_if_needed(
    original: Option<CFPropertyList>,
    request: &OverlayRequest,
) -> Result<()> {
    if !dynamic_global_matches(&request.host, request.port) {
        return Ok(());
    }
    let store = SCDynamicStoreBuilder::new("PulseCap restore system proxy")
        .build()
        .ok_or_else(|| anyhow!("无法创建 macOS Dynamic Store 恢复会话"))?;
    let restored = if let Some(original) = original {
        store.set_raw(GLOBAL_PROXY_KEY, &original)
    } else {
        store.remove(GLOBAL_PROXY_KEY)
    };
    if !restored {
        return Err(anyhow!("恢复 VPN 原始全局代理状态失败"));
    }
    Ok(())
}

fn launch_elevated(executable: &Path, control_dir: &Path) -> Result<()> {
    let executable = apple_script_string(&executable.to_string_lossy());
    let control_dir = apple_script_string(&control_dir.to_string_lossy());
    let script = format!(
        "do shell script (quoted form of \"{executable}\" & \" --system-proxy-helper --control-dir \" & quoted form of \"{control_dir}\" & \" >/dev/null 2>&1 &\") with administrator privileges"
    );
    let output = Command::new("osascript").args(["-e", &script]).output()?;
    if !output.status.success() {
        return Err(anyhow!(
            "管理员授权失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

fn helper_control_dir() -> Option<PathBuf> {
    let args = std::env::args().collect::<Vec<_>>();
    args.iter()
        .position(|arg| arg == "--control-dir")
        .and_then(|index| args.get(index + 1))
        .map(PathBuf::from)
}

fn read_status(control_dir: &Path) -> Option<OverlayStatus> {
    let text = fs::read_to_string(control_dir.join(STATUS_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_status(control_dir: &Path, state: &str, message: Option<&str>) -> Result<()> {
    let status = OverlayStatus {
        state: state.into(),
        pid: std::process::id(),
        message: message.map(str::to_owned),
    };
    fs::write(control_dir.join(STATUS_FILE), serde_json::to_vec(&status)?)?;
    Ok(())
}

fn clear_control_files(control_dir: &Path) {
    let _ = fs::remove_file(control_dir.join(STOP_FILE));
    let _ = fs::remove_file(control_dir.join(STATUS_FILE));
    let _ = fs::remove_file(control_dir.join(REQUEST_FILE));
}

fn process_running(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let result = unsafe { libc::kill(pid as libc::pid_t, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

fn apple_script_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}
