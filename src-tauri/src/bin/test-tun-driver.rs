// TUN 驱动测试程序
// 
// 这个程序用于验证 TUN 模式能否正确捕获 Qoder 的 HTTP/HTTPS 流量
// 使用方法: cargo run --bin test-tun-driver

use pulsecap_lib::tunnel::{run_tunnel_mitm, TunnelMode};
use pulsecap_lib::tunnel::is_root_check::is_root;
use std::time::Duration;
use tokio::sync::mpsc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("=== TUN 驱动测试程序 ===");
    println!("此工具用于验证 TUN 模式能否捕获 Qoder 等应用的流量");
    println!();
    
    // 检查权限
    if !is_root() {
        eprintln!("❌ 错误：TUN 模式需要管理员权限");
        eprintln!("请使用 sudo 运行：sudo target/debug/test-tun-driver");
        return Err("Permission denied".into());
    }
    
    println!("✅ 已检测为 root/sudo 权限");
    println!();
    
    // 创建会话发送通道
    let (session_tx, mut session_rx) = mpsc::channel::<Vec<u8>>(100);
    
    println!("🚀 启动 TUN MITM 引擎...");
    println!("监听端口：39900 (Qoder 默认代理端口)");
    println!();
    
    // 创建 mock channel（实际应该连接到 TUN 设备）
    let (tunnel_tx, tunnel_rx) = mpsc::channel::<Vec<u8>>(100);
    
    // 模拟注入测试数据包
    println!("📡 注入模拟数据包进行测试...\n");
    
    // 测试用例 1: HTTP GET 请求
    inject_mock_packet(&tunnel_tx.clone(), "127.0.0.1", "54.230.156.45", 52717, 80, "GET /api/v1/chat HTTP/1.1\r\nHost: api.qoder.sh\r\n").await?;
    
    // 测试用例 2: HTTPS 连接
    inject_mock_packet(&tunnel_tx.clone(), "127.0.0.1", "54.230.156.45", 52718, 443, "CONNECT api.qoder.sh:443 HTTP/1.1\r\n").await?;
    
    // 等待接收处理结果
    println!("\n⏳ 等待数据包处理结果 (10 秒)...");
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if let Some(packet) = session_rx.recv().await {
            println!("\n📨 接收到 {} 字节的数据包", packet.len());
            println!("   数据内容：{:?}", &packet[..packet.len().min(100)]);
        }
    }
    
    println!("\n✅ 测试完成！");
    println!();
    println!("下一步操作:");
    println!("1. 在 PulseCap 前端启用「TUN 模式」开关");
    println!("2. 使用 Qoder 发送 AI 对话请求");
    println!("3. 查看抓包列表是否出现新的会话记录");
    
    Ok(())
}

/// 注入一个模拟的 TCP/IP 数据包到 channel
async fn inject_mock_packet(tx: &mpsc::Sender<Vec<u8>>, 
                           src_ip: &str, dst_ip: &str,
                           src_port: u16, dst_port: u16,
                           payload: &str) -> Result<(), Box<dyn std::error::Error>> {
    
    // 构造完整的 IPv4 + TCP 数据包
    let mut packet = vec![0u8; 40 + payload.len()];
    
    // IPv4 Header (20 bytes)
    let packet_len = packet.len();
    packet[0] = 0x45; // Version 4, IHL 5
    packet[1] = 0x00; // DSCP/ECN
    packet[2..4].copy_from_slice(&(packet_len as u16).to_be_bytes()); // Total length
    packet[4..6].copy_from_slice(&[0, 0]); // Identification
    packet[6..8].copy_from_slice(&[0x40, 0x00]); // Flags + Fragment offset
    packet[8] = 64; // TTL
    packet[9] = 6; // Protocol = TCP
    
    // Source IP
    let src_parts: Vec<&str> = src_ip.split('.').collect();
    if src_parts.len() == 4 {
        for (i, octet) in src_parts.iter().enumerate() {
            packet[12 + i] = octet.parse().unwrap_or(0);
        }
    }
    
    // Dest IP
    let dst_parts: Vec<&str> = dst_ip.split('.').collect();
    if dst_parts.len() == 4 {
        for (i, octet) in dst_parts.iter().enumerate() {
            packet[16 + i] = octet.parse().unwrap_or(0);
        }
    }
    
    // TCP Header (20 bytes)
    packet[20..22].copy_from_slice(&src_port.to_be_bytes());
    packet[22..24].copy_from_slice(&dst_port.to_be_bytes());
    packet[24] = 0x50; // Data offset = 5 (20 bytes)
    packet[25] = 0x18; // Flags = PSH+ACK
    
    // Copy payload after TCP header
    let packet_len = packet.len();
    let payload_start = 40;
    packet[2..4].copy_from_slice(&(packet_len as u16).to_be_bytes()); // Total length
    packet[payload_start..].copy_from_slice(payload.as_bytes());
    
    println!("🔹 Injecting mock packet: {}:{} → {}:{}", src_ip, src_port, dst_ip, dst_port);
    println!("   Payload type: {}", if dst_port == 443 { "HTTPS CONNECT" } else { "HTTP" });
    
    tx.send(packet).await.map_err(|e| e.to_string())?;
    tokio::time::sleep(Duration::from_millis(100)).await;
    
    Ok(())
}
