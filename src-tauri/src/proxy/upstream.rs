use anyhow::{anyhow, Context, Result};
use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use std::net::{IpAddr, SocketAddr};
use std::num::NonZeroU32;
use std::sync::atomic::Ordering;
use tokio::net::{TcpStream, UdpSocket};

use crate::state::AppState;

pub async fn connect_tcp(state: &AppState, host: &str, port: u16) -> Result<TcpStream> {
    let addresses = resolve(host, port).await?;
    let interface_index = state.upstream_interface_index.load(Ordering::SeqCst);
    let mut last_error = None;
    for address in addresses {
        match connect_address(address, interface_index).await {
            Ok(stream) => return Ok(stream),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| anyhow!("{host}:{port} 没有可用地址")))
}

/// DNS 解析与 TCP 连接各自的超时，防止半开连接让会话任务永久悬挂。
///
/// @author duanwei
const RESOLVE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const TCP_CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

pub fn bind_udp(state: &AppState, ipv6: bool) -> Result<UdpSocket> {
    let domain = if ipv6 { Domain::IPV6 } else { Domain::IPV4 };
    let socket = Socket::new(domain, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_nonblocking(true)?;
    bind_interface(
        &socket,
        ipv6,
        state.upstream_interface_index.load(Ordering::SeqCst),
    )?;
    let address = if ipv6 {
        SocketAddr::from(([0u16; 8], 0))
    } else {
        SocketAddr::from(([0, 0, 0, 0], 0))
    };
    socket.bind(&SockAddr::from(address))?;
    Ok(UdpSocket::from_std(socket.into())?)
}

async fn resolve(host: &str, port: u16) -> Result<Vec<SocketAddr>> {
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let lookup = tokio::time::timeout(RESOLVE_TIMEOUT, tokio::net::lookup_host((host, port)))
        .await
        .with_context(|| format!("解析 {host}:{port} 超时"))?
        .with_context(|| format!("解析 {host}:{port}"))?;
    Ok(lookup.collect())
}

async fn connect_address(address: SocketAddr, interface_index: u32) -> Result<TcpStream> {
    let socket = Socket::new(
        Domain::for_address(address),
        Type::STREAM,
        Some(Protocol::TCP),
    )?;
    socket.set_nonblocking(true)?;
    socket.set_tcp_nodelay(true)?;
    bind_interface(&socket, address.is_ipv6(), interface_index)?;
    match socket.connect(&SockAddr::from(address)) {
        Ok(()) => {}
        Err(error) if connect_is_pending(&error) => {}
        Err(error) => return Err(error.into()),
    }
    let stream = TcpStream::from_std(socket.into())?;
    // 等待可写即连接就绪；半开连接必须有超时兜底
    tokio::time::timeout(TCP_CONNECT_TIMEOUT, stream.writable())
        .await
        .with_context(|| format!("连接 {address} 超时"))??;
    if let Some(error) = stream.take_error()? {
        return Err(error.into());
    }
    Ok(stream)
}

fn connect_is_pending(error: &std::io::Error) -> bool {
    if error.kind() == std::io::ErrorKind::WouldBlock {
        return true;
    }
    #[cfg(unix)]
    {
        return matches!(
            error.raw_os_error(),
            Some(libc::EINPROGRESS) | Some(libc::EALREADY)
        );
    }
    #[cfg(windows)]
    {
        return matches!(error.raw_os_error(), Some(10035) | Some(10037));
    }
    #[allow(unreachable_code)]
    false
}

#[cfg(target_os = "macos")]
fn bind_interface(socket: &Socket, ipv6: bool, interface_index: u32) -> Result<()> {
    let index = NonZeroU32::new(interface_index);
    if let Some(index) = index {
        if ipv6 {
            socket.bind_device_by_index_v6(Some(index))?;
        } else {
            socket.bind_device_by_index_v4(Some(index))?;
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn bind_interface(socket: &Socket, ipv6: bool, interface_index: u32) -> Result<()> {
    if interface_index == 0 {
        return Ok(());
    }
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Networking::WinSock::{
        setsockopt, IPPROTO_IP, IPPROTO_IPV6, IPV6_UNICAST_IF, IP_UNICAST_IF, SOCKET_ERROR,
    };

    let (level, option, value) = if ipv6 {
        (IPPROTO_IPV6 as i32, IPV6_UNICAST_IF as i32, interface_index)
    } else {
        (
            IPPROTO_IP as i32,
            IP_UNICAST_IF as i32,
            interface_index.to_be(),
        )
    };
    let result = unsafe {
        setsockopt(
            socket.as_raw_socket() as _,
            level,
            option,
            (&value as *const u32).cast(),
            std::mem::size_of::<u32>() as i32,
        )
    };
    if result == SOCKET_ERROR {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn bind_interface(_socket: &Socket, _ipv6: bool, _interface_index: u32) -> Result<()> {
    Ok(())
}
