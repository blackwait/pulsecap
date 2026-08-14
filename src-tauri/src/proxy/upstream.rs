use anyhow::{anyhow, Context, Result};
use std::net::{IpAddr, SocketAddr};
use tokio::net::TcpStream;

use crate::state::AppState;

pub async fn connect_tcp(_state: &AppState, host: &str, port: u16) -> Result<TcpStream> {
    let addresses = resolve(host, port).await?;
    let mut last_error = None;
    for address in addresses {
        match TcpStream::connect(address).await {
            Ok(stream) => return Ok(stream),
            Err(error) => last_error = Some(error),
        }
    }
    match last_error {
        Some(error) => Err(error.into()),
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
