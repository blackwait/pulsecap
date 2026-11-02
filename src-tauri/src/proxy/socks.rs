use super::{handle_socks_tcp, upstream, ProxyContext};
use anyhow::{anyhow, Context, Result};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};

enum TargetHost {
    Ip(IpAddr),
    Domain(String),
}

impl TargetHost {
    fn display(&self) -> String {
        match self {
            Self::Ip(ip) => ip.to_string(),
            Self::Domain(domain) => domain.clone(),
        }
    }
}

pub async fn handle(mut stream: TcpStream, peer: SocketAddr, ctx: ProxyContext) -> Result<()> {
    // SOCKS 握手（协商 + 请求头）必须有整体超时，防止连上不发包的半开连接永久悬挂
    let negotiation = async {
        let mut greeting = [0u8; 2];
        stream.read_exact(&mut greeting).await?;
        if greeting[0] != 5 {
            return Err(anyhow!("unsupported SOCKS version"));
        }
        let mut methods = vec![0u8; greeting[1] as usize];
        stream.read_exact(&mut methods).await?;
        if !methods.contains(&0) {
            stream.write_all(&[5, 0xff]).await?;
            return Err(anyhow!("SOCKS client requires authentication"));
        }
        stream.write_all(&[5, 0]).await?;

        let mut request = [0u8; 4];
        stream.read_exact(&mut request).await?;
        if request[0] != 5 || request[2] != 0 {
            send_reply(&mut stream, 1, None).await?;
            return Err(anyhow!("invalid SOCKS request"));
        }
        let target = read_target(&mut stream, request[3]).await?;
        let mut port_bytes = [0u8; 2];
        stream.read_exact(&mut port_bytes).await?;
        let port = u16::from_be_bytes(port_bytes);
        Ok((request[1], target, port))
    };
    let (command, target, port) =
        tokio::time::timeout(std::time::Duration::from_secs(10), negotiation)
            .await
            .context("SOCKS 握手超时")??;

    match command {
        1 => {
            send_reply(&mut stream, 0, None).await?;
            handle_socks_tcp(stream, peer, ctx, target.display(), port).await
        }
        3 => handle_udp_associate(stream, ctx, target, port).await,
        _ => {
            send_reply(&mut stream, 7, None).await?;
            Err(anyhow!("unsupported SOCKS command"))
        }
    }
}

async fn handle_udp_associate(
    mut control: TcpStream,
    ctx: ProxyContext,
    _target: TargetHost,
    _port: u16,
) -> Result<()> {
    let relay = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let relay_addr = relay.local_addr()?;
    send_reply(&mut control, 0, Some(relay_addr)).await?;
    let outbound_v4 = upstream::bind_udp(&ctx.state, false)?;
    let outbound_v6 = upstream::bind_udp(&ctx.state, true).ok();
    let mut client_addr = None;
    let mut relay_buffer = vec![0u8; 65_535];
    let mut upstream_v4_buffer = vec![0u8; 65_535];
    let mut upstream_v6_buffer = vec![0u8; 65_535];
    let mut control_probe = [0u8; 1];

    loop {
        tokio::select! {
            result = control.read(&mut control_probe) => {
                if result.unwrap_or(0) == 0 {
                    return Ok(());
                }
            }
            result = relay.recv_from(&mut relay_buffer) => {
                let (size, source) = result?;
                client_addr = Some(source);
                let Some((target, port, payload_offset)) = parse_udp_request(&relay_buffer[..size])? else {
                    continue;
                };
                // QUIC/HTTP3 不经过 HTTP MITM，丢弃后浏览器和小程序会自动回退 TCP。
                if matches!(port, 443 | 8443) {
                    continue;
                }
                match target {
                    TargetHost::Ip(IpAddr::V4(ip)) => {
                        outbound_v4.send_to(&relay_buffer[payload_offset..size], SocketAddr::new(ip.into(), port)).await?;
                    }
                    TargetHost::Ip(IpAddr::V6(ip)) => {
                        if let Some(socket) = &outbound_v6 {
                            socket.send_to(&relay_buffer[payload_offset..size], SocketAddr::new(ip.into(), port)).await?;
                        }
                    }
                    TargetHost::Domain(domain) => {
                        outbound_v4.send_to(&relay_buffer[payload_offset..size], (domain.as_str(), port)).await?;
                    }
                }
            }
            result = outbound_v4.recv_from(&mut upstream_v4_buffer) => {
                let (size, source) = result?;
                if let Some(client) = client_addr {
                    let response = build_udp_response(source, &upstream_v4_buffer[..size]);
                    relay.send_to(&response, client).await?;
                }
            }
            result = async {
                match &outbound_v6 {
                    Some(socket) => socket.recv_from(&mut upstream_v6_buffer).await,
                    None => std::future::pending().await,
                }
            } => {
                let (size, source) = result?;
                if let Some(client) = client_addr {
                    let response = build_udp_response(source, &upstream_v6_buffer[..size]);
                    relay.send_to(&response, client).await?;
                }
            }
        }
    }
}

async fn read_target(stream: &mut TcpStream, address_type: u8) -> Result<TargetHost> {
    match address_type {
        1 => {
            let mut octets = [0u8; 4];
            stream.read_exact(&mut octets).await?;
            Ok(TargetHost::Ip(Ipv4Addr::from(octets).into()))
        }
        3 => {
            let length = stream.read_u8().await? as usize;
            let mut bytes = vec![0u8; length];
            stream.read_exact(&mut bytes).await?;
            Ok(TargetHost::Domain(String::from_utf8(bytes)?))
        }
        4 => {
            let mut octets = [0u8; 16];
            stream.read_exact(&mut octets).await?;
            Ok(TargetHost::Ip(Ipv6Addr::from(octets).into()))
        }
        _ => Err(anyhow!("unsupported SOCKS address type")),
    }
}

async fn send_reply(stream: &mut TcpStream, code: u8, address: Option<SocketAddr>) -> Result<()> {
    let address = address.unwrap_or_else(|| SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)));
    let mut response = vec![5, code, 0];
    match address.ip() {
        IpAddr::V4(ip) => {
            response.push(1);
            response.extend_from_slice(&ip.octets());
        }
        IpAddr::V6(ip) => {
            response.push(4);
            response.extend_from_slice(&ip.octets());
        }
    }
    response.extend_from_slice(&address.port().to_be_bytes());
    stream.write_all(&response).await?;
    Ok(())
}

fn parse_udp_request(packet: &[u8]) -> Result<Option<(TargetHost, u16, usize)>> {
    if packet.len() < 7 || packet[0] != 0 || packet[1] != 0 {
        return Ok(None);
    }
    if packet[2] != 0 {
        return Ok(None);
    }
    let (target, offset) = match packet[3] {
        1 if packet.len() >= 10 => (
            TargetHost::Ip(Ipv4Addr::new(packet[4], packet[5], packet[6], packet[7]).into()),
            8,
        ),
        3 if packet.len() >= 7 => {
            let length = packet[4] as usize;
            let end = 5 + length;
            if packet.len() < end + 2 {
                return Ok(None);
            }
            (
                TargetHost::Domain(String::from_utf8(packet[5..end].to_vec())?),
                end,
            )
        }
        4 if packet.len() >= 22 => {
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&packet[4..20]);
            (TargetHost::Ip(Ipv6Addr::from(octets).into()), 20)
        }
        _ => return Ok(None),
    };
    if packet.len() < offset + 2 {
        return Ok(None);
    }
    let port = u16::from_be_bytes([packet[offset], packet[offset + 1]]);
    Ok(Some((target, port, offset + 2)))
}

fn build_udp_response(source: SocketAddr, payload: &[u8]) -> Vec<u8> {
    let mut response = vec![0, 0, 0];
    match source.ip() {
        IpAddr::V4(ip) => {
            response.push(1);
            response.extend_from_slice(&ip.octets());
        }
        IpAddr::V6(ip) => {
            response.push(4);
            response.extend_from_slice(&ip.octets());
        }
    }
    response.extend_from_slice(&source.port().to_be_bytes());
    response.extend_from_slice(payload);
    response
}
