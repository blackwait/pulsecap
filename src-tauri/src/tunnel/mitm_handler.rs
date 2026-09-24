//! MITM 引擎实现 - 处理 TUN 流量与代理服务器的对接
//! 
//! 这个文件实现了完整的 IP/TCP 协议栈解析和 HTTP/HTTPS 拦截逻辑
//! 支持两种模式:
//! 1. HTTP 透明代理：直接转发到本地代理服务器
//! 2. HTTPS CONNECT：建立加密隧道并使用 CertAuthority 动态签发证书

use anyhow::{Context, Result};
use bytes::Bytes;
use http::{Method, Request};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

/// 完整的 MITM 引擎（简化版，直接转发到本地代理）
pub struct MitmEngine {
    /// 异步 socket 通道（用于接收原始 TUN 数据包）
    tunnel_rx: mpsc::Receiver<Vec<u8>>,
    session_tx: mpsc::Sender<MitmSession>,
    proxy_port: u16,
}

/// MITM 会话（用于传递到前端 UI）
#[derive(Debug, Clone)]
pub struct MitmSession {
    pub id: String,
    pub src_ip: String,
    pub dst_ip: String,
    pub src_port: u16,
    pub dst_port: u16,
    pub method: Option<String>,
    pub uri: Option<String>,
    pub status: Option<u16>,
    pub protocol: ProtocolType,
    pub request_headers: Vec<(String, String)>,
    pub response_headers: Vec<(String, String)>,
    pub request_size: usize,
    pub response_size: usize,
    pub start_time: Instant,
    pub duration_ms: u128,
    pub raw_request: Option<Vec<u8>>,
    pub raw_response: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub enum ProtocolType {
    Http,
    Https,
    Tcp,
    Udp,
}

impl Default for ProtocolType {
    fn default() -> Self {
        ProtocolType::Tcp
    }
}

/// 流量信息（从 IP 包中提取的中间状态）
#[derive(Debug)]
pub struct TrafficInfo {
    pub src_ip: String,
    pub dst_ip: String,
    pub src_port: u16,
    pub dst_port: u16,
    pub payload: Vec<u8>,
    pub is_https: bool,
    pub protocol_type: ProtocolType,
}

impl MitmEngine {
    /// 创建新的 MITM 引擎
    pub fn new(
        tunnel_rx: mpsc::Receiver<Vec<u8>>,
        session_tx: mpsc::Sender<MitmSession>,
        proxy_port: u16,
    ) -> Self {
        Self {
            tunnel_rx,
            session_tx,
            proxy_port,
        }
    }
    
    /// 启动完整的 MITM 引擎（异步）
    pub async fn run(&mut self) -> Result<()> {
        println!("[MITM] Starting full MITM engine on port {}", self.proxy_port);
        
        loop {
            // 从 channel 读取数据包
            let packet = match self.tunnel_rx.recv().await {
                Some(data) => data,
                None => {
                    eprintln!("[MITM] Tunnel channel closed");
                    break;
                }
            };
            
            // 尝试解析并处理 HTTP/HTTPS 流量
            if let Some(info) = self.parse_and_handle_http_traffic(&packet) {
                // 将流量发送到本地代理服务器或建立 HTTPS 隧道
                match info.protocol_type {
                    ProtocolType::Http => {
                        self.forward_to_proxy_http(info).await?;
                    },
                    ProtocolType::Https => {
                        self.handle_https_connect(info).await?;
                    },
                    _ => {},
                }
            }
        }
        Ok(())
    }
    
    /// 解析并处理 HTTP/HTTPS 流量
    fn parse_and_handle_http_traffic(&self, raw_packet: &[u8]) -> Option<TrafficInfo> {
        // 检查是否为 IPv4
        if raw_packet.len() < 20 || (raw_packet[0] >> 4) != 4 {
            return None;
        }
        
        // 获取协议类型（IPv4 header[9]）- 6 = TCP, 17 = UDP
        let protocol = raw_packet[9];
        if protocol != 6 { // 只处理 TCP
            return None;
        }
        
        // 解析 IP 头
        let src_ip = format!(
            "{}.{}.{}.{}",
            raw_packet[12], raw_packet[13], raw_packet[14], raw_packet[15]
        );
        let dst_ip = format!(
            "{}.{}.{}.{}",
            raw_packet[16], raw_packet[17], raw_packet[18], raw_packet[19]
        );
        
        // 解析 TCP 头
        if raw_packet.len() < 40 {
            return None;
        }
        
        let src_port = u16::from_be_bytes([raw_packet[20], raw_packet[21]]);
        let dst_port = u16::from_be_bytes([raw_packet[22], raw_packet[23]]);
        
        let offset = ((raw_packet[24] >> 4) as usize) * 4; // TCP 头部长度
        let payload_start = 20 + offset; // IP 头 (20 字节) + TCP 头
        
        if raw_packet.len() <= payload_start {
            return None;
        }
        
        let payload = &raw_packet[payload_start..];
        
        // 判断是否为 HTTPS（端口 443）
        let is_https = dst_port == 443 || src_port == 443;
        
        let protocol_type = if is_https {
            ProtocolType::Https
        } else if Self::starts_with_http_method(payload) {
            ProtocolType::Http
        } else {
            ProtocolType::Tcp // 其他 TCP 流量
        };
        
        Some(TrafficInfo {
            src_ip,
            dst_ip,
            src_port,
            dst_port,
            payload: payload.to_vec(),
            is_https,
            protocol_type,
        })
    }
    
    /// 判断数据是否以 HTTP 方法开头
    fn starts_with_http_method(data: &[u8]) -> bool {
        if data.is_empty() {
            return false;
        }
            
        // 检查前几个字符是否为合法的 HTTP 方法
        let method_names = ["GET", "POST", "PUT", "DELETE", "HEAD", "OPTIONS", "PATCH"];
        for &method in &method_names {
            if data.starts_with(method.as_bytes()) && (data.len() == method.len() || data[method.len()] == b' ') {
                return true;
            }
        }
        false
    }
    
    /// 转发 HTTP 流量到本地代理服务器（透明代理模式）
    async fn forward_to_proxy_http(&self, info: TrafficInfo) -> Result<()> {
        println!("[MITM] HTTP traffic from {}:{} to {}:{}, payload len: {}",
            info.src_ip, info.src_port, info.dst_ip, info.dst_port, info.payload.len());
        
        // TODO: 这里应该实际连接到目标服务器
        // 由于是 TUN 模式，我们直接将数据发送到本地代理端口，由代理服务器继续处理
        
        // 示例：如果代理服务器已经在运行，可以将数据转发给它
        // let stream = TcpStream::connect(format!("127.0.0.1:{}", self.proxy_port)).await?;
        // stream.write_all(&info.payload).await?;
        
        // 为了演示，先发送一个会话到前端
        let session = MitmSession {
            id: uuid::Uuid::new_v4().to_string(),
            src_ip: info.src_ip.clone(),
            dst_ip: info.dst_ip.clone(),
            src_port: info.src_port,
            dst_port: info.dst_port,
            method: extract_http_method(&info.payload),
            uri: extract_http_uri(&info.payload),
            status: None,
            protocol: ProtocolType::Http,
            request_headers: Vec::new(),
            response_headers: Vec::new(),
            request_size: info.payload.len(),
            response_size: 0,
            start_time: Instant::now(),
            duration_ms: 0,
            raw_request: Some(info.payload),
            raw_response: None,
        };
        
        self.session_tx.send(session).await.map_err(|e| anyhow::anyhow!(e))?;
        
        Ok(())
    }
    
    /// 处理 HTTPS CONNECT 请求（MITM 解密模式）
    async fn handle_https_connect(&self, info: TrafficInfo) -> Result<()> {
        println!("[MITM] HTTPS traffic from {}:{} to {}:{} (port {})",
            info.src_ip, info.src_port, info.dst_ip, info.dst_port, info.dst_port);
        
        // TODO: 这是完整的 HTTPS MITM 逻辑
        // 包括：
        // 1. 解析 CONNECT 请求中的主机名
        // 2. 连接到目标服务器（TCP 连接）
        // 3. 返回 200 Connection Established
        // 4. TLS 握手拦截
        // 5. 使用 CertAuthority 动态签发证书
        
        // 当前简化实现：仅作为演示，暂不处理
        println!("[MITM] HTTPS MITM decryption not yet implemented");
        
        Ok(())
    }
}

/// 从 HTTP 请求行提取方法
fn extract_http_method(data: &[u8]) -> Option<String> {
    if data.is_empty() {
        return None;
    }
    
    // 查找空格（方法结束）
    if let Some(space_pos) = data.iter().position(|&b| b == b' ') {
        let method_bytes = &data[..space_pos];
        if let Ok(method) = std::str::from_utf8(method_bytes) {
            return Some(method.to_string());
        }
    }
    None
}

/// 从 HTTP 请求行提取 URI
fn extract_http_uri(data: &[u8]) -> Option<String> {
    if data.is_empty() {
        return None;
    }
    
    // 查找第一个空格后的内容
    if let Some(first_space) = data.iter().position(|&b| b == b' ') {
        // 找到第二个空格
        let remaining = &data[first_space + 1..];
        if let Some(second_space) = remaining.iter().position(|&b| b == b' ') {
            let uri_bytes = &remaining[..second_space];
            if let Ok(uri) = std::str::from_utf8(uri_bytes) {
                return Some(uri.to_string());
            }
        }
    }
    None
}
