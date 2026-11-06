mod socks;
mod upstream;
mod ws_frames;

use crate::cert::CertAuthority;
use crate::state::AppState;
use crate::store::{HeaderPair, NewSession, SessionStore, TrafficSource};
use anyhow::{anyhow, Context, Result};
use bytes::Bytes;
use http::header::{
    HeaderMap, HeaderName, HeaderValue, CONNECTION, CONTENT_LENGTH, CONTENT_TYPE, HOST, UPGRADE,
};
use http::{Method, Request, Response, StatusCode, Uri};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};
use rustls::ServerConfig;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;
use tauri::{AppHandle, Emitter};
use tokio::io::{copy_bidirectional, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::sync::watch;
use tokio_rustls::TlsAcceptor;
use uuid::Uuid;

/// 响应体统一类型：支持整包（Full）与流式回源（Incoming + tee 捕获）。
type BoxBody = http_body_util::combinators::UnsyncBoxBody<Bytes, hyper::Error>;

/// 客户端请求体在内存中的硬上限：超出直接拒绝，防止异常客户端耗尽代理内存。
const MAX_REQUEST_BODY_BYTES: usize = 256 * 1024 * 1024;
/// 上游 TCP 连接 / TLS 握手超时。
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
/// MITM 场景等待客户端 TLS 握手的超时：连上但不握手的半开连接不能永久悬挂。
const TLS_ACCEPT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
/// 代理并发连接上限：超出后直接丢弃新连接，避免无界 tokio::spawn 耗尽资源。
const MAX_CONCURRENT_CONNECTIONS: usize = 512;

/// 构造整包响应体。
fn full_body(bytes: Bytes) -> BoxBody {
    Full::new(bytes)
        .map_err(|never| match never {})
        .boxed_unsync()
}

#[derive(Clone)]
struct ProxyContext {
    store: Arc<SessionStore>,
    ca: Arc<CertAuthority>,
    app: AppHandle,
    state: Arc<AppState>,
    conn_limit: Arc<tokio::sync::Semaphore>,
}

pub async fn start_proxy_server(
    state: Arc<AppState>,
    app: AppHandle,
    mut shutdown_rx: watch::Receiver<bool>,
    startup_tx: oneshot::Sender<Result<(), String>>,
) -> Result<()> {
    let settings = state.settings.lock().clone();
    let addr: SocketAddr = match format!("{}:{}", settings.listen_addr, settings.port).parse() {
        Ok(addr) => addr,
        Err(error) => {
            let message = format!("代理监听地址无效: {error}");
            let _ = startup_tx.send(Err(message.clone()));
            return Err(anyhow!(message));
        }
    };
    let listener = match TcpListener::bind(addr).await {
        Ok(listener) => listener,
        Err(error) => {
            let message = format!("无法监听代理端口 {addr}: {error}（端口可能被占用）");
            let _ = startup_tx.send(Err(message.clone()));
            return Err(anyhow!(message));
        }
    };
    let socks_listener = match TcpListener::bind(("127.0.0.1", 0)).await {
        Ok(listener) => listener,
        Err(error) => {
            let message = format!("无法分配增强抓包接入端口: {error}");
            let _ = startup_tx.send(Err(message.clone()));
            return Err(anyhow!(message));
        }
    };
    let socks_port = match socks_listener.local_addr() {
        Ok(address) => address.port(),
        Err(error) => {
            let message = format!("无法读取增强抓包接入端口: {error}");
            let _ = startup_tx.send(Err(message.clone()));
            return Err(anyhow!(message));
        }
    };
    state
        .enhanced_capture_port
        .store(socks_port, std::sync::atomic::Ordering::SeqCst);
    tracing::info!(
        "PulseCap proxy listening on {addr}, enhanced capture SOCKS on 127.0.0.1:{socks_port}"
    );
    state
        .running
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let _ = startup_tx.send(Ok(()));
    let _ = app.emit("proxy://status", state.status());

    let ctx = ProxyContext {
        store: state.store.clone(),
        ca: state.ca.clone(),
        app: app.clone(),
        state: state.clone(),
        conn_limit: Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_CONNECTIONS)),
    };

    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
            }
            accepted = listener.accept() => {
                let (stream, peer) = match accepted {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = app.emit("proxy://error", format!("accept error: {e}"));
                        continue;
                    }
                };
                let Ok(permit) = ctx.conn_limit.clone().try_acquire_owned() else {
                    continue;
                };
                let _ = stream.set_nodelay(true);
                let ctx = ctx.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    if let Err(e) = handle_client(stream, peer, ctx).await {
                        tracing::debug!("client error: {e:#}");
                    }
                });
            }
            accepted = socks_listener.accept() => {
                let (stream, peer) = match accepted {
                    Ok(value) => value,
                    Err(error) => {
                        let _ = app.emit("proxy://error", format!("SOCKS accept error: {error}"));
                        continue;
                    }
                };
                let Ok(permit) = ctx.conn_limit.clone().try_acquire_owned() else {
                    continue;
                };
                let _ = stream.set_nodelay(true);
                let ctx = ctx.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    if let Err(error) = socks::handle(stream, peer, ctx).await {
                        tracing::debug!("SOCKS client error: {error:#}");
                    }
                });
            }
        }
    }
    Ok(())
}

async fn handle_client(stream: TcpStream, peer: SocketAddr, ctx: ProxyContext) -> Result<()> {
    let io = TokioIo::new(stream);
    let svc = service_fn(move |req: Request<Incoming>| {
        let ctx = ctx.clone();
        async move { dispatch(req, peer, ctx).await }
    });
    http1::Builder::new()
        .preserve_header_case(true)
        .title_case_headers(true)
        .serve_connection(io, svc)
        .with_upgrades()
        .await
        .map_err(|e| anyhow!(e))?;
    Ok(())
}

async fn dispatch(
    req: Request<Incoming>,
    peer: SocketAddr,
    ctx: ProxyContext,
) -> Result<Response<BoxBody>, hyper::Error> {
    // 本地引导页只服务“直连 PulseCap”的请求（origin-form 或 authority 指向本机监听口）。
    // 代理形态的 `GET http://任意站点/cert` 必须照常转发，否则破坏代理语义并泄露本机指纹。
    let is_local_direct =
        req.uri().authority().is_none() || is_self_authority(req.uri(), &ctx.state);
    if req.method() == Method::GET && is_local_direct {
        let path = req.uri().path();
        // Android/iOS 安装器更认 .crt；默认 /cert 下发 CRT（PEM 编码 + .crt 文件名）
        if path == "/cert"
            || path == "/cert.crt"
            || path == "/PulseCapRootCA.crt"
            || path == "/ca.crt"
        {
            return Ok(cert_response(&ctx, "crt"));
        }
        if path == "/cert.pem" || path == "/PulseCapRootCA.pem" {
            return Ok(cert_response(&ctx, "pem"));
        }
        if path == "/cert.cer"
            || path == "/cert.der"
            || path == "/PulseCapRootCA.cer"
            || path == "/PulseCapRootCA.der"
        {
            return Ok(cert_response(&ctx, "der"));
        }
        if path == "/health" {
            return Ok(text_response(StatusCode::OK, "ok"));
        }
        if path == "/" || path == "/setup" || path == "/ios" || path == "/android" {
            return Ok(setup_page(&ctx, path));
        }
    }

    if req.method() == Method::CONNECT {
        return handle_connect(req, peer, ctx).await;
    }

    handle_http(req, peer, ctx, false).await
}

/// 判断 absolute-form 请求的目标是否就是本代理自身（避免转发回环）。
///
/// @author duanwei
fn is_self_authority(uri: &Uri, state: &AppState) -> bool {
    let Some(authority) = uri.authority() else {
        return false;
    };
    let settings = state.settings.lock();
    if authority.port_u16() != Some(settings.port) {
        return false;
    }
    let host = authority.host();
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(ip) => {
            if ip.is_loopback() {
                return true;
            }
            // 本机局域网 IP:端口 也算直连自己
            let listen_specific = settings
                .listen_addr
                .parse::<std::net::IpAddr>()
                .map(|listen| !listen.is_unspecified() && listen == ip)
                .unwrap_or(false);
            listen_specific || state.cached_lan_ips().iter().any(|lan| lan == host)
        }
        Err(_) => false,
    }
}

fn cert_response(ctx: &ProxyContext, format: &str) -> Response<BoxBody> {
    // 说明：
    // - Android「安装证书」对话框通常识别 .crt / .cer
    // - .crt 内容可以是 PEM 文本（BEGIN CERTIFICATE），与 Reqable/Charles 一致
    // - .pem 也能装，但部分机型只在文件管理器里当文本，体验差
    let (body, content_type, filename) = match format {
        "der" => {
            let der = match ctx.ca.root_cert_der() {
                Ok(v) => v,
                Err(_) => {
                    return text_response(StatusCode::INTERNAL_SERVER_ERROR, "cert der error");
                }
            };
            (
                Bytes::from(der),
                "application/pkix-cert",
                "PulseCapRootCA.cer",
            )
        }
        "pem" => (
            ctx.ca.root_cert_pem.clone().into(),
            "application/x-pem-file",
            "PulseCapRootCA.pem",
        ),
        // 默认 crt：PEM 字节 + .crt 文件名 + x509 CA content-type
        _ => (
            ctx.ca.root_cert_pem.clone().into(),
            "application/x-x509-ca-cert",
            "PulseCapRootCA.crt",
        ),
    };
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", content_type)
        .header(
            "Content-Disposition",
            format!("attachment; filename=\"{filename}\""),
        )
        .body(full_body(body))
        .unwrap_or_else(|_| text_response(StatusCode::INTERNAL_SERVER_ERROR, "cert error"))
}

fn text_response(status: StatusCode, body: &str) -> Response<BoxBody> {
    Response::builder()
        .status(status)
        .header("Content-Type", "text/plain; charset=utf-8")
        .body(full_body(Bytes::from(body.to_string())))
        .unwrap_or_else(|_| Response::new(full_body(Bytes::from_static(b"error"))))
}

fn html_response(body: String) -> Response<BoxBody> {
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", "text/html; charset=utf-8")
        .body(full_body(Bytes::from(body)))
        .unwrap_or_else(|_| text_response(StatusCode::INTERNAL_SERVER_ERROR, "html error"))
}

fn setup_page(ctx: &ProxyContext, path: &str) -> Response<BoxBody> {
    let port = ctx.state.settings.lock().port;
    let ips = crate::state::list_lan_ips();
    let ip = ips.first().cloned().unwrap_or_else(|| "电脑IP".into());
    let focus = match path {
        "/ios" => "ios",
        "/android" => "android",
        _ => "all",
    };
    let html = format!(
        r#"<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8"/>
<meta name="viewport" content="width=device-width,initial-scale=1"/>
<title>PulseCap 设备接入</title>
<style>
body{{font-family:-apple-system,BlinkMacSystemFont,Segoe UI,sans-serif;margin:0;background:#0d1117;color:#e5e7eb}}
.wrap{{max-width:720px;margin:0 auto;padding:24px}}
.card{{background:#171d27;border:1px solid #2a3544;border-radius:12px;padding:16px;margin:12px 0}}
a.btn{{display:inline-block;background:#3b82f6;color:#fff;text-decoration:none;padding:10px 14px;border-radius:8px}}
code,pre{{background:#0d1117;border:1px solid #2a3544;border-radius:8px;padding:8px;display:block;overflow:auto}}
.muted{{color:#94a3b8}}
h1{{font-size:22px}} h2{{font-size:16px;margin-top:0}}
</style></head><body><div class="wrap">
<h1>PulseCap 设备接入</h1>
<p class="muted">代理地址 <code style="display:inline;padding:2px 6px">{ip}:{port}</code> · 证书 <a href="/cert">下载 CA（.crt）</a></p>
{android}
{ios}
<div class="card"><h2>通用说明</h2>
<ol>
<li>手机与电脑同一 Wi‑Fi</li>
<li>Wi‑Fi 代理设为手动：主机 {ip}，端口 {port}</li>
<li>安装并信任 PulseCap 根证书</li>
<li>证书钉扎 App 仍可能抓不到 HTTPS</li>
</ol></div>
</div></body></html>"#,
        android = if focus != "ios" {
            format!(
                r#"<div class="card"><h2>Android</h2>
<ol>
<li>下载并安装证书：<a class="btn" href="/cert">安装 CA（PulseCapRootCA.crt）</a></li>
<li>设置 → 安全 → 加密与凭据 → 安装证书 → CA 证书</li>
<li>Android 7+ 用户 CA 默认不对 App 生效；调试包需 networkSecurityConfig 信任用户证书</li>
<li>Wi‑Fi 高级 → 代理手动 → {ip} / {port}</li>
</ol></div>"#
            )
        } else {
            String::new()
        },
        ios = if focus != "android" {
            format!(
                r#"<div class="card"><h2>iOS</h2>
<ol>
<li>Safari 打开本页，点击 <a class="btn" href="/cert">下载证书（.crt）</a></li>
<li>设置 → 已下载描述文件 → 安装</li>
<li>设置 → 通用 → 关于本机 → 证书信任设置 → 启用 PulseCap Root CA 完全信任</li>
<li>Wi‑Fi → 信息 → 配置代理 → 手动 → {ip} / {port}</li>
<li>仅 HTTP/HTTPS；App Transport / 钉扎仍可能失败</li>
</ol></div>"#
            )
        } else {
            String::new()
        }
    );
    html_response(html)
}

async fn handle_connect(
    req: Request<Incoming>,
    peer: SocketAddr,
    ctx: ProxyContext,
) -> Result<Response<BoxBody>, hyper::Error> {
    let authority = req
        .uri()
        .authority()
        .map(|a| a.to_string())
        .unwrap_or_default();
    if authority.is_empty() {
        return Ok(text_response(StatusCode::BAD_REQUEST, "missing authority"));
    }

    // 用 Authority 解析兼容 IPv6 字面量（[::1]:443），host() 会自动剥离方括号
    let Some((host, port)) = parse_connect_authority(&authority) else {
        return Ok(text_response(StatusCode::BAD_REQUEST, "bad authority"));
    };

    let ssl_enabled = {
        let settings = ctx.state.settings.lock();
        settings.ssl_enabled
            && !settings
                .ssl_bypass_hosts
                .iter()
                .any(|item| item.eq_ignore_ascii_case(&host))
    };

    tokio::spawn(async move {
        match hyper::upgrade::on(req).await {
            Ok(upgraded) => {
                let result = if ssl_enabled {
                    mitm_tunnel(upgraded, host, port, peer, ctx).await
                } else {
                    passthrough_tunnel(upgraded, &host, port, &ctx.state).await
                };
                if let Err(error) = result {
                    tracing::debug!("https tunnel error: {error:#}");
                }
            }
            Err(e) => tracing::debug!("upgrade error: {e}"),
        }
    });

    Ok(Response::builder()
        .status(StatusCode::OK)
        .body(full_body(Bytes::new()))
        .unwrap())
}

/// 解析 CONNECT 的 authority（host:port / [::1]:443 / 裸域名默认 443）。
///
/// @author duanwei
fn parse_connect_authority(authority: &str) -> Option<(String, u16)> {
    let parsed = authority.parse::<http::uri::Authority>().ok()?;
    let host = parsed.host().to_string();
    if host.is_empty() {
        return None;
    }
    let port = parsed.port_u16().unwrap_or(443);
    Some((host, port))
}

async fn passthrough_tunnel(
    upgraded: hyper::upgrade::Upgraded,
    host: &str,
    port: u16,
    state: &AppState,
) -> Result<()> {
    let mut client = TokioIo::new(upgraded);
    let mut server = upstream::connect_tcp(state, host, port)
        .await
        .with_context(|| format!("connect passthrough upstream {host}:{port}"))?;
    copy_bidirectional(&mut client, &mut server).await?;
    Ok(())
}

async fn handle_socks_tcp(
    mut stream: TcpStream,
    peer: SocketAddr,
    ctx: ProxyContext,
    host: String,
    port: u16,
) -> Result<()> {
    let mut prefix = [0u8; 8];
    let read = tokio::time::timeout(std::time::Duration::from_secs(3), stream.peek(&mut prefix))
        .await
        .context("等待 SOCKS 目标发送首包超时")??;
    let is_tls = read >= 3 && prefix[0] == 0x16 && prefix[1] == 0x03;
    // 注意：不要把 "CON" 当 HTTP——TUN 透明转发场景客户端不会发 CONNECT（那是代理协议），
    // 误判会把非 HTTP 流量送进 HTTP 服务直接解析失败
    let is_http = read >= 3
        && ["GET", "POS", "PUT", "PAT", "DEL", "HEA", "OPT"]
            .iter()
            .any(|method| prefix.starts_with(method.as_bytes()));
    let ssl_enabled = {
        let settings = ctx.state.settings.lock();
        settings.ssl_enabled
            && !settings
                .ssl_bypass_hosts
                .iter()
                .any(|item| item.eq_ignore_ascii_case(&host))
    };

    if is_tls && ssl_enabled {
        return mitm_stream(stream, host, port, peer, ctx).await;
    }
    if is_http {
        return serve_http_stream(stream, host, port, peer, ctx).await;
    }
    let mut upstream = upstream::connect_tcp(&ctx.state, &host, port).await?;
    copy_bidirectional(&mut stream, &mut upstream).await?;
    Ok(())
}

async fn serve_http_stream<S>(
    stream: S,
    host: String,
    port: u16,
    peer: SocketAddr,
    ctx: ProxyContext,
) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let authority = if port == 80 {
        host
    } else {
        format!("{host}:{port}")
    };
    let service = service_fn(move |req: Request<Incoming>| {
        let ctx = ctx.clone();
        let authority = authority.clone();
        async move {
            let req = ensure_absolute_uri(req, &authority, false);
            handle_http(req, peer, ctx, false).await
        }
    });
    http1::Builder::new()
        .preserve_header_case(true)
        .title_case_headers(true)
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades()
        .await
        .map_err(|error| anyhow!(error))?;
    Ok(())
}

async fn mitm_stream<S>(
    stream: S,
    host: String,
    port: u16,
    peer: SocketAddr,
    ctx: ProxyContext,
) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let authority = if port == 443 {
        host.clone()
    } else {
        format!("{host}:{port}")
    };
    let (cert_der, key_der) = ctx.ca.issue_for_host(&host)?;
    let mut certs = vec![CertificateDer::from(cert_der)];
    if let Some(root_der) = pem_to_der_bytes(&ctx.ca.root_cert_pem) {
        if !root_der.is_empty() {
            certs.push(CertificateDer::from(root_der));
        }
    }
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der));
    let mut server_config = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|error| anyhow!("tls config: {error}"))?;
    server_config.alpn_protocols = alpn_protocols(ctx.state.settings.lock().http2_enabled);
    let tls_stream = tokio::time::timeout(
        TLS_ACCEPT_TIMEOUT,
        TlsAcceptor::from(Arc::new(server_config)).accept(stream),
    )
    .await
    .context("等待客户端 TLS 握手超时")?
    .context("tls accept")?;
    serve_mitm_connection(tls_stream, authority, peer, ctx).await
}

/// ALPN 列表：h2 开启时优先协商 h2，客户端不支持则回落 http/1.1。
fn alpn_protocols(http2: bool) -> Vec<Vec<u8>> {
    if http2 {
        vec![b"h2".to_vec(), b"http/1.1".to_vec()]
    } else {
        vec![b"http/1.1".to_vec()]
    }
}

/// TLS 已建立后的统一服务入口：按 ALPN 实际协商结果选择 h2 或 h1，
/// 两条协议路径复用同一个 handle_http，保证抓到的会话结构一致。
async fn serve_mitm_connection<I>(
    tls_stream: tokio_rustls::server::TlsStream<I>,
    authority: String,
    peer: SocketAddr,
    ctx: ProxyContext,
) -> Result<()>
where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let negotiated = tls_stream
        .get_ref()
        .1
        .alpn_protocol()
        .map(|value| value.to_vec());
    if negotiated.as_deref() == Some(b"h2") {
        tracing::debug!("MITM negotiate h2 host={authority}");
    }
    let service = service_fn(move |req: Request<Incoming>| {
        let ctx = ctx.clone();
        let authority = authority.clone();
        async move {
            let req = ensure_absolute_uri(req, &authority, true);
            handle_http(req, peer, ctx, true).await
        }
    });
    if negotiated.as_deref() == Some(b"h2") {
        hyper::server::conn::http2::Builder::new(TokioExecutor::new())
            .serve_connection(TokioIo::new(tls_stream), service)
            .await
            .ok();
    } else {
        http1::Builder::new()
            .preserve_header_case(true)
            .title_case_headers(true)
            .serve_connection(TokioIo::new(tls_stream), service)
            .with_upgrades()
            .await
            .ok();
    }
    Ok(())
}

async fn mitm_tunnel(
    upgraded: hyper::upgrade::Upgraded,
    host: String,
    port: u16,
    peer: SocketAddr,
    ctx: ProxyContext,
) -> Result<()> {
    let authority = format_authority(&host, port, 443);
    let (cert_der, key_der) = ctx.ca.issue_for_host(&host)?;
    let mut certs = vec![CertificateDer::from(cert_der)];
    if let Some(root_der) = pem_to_der_bytes(&ctx.ca.root_cert_pem) {
        if !root_der.is_empty() {
            certs.push(CertificateDer::from(root_der));
        }
    }
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der));
    let mut server_config = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| anyhow!("tls config: {e}"))?;
    server_config.alpn_protocols = alpn_protocols(ctx.state.settings.lock().http2_enabled);
    let acceptor = TlsAcceptor::from(Arc::new(server_config));

    let io = TokioIo::new(upgraded);
    let tls_stream = tokio::time::timeout(TLS_ACCEPT_TIMEOUT, acceptor.accept(io))
        .await
        .context("等待客户端 TLS 握手超时")?
        .context("tls accept")?;
    tracing::debug!("MITM host={host} port={port}");
    serve_mitm_connection(tls_stream, authority, peer, ctx).await
}

fn pem_to_der_bytes(pem: &str) -> Option<Vec<u8>> {
    let b64: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(b64.trim().as_bytes())
        .ok()
}

fn format_authority(host: &str, port: u16, default_port: u16) -> String {
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    if port == default_port {
        host
    } else {
        format!("{host}:{port}")
    }
}

fn ensure_absolute_uri<B>(mut req: Request<B>, authority: &str, https: bool) -> Request<B> {
    if req.uri().scheme().is_some() {
        return req;
    }
    let path = req
        .uri()
        .path_and_query()
        .map(|p| p.as_str())
        .unwrap_or("/");
    let scheme = if https { "https" } else { "http" };
    let new_uri = format!("{scheme}://{authority}{path}");
    if let Ok(uri) = new_uri.parse::<Uri>() {
        *req.uri_mut() = uri;
    }
    req
}

async fn handle_http(
    mut req: Request<Incoming>,
    peer: SocketAddr,
    ctx: ProxyContext,
    https: bool,
) -> Result<Response<BoxBody>, hyper::Error> {
    let started = Instant::now();
    let method = req.method().clone();
    let uri = req.uri().clone();
    let mut url = full_url(&uri, https);
    let mut host = uri.host().unwrap_or("").to_string();
    let path = uri
        .path_and_query()
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|| "/".into());
    let protocol = if https { "HTTPS" } else { "HTTP" }.to_string();
    let http_version = format!("{:?}", req.version());
    let is_websocket = req
        .headers()
        .get("upgrade")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.eq_ignore_ascii_case("websocket"))
        .unwrap_or(false);
    // WebSocket 升级请求：在消费 req 前取出客户端升级句柄，供 101 后接管字节流
    let client_on_upgrade = is_websocket.then(|| hyper::upgrade::on(&mut req));
    let source = classify_source(peer);
    let mut req_headers = header_pairs(req.headers());

    // Apply rewrite rules on request
    let applied = ctx.state.rules.apply_request(&url);
    if let Some(new_url) = applied.url.clone() {
        url = new_url;
        if let Ok(u) = url.parse::<Uri>() {
            if let Some(h) = u.host() {
                host = h.to_string();
            }
        }
    }
    for name in &applied.remove_headers {
        req_headers.retain(|h| !h.name.eq_ignore_ascii_case(name));
    }
    for (name, value) in &applied.set_headers {
        if let Some(h) = req_headers
            .iter_mut()
            .find(|h| h.name.eq_ignore_ascii_case(name))
        {
            h.value = value.clone();
        } else {
            req_headers.push(HeaderPair {
                name: name.clone(),
                value: value.clone(),
                ..Default::default()
            });
        }
    }

    let id = Uuid::new_v4().to_string();
    let capturing = ctx.state.is_capturing();
    if capturing {
        let summary = ctx.store.begin(NewSession {
            id: id.clone(),
            method: method.as_str().to_string(),
            url: url.clone(),
            host: host.clone(),
            path: path.clone(),
            protocol: protocol.clone(),
            http_version,
            is_websocket,
            source,
            remote_ip: Some(peer.ip().to_string()),
            req_headers: req_headers.clone(),
        });
        let summary = if !applied.matched_rule_names.is_empty() {
            ctx.store
                .set_process_name(
                    &id,
                    format!("rewrite:{}", applied.matched_rule_names.join(",")),
                )
                .unwrap_or(summary)
        } else {
            summary
        };
        let _ = ctx.app.emit("proxy://session_upsert", summary);
    }

    let (parts, body) = req.into_parts();
    let body_bytes = match collect_request_body(body, MAX_REQUEST_BODY_BYTES).await {
        Ok(c) => c,
        Err(CollectError::TooLarge) => {
            if capturing {
                if let Some(s) = ctx.store.finish_err(
                    &id,
                    format!(
                        "请求体超过 {}MB 内存上限",
                        MAX_REQUEST_BODY_BYTES / 1024 / 1024
                    ),
                    started.elapsed().as_secs_f64() * 1000.0,
                ) {
                    let _ = ctx.app.emit("proxy://session_upsert", s);
                }
            }
            return Ok(text_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                "request body exceeds proxy memory limit",
            ));
        }
        Err(CollectError::Read(error)) => {
            if capturing {
                if let Some(s) = ctx.store.finish_err(
                    &id,
                    format!("read request body: {error}"),
                    started.elapsed().as_secs_f64() * 1000.0,
                ) {
                    let _ = ctx.app.emit("proxy://session_upsert", s);
                }
            }
            return Ok(text_response(StatusCode::BAD_REQUEST, "bad request body"));
        }
    };
    if capturing {
        if let Some(s) = ctx.store.set_request_body(&id, body_bytes.clone()) {
            let _ = ctx.app.emit("proxy://session_upsert", s);
        }
    }

    // Mock response short-circuit
    if let Some(mock) = applied.mock {
        let mut res_headers = vec![HeaderPair {
            name: "content-type".into(),
            value: mock.content_type.clone(),
            ..Default::default()
        }];
        ctx.state
            .rules
            .apply_response_headers(&url, &mut res_headers);
        let body = Bytes::from(mock.body);
        if capturing {
            ctx.store
                .mark_response_start(&id, started.elapsed().as_secs_f64() * 1000.0);
            if let Some(s) = ctx.store.finish_ok(
                &id,
                mock.status,
                res_headers.clone(),
                body.clone(),
                started.elapsed().as_secs_f64() * 1000.0,
            ) {
                let _ = ctx.app.emit("proxy://session_upsert", s);
                let _ = ctx.app.emit("proxy://status", ctx.state.status());
            }
        }
        return Ok(Response::builder()
            .status(StatusCode::from_u16(mock.status).unwrap_or(StatusCode::OK))
            .header(CONTENT_TYPE, mock.content_type)
            .body(full_body(body))
            .unwrap_or_else(|_| text_response(StatusCode::OK, "")));
    }

    let upstream_uri = url.parse::<Uri>().unwrap_or(parts.uri.clone());

    // rebuild headers map from possibly rewritten pairs
    let mut header_map = HeaderMap::new();
    for h in &req_headers {
        if let (Ok(name), Ok(val)) = (
            HeaderName::from_bytes(h.name.as_bytes()),
            HeaderValue::from_str(&h.value),
        ) {
            header_map.append(name, val);
        }
    }
    // also keep original non-listed? already from rewritten list

    match forward_request(
        method,
        upstream_uri,
        header_map,
        body_bytes,
        is_websocket,
        &ctx.state,
    )
    .await
    {
        Ok(upstream) => {
            if capturing {
                ctx.store
                    .mark_response_start(&id, started.elapsed().as_secs_f64() * 1000.0);
            }
            let UpstreamResponse {
                status,
                headers: res_headers_map,
                body: upstream_body,
                upgrade: upstream_upgrade,
            } = upstream;
            let mut res_headers = header_pairs(&res_headers_map);
            ctx.state
                .rules
                .apply_response_headers(&url, &mut res_headers);

            // WebSocket 101：接管双方升级后的字节流双向透传，旁路做只读帧级解析记录
            if let (Some(client_upgrade), Some(upstream_upgrade)) =
                (client_on_upgrade, upstream_upgrade)
            {
                let mut builder = Response::builder().status(status);
                for h in &res_headers {
                    if let (Ok(name), Ok(val)) = (
                        HeaderName::from_bytes(h.name.as_bytes()),
                        HeaderValue::from_str(&h.value),
                    ) {
                        builder = builder.header(name, val);
                    }
                }
                let relay_ctx = ctx.clone();
                let relay_headers = res_headers.clone();
                let relay_id = id.clone();
                tokio::spawn(async move {
                    relay_websocket(
                        relay_ctx,
                        relay_id,
                        relay_headers,
                        client_upgrade,
                        upstream_upgrade,
                        started,
                    )
                    .await;
                });
                return Ok(builder
                    .body(full_body(Bytes::new()))
                    .unwrap_or_else(|_| text_response(StatusCode::OK, "")));
            }

            let mut builder = Response::builder().status(status);
            for h in &res_headers {
                if let (Ok(name), Ok(val)) = (
                    HeaderName::from_bytes(h.name.as_bytes()),
                    HeaderValue::from_str(&h.value),
                ) {
                    if hop_by_hop(&name) {
                        continue;
                    }
                    builder = builder.header(name, val);
                }
            }
            if capturing {
                // 流式回源 + tee 捕获：字节即时转发给客户端，抓包只按上限截取前缀，
                // 大文件下载与 SSE 长连接不再把进程内存打爆
                let tee = TeeBody::new(
                    upstream_body,
                    ctx.clone(),
                    id.clone(),
                    status.as_u16(),
                    res_headers,
                    started,
                    ctx.store.body_limit(),
                );
                Ok(builder.body(tee.boxed_unsync()).unwrap_or_else(|_| {
                    text_response(StatusCode::BAD_GATEWAY, "build resp failed")
                }))
            } else {
                Ok(builder
                    .body(upstream_body.boxed_unsync())
                    .unwrap_or_else(|_| {
                        text_response(StatusCode::BAD_GATEWAY, "build resp failed")
                    }))
            }
        }
        Err(e) => {
            if capturing {
                if let Some(s) = ctx.store.finish_err(
                    &id,
                    e.to_string(),
                    started.elapsed().as_secs_f64() * 1000.0,
                ) {
                    let _ = ctx.app.emit("proxy://session_upsert", s);
                }
            }
            Ok(text_response(
                StatusCode::BAD_GATEWAY,
                &format!("upstream error: {e}"),
            ))
        }
    }
}

/// 请求体收集失败的类别：超限与读取错误分开，便于返回准确的 4xx。
///
/// @author duanwei
enum CollectError {
    TooLarge,
    Read(String),
}

/// 限量收集客户端请求体：超出上限即报错，防止异常客户端耗尽代理内存。
///
/// @author duanwei
async fn collect_request_body(
    mut body: Incoming,
    max: usize,
) -> std::result::Result<Bytes, CollectError> {
    let mut buffer = Vec::new();
    loop {
        match body.frame().await {
            Some(Ok(frame)) => {
                if let Some(data) = frame.data_ref() {
                    if buffer.len() + data.len() > max {
                        return Err(CollectError::TooLarge);
                    }
                    buffer.extend_from_slice(data);
                }
            }
            Some(Err(error)) => return Err(CollectError::Read(error.to_string())),
            None => break,
        }
    }
    Ok(Bytes::from(buffer))
}

/// 响应体流式三通（tee）：字节原样转发给客户端，同时按上限捕获到抓包存储。
///
/// @author duanwei
struct TeeBody {
    inner: Incoming,
    captured: Vec<u8>,
    total: u64,
    limit: usize,
    ctx: ProxyContext,
    id: String,
    status: u16,
    headers: Vec<HeaderPair>,
    started: Instant,
    finished: bool,
}

impl TeeBody {
    #[allow(clippy::too_many_arguments)]
    fn new(
        inner: Incoming,
        ctx: ProxyContext,
        id: String,
        status: u16,
        headers: Vec<HeaderPair>,
        started: Instant,
        limit: usize,
    ) -> Self {
        Self {
            inner,
            captured: Vec::new(),
            total: 0,
            limit,
            ctx,
            id,
            status,
            headers,
            started,
            finished: false,
        }
    }

    fn elapsed_ms(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    fn finalize_ok(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        if let Some(summary) = self.ctx.store.finish_streaming_ok(
            &self.id,
            self.status,
            std::mem::take(&mut self.headers),
            Bytes::from(std::mem::take(&mut self.captured)),
            self.total,
            self.elapsed_ms(),
            self.limit,
        ) {
            let _ = self.ctx.app.emit("proxy://session_upsert", summary);
            let _ = self.ctx.app.emit("proxy://status", self.ctx.state.status());
        }
    }

    fn finalize_err(&mut self, error: String) {
        if self.finished {
            return;
        }
        self.finished = true;
        if let Some(summary) = self
            .ctx
            .store
            .finish_err(&self.id, error, self.elapsed_ms())
        {
            let _ = self.ctx.app.emit("proxy://session_upsert", summary);
        }
    }
}

impl http_body::Body for TeeBody {
    type Data = Bytes;
    type Error = hyper::Error;

    fn poll_frame(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<std::result::Result<http_body::Frame<Self::Data>, Self::Error>>>
    {
        let this = self.get_mut();
        match std::pin::Pin::new(&mut this.inner).poll_frame(cx) {
            std::task::Poll::Ready(Some(Ok(frame))) => {
                if let Some(data) = frame.data_ref() {
                    this.total += data.len() as u64;
                    let room = this.limit.saturating_sub(this.captured.len());
                    if room > 0 {
                        this.captured
                            .extend_from_slice(&data[..data.len().min(room)]);
                    }
                }
                std::task::Poll::Ready(Some(Ok(frame)))
            }
            std::task::Poll::Ready(Some(Err(error))) => {
                this.finalize_err(format!("读取上游响应中断: {error}"));
                std::task::Poll::Ready(Some(Err(error)))
            }
            std::task::Poll::Ready(None) => {
                this.finalize_ok();
                std::task::Poll::Ready(None)
            }
            std::task::Poll::Pending => std::task::Poll::Pending,
        }
    }
}

impl Drop for TeeBody {
    fn drop(&mut self) {
        if !self.finished {
            // 客户端中断/取消：记录已捕获部分，避免会话永远停留在进行中
            self.finalize_err("连接提前中断（客户端取消或网络断开）".into());
        }
    }
}

/// WebSocket 双向字节中继：客户端与上游各自升级完成后透传，结束时落库会话。
///
/// @author duanwei
async fn relay_websocket(
    ctx: ProxyContext,
    id: String,
    res_headers: Vec<HeaderPair>,
    client_upgrade: hyper::upgrade::OnUpgrade,
    upstream_upgrade: hyper::upgrade::OnUpgrade,
    started: Instant,
) {
    let frame_store = ctx.store.clone();
    let frame_session_id = id.clone();
    let relay = async {
        let client = client_upgrade.await.context("客户端升级通道建立失败")?;
        let upstream = upstream_upgrade.await.context("上游升级通道建立失败")?;
        let mut client_io = TokioIo::new(client);
        let mut upstream_io = TokioIo::new(upstream);
        // 手动双向泵：字节原样透传，同时旁路喂给只读帧解析器记录帧元数据
        let mut send_parser = ws_frames::WsFrameParser::new("send");
        let mut recv_parser = ws_frames::WsFrameParser::new("recv");
        let mut client_buf = vec![0u8; 16 * 1024];
        let mut upstream_buf = vec![0u8; 16 * 1024];
        let mut client_eof = false;
        let mut upstream_eof = false;
        let mut relayed_bytes = 0u64;
        while !(client_eof && upstream_eof) {
            tokio::select! {
                read = client_io.read(&mut client_buf), if !client_eof => {
                    match read {
                        Ok(0) => {
                            client_eof = true;
                            let _ = upstream_io.shutdown().await;
                        }
                        Ok(n) => {
                            let chunk = &client_buf[..n];
                            for frame in send_parser.feed(chunk) {
                                frame_store.add_ws_frame(&frame_session_id, frame);
                            }
                            upstream_io.write_all(chunk).await.context("写入上游失败")?;
                        }
                        Err(error) => return Err(error).context("读取客户端失败"),
                    }
                }
                read = upstream_io.read(&mut upstream_buf), if !upstream_eof => {
                    match read {
                        Ok(0) => {
                            upstream_eof = true;
                            let _ = client_io.shutdown().await;
                        }
                        Ok(n) => {
                            let chunk = &upstream_buf[..n];
                            relayed_bytes += n as u64;
                            for frame in recv_parser.feed(chunk) {
                                frame_store.add_ws_frame(&frame_session_id, frame);
                            }
                            client_io.write_all(chunk).await.context("写入客户端失败")?;
                        }
                        Err(error) => return Err(error).context("读取上游失败"),
                    }
                }
            }
        }
        Ok(relayed_bytes)
    };
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    match relay.await {
        Ok(relayed_bytes) => {
            if let Some(summary) = ctx.store.finish_streaming_ok(
                &id,
                StatusCode::SWITCHING_PROTOCOLS.as_u16(),
                res_headers,
                Bytes::new(),
                relayed_bytes,
                elapsed_ms,
                0,
            ) {
                let _ = ctx.app.emit("proxy://session_upsert", summary);
                let _ = ctx.app.emit("proxy://status", ctx.state.status());
            }
        }
        Err(error) => {
            if let Some(summary) =
                ctx.store
                    .finish_err(&id, format!("WebSocket 中继失败: {error:#}"), elapsed_ms)
            {
                let _ = ctx.app.emit("proxy://session_upsert", summary);
            }
        }
    }
}

/// 上游响应：状态、头部、流式正文，以及 WebSocket 场景的上游升级句柄。
///
/// @author duanwei
struct UpstreamResponse {
    status: StatusCode,
    headers: HeaderMap,
    body: Incoming,
    upgrade: Option<hyper::upgrade::OnUpgrade>,
}

/// HTTPS 上游 TLS 配置全局缓存：webpki-roots 解析与 ClientConfig 构建只做一次。
///
/// @author duanwei
fn upstream_tls_connector(http2: bool) -> tokio_rustls::TlsConnector {
    static H1: std::sync::OnceLock<tokio_rustls::TlsConnector> = std::sync::OnceLock::new();
    static H2: std::sync::OnceLock<tokio_rustls::TlsConnector> = std::sync::OnceLock::new();
    let cell = if http2 { &H2 } else { &H1 };
    cell.get_or_init(|| {
        let mut root_store = rustls::RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let mut client_config = rustls::ClientConfig::builder()
            .with_root_certificates(root_store)
            .with_no_client_auth();
        client_config.alpn_protocols = alpn_protocols(http2);
        tokio_rustls::TlsConnector::from(Arc::new(client_config))
    })
    .clone()
}

fn upstream_target(
    uri: &Uri,
    logical_host: &str,
    resolve_host: impl FnOnce(&str) -> String,
) -> Result<(String, String, u16, bool)> {
    let host_header = uri
        .authority()
        .ok_or_else(|| anyhow!("missing authority"))?
        .as_str()
        .to_string();
    let https = uri.scheme_str() == Some("https");
    let port = uri.port_u16().unwrap_or(if https { 443 } else { 80 });
    let connect_host = resolve_host(logical_host);
    Ok((connect_host, host_header, port, https))
}

async fn forward_request(
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
    is_upgrade: bool,
    state: &AppState,
) -> Result<UpstreamResponse> {
    let http2 = state.settings.lock().http2_enabled;
    match forward_once(&method, &uri, &headers, &body, is_upgrade, state, http2).await {
        Ok(response) => Ok(response),
        // h2 回源失败（对端实现不完整、握手后立刻 RST 等）时用全新连接退回 h1，
        // 请求体是内存中的 Bytes，可以安全重放，不影响原先 h1 可抓的站点。
        Err(error) if http2 => {
            tracing::warn!("h2 upstream failed, retry with http/1.1: {error:#}");
            forward_once(&method, &uri, &headers, &body, is_upgrade, state, false).await
        }
        Err(error) => Err(error),
    }
}

async fn forward_once(
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    body: &Bytes,
    is_upgrade: bool,
    state: &AppState,
    http2: bool,
) -> Result<UpstreamResponse> {
    let logical_host = uri
        .host()
        .ok_or_else(|| anyhow!("missing host"))?
        .to_string();
    let (connect_host, host_header, port, https) =
        upstream_target(uri, &logical_host, |host| state.rules.resolve_host(host))?;
    let addr = format!("{connect_host}:{port}");

    let stream = upstream::connect_tcp(state, &connect_host, port)
        .await
        .with_context(|| format!("connect {addr}"))?;
    let _ = stream.set_nodelay(true);

    let path = uri.path_and_query().map(|p| p.as_str()).unwrap_or("/");

    if https {
        // SNI 使用逻辑主机名（Hosts 改写只换连接目标）
        let server_name = rustls_pki_types::ServerName::try_from(logical_host.clone())
            .map_err(|e| anyhow!("sni: {e}"))?;
        let tls = tokio::time::timeout(
            CONNECT_TIMEOUT,
            upstream_tls_connector(http2).connect(server_name, stream),
        )
        .await
        .context("上游 TLS 握手超时")??;
        // 以服务端实际协商结果为准：对端不支持 h2 时自然走 h1，不改变原有行为
        let use_h2 = http2 && tls.get_ref().1.alpn_protocol() == Some(b"h2".as_slice());
        forward_over_stream(
            tls,
            method,
            path,
            headers,
            body,
            host_header,
            is_upgrade,
            use_h2,
            true,
        )
        .await
    } else {
        forward_over_stream(
            stream,
            method,
            path,
            headers,
            body,
            host_header,
            is_upgrade,
            false,
            false,
        )
        .await
    }
}

/// 在已建立的流上完成请求发送与响应接收（h1 / h2 公共路径，消除 HTTPS/HTTP 重复）。
///
/// @author duanwei
#[allow(clippy::too_many_arguments)]
async fn forward_over_stream<S>(
    stream: S,
    method: &Method,
    path: &str,
    headers: &HeaderMap,
    body: &Bytes,
    host_header: String,
    is_upgrade: bool,
    use_h2: bool,
    https: bool,
) -> Result<UpstreamResponse>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let io = TokioIo::new(stream);
    // h2 需要绝对 URI 来生成 :scheme/:authority；h1 保持原有的 origin-form
    let request_uri = if use_h2 {
        format!(
            "{}://{}{}",
            if https { "https" } else { "http" },
            host_header,
            path
        )
    } else {
        path.to_string()
    };
    let mut builder = Request::builder().method(method.clone()).uri(request_uri);
    for (name, value) in headers.iter() {
        // 升级请求的 Connection/Upgrade 头必须透传，否则上游不会回 101；h2 无升级语义
        let is_upgrade_header = !use_h2 && is_upgrade && (name == CONNECTION || name == UPGRADE);
        if name == HOST || (hop_by_hop(name) && !is_upgrade_header) {
            continue;
        }
        builder = builder.header(name, value);
    }
    if !use_h2 {
        builder = builder.header(HOST, &host_header);
    }
    if !headers.contains_key(CONTENT_LENGTH) {
        builder = builder.header(CONTENT_LENGTH, body.len());
    }
    let req = builder.body(Full::new(body.clone()))?;
    let mut res = if use_h2 {
        let (mut sender, conn) = hyper::client::conn::http2::Builder::new(TokioExecutor::new())
            .handshake(io)
            .await
            .context("h2 handshake")?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        sender.send_request(req).await.context("h2 send_request")?
    } else {
        let (mut sender, conn) = hyper::client::conn::http1::handshake(io).await?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        sender.send_request(req).await?
    };
    let status = res.status();
    let upgrade = if !use_h2 && status == StatusCode::SWITCHING_PROTOCOLS {
        Some(hyper::upgrade::on(&mut res))
    } else {
        None
    };
    Ok(UpstreamResponse {
        status,
        headers: res.headers().clone(),
        body: res.into_body(),
        upgrade,
    })
}

fn hop_by_hop(name: &HeaderName) -> bool {
    matches!(
        name.as_str().to_ascii_lowercase().as_str(),
        "connection"
            | "proxy-connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailers"
            | "transfer-encoding"
            | "upgrade"
    )
}

fn header_pairs(map: &HeaderMap) -> Vec<HeaderPair> {
    map.iter()
        .map(|(k, v)| HeaderPair {
            name: k.to_string(),
            value: v.to_str().unwrap_or("").to_string(),
            ..Default::default()
        })
        .collect()
}

fn full_url(uri: &Uri, https: bool) -> String {
    if uri.scheme().is_some() {
        return uri.to_string();
    }
    let host = uri.authority().map(|a| a.as_str()).unwrap_or("");
    let path = uri.path_and_query().map(|p| p.as_str()).unwrap_or("/");
    let scheme = if https { "https" } else { "http" };
    if host.is_empty() {
        path.to_string()
    } else {
        format!("{scheme}://{host}{path}")
    }
}

fn classify_source(peer: SocketAddr) -> TrafficSource {
    if peer.ip().is_loopback() {
        TrafficSource::Local
    } else {
        // 外部设备（手机/平板/其他电脑）仅凭 IP 无法区分 iOS 还是 Android，如实标记未知
        TrafficSource::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_authority_preserves_ip_and_non_default_port() {
        assert_eq!(format_authority("example.com", 443, 443), "example.com");
        assert_eq!(format_authority("127.0.0.1", 8443, 443), "127.0.0.1:8443");
        assert_eq!(format_authority("::1", 8443, 443), "[::1]:8443");
        assert_eq!(format_authority("::1", 443, 443), "[::1]");
    }

    #[test]
    fn origin_form_uri_preserves_non_default_connect_port() {
        let req = Request::builder().uri("/a?b=1").body(()).unwrap();
        let req = ensure_absolute_uri(req, "example.com:8443", true);
        let expected = "https://example.com:8443/a?b=1".parse::<Uri>().unwrap();
        assert_eq!(req.uri(), &expected);
    }

    #[test]
    fn hosts_mapping_only_changes_connect_host() {
        let uri = "https://logical.example:8443/a".parse::<Uri>().unwrap();
        let (connect_host, host_header, port, https) =
            upstream_target(&uri, "logical.example", |host| {
                assert_eq!(host, "logical.example");
                "127.0.0.1".to_string()
            })
            .unwrap();
        assert_eq!(connect_host, "127.0.0.1");
        assert_eq!(host_header, "logical.example:8443");
        assert_eq!(port, 8443);
        assert!(https);
    }

    #[test]
    fn final_uri_scheme_controls_tls_and_default_port() {
        let http = "http://logical.example/a".parse::<Uri>().unwrap();
        let (_, host_header, port, https) =
            upstream_target(&http, "logical.example", str::to_string).unwrap();
        assert_eq!(host_header, "logical.example");
        assert_eq!(port, 80);
        assert!(!https);

        let https_uri = "https://logical.example/a".parse::<Uri>().unwrap();
        let (_, _, port, https) =
            upstream_target(&https_uri, "logical.example", str::to_string).unwrap();
        assert_eq!(port, 443);
        assert!(https);
    }
}
