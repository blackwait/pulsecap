use crate::workspace::http_client::{AuthSpec, FormField, OAuth2ClientAuth, OAuth2GrantType};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

static FLOWS: Lazy<Mutex<HashMap<String, oneshot::Sender<()>>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

const CALLBACK_HEADER_LIMIT: usize = 8192;
const CALLBACK_READ_TIMEOUT: Duration = Duration::from_secs(3);

enum Callback {
    Code {
        state: String,
        code: String,
    },
    Error {
        state: String,
        error: String,
        description: String,
    },
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    token_type: Option<String>,
    #[serde(default)]
    expires_in: Option<serde_json::Value>,
}

pub async fn authorize(
    flow_id: &str,
    auth: AuthSpec,
    timeout_secs: u64,
) -> anyhow::Result<AuthSpec> {
    let AuthSpec::OAuth2 {
        grant_type: OAuth2GrantType::AuthorizationCode,
        auth_url,
        client_id,
        scope,
        pkce,
        callback_port,
        auth_params,
        ..
    } = &auth
    else {
        anyhow::bail!("当前 OAuth 2.0 配置不是授权码模式");
    };
    validate_flow_id(flow_id)?;
    let mut authorization_url = validate_endpoint(auth_url, "授权地址")?;
    if client_id.trim().is_empty() {
        anyhow::bail!("OAuth 2.0 Client ID 为空");
    }
    reject_reserved(
        auth_params,
        &[
            "response_type",
            "client_id",
            "redirect_uri",
            "scope",
            "state",
            "code_challenge",
            "code_challenge_method",
        ],
        "授权参数",
    )?;
    reject_reserved_query(
        &authorization_url,
        &[
            "response_type",
            "client_id",
            "redirect_uri",
            "scope",
            "state",
            "code_challenge",
            "code_challenge_method",
        ],
        "授权地址",
    )?;

    let listener = TcpListener::bind(("127.0.0.1", *callback_port))
        .await
        .map_err(|error| anyhow::anyhow!("OAuth 2.0 回调端口绑定失败: {error}"))?;
    let port = listener.local_addr()?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/oauth2/callback");
    let state = uuid::Uuid::new_v4().simple().to_string();
    let verifier = if *pkce {
        Some(format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        ))
    } else {
        None
    };

    {
        let mut query = authorization_url.query_pairs_mut();
        query.append_pair("response_type", "code");
        query.append_pair("client_id", client_id);
        query.append_pair("redirect_uri", &redirect_uri);
        query.append_pair("state", &state);
        if !scope.trim().is_empty() {
            query.append_pair("scope", scope.trim());
        }
        if let Some(verifier) = verifier.as_ref() {
            let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
            query.append_pair("code_challenge", &challenge);
            query.append_pair("code_challenge_method", "S256");
        }
        append_params(&mut query, auth_params);
    }

    let (cancel_tx, mut cancel_rx) = oneshot::channel();
    {
        let mut flows = FLOWS.lock();
        if flows.contains_key(flow_id) {
            anyhow::bail!("相同 OAuth 2.0 flow_id 已在执行");
        }
        flows.insert(flow_id.to_string(), cancel_tx);
    }
    let result = async {
        open_browser(authorization_url.as_str())?;
        let code = match tokio::time::timeout(
            Duration::from_secs(timeout_secs.clamp(30, 600)),
            wait_for_callback(listener, &state, &mut cancel_rx),
        )
        .await
        {
            Ok(result) => result?,
            Err(_) => anyhow::bail!("OAuth 2.0 授权等待超时"),
        };
        exchange_token(
            auth,
            vec![
                ("grant_type".into(), "authorization_code".into()),
                ("code".into(), code),
                ("redirect_uri".into(), redirect_uri),
            ],
            verifier.map(|value| ("code_verifier".into(), value)),
            Some(&mut cancel_rx),
        )
        .await
    }
    .await;
    FLOWS.lock().remove(flow_id);
    result
}

pub async fn acquire(auth: AuthSpec) -> anyhow::Result<AuthSpec> {
    let AuthSpec::OAuth2 {
        grant_type,
        scope,
        username,
        password,
        ..
    } = &auth
    else {
        anyhow::bail!("认证配置不是 OAuth 2.0");
    };
    let mut params = match grant_type {
        OAuth2GrantType::ClientCredentials => {
            vec![("grant_type".into(), "client_credentials".into())]
        }
        OAuth2GrantType::Password => vec![
            ("grant_type".into(), "password".into()),
            ("username".into(), username.clone()),
            ("password".into(), password.clone()),
        ],
        OAuth2GrantType::AuthorizationCode => {
            anyhow::bail!("授权码模式需要通过内置浏览器回调获取 Token")
        }
    };
    if !scope.trim().is_empty() {
        params.push(("scope".into(), scope.trim().into()));
    }
    exchange_token(auth, params, None, None).await
}

pub async fn refresh(auth: AuthSpec) -> anyhow::Result<AuthSpec> {
    let AuthSpec::OAuth2 { refresh_token, .. } = &auth else {
        anyhow::bail!("认证配置不是 OAuth 2.0");
    };
    if refresh_token.trim().is_empty() {
        anyhow::bail!("OAuth 2.0 没有可用的 Refresh Token");
    }
    exchange_token(
        auth.clone(),
        vec![
            ("grant_type".into(), "refresh_token".into()),
            ("refresh_token".into(), refresh_token.clone()),
        ],
        None,
        None,
    )
    .await
}

pub fn cancel(flow_id: &str) -> bool {
    FLOWS
        .lock()
        .remove(flow_id)
        .is_some_and(|sender| sender.send(()).is_ok())
}

async fn exchange_token(
    mut auth: AuthSpec,
    mut params: Vec<(String, String)>,
    extra: Option<(String, String)>,
    mut cancel_rx: Option<&mut oneshot::Receiver<()>>,
) -> anyhow::Result<AuthSpec> {
    let AuthSpec::OAuth2 {
        token_url,
        client_id,
        client_secret,
        client_auth,
        token_params,
        ..
    } = &auth
    else {
        anyhow::bail!("认证配置不是 OAuth 2.0");
    };
    let endpoint = validate_endpoint(token_url, "Token 地址")?;
    if client_id.trim().is_empty() {
        anyhow::bail!("OAuth 2.0 Client ID 为空");
    }
    reject_reserved(
        token_params,
        &[
            "grant_type",
            "code",
            "redirect_uri",
            "code_verifier",
            "refresh_token",
            "client_id",
            "client_secret",
            "username",
            "password",
            "scope",
        ],
        "Token 参数",
    )?;
    reject_reserved_query(
        &endpoint,
        &[
            "grant_type",
            "code",
            "redirect_uri",
            "code_verifier",
            "refresh_token",
            "client_id",
            "client_secret",
            "username",
            "password",
            "scope",
        ],
        "Token 地址",
    )?;
    if let Some(extra) = extra {
        params.push(extra);
    }
    params.extend(
        token_params
            .iter()
            .filter(|param| param.enabled && !param.name.trim().is_empty())
            .map(|param| (param.name.clone(), param.value.clone())),
    );
    if *client_auth == OAuth2ClientAuth::Body {
        params.push(("client_id".into(), client_id.clone()));
        if !client_secret.is_empty() {
            params.push(("client_secret".into(), client_secret.clone()));
        }
    }

    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()?;
    let mut request = client
        .post(endpoint)
        .header(reqwest::header::ACCEPT, "application/json")
        .form(&params);
    if *client_auth == OAuth2ClientAuth::Basic {
        let credentials = format!(
            "{}:{}",
            form_encode_component(client_id),
            form_encode_component(client_secret)
        );
        request = request.header(
            reqwest::header::AUTHORIZATION,
            format!("Basic {}", STANDARD.encode(credentials)),
        );
    }
    let response = if let Some(cancel_rx) = cancel_rx.as_mut() {
        tokio::select! {
            _ = &mut **cancel_rx => anyhow::bail!("OAuth 2.0 授权已取消"),
            response = request.send() => response,
        }
    } else {
        request.send().await
    }
    .map_err(|error| anyhow::anyhow!("OAuth 2.0 Token 请求失败: {error}"))?;
    let status = response.status();
    let body = if let Some(cancel_rx) = cancel_rx.as_mut() {
        tokio::select! {
            _ = &mut **cancel_rx => anyhow::bail!("OAuth 2.0 授权已取消"),
            body = response.text() => body,
        }
    } else {
        response.text().await
    }?;
    if !status.is_success() {
        anyhow::bail!(
            "OAuth 2.0 Token 端点返回 {}: {}",
            status.as_u16(),
            compact_error(&body)
        );
    }
    let token: TokenResponse = serde_json::from_str(&body)
        .map_err(|error| anyhow::anyhow!("OAuth 2.0 Token 响应无法解析: {error}"))?;
    if token.access_token.trim().is_empty() {
        anyhow::bail!("OAuth 2.0 Token 响应缺少 access_token");
    }
    let expires_in = token.expires_in.as_ref().and_then(parse_expires_in);
    if let AuthSpec::OAuth2 {
        access_token,
        refresh_token,
        token_type,
        expires_at,
        ..
    } = &mut auth
    {
        *access_token = token.access_token;
        if let Some(value) = token.refresh_token {
            *refresh_token = value;
        }
        *token_type = token
            .token_type
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "Bearer".into());
        *expires_at = expires_in.map(|seconds| unix_time_secs().saturating_add(seconds));
    }
    Ok(auth)
}

async fn wait_for_callback(
    listener: TcpListener,
    expected_state: &str,
    cancel_rx: &mut oneshot::Receiver<()>,
) -> anyhow::Result<String> {
    loop {
        let (mut stream, _) = tokio::select! {
            _ = &mut *cancel_rx => anyhow::bail!("OAuth 2.0 授权已取消"),
            accepted = listener.accept() => accepted?,
        };
        let callback = tokio::select! {
            _ = &mut *cancel_rx => anyhow::bail!("OAuth 2.0 授权已取消"),
            result = tokio::time::timeout(CALLBACK_READ_TIMEOUT, read_callback(&mut stream)) => {
                match result {
                    Ok(result) => result,
                    Err(_) => Err(anyhow::anyhow!("OAuth 2.0 回调请求读取超时")),
                }
            }
        };
        match callback {
            Ok(Callback::Code { state, code }) if state == expected_state => {
                write_callback_response(&mut stream, 200, "授权完成，可以关闭此页面。").await;
                return Ok(code);
            }
            Ok(Callback::Error {
                state,
                error,
                description,
            }) if state == expected_state => {
                write_callback_response(&mut stream, 400, "授权未完成，可以关闭此页面。").await;
                anyhow::bail!("OAuth 2.0 授权被拒绝: {error} {description}");
            }
            Ok(_) => {
                write_callback_response(&mut stream, 400, "授权失败：state 校验不通过。").await;
            }
            Err(_) => {
                write_callback_response(&mut stream, 400, "无效的 OAuth 2.0 回调请求。").await;
            }
        }
    }
}

async fn read_callback(stream: &mut TcpStream) -> anyhow::Result<Callback> {
    let mut buffer = Vec::with_capacity(1024);
    loop {
        if buffer.len() >= CALLBACK_HEADER_LIMIT {
            anyhow::bail!("OAuth 2.0 回调请求头过大");
        }
        let mut chunk = [0_u8; 1024];
        let remaining = CALLBACK_HEADER_LIMIT - buffer.len();
        let read_len = remaining.min(chunk.len());
        let size = stream.read(&mut chunk[..read_len]).await?;
        if size == 0 {
            anyhow::bail!("OAuth 2.0 回调请求未完整发送");
        }
        buffer.extend_from_slice(&chunk[..size]);
        if buffer.windows(4).any(|value| value == b"\r\n\r\n")
            || buffer.windows(2).any(|value| value == b"\n\n")
        {
            break;
        }
    }
    let request = std::str::from_utf8(&buffer)?;
    let line = request
        .lines()
        .next()
        .ok_or_else(|| anyhow::anyhow!("OAuth 2.0 回调请求为空"))?;
    let mut parts = line.split_whitespace();
    if parts.next() != Some("GET") {
        anyhow::bail!("OAuth 2.0 回调仅接受 GET");
    }
    let target = parts
        .next()
        .ok_or_else(|| anyhow::anyhow!("OAuth 2.0 回调缺少路径"))?;
    let url = url::Url::parse(&format!("http://127.0.0.1{target}"))?;
    if url.path() != "/oauth2/callback" {
        anyhow::bail!("OAuth 2.0 回调路径不匹配");
    }
    let query: HashMap<String, String> = url.query_pairs().into_owned().collect();
    if let Some(error) = query.get("error") {
        let state = query
            .get("state")
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("OAuth 2.0 错误回调缺少 state"))?;
        let description = query.get("error_description").cloned().unwrap_or_default();
        return Ok(Callback::Error {
            state,
            error: error.clone(),
            description,
        });
    }
    let state = query
        .get("state")
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("OAuth 2.0 回调缺少 state"))?;
    let code = query
        .get("code")
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("OAuth 2.0 回调缺少 code"))?;
    Ok(Callback::Code { state, code })
}

async fn write_callback_response(stream: &mut TcpStream, status: u16, message: &str) {
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>PulseCap OAuth 2.0</title><p>{message}</p>"
    );
    let reason = if status == 200 { "OK" } else { "Bad Request" };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
}

fn validate_endpoint(value: &str, label: &str) -> anyhow::Result<url::Url> {
    let url = url::Url::parse(value.trim())
        .map_err(|error| anyhow::anyhow!("OAuth 2.0 {label}无效: {error}"))?;
    let host = url
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("OAuth 2.0 {label}缺少主机名"))?;
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    if url.scheme() != "https" && !(url.scheme() == "http" && loopback) {
        anyhow::bail!("OAuth 2.0 {label}必须使用 HTTPS（本机回环地址除外）");
    }
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        anyhow::bail!("OAuth 2.0 {label}不能包含用户凭据或 fragment");
    }
    Ok(url)
}

fn form_encode_component(value: &str) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .append_pair("value", value)
        .finish()
        .strip_prefix("value=")
        .unwrap_or_default()
        .to_string()
}

fn append_params(
    query: &mut url::form_urlencoded::Serializer<'_, url::UrlQuery<'_>>,
    params: &[FormField],
) {
    for param in params
        .iter()
        .filter(|param| param.enabled && !param.name.trim().is_empty())
    {
        query.append_pair(param.name.trim(), &param.value);
    }
}

fn reject_reserved(params: &[FormField], reserved: &[&str], label: &str) -> anyhow::Result<()> {
    if let Some(param) = params.iter().find(|param| {
        param.enabled
            && reserved
                .iter()
                .any(|reserved| param.name.eq_ignore_ascii_case(reserved))
    }) {
        anyhow::bail!("OAuth 2.0 {label}不能覆盖保留字段: {}", param.name);
    }
    Ok(())
}

fn reject_reserved_query(url: &url::Url, reserved: &[&str], label: &str) -> anyhow::Result<()> {
    if let Some((name, _)) = url.query_pairs().find(|(name, _)| {
        reserved
            .iter()
            .any(|reserved| name.eq_ignore_ascii_case(reserved))
    }) {
        anyhow::bail!("OAuth 2.0 {label}不能预置保留字段: {name}");
    }
    Ok(())
}

fn validate_flow_id(flow_id: &str) -> anyhow::Result<()> {
    if flow_id.is_empty()
        || flow_id.len() > 128
        || !flow_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        anyhow::bail!("OAuth 2.0 flow_id 无效");
    }
    Ok(())
}

fn parse_expires_in(value: &serde_json::Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn compact_error(body: &str) -> String {
    let compact = body.split_whitespace().collect::<Vec<_>>().join(" ");
    compact.chars().take(500).collect()
}

fn unix_time_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(target_os = "macos")]
fn open_browser(url: &str) -> anyhow::Result<()> {
    let mut command = Command::new("open");
    command.arg(url);
    spawn_browser(command)
}

#[cfg(target_os = "windows")]
fn open_browser(url: &str) -> anyhow::Result<()> {
    let mut command = Command::new("rundll32");
    command.arg("url.dll,FileProtocolHandler").arg(url);
    spawn_browser(command)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_browser(url: &str) -> anyhow::Result<()> {
    let mut command = Command::new("xdg-open");
    command.arg(url);
    spawn_browser(command)
}

fn spawn_browser(mut command: Command) -> anyhow::Result<()> {
    let mut child = command
        .spawn()
        .map_err(|error| anyhow::anyhow!("无法启动系统浏览器: {error}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
