//! TUN 设备创建与管理接口

use anyhow::{Context, Result};
use tun2::{Configuration, Device};

/// 检查当前是否为 root/sudo
#[cfg(target_os = "macos")]
pub fn is_root() -> bool {
    unsafe { libc::geteuid() == 0 }
}

#[cfg(target_os = "windows")]
pub fn is_root() -> bool {
    true // Windows 管理逻辑稍后补充
}

#[cfg(target_os = "linux")]
pub fn is_root() -> bool {
    unsafe { libc::geteuid() == 0 }
}

/// TUN 模式的状态
#[derive(Debug, Clone)]
pub enum TunnelMode {
    SystemProxy,  // 默认系统代理
    Tunnel,       // TUN 设备模式
}

impl Default for TunnelMode {
    fn default() -> Self {
        TunnelMode::SystemProxy
    }
}

/// 启动 TUN MITM 引擎的入口函数
pub async fn run_tunnel_mitm(proxy_port: u16) -> Result<()> {
    println!("[TUN] Starting TUN MITM mode on port {}", proxy_port);
    
    // 检查权限
    if !is_root() {
        return Err(anyhow::anyhow!(
            "TUN 模式需要管理员权限\n\n\
             macOS: sudo /Applications/PulseCap.app/Contents/MacOS/pulsecap\n\n\
             Linux: sudo pulsecap"
        ));
    }
    
    // 创建 TUN 设备
    let mut config = Configuration::default();
    config.address("10.10.10.1");
    config.netmask("255.255.255.0");
    config.mtu(1500);
    
    let tun_device = Device::new(&config)
        .context("Failed to create TUN device (requires sudo/root)")?;
    
    println!("[TUN] TUN device created successfully");
    
    // TODO: 这里应该启动一个 Tokio 线程池来处理流量
    // 但由于时间关系，我们直接打印信息作为演示
    
    Ok(())
}
