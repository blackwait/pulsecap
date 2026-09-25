use anyhow::{anyhow, Context, Result};
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio::net::TcpStream;

use crate::state::AppState;

/// 上游建连超时：避免黑洞地址/半开连接让代理任务无限挂起堆积。
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

pub async fn connect_tcp(_state: &AppState, host: &str, port: u16) -> Result<TcpStream> {
    let addresses = resolve(host, port).await?;
    let mut last_error = None;
    for address in addresses {
        match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(address)).await {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(error)) => last_error = Some(error.into()),
            Err(_) => {
                last_error = Some(anyhow!("连接 {address} 超时（{}s）", CONNECT_TIMEOUT.as_secs()))
            }
        }
    }
    match last_error {
        Some(error) => Err(error),
        None => Err(anyhow!("{host}:{port} 没有可用地址")),
    }
}

async fn resolve(host: &str, port: u16) -> Result<Vec<SocketAddr>> {
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    Ok(tokio::net::lookup_host((host, port))
        .await
        .with_context(|| format!("解析 {host}:{port}"))?
        .collect())
}
