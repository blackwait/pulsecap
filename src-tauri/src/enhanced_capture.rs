use crate::process_utils::std_command;
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tun2proxy::{ArgDns, ArgProxy, Args, CancellationToken};

const STATUS_FILE: &str = "status.json";
const STOP_FILE: &str = "stop.request";

#[cfg(any(target_os = "macos", target_os = "windows"))]
const IPV4_CAPTURE_ROUTES: [(&str, &str); 4] = [
    ("0.0.0.0", "192.0.0.0"),
    ("64.0.0.0", "192.0.0.0"),
    ("128.0.0.0", "192.0.0.0"),
    ("192.0.0.0", "192.0.0.0"),
];

#[cfg(target_os = "macos")]
#[derive(Debug, Serialize, Deserialize)]
struct MacosRouteState {
    interface_name: String,
    routes: Vec<String>,
}

#[cfg(target_os = "windows")]
#[derive(Debug, Serialize, Deserialize)]
struct WindowsRouteState {
    interface_index: u32,
    routes: Vec<WindowsRoute>,
    #[serde(default = "default_windows_dns_configured")]
    dns_configured: bool,
}

#[cfg(target_os = "windows")]
fn default_windows_dns_configured() -> bool {
    // 兼容旧版状态文件：旧结构只会在 DNS 配置完成后进入正常运行状态。
    true
}

#[cfg(target_os = "windows")]
#[derive(Debug, Clone, Serialize, Deserialize)]
struct WindowsRoute {
    network: String,
    netmask: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HelperStatus {
    state: String,
    pid: u32,
    message: Option<String>,
}

pub struct EnhancedCaptureController {
    control_dir: PathBuf,
    enabled: bool,
    pending: bool,
    requested: bool,
    message: Option<String>,
}

impl EnhancedCaptureController {
    pub fn with_app_dir(app_dir: &Path) -> Self {
        let control_dir = app_dir.join("enhanced-capture");
        let _ = fs::create_dir_all(&control_dir);
        let mut controller = Self {
            control_dir,
            enabled: false,
            pending: false,
            requested: false,
            message: None,
        };
        controller.recover_previous_session();
        controller
    }

    pub fn is_supported(&self) -> bool {
        cfg!(any(target_os = "macos", target_os = "windows"))
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn is_pending(&self) -> bool {
        self.pending
    }

    pub fn message(&self) -> Option<String> {
        self.message.clone()
    }

    pub fn should_start(&self) -> bool {
        self.requested
    }

    pub fn request_enable(&mut self) {
        self.requested = true;
        self.pending = true;
        self.message = Some("已选择增强抓包，点击开始抓包后生效".into());
    }

    pub fn begin_start(&mut self, executable: &Path, socks_port: u16) -> Result<u32> {
        if !self.is_supported() {
            return Err(anyhow!("当前平台暂不支持增强抓包"));
        }
        fs::create_dir_all(&self.control_dir)?;
        self.clear_control_files();
        let interface_index = active_interface_index()?;
        launch_elevated(executable, &self.control_dir, "run", Some(socks_port))?;
        self.requested = false;
        self.pending = true;
        self.enabled = false;
        self.message = Some("等待管理员辅助程序接管系统流量".into());
        Ok(interface_index)
    }

    pub fn refresh(&mut self) {
        let Some(status) = self.read_status() else {
            return;
        };
        match status.state.as_str() {
            "active" => {
                self.enabled = true;
                self.pending = false;
                self.message = status.message;
            }
            "starting" | "stopping" => {
                self.enabled = false;
                self.pending = true;
                self.message = status.message;
            }
            "stopped" => {
                self.enabled = false;
                self.pending = false;
                self.message = status.message;
            }
            "error" => {
                self.enabled = false;
                self.pending = false;
                self.message = status
                    .message
                    .or_else(|| Some("增强抓包辅助程序启动失败".into()));
            }
            _ => {}
        }
    }

    pub fn request_stop(&mut self) {
        let helper_running = self.enabled
            || self.read_status().is_some_and(|status| {
                matches!(status.state.as_str(), "starting" | "active" | "stopping")
            });
        self.requested = false;
        if !helper_running {
            self.enabled = false;
            self.pending = false;
            self.message = Some("增强抓包未开启".into());
            let _ = fs::remove_file(self.control_dir.join(STOP_FILE));
            return;
        }
        if let Err(error) = fs::create_dir_all(&self.control_dir)
            .and_then(|_| fs::write(self.control_dir.join(STOP_FILE), b"stop"))
        {
            self.message = Some(format!("请求停止增强抓包失败: {error}"));
            return;
        }
        self.enabled = false;
        self.pending = true;
        self.message = Some("正在恢复增强抓包修改的路由与 DNS".into());
    }

    pub fn begin_restore(&mut self, executable: &Path) -> Result<()> {
        launch_elevated(executable, &self.control_dir, "restore", None)?;
        self.refresh();
        if self.pending {
            self.pending = false;
            self.message = Some("网络恢复命令已执行".into());
        }
        Ok(())
    }

    fn read_status(&self) -> Option<HelperStatus> {
        let text = fs::read_to_string(self.control_dir.join(STATUS_FILE)).ok()?;
        serde_json::from_str(&text).ok()
    }

    fn clear_control_files(&self) {
        let _ = fs::remove_file(self.control_dir.join(STOP_FILE));
        let _ = fs::remove_file(self.control_dir.join(STATUS_FILE));
    }

    fn recover_previous_session(&mut self) {
        let Some(status) = self.read_status() else {
            return;
        };
        if !matches!(status.state.as_str(), "starting" | "active" | "stopping") {
            return;
        }
        if helper_process_running(status.pid) {
            self.request_stop();
            self.message = Some("检测到上次增强抓包仍在运行，正在恢复网络".into());
            return;
        }

        self.pending = true;
        self.message = Some("检测到增强抓包异常退出，等待管理员授权恢复网络".into());
        let result = std::env::current_exe()
            .context("无法读取当前程序路径")
            .and_then(|executable| self.begin_restore(&executable));
        if let Err(error) = result {
            self.pending = false;
            self.message = Some(format!("增强抓包异常退出后自动恢复失败: {error:#}"));
        }
    }
}

pub fn run_helper() -> i32 {
    match run_helper_inner() {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("PulseCap enhanced helper failed: {error:#}");
            1
        }
    }
}

fn run_helper_inner() -> Result<()> {
    let args = std::env::args().collect::<Vec<_>>();
    let mode = option_after(&args, "--enhanced-helper").unwrap_or("run");
    let control_dir = option_value(&args, "--control-dir")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("missing --control-dir"))?;
    fs::create_dir_all(&control_dir)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    if mode == "restore" {
        return match runtime.block_on(restore_platform_network(&control_dir)) {
            Ok(()) => write_status(&control_dir, "stopped", Some("路由与 DNS 已恢复")),
            Err(error) => {
                write_status(
                    &control_dir,
                    "error",
                    Some(&format!("路由与 DNS 恢复失败: {error}")),
                )?;
                Err(error)
            }
        };
    }
    if mode != "run" {
        return Err(anyhow!("unsupported enhanced helper mode: {mode}"));
    }

    let socks_port = option_value(&args, "--proxy-port")
        .ok_or_else(|| anyhow!("missing --proxy-port"))?
        .parse::<u16>()
        .context("invalid --proxy-port")?;
    runtime.block_on(run_tunnel(control_dir, socks_port))
}

async fn run_tunnel(control_dir: PathBuf, socks_port: u16) -> Result<()> {
    let _ = fs::remove_file(control_dir.join(STOP_FILE));
    write_status(&control_dir, "starting", Some("正在创建虚拟网卡并配置路由"))?;

    // 上次被强制结束时，必须先恢复持久化的网络快照，避免覆盖尚未恢复的状态。
    if let Err(error) = restore_platform_network(&control_dir).await {
        write_status(
            &control_dir,
            "error",
            Some(&format!("恢复上次增强抓包网络配置失败: {error}")),
        )?;
        return Err(error);
    }

    let mut args = Args::default();
    args.proxy = ArgProxy::try_from(format!("socks5://127.0.0.1:{socks_port}").as_str())?;
    args.dns = ArgDns::OverTcp;
    args.dns_addr = "1.1.1.1".parse().expect("static DNS address");
    args.setup = cfg!(target_os = "macos");
    args.ipv6_enabled = false;
    args.max_sessions = 4096;
    args.tcp_mss = Some(1360);
    #[cfg(target_os = "windows")]
    {
        args.tun = Some("PulseCap".into());
    }

    let cancellation = CancellationToken::new();
    let run_cancellation = cancellation.clone();
    let mut tunnel = tokio::spawn(async move {
        tun2proxy::general_run_async(args, 1400, cfg!(target_os = "macos"), run_cancellation).await
    });
    let ready_delay = tokio::time::sleep(Duration::from_millis(1200));
    tokio::pin!(ready_delay);
    let mut interval = tokio::time::interval(Duration::from_millis(200));
    let mut active = false;

    loop {
        tokio::select! {
            result = &mut tunnel => {
                let result = match result {
                    Ok(Ok(value)) => Ok(value),
                    Ok(Err(error)) => Err(anyhow!(error)),
                    Err(error) => Err(anyhow!("tunnel task failed: {error}")),
                };
                let restore_result = restore_platform_network(&control_dir).await;
                if let Err(error) = restore_result {
                    write_status(&control_dir, "error", Some(&format!("增强抓包退出后恢复网络失败: {error}")))?;
                    return Err(error);
                }
                match result {
                    Ok(_) if control_dir.join(STOP_FILE).exists() => {
                        write_status(&control_dir, "stopped", Some("增强抓包已停止，网络配置已恢复"))?;
                        return Ok(());
                    }
                    Ok(_) => {
                        write_status(&control_dir, "error", Some("增强抓包进程意外结束"))?;
                        return Err(anyhow!("enhanced tunnel exited unexpectedly"));
                    }
                    Err(error) => {
                        write_status(&control_dir, "error", Some(&format!("增强抓包启动失败: {error}")))?;
                        return Err(error.into());
                    }
                }
            }
            _ = &mut ready_delay, if !active => {
                if let Err(error) = setup_platform_network(&control_dir).await {
                    cancellation.cancel();
                    let _ = tunnel.await;
                    let _ = restore_platform_network(&control_dir).await;
                    write_status(&control_dir, "error", Some(&format!("增强抓包路由配置失败: {error}")))?;
                    return Err(error);
                }
                active = true;
                write_status(&control_dir, "active", Some("增强抓包已接管 TCP/UDP 流量"))?;
            }
            _ = interval.tick() => {
                if control_dir.join(STOP_FILE).exists() {
                    write_status(&control_dir, "stopping", Some("正在恢复路由与 DNS"))?;
                    cancellation.cancel();
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
async fn setup_platform_network(control_dir: &Path) -> Result<()> {
    let mut interface_name = None;
    for _ in 0..50 {
        let output = std_command("route")
            .args(["-n", "get", "default"])
            .output()?;
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout);
            let gateway = route_value(&text, "gateway:");
            let interface = route_value(&text, "interface:");
            if gateway.as_deref() == Some("10.0.0.1")
                && interface
                    .as_deref()
                    .is_some_and(|value| value.starts_with("utun"))
            {
                interface_name = interface;
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let interface_name =
        interface_name.ok_or_else(|| anyhow!("未找到 PulseCap 创建的 utun 虚拟网卡"))?;
    let state_path = control_dir.join("macos-routes.json");
    let mut state = MacosRouteState {
        interface_name: interface_name.clone(),
        routes: Vec::new(),
    };
    write_json_state(&state_path, &state)?;

    // /2 比 Clash 常见的 /1 更具体，同时不覆盖局域网和企业内网的更具体路由。
    for (network, _) in IPV4_CAPTURE_ROUTES {
        let route = format!("{network}/2");
        state.routes.push(route.clone());
        write_json_state(&state_path, &state)?;
        run_command_checked(
            "route",
            &["-n", "add", "-net", &route, "-interface", &interface_name],
        )?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
async fn restore_platform_network(control_dir: &Path) -> Result<()> {
    let state_path = control_dir.join("macos-routes.json");
    if let Ok(text) = fs::read_to_string(&state_path) {
        if let Ok(state) = serde_json::from_str::<MacosRouteState>(&text) {
            for route in state.routes.iter().rev() {
                let _ = run_command_checked(
                    "route",
                    &[
                        "-n",
                        "delete",
                        "-net",
                        route,
                        "-interface",
                        &state.interface_name,
                    ],
                );
            }
        }
    }
    let _ = fs::remove_file(state_path);
    tproxy_config::tproxy_remove(None).await?;
    Ok(())
}

#[cfg(target_os = "windows")]
async fn setup_platform_network(control_dir: &Path) -> Result<()> {
    let mut interface_index = None;
    for _ in 0..30 {
        let output = std_command("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Get-NetAdapter -Name 'PulseCap' -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty ifIndex",
            ])
            .output()?;
        if output.status.success() {
            interface_index = String::from_utf8_lossy(&output.stdout)
                .trim()
                .parse::<u32>()
                .ok();
        }
        if interface_index.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let interface_index = interface_index.ok_or_else(|| anyhow!("未找到 PulseCap 虚拟网卡"))?;
    let interface = interface_index.to_string();

    let state_path = control_dir.join("windows-route.json");
    let mut state = WindowsRouteState {
        interface_index,
        routes: Vec::new(),
        dns_configured: false,
    };
    write_json_state(&state_path, &state)?;

    // 只增加 PulseCap 自己的 /2 路由，不删除或重建 GlobalProtect/Clash 的现有路由。
    for (network, netmask) in IPV4_CAPTURE_ROUTES {
        state.routes.push(WindowsRoute {
            network: network.into(),
            netmask: netmask.into(),
        });
        write_json_state(&state_path, &state)?;
        run_command_checked(
            "route.exe",
            &[
                "add", network, "mask", netmask, "10.0.0.1", "metric", "6", "if", &interface,
            ],
        )?;
    }
    state.dns_configured = true;
    write_json_state(&state_path, &state)?;
    let script = format!(
        "Set-NetIPInterface -InterfaceIndex {interface_index} -InterfaceMetric 5; Set-DnsClientServerAddress -InterfaceIndex {interface_index} -ServerAddresses ('10.0.0.1'); Clear-DnsClientCache"
    );
    run_command_checked(
        "powershell.exe",
        &["-NoProfile", "-NonInteractive", "-Command", &script],
    )?;
    Ok(())
}

#[cfg(target_os = "windows")]
async fn restore_platform_network(control_dir: &Path) -> Result<()> {
    let state_path = control_dir.join("windows-route.json");
    let text = match fs::read_to_string(&state_path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).context("读取 Windows 增强抓包网络状态失败"),
    };
    let mut state: WindowsRouteState =
        serde_json::from_str(&text).context("解析 Windows 增强抓包网络状态失败")?;
    let mut restore_errors = Vec::new();
    let mut remaining_routes = Vec::new();

    for route in state.routes.iter().rev() {
        if let Err(error) = remove_windows_route(route, state.interface_index) {
            restore_errors.push(error.to_string());
            remaining_routes.push(route.clone());
        }
    }
    remaining_routes.reverse();
    state.routes = remaining_routes;

    if state.dns_configured {
        let script = format!(
            "$adapter = Get-NetAdapter -InterfaceIndex {} -ErrorAction SilentlyContinue; if ($null -ne $adapter) {{ Set-DnsClientServerAddress -InterfaceIndex {} -ResetServerAddresses -ErrorAction Stop }}; Clear-DnsClientCache -ErrorAction Stop",
            state.interface_index, state.interface_index
        );
        match run_command_checked(
            "powershell.exe",
            &["-NoProfile", "-NonInteractive", "-Command", &script],
        ) {
            Ok(()) => state.dns_configured = false,
            Err(error) => restore_errors.push(error.to_string()),
        }
    }

    if restore_errors.is_empty() {
        fs::remove_file(&state_path).context("删除已恢复的 Windows 网络状态失败")?;
        return Ok(());
    }

    write_json_state(&state_path, &state)?;
    Err(anyhow!(
        "Windows 路由或 DNS 恢复失败: {}",
        restore_errors.join("; ")
    ))
}

#[cfg(target_os = "windows")]
fn remove_windows_route(route: &WindowsRoute, interface_index: u32) -> Result<()> {
    let network = route
        .network
        .parse::<std::net::Ipv4Addr>()
        .context("Windows 路由网络地址无效")?;
    let netmask = route
        .netmask
        .parse::<std::net::Ipv4Addr>()
        .context("Windows 路由掩码无效")?;
    let mask_bits = u32::from(netmask);
    let prefix_length = mask_bits.leading_ones();
    let expected_mask = if prefix_length == 0 {
        0
    } else {
        u32::MAX << (32 - prefix_length)
    };
    if mask_bits != expected_mask {
        return Err(anyhow!("Windows 路由掩码不连续: {}", route.netmask));
    }
    let prefix = format!("{network}/{prefix_length}");
    let script = format!(
        "$routes = @(Get-NetRoute -AddressFamily IPv4 -DestinationPrefix '{prefix}' -InterfaceIndex {interface_index} -ErrorAction SilentlyContinue | Where-Object {{ $_.NextHop -eq '10.0.0.1' }}); if ($routes.Count -gt 0) {{ $routes | Remove-NetRoute -Confirm:$false -ErrorAction Stop }}"
    );
    run_command_checked(
        "powershell.exe",
        &["-NoProfile", "-NonInteractive", "-Command", &script],
    )
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
async fn setup_platform_network(_control_dir: &Path) -> Result<()> {
    Err(anyhow!("当前平台暂不支持增强抓包"))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
async fn restore_platform_network(_control_dir: &Path) -> Result<()> {
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn run_command_checked(command: &str, args: &[&str]) -> Result<()> {
    let output = std_command(command).args(args).output()?;
    if !output.status.success() {
        let detail = if output.stderr.is_empty() {
            &output.stdout
        } else {
            &output.stderr
        };
        return Err(anyhow!(
            "{command} 执行失败: {}",
            String::from_utf8_lossy(detail).trim()
        ));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn route_value(output: &str, key: &str) -> Option<String> {
    output
        .lines()
        .find_map(|line| line.trim().strip_prefix(key).map(str::trim))
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn write_json_state<T: Serialize>(path: &Path, state: &T) -> Result<()> {
    fs::write(path, serde_json::to_vec(state)?)?;
    Ok(())
}

fn write_status(control_dir: &Path, state: &str, message: Option<&str>) -> Result<()> {
    let status = HelperStatus {
        state: state.into(),
        pid: std::process::id(),
        message: message.map(str::to_owned),
    };
    fs::write(control_dir.join(STATUS_FILE), serde_json::to_vec(&status)?)?;
    Ok(())
}

fn option_after<'a>(args: &'a [String], key: &str) -> Option<&'a str> {
    args.iter()
        .position(|arg| arg == key)
        .and_then(|index| args.get(index + 1))
        .map(String::as_str)
}

fn option_value<'a>(args: &'a [String], key: &str) -> Option<&'a str> {
    option_after(args, key)
}

#[cfg(target_os = "macos")]
fn helper_process_running(pid: u32) -> bool {
    let result = unsafe { libc::kill(pid as libc::pid_t, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(target_os = "windows")]
fn helper_process_running(pid: u32) -> bool {
    let script = format!(
        "if (Get-Process -Id {pid} -ErrorAction SilentlyContinue) {{ exit 0 }} else {{ exit 1 }}"
    );
    std_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn helper_process_running(_pid: u32) -> bool {
    false
}

#[cfg(target_os = "macos")]
fn active_interface_index() -> Result<u32> {
    let output = std_command("route")
        .args(["-n", "get", "default"])
        .output()?;
    if !output.status.success() {
        return Err(anyhow!("无法读取增强抓包前的默认路由"));
    }
    let output_text = String::from_utf8_lossy(&output.stdout);
    let interface = output_text
        .lines()
        .find_map(|line| line.trim().strip_prefix("interface:").map(str::trim))
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow!("默认路由没有接口信息"))?;
    let interface = std::ffi::CString::new(interface)?;
    let index = unsafe { libc::if_nametoindex(interface.as_ptr()) };
    if index == 0 {
        return Err(anyhow!("无法解析默认路由接口索引"));
    }
    Ok(index)
}

#[cfg(target_os = "windows")]
fn active_interface_index() -> Result<u32> {
    let script = "(Get-NetRoute -AddressFamily IPv4 -DestinationPrefix '0.0.0.0/0' | Sort-Object RouteMetric,InterfaceMetric | Select-Object -First 1 -ExpandProperty InterfaceIndex)";
    let output = std_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()?;
    if !output.status.success() {
        return Err(anyhow!("无法读取增强抓包前的默认路由"));
    }
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u32>()
        .context("无法解析默认路由接口索引")
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn active_interface_index() -> Result<u32> {
    Err(anyhow!("当前平台暂不支持增强抓包"))
}

#[cfg(target_os = "macos")]
fn launch_elevated(
    executable: &Path,
    control_dir: &Path,
    mode: &str,
    port: Option<u16>,
) -> Result<()> {
    let executable = apple_script_string(&executable.to_string_lossy());
    let control_dir = apple_script_string(&control_dir.to_string_lossy());
    let port_arg = port
        .map(|value| format!(" --proxy-port {value}"))
        .unwrap_or_default();
    let background = if mode == "run" {
        " >/dev/null 2>&1 &"
    } else {
        ""
    };
    let script = format!(
        "do shell script (quoted form of \"{executable}\" & \" --enhanced-helper {mode} --control-dir \" & quoted form of \"{control_dir}\" & \"{port_arg}{background}\") with administrator privileges"
    );
    let output = std_command("osascript").args(["-e", &script]).output()?;
    if !output.status.success() {
        return Err(anyhow!(
            "管理员授权失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn launch_elevated(
    executable: &Path,
    control_dir: &Path,
    mode: &str,
    port: Option<u16>,
) -> Result<()> {
    let executable = powershell_quote(&executable.to_string_lossy());
    let control_dir = powershell_quote(&control_dir.to_string_lossy());
    let mut arguments = vec![
        "'--enhanced-helper'".to_string(),
        format!("'{}'", powershell_quote(mode)),
        "'--control-dir'".to_string(),
        // Start-Process 会把 ArgumentList 重新拼成命令行，路径本身必须保留双引号。
        format!("'\"{control_dir}\"'"),
    ];
    if let Some(port) = port {
        arguments.push("'--proxy-port'".into());
        arguments.push(format!("'{port}'"));
    }
    let script = if mode == "restore" {
        format!(
            "$process = Start-Process -FilePath '{executable}' -ArgumentList @({}) -Verb RunAs -WindowStyle Hidden -Wait -PassThru; exit $process.ExitCode",
            arguments.join(",")
        )
    } else {
        format!(
            "Start-Process -FilePath '{executable}' -ArgumentList @({}) -Verb RunAs -WindowStyle Hidden",
            arguments.join(",")
        )
    };
    let output = std_command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()?;
    if !output.status.success() {
        return Err(anyhow!(
            "管理员授权失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn launch_elevated(
    _executable: &Path,
    _control_dir: &Path,
    _mode: &str,
    _port: Option<u16>,
) -> Result<()> {
    Err(anyhow!("当前平台暂不支持增强抓包"))
}

#[cfg(target_os = "macos")]
fn apple_script_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(target_os = "windows")]
fn powershell_quote(value: &str) -> String {
    value.replace('\'', "''")
}
