mod socks;
mod upstream;

use crate::cert::CertAuthority;
use crate::state::AppState;
use crate::store::{HeaderPair, SessionStore, TrafficSource};
use anyhow::{anyhow, Context, Result};
use bytes::Bytes;
use http::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_LENGTH, CONTENT_TYPE, HOST};
use http::{Method, Request, Response, StatusCode, Uri};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use rustls::ServerConfig;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;
use tauri::{AppHandle, Emitter};
use tokio::io::{copy_bidirectional, AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::sync::watch;
use tokio_rustls::TlsAcceptor;
use uuid::Uuid;

type BoxBody = http_body_util::Full<Bytes>;

#[derive(Clone)]
struct ProxyContext {
    store: Arc<SessionStore>,
    ca: Arc<CertAuthority>,
    app: AppHandle,
    state: Arc<AppState>,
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
    tracing::info!("PulseCap proxy listening on {addr}, enhanced capture SOCKS on 127.0.0.1:{socks_port}");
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
                let _ = stream.set_nodelay(true);
                let ctx = ctx.clone();
                tokio::spawn(async move {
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
                let _ = stream.set_nodelay(true);
                let ctx = ctx.clone();
                tokio::spawn(async move {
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
    // 设备接入页 / 证书下载仅在「直连代理本机」时返回；
    // 系统代理转发其它站点（含 http://xxx/）必须走上游，否则会劫持抓包。
    if req.method() == Method::GET && is_local_helper_request(&req, &ctx) {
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

/// 从 Host / absolute-URI 取出主机名（去掉端口）
fn strip_host_port(raw: &str) -> &str {
    let host = raw.trim();
    if let Some(rest) = host.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            return &rest[..end];
        }
    }
    if let Some((name, port)) = host.rsplit_once(':') {
        if !name.is_empty() && port.chars().all(|c| c.is_ascii_digit()) {
            return name;
        }
    }
    host
}

/// 请求目标是否为代理自身（局域网 IP / localhost / 监听地址）
fn is_local_helper_request(req: &Request<Incoming>, ctx: &ProxyContext) -> bool {
    let host = req.uri().host().map(|h| h.to_string()).or_else(|| {
        req.headers()
            .get(HOST)
            .and_then(|v| v.to_str().ok())
            .map(|h| strip_host_port(h).to_string())
    });

    let Some(host) = host else {
        // 无 Host：视为直连代理端口
        return true;
    };

    let host = host.trim().trim_matches(|c| c == '[' || c == ']');
    let lower = host.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "localhost" | "127.0.0.1" | "::1" | "0.0.0.0" | "::"
    ) {
        return true;
    }

    let listen = ctx.state.settings.lock().listen_addr.clone();
    let listen = listen.trim().to_ascii_lowercase();
    if !listen.is_empty()
        && !matches!(listen.as_str(), "0.0.0.0" | "::" | "*")
        && lower == listen
    {
        return true;
    }

    crate::state::list_lan_ips()
        .iter()
        .any(|ip| ip.eq_ignore_ascii_case(host))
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
            Bytes::from(ctx.ca.root_cert_pem.clone()),
            "application/x-pem-file",
            "PulseCapRootCA.pem",
        ),
        // 默认 crt：PEM 字节 + .crt 文件名 + x509 CA content-type
        _ => (
            Bytes::from(ctx.ca.root_cert_pem.clone()),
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
        .body(Full::new(body))
        .unwrap_or_else(|_| text_response(StatusCode::INTERNAL_SERVER_ERROR, "cert error"))
}

fn text_response(status: StatusCode, body: &str) -> Response<BoxBody> {
    Response::builder()
        .status(status)
        .header("Content-Type", "text/plain; charset=utf-8")
        .body(Full::new(Bytes::from(body.to_string())))
        .unwrap_or_else(|_| Response::new(Full::new(Bytes::from_static(b"error"))))
}

fn html_response(body: String) -> Response<BoxBody> {
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", "text/html; charset=utf-8")
        .body(Full::new(Bytes::from(body)))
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

    let host = authority
        .rsplit_once(':')
        .map(|(h, _)| h.to_string())
        .unwrap_or_else(|| authority.clone());
    let port: u16 = authority
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse().ok())
        .unwrap_or(443);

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
        .body(Full::new(Bytes::new()))
        .unwrap())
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
    let is_http = read >= 3
        && ["GET", "POS", "PUT", "PAT", "DEL", "HEA", "OPT", "CON"]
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
    server_config.alpn_protocols = vec![b"http/1.1".to_vec()];
    let tls_stream = TlsAcceptor::from(Arc::new(server_config))
        .accept(stream)
        .await
        .context("tls accept")?;
    let service = service_fn(move |req: Request<Incoming>| {
        let ctx = ctx.clone();
        let authority = authority.clone();
        async move {
            let req = ensure_absolute_uri(req, &authority, true);
            handle_http(req, peer, ctx, true).await
        }
    });
    http1::Builder::new()
        .preserve_header_case(true)
        .title_case_headers(true)
        .serve_connection(TokioIo::new(tls_stream), service)
        .await
        .ok();
    Ok(())
}

async fn mitm_tunnel(
    upgraded: hyper::upgrade::Upgraded,
    host: String,
    port: u16,
    peer: SocketAddr,
    ctx: ProxyContext,
) -> Result<()> {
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
    server_config.alpn_protocols = vec![b"http/1.1".to_vec()];
    let acceptor = TlsAcceptor::from(Arc::new(server_config));

    let io = TokioIo::new(upgraded);
    let tls_stream = acceptor.accept(io).await.context("tls accept")?;
    let tls_io = TokioIo::new(tls_stream);
    tracing::debug!("MITM host={host} port={port}");

    let svc = service_fn(move |req: Request<Incoming>| {
        let ctx = ctx.clone();
        let host = host.clone();
        async move {
            let req = ensure_absolute_uri(req, &host, true);
            handle_http(req, peer, ctx, true).await
        }
    });

    http1::Builder::new()
        .preserve_header_case(true)
        .title_case_headers(true)
        .serve_connection(tls_io, svc)
        .await
        .ok();
    Ok(())
}

fn pem_to_der_bytes(pem: &str) -> Option<Vec<u8>> {
    let b64: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(b64.trim().as_bytes())
        .ok()
}

fn ensure_absolute_uri(mut req: Request<Incoming>, host: &str, https: bool) -> Request<Incoming> {
    if req.uri().scheme().is_some() {
        return req;
    }
    let path = req
        .uri()
        .path_and_query()
        .map(|p| p.as_str())
        .unwrap_or("/");
    let scheme = if https { "https" } else { "http" };
    let new_uri = format!("{scheme}://{host}{path}");
    if let Ok(uri) = new_uri.parse::<Uri>() {
        *req.uri_mut() = uri;
    }
    req
}

async fn handle_http(
    req: Request<Incoming>,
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
        let summary = ctx.store.begin(
            id.clone(),
            method.as_str().to_string(),
            url.clone(),
            host.clone(),
            path.clone(),
            protocol.clone(),
            http_version,
            is_websocket,
            source,
            Some(peer.ip().to_string()),
            req_headers.clone(),
        );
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
    let body_bytes = match body.collect().await {
        Ok(c) => c.to_bytes(),
        Err(e) => {
            if capturing {
                if let Some(s) = ctx.store.finish_err(
                    &id,
                    format!("read request body: {e}"),
                    started.elapsed().as_secs_f64() * 1000.0,
                ) {
                    let _ = ctx.app.emit("proxy://session_upsert", s);
                }
            }
            return Ok(text_response(StatusCode::BAD_GATEWAY, "bad request body"));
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
            .body(Full::new(body))
            .unwrap_or_else(|_| text_response(StatusCode::OK, "")));
    }

    // Hosts rewrite for connect target
    let mut upstream_uri = if parts.uri.scheme().is_some() {
        url.parse::<Uri>().unwrap_or(parts.uri.clone())
    } else {
        url.parse::<Uri>().unwrap_or(parts.uri.clone())
    };
    if let Some(h) = upstream_uri.host() {
        let mapped = ctx.state.rules.resolve_host(h);
        if mapped != h {
            let scheme = upstream_uri
                .scheme_str()
                .unwrap_or(if https { "https" } else { "http" });
            let port = upstream_uri
                .port_u16()
                .map(|p| format!(":{p}"))
                .unwrap_or_default();
            let pq = upstream_uri
                .path_and_query()
                .map(|p| p.as_str())
                .unwrap_or("/");
            if let Ok(u) = format!("{scheme}://{mapped}{port}{pq}").parse::<Uri>() {
                upstream_uri = u;
            }
        }
    }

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
        https,
        &ctx.state,
    )
    .await
    {
        Ok((status, res_headers_map, res_body)) => {
            let mut res_headers = header_pairs(&res_headers_map);
            ctx.state
                .rules
                .apply_response_headers(&url, &mut res_headers);
            if capturing {
                if let Some(s) = ctx.store.finish_ok(
                    &id,
                    status.as_u16(),
                    res_headers.clone(),
                    res_body.clone(),
                    started.elapsed().as_secs_f64() * 1000.0,
                ) {
                    let _ = ctx.app.emit("proxy://session_upsert", s);
                    let _ = ctx.app.emit("proxy://status", ctx.state.status());
                }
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
            Ok(builder
                .body(Full::new(res_body))
                .unwrap_or_else(|_| text_response(StatusCode::BAD_GATEWAY, "build resp failed")))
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

async fn forward_request(
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
    https: bool,
    state: &AppState,
) -> Result<(StatusCode, HeaderMap, Bytes)> {
    let logical_host = uri
        .host()
        .ok_or_else(|| anyhow!("missing host"))?
        .to_string();
    let connect_host = state.rules.resolve_host(&logical_host);
    let port = uri.port_u16().unwrap_or(if https { 443 } else { 80 });
    let addr = format!("{connect_host}:{port}");

    let stream = upstream::connect_tcp(state, &connect_host, port)
        .await
        .with_context(|| format!("connect {addr}"))?;
    let _ = stream.set_nodelay(true);

    let authority = format!("{logical_host}:{port}");
    let path = uri.path_and_query().map(|p| p.as_str()).unwrap_or("/");

    if https {
        let mut root_store = rustls::RootCertStore::empty();
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let mut client_config = rustls::ClientConfig::builder()
            .with_root_certificates(root_store)
            .with_no_client_auth();
        client_config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let connector = tokio_rustls::TlsConnector::from(Arc::new(client_config));
        // SNI should use logical host
        let server_name = rustls_pki_types::ServerName::try_from(logical_host.clone())
            .map_err(|e| anyhow!("sni: {e}"))?;
        let tls = connector.connect(server_name, stream).await?;
        let io = TokioIo::new(tls);
        let (mut sender, conn) = hyper::client::conn::http1::handshake(io).await?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        let mut builder = Request::builder().method(method).uri(path);
        for (k, v) in headers.iter() {
            if hop_by_hop(k) || k == HOST {
                continue;
            }
            builder = builder.header(k, v);
        }
        builder = builder.header(HOST, &logical_host);
        if !headers.contains_key(CONTENT_LENGTH) {
            builder = builder.header(CONTENT_LENGTH, body.len());
        }
        let req = builder.body(Full::new(body))?;
        let res = sender.send_request(req).await?;
        let status = res.status();
        let res_headers = res.headers().clone();
        let res_body = res.collect().await?.to_bytes();
        Ok((status, res_headers, res_body))
    } else {
        let io = TokioIo::new(stream);
        let (mut sender, conn) = hyper::client::conn::http1::handshake(io).await?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        let mut builder = Request::builder().method(method).uri(path);
        for (k, v) in headers.iter() {
            if hop_by_hop(k) {
                continue;
            }
            builder = builder.header(k, v);
        }
        if !headers.contains_key(HOST) {
            builder = builder.header(HOST, &authority);
        }
        if !headers.contains_key(CONTENT_LENGTH) {
            builder = builder.header(CONTENT_LENGTH, body.len());
        }
        let req = builder.body(Full::new(body))?;
        let res = sender.send_request(req).await?;
        let status = res.status();
        let res_headers = res.headers().clone();
        let res_body = res.collect().await?.to_bytes();
        Ok((status, res_headers, res_body))
    }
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
        // 手机/平板入站统一标 android；iOS 也走同一通道，前端可再细分
        TrafficSource::Android
    }
}
