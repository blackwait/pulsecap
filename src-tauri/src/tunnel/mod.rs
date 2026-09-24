//! TUN 模式 MITM 引擎 - 完整实现
//! 
//! 这个模块提供 TUN 设备与现有代理服务器的深度整合
//! 
//! 使用方式（示意，尚未接入）:
//! ```text
//! let (tx, rx) = mpsc::channel(100);
//! let mut engine = FullMitmEngine::new(tun_device, tx, proxy_port);
//! engine.run().await?;
//! ```

/// TUN 设备创建与管理接口
pub mod tunnel_impl;

/// MITM 引擎处理程序
pub mod mitm_handler;

// 将 tests 模块移到外面，这样无论什么配置都能访问
pub mod is_root_check;

pub use tunnel_impl::{run_tunnel_mitm, TunnelMode};
pub use mitm_handler::{MitmSession, MitmEngine, ProtocolType, TrafficInfo};

/// 用于 TUN 模式测试的辅助函数
#[cfg(test)]
pub mod tests {
    use super::*;
    
    /// 生成模拟的 IPv4 TCP 数据包（用于测试）
    pub fn generate_mock_http_packet(src_ip: &str, dst_ip: &str, 
                                      src_port: u16, dst_port: u16,
                                      http_method: &str, uri: &str) -> Vec<u8> {
        // 构造一个完整的 IPv4 TCP/IP 包
        let packet_len = 40; // IP 头 (20) + TCP 头 (20)
        let mut packet = vec![0u8; packet_len];
        
        // IPv4 头部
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
            packet[12] = src_parts[0].parse().unwrap_or(0);
            packet[13] = src_parts[1].parse().unwrap_or(0);
            packet[14] = src_parts[2].parse().unwrap_or(0);
            packet[15] = src_parts[3].parse().unwrap_or(0);
            
            let dst_parts: Vec<&str> = dst_ip.split('.').collect();
            if dst_parts.len() == 4 {
                packet[16] = dst_parts[0].parse().unwrap_or(0);
                packet[17] = dst_parts[1].parse().unwrap_or(0);
                packet[18] = dst_parts[2].parse().unwrap_or(0);
                packet[19] = dst_parts[3].parse().unwrap_or(0);
            }
        } else {
            // 默认值
            packet[12..16].copy_from_slice(&[192, 168, 1, 1]);
            packet[16..20].copy_from_slice(&[10, 0, 0, 1]);
        }
        
        // TCP 头部
        packet[20..22].copy_from_slice(&src_port.to_be_bytes());
        packet[22..24].copy_from_slice(&dst_port.to_be_bytes());
        packet[24] = 0x50; // Data offset = 5 (20 bytes), Reserved bits = 0
        packet[25] = 0x02; // Flags = SYN (for test)
        
        packet
    }
}
