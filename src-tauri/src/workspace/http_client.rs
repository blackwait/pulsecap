//! 工作台请求内核：把前端的 RequestSpec 变成真实 HTTP 请求并采集时序。
//!
//! 与抓包代理（proxy 模块）相互独立：这里是「主动发起」，proxy 是「被动拦截」。
//! 但两者共享 store 里的 HeaderPair / 二进制判定逻辑，导出 HAR 时格式一致。

use crate::store::{prepare_captured_body, HeaderPair};
use crate::workspace::auth::{
    build_aws_sigv4, build_digest_authorization, build_hawk_authorization,
    build_oauth1_authorization, find_digest_challenge, is_stale_challenge, AwsSigV4Credentials,
    DigestCredentials, HawkAlgorithm, HawkCredentials, OAuth1Credentials, OAuth1SignatureMethod,
};
use anyhow::Context as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use bytes::Bytes;
use http_body_util::Full;
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use parking_lot::Mutex;
use reqwest::cookie::CookieStore;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt::Debug;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;

/// 请求体模式，与 Postman 的 body mode 对齐。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum RequestBody {
    #[default]
    None,
    /// raw：JSON / XML / Text / JavaScript / HTML，由 content_type 决定
    Raw { content_type: String, text: String },
    /// application/x-www-form-urlencoded
    UrlEncoded { fields: Vec<FormField> },
    /// multipart/form-data，支持文本字段与文件字段混合
    Multipart { fields: Vec<MultipartField> },
    /// 直接上传单个文件
    Binary {
        path: String,
        content_type: Option<String>,
    },
    /// GraphQL：内部转成 {"query":...,"variables":...}
    GraphQl { query: String, variables: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FormField {
    pub name: String,
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultipartField {
    pub name: String,
    /// text 字段用 value；file 字段用 path
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct QueryParam {
    pub name: String,
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub required: bool,
    /// 由 PCAS 同步维护；手工参数为 None。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_state: Option<SourceFieldState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OAuth2GrantType {
    AuthorizationCode,
    ClientCredentials,
    Password,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OAuth2ClientAuth {
    Basic,
    Body,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceFieldState {
    Synced,
    Added,
    Removed,
}

/// 工作台认证配置。交互式 OAuth 2.0 获取 Token 由独立命令处理。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AuthSpec {
    #[default]
    None,
    Basic {
        username: String,
        password: String,
    },
    Bearer {
        token: String,
    },
    Digest {
        username: String,
        password: String,
    },
    Ntlm {
        username: String,
        password: String,
        #[serde(default)]
        domain: String,
        #[serde(default)]
        workstation: String,
    },
    #[serde(rename = "oauth1")]
    OAuth1 {
        consumer_key: String,
        consumer_secret: String,
        #[serde(default)]
        token: String,
        #[serde(default)]
        token_secret: String,
        signature_method: OAuth1SignatureMethod,
        #[serde(default)]
        realm: String,
        #[serde(default)]
        add_to_query: bool,
    },
    #[serde(rename = "oauth2")]
    OAuth2 {
        grant_type: OAuth2GrantType,
        auth_url: String,
        token_url: String,
        client_id: String,
        #[serde(default)]
        client_secret: String,
        #[serde(default)]
        scope: String,
        #[serde(default)]
        username: String,
        #[serde(default)]
        password: String,
        #[serde(default = "default_true")]
        pkce: bool,
        #[serde(default)]
        callback_port: u16,
        #[serde(default = "default_oauth2_client_auth")]
        client_auth: OAuth2ClientAuth,
        #[serde(default)]
        auth_params: Vec<FormField>,
        #[serde(default)]
        token_params: Vec<FormField>,
        #[serde(default)]
        access_token: String,
        #[serde(default)]
        refresh_token: String,
        #[serde(default = "default_bearer_token_type")]
        token_type: String,
        #[serde(default)]
        expires_at: Option<u64>,
        #[serde(default)]
        add_to_query: bool,
    },
    #[serde(rename = "aws_sig_v4")]
    AwsSigV4 {
        access_key: String,
        secret_key: String,
        region: String,
        service: String,
        #[serde(default)]
        session_token: String,
        #[serde(default)]
        add_to_query: bool,
        #[serde(default = "default_aws_expiry")]
        expires_sec: u32,
    },
    Hawk {
        id: String,
        key: String,
        algorithm: HawkAlgorithm,
        #[serde(default)]
        ext: String,
        #[serde(default)]
        app: String,
        #[serde(default)]
        dlg: String,
        #[serde(default = "default_true")]
        include_payload_hash: bool,
    },
    /// API Key 放 header 或 query
    ApiKey {
        key: String,
        value: String,
        #[serde(default)]
        in_query: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestOptions {
    pub timeout_ms: u64,
    pub follow_redirects: bool,
    pub max_redirects: usize,
    /// 关掉即忽略证书错误，联调自签名服务时需要
    pub verify_ssl: bool,
    /// 形如 http://127.0.0.1:9080，可把请求打进自己的抓包代理形成完整时序
    pub proxy: Option<String>,
    /// 为当前请求额外信任的 CA 证书（PEM 或 DER）。
    #[serde(default)]
    pub ca_cert_path: Option<String>,
    /// mTLS 客户端身份，PEM 文件需同时包含证书链与私钥。
    #[serde(default)]
    pub client_identity_path: Option<String>,
}

impl Default for RequestOptions {
    fn default() -> Self {
        Self {
            timeout_ms: 30_000,
            follow_redirects: true,
            max_redirects: 10,
            verify_ssl: true,
            proxy: None,
            ca_cert_path: None,
            client_identity_path: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestSpec {
    /// 前端生成的本次执行 ID，用于取消
    pub exec_id: String,
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: Vec<HeaderPair>,
    #[serde(default)]
    pub query: Vec<QueryParam>,
    #[serde(default)]
    pub body: RequestBody,
    /// None 表示由集合继承；Some(None) 表示明确禁用认证。
    #[serde(default)]
    pub auth: Option<AuthSpec>,
    #[serde(default)]
    pub options: RequestOptions,
    /// {{var}} 插值表，作用域合并后的最终结果由调用方给出
    #[serde(default)]
    pub vars: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ResponseTimings {
    /// 发出请求到收到响应头
    pub ttfb_ms: f64,
    /// 读完响应体
    pub download_ms: f64,
    pub total_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CookieItem {
    pub name: String,
    pub value: String,
    pub domain: Option<String>,
    pub path: Option<String>,
    pub expires: Option<String>,
    pub http_only: bool,
    pub secure: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResponseResult {
    pub exec_id: String,
    pub status: u16,
    pub status_text: String,
    pub http_version: String,
    /// 实际发出的最终 URL（跟随重定向后）
    pub final_url: String,
    pub headers: Vec<HeaderPair>,
    pub cookies: Vec<CookieItem>,
    pub body_text: Option<String>,
    pub body_b64: Option<String>,
    pub body_size: u64,
    pub timings: ResponseTimings,
    pub remote_ip: Option<String>,
    pub redirects: Vec<String>,
    /// 回显真实发出的请求，便于「实际发送了什么」排查
    pub sent_url: String,
    pub sent_headers: Vec<HeaderPair>,
    pub sent_body_preview: Option<String>,
    #[serde(default)]
    pub tests: Vec<ScriptTestResult>,
    #[serde(default)]
    pub script_logs: Vec<ScriptLog>,
    #[serde(default)]
    pub script_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptTestResult {
    pub name: String,
    pub passed: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptLog {
    pub level: String,
    pub message: String,
}

/// 执行中的请求登记表，支撑取消。
#[derive(Default)]
pub struct ExecRegistry {
    inner: Mutex<HashMap<String, tokio::sync::oneshot::Sender<()>>>,
}

impl ExecRegistry {
    pub fn register(&self, exec_id: &str) -> tokio::sync::oneshot::Receiver<()> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // 同 id 重复注册时显式取消旧请求：静默 Drop 旧 sender 会让旧请求误判为被外部取消
        if let Some(old_tx) = self.inner.lock().insert(exec_id.to_string(), tx) {
            tracing::warn!("exec_id {exec_id} 重复注册，已取消旧请求");
            let _ = old_tx.send(());
        }
        rx
    }

    pub fn finish(&self, exec_id: &str) {
        self.inner.lock().remove(exec_id);
    }

    /// 返回是否确实取消了一个在跑的请求
    pub fn cancel(&self, exec_id: &str) -> bool {
        match self.inner.lock().remove(exec_id) {
            Some(tx) => tx.send(()).is_ok(),
            None => false,
        }
    }

    pub fn cancel_all(&self) -> usize {
        let taken: Vec<_> = self.inner.lock().drain().map(|(_, tx)| tx).collect();
        let n = taken.len();
        for tx in taken {
            let _ = tx.send(());
        }
        n
    }
}

fn default_true() -> bool {
    true
}

fn default_aws_expiry() -> u32 {
    900
}

fn default_oauth2_client_auth() -> OAuth2ClientAuth {
    OAuth2ClientAuth::Basic
}

fn default_bearer_token_type() -> String {
    "Bearer".into()
}

/// 把 `{{name}}` 替换为变量值；未定义的变量原样保留，方便用户看出漏配了什么。
pub fn interpolate(input: &str, vars: &HashMap<String, String>) -> String {
    if !input.contains("{{") {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'{' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            if let Some(rel) = input[i + 2..].find("}}") {
                let raw = &input[i + 2..i + 2 + rel];
                let key = raw.trim();
                match vars.get(key).cloned().or_else(|| dynamic_variable(key)) {
                    Some(v) => out.push_str(&v),
                    None => {
                        out.push_str("{{");
                        out.push_str(raw);
                        out.push_str("}}");
                    }
                }
                i = i + 2 + rel + 2;
                continue;
            }
        }
        // 按字符推进，避免截断多字节 UTF-8
        let ch_len = utf8_len(bytes[i]);
        out.push_str(&input[i..(i + ch_len).min(input.len())]);
        i += ch_len;
    }
    out
}

/// Postman 风格动态变量。每次解析都生成新值，不进入持久化变量表。
pub fn dynamic_variable(name: &str) -> Option<String> {
    let uuid = uuid::Uuid::new_v4();
    let bytes = uuid.as_bytes();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    match name {
        "$randomInt" => {
            Some((u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) % 1001).to_string())
        }
        "$guid" | "$randomUUID" => Some(uuid.to_string()),
        "$timestamp" => Some(now.as_secs().to_string()),
        "$isoTimestamp" => time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .ok(),
        "$randomEmail" => Some(format!(
            "user-{}@example.com",
            &uuid.simple().to_string()[..12]
        )),
        "$randomBoolean" => Some((bytes[0].is_multiple_of(2)).to_string()),
        // 对齐 Postman：8 位字母数字串（从 UUID 字节映射到 base62 字符集）
        "$randomAlphaNumeric" => Some(
            bytes[..8]
                .iter()
                .map(|byte| BASE62_ALPHABET[(*byte % 62) as usize] as char)
                .collect(),
        ),
        _ => None,
    }
}

/// base62 字符集，供 $randomAlphaNumeric 使用。
const BASE62_ALPHABET: &[u8; 62] =
    b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";

fn utf8_len(b: u8) -> usize {
    if b < 0x80 {
        1
    } else if b >> 5 == 0b110 {
        2
    } else if b >> 4 == 0b1110 {
        3
    } else if b >> 3 == 0b11110 {
        4
    } else {
        1
    }
}

fn build_client(
    opts: &RequestOptions,
    jar: Arc<reqwest::cookie::Jar>,
    redirects: Arc<Mutex<Vec<String>>>,
    http1_only: bool,
) -> anyhow::Result<reqwest::Client> {
    let policy = if opts.follow_redirects {
        let max = opts.max_redirects.clamp(1, 100);
        let sink = redirects.clone();
        redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= max {
                return attempt.error("重定向次数超过上限（最大 100 次）");
            }
            // 跨源重定向时 reqwest 会自动剥离 Authorization/Cookie 等敏感头；
            // 这里再显式记录，便于排查跨域跳转
            if let Some(previous) = attempt.previous().last() {
                if !same_origin(previous, attempt.url()) {
                    tracing::debug!("重定向跨源: {} -> {}", previous, attempt.url());
                }
            }
            sink.lock().push(attempt.url().to_string());
            attempt.follow()
        })
    } else {
        redirect::Policy::none()
    };

    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_millis(opts.timeout_ms.clamp(100, 600_000)))
        .redirect(policy)
        .cookie_provider(jar)
        // 由我们自己填 UA，避免暴露 reqwest 版本
        .user_agent("PulseCap/0.2 (Workspace)");

    if !opts.verify_ssl {
        builder = builder.danger_accept_invalid_certs(true);
    }
    if let Some(path) = opts
        .ca_cert_path
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let bytes = read_tls_file(path)?;
        let certificate = reqwest::Certificate::from_pem(&bytes)
            .or_else(|_| reqwest::Certificate::from_der(&bytes))
            .with_context(|| format!("CA 证书格式无效: {path}"))?;
        builder = builder.add_root_certificate(certificate);
    }
    if let Some(path) = opts
        .client_identity_path
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let bytes = read_tls_file(path)?;
        let identity = reqwest::Identity::from_pem(&bytes)
            .with_context(|| format!("客户端身份 PEM 格式无效: {path}"))?;
        builder = builder.identity(identity);
    }
    if http1_only {
        builder = builder.http1_only();
    }

    match opts.proxy.as_deref().map(str::trim) {
        Some(p) if !p.is_empty() => {
            builder = builder.proxy(reqwest::Proxy::all(p)?);
        }
        _ => {
            // 明确不继承系统代理，否则开着系统代理时会形成自我回环
            builder = builder.no_proxy();
        }
    }

    Ok(builder.build()?)
}

fn read_tls_file(path: &str) -> anyhow::Result<Vec<u8>> {
    let metadata = std::fs::metadata(path).with_context(|| format!("无法读取证书文件: {path}"))?;
    anyhow::ensure!(metadata.is_file(), "证书路径不是文件: {path}");
    anyhow::ensure!(metadata.len() <= 5 * 1024 * 1024, "证书文件不能超过 5 MB");
    std::fs::read(path).with_context(|| format!("无法读取证书文件: {path}"))
}

trait NtlmIo: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T> NtlmIo for T where T: AsyncRead + AsyncWrite + Unpin + Send {}

struct BoxNtlmIo(Box<dyn NtlmIo>);

struct AbortConnection(tokio::task::JoinHandle<()>);

impl Drop for AbortConnection {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl AsyncRead for BoxNtlmIo {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut *self.0).poll_read(cx, buf)
    }
}

impl AsyncWrite for BoxNtlmIo {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize, std::io::Error>> {
        Pin::new(&mut *self.0).poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Result<(), std::io::Error>> {
        Pin::new(&mut *self.0).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Result<(), std::io::Error>> {
        Pin::new(&mut *self.0).poll_shutdown(cx)
    }
}

#[derive(Debug)]
struct AcceptAnyServerCertificate;

impl rustls::client::danger::ServerCertVerifier for AcceptAnyServerCertificate {
    fn verify_server_cert(
        &self,
        _end_entity: &rustls_pki_types::CertificateDer<'_>,
        _intermediates: &[rustls_pki_types::CertificateDer<'_>],
        _server_name: &rustls_pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls_pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &rustls_pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &rustls_pki_types::CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        vec![
            rustls::SignatureScheme::RSA_PKCS1_SHA1,
            rustls::SignatureScheme::ECDSA_SHA1_Legacy,
            rustls::SignatureScheme::RSA_PKCS1_SHA256,
            rustls::SignatureScheme::ECDSA_NISTP256_SHA256,
            rustls::SignatureScheme::RSA_PKCS1_SHA384,
            rustls::SignatureScheme::ECDSA_NISTP384_SHA384,
            rustls::SignatureScheme::RSA_PKCS1_SHA512,
            rustls::SignatureScheme::ECDSA_NISTP521_SHA512,
            rustls::SignatureScheme::RSA_PSS_SHA256,
            rustls::SignatureScheme::RSA_PSS_SHA384,
            rustls::SignatureScheme::RSA_PSS_SHA512,
            rustls::SignatureScheme::ED25519,
            rustls::SignatureScheme::ED448,
        ]
    }
}

fn ntlm_tls_config(
    opts: &RequestOptions,
    include_client_identity: bool,
) -> anyhow::Result<Arc<rustls::ClientConfig>> {
    let mut root_store = rustls::RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if let Some(path) = opts
        .ca_cert_path
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let bytes = read_tls_file(path)?;
        let mut reader = std::io::Cursor::new(bytes.as_slice());
        let mut certificates = rustls_pemfile::certs(&mut reader)
            .collect::<Result<Vec<_>, _>>()
            .with_context(|| format!("CA 证书格式无效: {path}"))?;
        if certificates.is_empty() {
            certificates.push(rustls_pki_types::CertificateDer::from(bytes));
        }
        for certificate in certificates {
            root_store
                .add(certificate)
                .with_context(|| format!("CA 证书无法加入信任库: {path}"))?;
        }
    }
    let builder = if opts.verify_ssl {
        rustls::ClientConfig::builder().with_root_certificates(root_store)
    } else {
        rustls::ClientConfig::builder()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AcceptAnyServerCertificate))
    };
    let mut config = if include_client_identity {
        if let Some(path) = opts
            .client_identity_path
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let bytes = read_tls_file(path)?;
            let mut cert_reader = std::io::Cursor::new(bytes.as_slice());
            let certificates = rustls_pemfile::certs(&mut cert_reader)
                .collect::<Result<Vec<_>, _>>()
                .with_context(|| format!("客户端证书格式无效: {path}"))?;
            anyhow::ensure!(!certificates.is_empty(), "客户端身份缺少证书: {path}");
            let mut key_reader = std::io::Cursor::new(bytes.as_slice());
            let key = rustls_pemfile::private_key(&mut key_reader)
                .with_context(|| format!("客户端私钥格式无效: {path}"))?
                .ok_or_else(|| anyhow::anyhow!("客户端身份缺少私钥: {path}"))?;
            builder
                .with_client_auth_cert(certificates, key)
                .with_context(|| format!("客户端证书与私钥不匹配: {path}"))?
        } else {
            builder.with_no_client_auth()
        }
    } else {
        builder.with_no_client_auth()
    };
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

async fn ntlm_tls_connect(
    io: BoxNtlmIo,
    host: &str,
    opts: &RequestOptions,
    include_client_identity: bool,
) -> anyhow::Result<BoxNtlmIo> {
    let server_name = rustls_pki_types::ServerName::try_from(host.to_string())
        .map_err(|error| anyhow::anyhow!("TLS SNI 无效: {error}"))?;
    let connector =
        tokio_rustls::TlsConnector::from(ntlm_tls_config(opts, include_client_identity)?);
    Ok(BoxNtlmIo(Box::new(
        connector.connect(server_name, io).await?,
    )))
}

fn url_authority(url: &url::Url) -> anyhow::Result<String> {
    let host = url
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("URL 缺少主机名"))?;
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    let port = url
        .port_or_known_default()
        .ok_or_else(|| anyhow::anyhow!("URL 缺少端口"))?;
    let default_port = match url.scheme() {
        "http" => 80,
        "https" => 443,
        scheme => anyhow::bail!("NTLM 不支持 URL scheme: {scheme}"),
    };
    Ok(if port == default_port {
        host
    } else {
        format!("{host}:{port}")
    })
}

fn proxy_tunnel_authority(url: &url::Url) -> anyhow::Result<String> {
    let host = url
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("URL 缺少主机名"))?;
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    let port = url
        .port_or_known_default()
        .ok_or_else(|| anyhow::anyhow!("URL 缺少端口"))?;
    Ok(format!("{host}:{port}"))
}

fn proxy_authorization(proxy: &url::Url) -> Option<HeaderValue> {
    if proxy.username().is_empty() {
        return None;
    }
    let raw = format!(
        "{}:{}",
        proxy.username(),
        proxy.password().unwrap_or_default()
    );
    HeaderValue::from_str(&format!("Basic {}", BASE64.encode(raw))).ok()
}

async fn connect_tcp(url: &url::Url) -> anyhow::Result<(BoxNtlmIo, String)> {
    let host = url
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("连接地址缺少主机名"))?;
    let port = url
        .port_or_known_default()
        .ok_or_else(|| anyhow::anyhow!("连接地址缺少端口"))?;
    let stream = TcpStream::connect((host, port)).await?;
    let remote_ip = stream.peer_addr().map(|address| address.to_string()).ok();
    let _ = stream.set_nodelay(true);
    Ok((BoxNtlmIo(Box::new(stream)), remote_ip.unwrap_or_default()))
}

async fn establish_proxy_tunnel(
    io: &mut BoxNtlmIo,
    authority: &str,
    authorization: Option<&HeaderValue>,
) -> anyhow::Result<()> {
    let mut request = format!(
        "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\nProxy-Connection: keep-alive\r\n"
    );
    if let Some(value) = authorization.and_then(|value| value.to_str().ok()) {
        request.push_str(&format!("Proxy-Authorization: {value}\r\n"));
    }
    request.push_str("\r\n");
    io.write_all(request.as_bytes()).await?;
    io.flush().await?;

    let mut response = Vec::with_capacity(1024);
    let mut chunk = [0_u8; 1024];
    while !response.windows(4).any(|window| window == b"\r\n\r\n") {
        if response.len() >= 32 * 1024 {
            anyhow::bail!("代理 CONNECT 响应头超过 32 KiB");
        }
        let size = io.read(&mut chunk).await?;
        if size == 0 {
            anyhow::bail!("代理在 CONNECT 完成前关闭连接");
        }
        response.extend_from_slice(&chunk[..size]);
    }
    let line = std::str::from_utf8(&response)?
        .lines()
        .next()
        .ok_or_else(|| anyhow::anyhow!("代理 CONNECT 响应为空"))?;
    let status = line
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| anyhow::anyhow!("代理 CONNECT 状态行无效"))?;
    if !(200..300).contains(&status) {
        anyhow::bail!("代理 CONNECT 返回 {status}");
    }
    Ok(())
}

async fn open_ntlm_connection(
    target: &url::Url,
    opts: &RequestOptions,
) -> anyhow::Result<(BoxNtlmIo, String)> {
    let Some(proxy) = opts
        .proxy
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        let (mut io, remote_ip) = connect_tcp(target).await?;
        if target.scheme() == "https" {
            io = ntlm_tls_connect(
                io,
                target
                    .host_str()
                    .ok_or_else(|| anyhow::anyhow!("URL 缺少主机名"))?,
                opts,
                true,
            )
            .await?;
        }
        return Ok((io, remote_ip));
    };

    let proxy = url::Url::parse(proxy).map_err(|error| anyhow::anyhow!("代理地址无效: {error}"))?;
    if !matches!(proxy.scheme(), "http" | "https") {
        anyhow::bail!("NTLM 仅支持 HTTP/HTTPS 代理");
    }
    let authorization = proxy_authorization(&proxy);
    let (mut io, remote_ip) = connect_tcp(&proxy).await?;
    if proxy.scheme() == "https" {
        io = ntlm_tls_connect(
            io,
            proxy
                .host_str()
                .ok_or_else(|| anyhow::anyhow!("代理地址缺少主机名"))?,
            opts,
            false,
        )
        .await?;
    }
    // NTLM 绑定服务端连接；即使目标是 HTTP 也走 CONNECT，避免代理为两次请求切换上游连接。
    let authority = proxy_tunnel_authority(target)?;
    establish_proxy_tunnel(&mut io, &authority, authorization.as_ref()).await?;
    if target.scheme() == "https" {
        io = ntlm_tls_connect(
            io,
            target
                .host_str()
                .ok_or_else(|| anyhow::anyhow!("URL 缺少主机名"))?,
            opts,
            true,
        )
        .await?;
    }
    Ok((io, remote_ip))
}

fn request_target(url: &url::Url) -> anyhow::Result<http::Uri> {
    let target = match url.query() {
        Some(query) => format!("{}?{query}", url.path()),
        None => url.path().to_string(),
    };
    target
        .parse()
        .map_err(|error| anyhow::anyhow!("请求 URI 无效: {error}"))
}

fn has_connection_close(headers: &HeaderMap) -> bool {
    headers
        .get_all(reqwest::header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|value| value.trim().eq_ignore_ascii_case("close"))
}

async fn send_ntlm_request(
    sender: &mut http1::SendRequest<Full<Bytes>>,
    method: &reqwest::Method,
    uri: &http::Uri,
    headers: &HeaderMap,
    body: Option<&Bytes>,
) -> anyhow::Result<hyper::Response<hyper::body::Incoming>> {
    let mut request = hyper::Request::builder()
        .method(method.clone())
        .uri(uri.clone())
        .body(Full::new(body.cloned().unwrap_or_default()))?;
    *request.headers_mut() = headers.clone();
    sender
        .send_request(request)
        .await
        .map_err(|error| anyhow::anyhow!("NTLM 请求发送失败: {error}"))
}

fn store_response_cookies(jar: &reqwest::cookie::Jar, headers: &HeaderMap, url: &url::Url) {
    let mut values = headers.get_all(reqwest::header::SET_COOKIE).iter();
    jar.set_cookies(&mut values, url);
}

#[allow(clippy::too_many_arguments)]
async fn execute_ntlm_bound(
    exec_id: String,
    method: reqwest::Method,
    url: url::Url,
    headers: HeaderMap,
    body: Option<Bytes>,
    body_preview: Option<String>,
    opts: &RequestOptions,
    jar: Arc<reqwest::cookie::Jar>,
    username: String,
    password: String,
    domain: String,
    workstation: String,
    cancel_rx: &mut tokio::sync::oneshot::Receiver<()>,
) -> anyhow::Result<ResponseResult> {
    let timeout = Duration::from_millis(opts.timeout_ms.clamp(100, 600_000));
    let request = execute_ntlm_bound_inner(
        exec_id,
        method,
        url,
        headers,
        body,
        body_preview,
        opts,
        jar,
        username,
        password,
        domain,
        workstation,
    );
    tokio::select! {
        biased;
        _ = cancel_rx => anyhow::bail!("已取消"),
        result = tokio::time::timeout(timeout, request) => match result {
            Ok(result) => result,
            Err(_) => anyhow::bail!("请求超时: NTLM 认证流程超过 {} ms", opts.timeout_ms),
        },
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_ntlm_bound_inner(
    exec_id: String,
    method: reqwest::Method,
    url: url::Url,
    mut headers: HeaderMap,
    body: Option<Bytes>,
    body_preview: Option<String>,
    opts: &RequestOptions,
    jar: Arc<reqwest::cookie::Jar>,
    username: String,
    password: String,
    domain: String,
    workstation: String,
) -> anyhow::Result<ResponseResult> {
    if !matches!(url.scheme(), "http" | "https") {
        anyhow::bail!("NTLM 仅支持 HTTP/HTTPS URL");
    }
    if has_connection_close(&headers) {
        anyhow::bail!("NTLM 认证不能使用 Connection: close");
    }

    let started = Instant::now();
    let (io, remote_ip) = open_ntlm_connection(&url, opts).await?;
    let uri = request_target(&url)?;
    let authority = url_authority(&url)?;
    if !headers.contains_key(reqwest::header::HOST) {
        headers.insert(reqwest::header::HOST, HeaderValue::from_str(&authority)?);
    }
    if !headers.contains_key(reqwest::header::USER_AGENT) {
        headers.insert(
            reqwest::header::USER_AGENT,
            HeaderValue::from_static("PulseCap/0.2 (Workspace)"),
        );
    }
    let auto_cookie = !headers.contains_key(reqwest::header::COOKIE);
    if auto_cookie {
        if let Some(value) = jar.cookies(&url) {
            headers.insert(reqwest::header::COOKIE, value);
        }
    }
    let ntlm = ntlmssp::Ntlm::new();
    let type1 = format!("NTLM {}", BASE64.encode(ntlm.negotiate()));
    headers.insert(
        reqwest::header::AUTHORIZATION,
        HeaderValue::from_str(&type1)?,
    );

    // 两阶段认证共用唯一 SendRequest，底层 IO 不进入任何连接池。
    let io = TokioIo::new(io);
    let (mut sender, connection) = http1::handshake(io)
        .await
        .map_err(|error| anyhow::anyhow!("NTLM HTTP/1.1 握手失败: {error}"))?;
    let _connection_task = AbortConnection(tokio::spawn(async move {
        if let Err(error) = connection.await {
            tracing::debug!("NTLM 独占连接结束: {error}");
        }
    }));

    let outcome = async {
        let first = send_ntlm_request(&mut sender, &method, &uri, &headers, body.as_ref()).await?;
        let (response, sent_headers) = if first.status() == reqwest::StatusCode::UNAUTHORIZED {
            if has_connection_close(first.headers()) {
                anyhow::bail!("服务端在 NTLM Type 2 响应中关闭了连接");
            }
            let challenge = find_ntlm_challenge(first.headers())
                .ok_or_else(|| anyhow::anyhow!("服务端未返回 NTLM Type 2 challenge"))?
                .to_string();
            let challenge = BASE64.decode(challenge).map_err(|error| {
                anyhow::anyhow!("NTLM Type 2 challenge 不是合法 Base64: {error}")
            })?;
            let workstation = if workstation.trim().is_empty() {
                "PULSECAP"
            } else {
                workstation.trim()
            };
            let (authenticate, _) = ntlm
                .authenticate(
                    &challenge,
                    domain.trim(),
                    username.trim(),
                    &password,
                    workstation,
                )
                .map_err(|error| anyhow::anyhow!("NTLM challenge 处理失败: {error}"))?;
            store_response_cookies(&jar, first.headers(), &url);
            read_hyper_body_limited(first.into_body())
                .await
                .map_err(|error| anyhow::anyhow!("读取 NTLM challenge 响应失败: {error}"))?;
            if auto_cookie {
                headers.remove(reqwest::header::COOKIE);
                if let Some(value) = jar.cookies(&url) {
                    headers.insert(reqwest::header::COOKIE, value);
                }
            }

            let type3 = format!("NTLM {}", BASE64.encode(authenticate));
            headers.insert(
                reqwest::header::AUTHORIZATION,
                HeaderValue::from_str(&type3)?,
            );
            let sent_headers = collect_headers(&headers);
            let response =
                send_ntlm_request(&mut sender, &method, &uri, &headers, body.as_ref()).await?;
            (response, sent_headers)
        } else {
            let sent_headers = collect_headers(&headers);
            (first, sent_headers)
        };

        let ttfb = started.elapsed();
        let status = response.status();
        let http_version = version_label(response.version());
        let response_headers = response.headers().clone();
        store_response_cookies(&jar, &response_headers, &url);
        let cookies = parse_set_cookie(&response_headers);
        let bytes = read_hyper_body_limited(response.into_body()).await?;
        let total = started.elapsed();
        let res_headers = collect_headers(&response_headers);
        let (body_text, body_b64) = prepare_captured_body(&res_headers, &bytes);

        Ok(ResponseResult {
            exec_id,
            status: status.as_u16(),
            status_text: status.canonical_reason().unwrap_or_default().to_string(),
            http_version,
            final_url: url.to_string(),
            headers: res_headers,
            cookies,
            body_text,
            body_b64,
            body_size: bytes.len() as u64,
            timings: ResponseTimings {
                ttfb_ms: ttfb.as_secs_f64() * 1000.0,
                download_ms: total.saturating_sub(ttfb).as_secs_f64() * 1000.0,
                total_ms: total.as_secs_f64() * 1000.0,
            },
            remote_ip: (!remote_ip.is_empty()).then_some(remote_ip),
            redirects: Vec::new(),
            sent_url: url.to_string(),
            sent_headers,
            sent_body_preview: body_preview,
            tests: Vec::new(),
            script_logs: Vec::new(),
            script_error: None,
        })
    }
    .await;
    outcome
}

fn parse_set_cookie(headers: &HeaderMap) -> Vec<CookieItem> {
    let mut out = Vec::new();
    for raw in headers.get_all(reqwest::header::SET_COOKIE).iter() {
        let Ok(text) = raw.to_str() else { continue };
        let mut parts = text.split(';');
        let Some(first) = parts.next() else { continue };
        let (name, value) = match first.split_once('=') {
            Some((n, v)) => (n.trim().to_string(), v.trim().to_string()),
            None => (first.trim().to_string(), String::new()),
        };
        let mut item = CookieItem {
            name,
            value,
            domain: None,
            path: None,
            expires: None,
            http_only: false,
            secure: false,
        };
        for attr in parts {
            let attr = attr.trim();
            let (k, v) = match attr.split_once('=') {
                Some((k, v)) => (k.trim().to_ascii_lowercase(), v.trim().to_string()),
                None => (attr.to_ascii_lowercase(), String::new()),
            };
            match k.as_str() {
                "domain" => item.domain = Some(v),
                "path" => item.path = Some(v),
                "expires" => item.expires = Some(v),
                "max-age" => {
                    if item.expires.is_none() {
                        item.expires = Some(format!("max-age={v}"));
                    }
                }
                "httponly" => item.http_only = true,
                "secure" => item.secure = true,
                _ => {}
            }
        }
        out.push(item);
    }
    out
}

fn collect_headers(headers: &HeaderMap) -> Vec<HeaderPair> {
    headers
        .iter()
        .map(|(k, v)| HeaderPair {
            name: k.as_str().to_string(),
            value: v.to_str().unwrap_or("<非 UTF-8>").to_string(),
            ..Default::default()
        })
        .collect()
}

fn normalize_request_header_name(name: &str) -> &str {
    let name = name.trim();
    name.strip_suffix(';').unwrap_or(name).trim()
}

fn version_label(v: reqwest::Version) -> String {
    match v {
        reqwest::Version::HTTP_09 => "HTTP/0.9",
        reqwest::Version::HTTP_10 => "HTTP/1.0",
        reqwest::Version::HTTP_11 => "HTTP/1.1",
        reqwest::Version::HTTP_2 => "HTTP/2",
        reqwest::Version::HTTP_3 => "HTTP/3",
        _ => "HTTP",
    }
    .to_string()
}

/// 执行一次请求。取消由 `cancel_rx` 触发，超时由 client 自身控制。
pub async fn execute(
    spec: RequestSpec,
    jar: Arc<reqwest::cookie::Jar>,
    mut cancel_rx: tokio::sync::oneshot::Receiver<()>,
) -> anyhow::Result<ResponseResult> {
    let vars = &spec.vars;
    let redirects = Arc::new(Mutex::new(Vec::<String>::new()));
    let mut client_options = spec.options.clone();
    if matches!(
        spec.auth.as_ref(),
        Some(
            AuthSpec::OAuth1 { .. }
                | AuthSpec::AwsSigV4 { .. }
                | AuthSpec::Hawk { .. }
                | AuthSpec::Ntlm { .. }
        )
    ) {
        // 请求签名绑定 method 与 URL，自动重定向会使签名失效或被错误转发。
        client_options.follow_redirects = false;
    }
    let is_ntlm = matches!(spec.auth.as_ref(), Some(AuthSpec::Ntlm { .. }));
    let client = build_client(&client_options, jar.clone(), redirects.clone(), is_ntlm)?;

    // URL：先插值，再挂上启用的 query 参数
    let raw_url = interpolate(spec.url.trim(), vars);
    if raw_url.is_empty() {
        anyhow::bail!("URL 为空");
    }
    let mut url = url::Url::parse(&raw_url)
        .or_else(|_| url::Url::parse(&format!("http://{raw_url}")))
        .map_err(|e| anyhow::anyhow!("URL 无法解析: {e}"))?;
    {
        let mut qp = url.query_pairs_mut();
        for p in spec
            .query
            .iter()
            .filter(|p| p.enabled && !p.name.is_empty())
        {
            qp.append_pair(&interpolate(&p.name, vars), &interpolate(&p.value, vars));
        }
    }
    if url.query() == Some("") {
        url.set_query(None);
    }

    let method = reqwest::Method::from_bytes(spec.method.trim().to_ascii_uppercase().as_bytes())
        .map_err(|_| anyhow::anyhow!("不支持的方法: {}", spec.method))?;

    let mut req = client.request(method.clone(), url.clone());

    // 请求头
    let mut header_map = HeaderMap::new();
    for h in &spec.headers {
        if h.name.trim().is_empty() {
            continue;
        }
        let raw_name = interpolate(&h.name, vars);
        // 兼容早期 cURL 导入保存的无值 Header（例如 "track_seed;"）。
        let name = normalize_request_header_name(&raw_name);
        let value = interpolate(&h.value, vars);
        match (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(&value),
        ) {
            (Ok(n), Ok(v)) => {
                header_map.append(n, v);
            }
            _ => anyhow::bail!("非法请求头: {name}"),
        }
    }

    // 认证：显式配置优先，不覆盖用户手写的同名头
    match spec.auth.as_ref().unwrap_or(&AuthSpec::None) {
        AuthSpec::None => {}
        AuthSpec::Basic { username, password } => {
            let raw = format!(
                "{}:{}",
                interpolate(username, vars),
                interpolate(password, vars)
            );
            let v = format!("Basic {}", BASE64.encode(raw));
            if !header_map.contains_key(reqwest::header::AUTHORIZATION) {
                header_map.insert(reqwest::header::AUTHORIZATION, HeaderValue::from_str(&v)?);
            }
        }
        AuthSpec::Bearer { token } => {
            let v = format!("Bearer {}", interpolate(token, vars));
            if !header_map.contains_key(reqwest::header::AUTHORIZATION) {
                header_map.insert(reqwest::header::AUTHORIZATION, HeaderValue::from_str(&v)?);
            }
        }
        AuthSpec::Digest { .. } => {
            // Digest 需要先取得服务端 challenge，首次请求不预先写 Authorization。
        }
        AuthSpec::Ntlm { .. } => {}
        AuthSpec::OAuth1 { .. } => {}
        AuthSpec::OAuth2 {
            access_token,
            token_type,
            add_to_query,
            expires_at,
            ..
        } => {
            let token = interpolate(access_token, vars).trim().to_string();
            if token.is_empty() {
                anyhow::bail!("OAuth 2.0 尚未获取 Access Token");
            }
            if expires_at.is_some_and(|expires| expires <= unix_time_secs()) {
                anyhow::bail!("OAuth 2.0 Access Token 已过期，请刷新或重新获取");
            }
            if *add_to_query {
                if url.query_pairs().any(|(key, _)| key == "access_token") {
                    anyhow::bail!("请求 URL 已包含 access_token，不能重复添加 OAuth 2.0 Token");
                }
                url.query_pairs_mut().append_pair("access_token", &token);
                req = client.request(method.clone(), url.clone());
            } else if !header_map.contains_key(reqwest::header::AUTHORIZATION) {
                let scheme = interpolate(token_type, vars);
                let scheme = if scheme.trim().is_empty() {
                    "Bearer"
                } else {
                    scheme.trim()
                };
                let value = HeaderValue::from_str(&format!("{scheme} {token}"))?;
                header_map.insert(reqwest::header::AUTHORIZATION, value);
            }
        }
        AuthSpec::AwsSigV4 { .. } => {}
        AuthSpec::Hawk { .. } => {}
        AuthSpec::ApiKey {
            key,
            value,
            in_query,
        } => {
            let k = interpolate(key, vars);
            let v = interpolate(value, vars);
            if *in_query {
                url.query_pairs_mut().append_pair(&k, &v);
                req = client.request(
                    reqwest::Method::from_bytes(
                        spec.method.trim().to_ascii_uppercase().as_bytes(),
                    )?,
                    url.clone(),
                );
            } else {
                let name = HeaderName::from_bytes(k.as_bytes())
                    .map_err(|error| anyhow::anyhow!("API Key 请求头名称无效: {error}"))?;
                let value = HeaderValue::from_str(&v)
                    .map_err(|_| anyhow::anyhow!("API Key 请求头值包含非法字符"))?;
                header_map.insert(name, value);
            }
        }
    }

    // 请求体统一物化为字节，保证 Digest challenge 后可以原样重放。
    let (body_bytes, body_preview) = match &spec.body {
        RequestBody::None => (None, None),
        RequestBody::Raw { content_type, text } => {
            let text = interpolate(text, vars);
            if !header_map.contains_key(reqwest::header::CONTENT_TYPE) && !content_type.is_empty() {
                header_map.insert(
                    reqwest::header::CONTENT_TYPE,
                    HeaderValue::from_str(content_type)?,
                );
            }
            let preview = truncate_preview(&text);
            (Some(Bytes::from(text)), Some(preview))
        }
        RequestBody::UrlEncoded { fields } => {
            let mut ser = url::form_urlencoded::Serializer::new(String::new());
            for f in fields.iter().filter(|f| f.enabled && !f.name.is_empty()) {
                ser.append_pair(&interpolate(&f.name, vars), &interpolate(&f.value, vars));
            }
            let encoded = ser.finish();
            let preview = truncate_preview(&encoded);
            if !header_map.contains_key(reqwest::header::CONTENT_TYPE) {
                header_map.insert(
                    reqwest::header::CONTENT_TYPE,
                    HeaderValue::from_static("application/x-www-form-urlencoded"),
                );
            }
            (Some(Bytes::from(encoded)), Some(preview))
        }
        RequestBody::Multipart { fields } => {
            let (bytes, boundary, preview) =
                build_multipart_body(fields, vars, &mut cancel_rx).await?;
            header_map.remove(reqwest::header::CONTENT_TYPE);
            header_map.insert(
                reqwest::header::CONTENT_TYPE,
                HeaderValue::from_str(&format!("multipart/form-data; boundary={boundary}"))?,
            );
            (Some(bytes), Some(preview))
        }
        RequestBody::Binary { path, content_type } => {
            let path = interpolate(path, vars);
            let bytes = read_request_file(&path, &mut cancel_rx).await?;
            let preview = format!("<binary {} bytes> {}", bytes.len(), path);
            if !header_map.contains_key(reqwest::header::CONTENT_TYPE) {
                let ct = content_type
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("application/octet-stream");
                header_map.insert(reqwest::header::CONTENT_TYPE, HeaderValue::from_str(ct)?);
            }
            (Some(Bytes::from(bytes)), Some(preview))
        }
        RequestBody::GraphQl { query, variables } => {
            let vars_json: serde_json::Value = {
                let t = interpolate(variables, vars);
                if t.trim().is_empty() {
                    serde_json::json!({})
                } else {
                    serde_json::from_str(&t)
                        .map_err(|e| anyhow::anyhow!("GraphQL variables 不是合法 JSON: {e}"))?
                }
            };
            let payload = serde_json::json!({
                "query": interpolate(query, vars),
                "variables": vars_json,
            });
            let text = serde_json::to_string(&payload)?;
            let preview = truncate_preview(&text);
            if !header_map.contains_key(reqwest::header::CONTENT_TYPE) {
                header_map.insert(
                    reqwest::header::CONTENT_TYPE,
                    HeaderValue::from_static("application/json"),
                );
            }
            (Some(Bytes::from(text)), Some(preview))
        }
    };

    if let Some(AuthSpec::OAuth1 {
        consumer_key,
        consumer_secret,
        token,
        token_secret,
        signature_method,
        realm,
        add_to_query,
    }) = spec.auth.as_ref()
    {
        if !header_map.contains_key(reqwest::header::AUTHORIZATION) {
            if header_map.contains_key(reqwest::header::HOST) {
                anyhow::bail!("OAuth 1.0 使用 URL 生成签名，不能同时手写 Host 请求头");
            }
            let is_form = header_map
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.split(';').next())
                .is_some_and(|mime| {
                    mime.trim()
                        .eq_ignore_ascii_case("application/x-www-form-urlencoded")
                });
            let form_params = if is_form {
                body_bytes
                    .as_deref()
                    .map(|body| {
                        url::form_urlencoded::parse(body)
                            .map(|(key, value)| (key.into_owned(), value.into_owned()))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let output = build_oauth1_authorization(
                method.as_str(),
                &url,
                &form_params,
                OAuth1Credentials {
                    consumer_key: &interpolate(consumer_key, vars),
                    consumer_secret: &interpolate(consumer_secret, vars),
                    token: &interpolate(token, vars),
                    token_secret: &interpolate(token_secret, vars),
                    signature_method: *signature_method,
                    realm: &interpolate(realm, vars),
                },
            )?;
            if *add_to_query {
                let query = match url.query() {
                    Some(existing) if !existing.is_empty() => {
                        format!("{existing}&{}", output.query)
                    }
                    _ => output.query,
                };
                url.set_query(Some(&query));
                req = client.request(method.clone(), url.clone());
            } else {
                header_map.insert(
                    reqwest::header::AUTHORIZATION,
                    HeaderValue::from_str(&output.authorization)?,
                );
            }
        }
    }

    if let Some(AuthSpec::AwsSigV4 {
        access_key,
        secret_key,
        region,
        service,
        session_token,
        add_to_query,
        expires_sec,
    }) = spec.auth.as_ref()
    {
        if !header_map.contains_key(reqwest::header::AUTHORIZATION) {
            if header_map.contains_key(reqwest::header::HOST) {
                anyhow::bail!("AWS SigV4 使用 URL 生成 Host，不能同时手写 Host 请求头");
            }
            for name in ["x-amz-date", "x-amz-content-sha256", "x-amz-security-token"] {
                header_map.remove(name);
            }
            let session_token = interpolate(session_token, vars).trim().to_string();
            let signed_headers = aws_signed_user_headers(&header_map)?;
            let output = build_aws_sigv4(
                method.as_str(),
                &url,
                body_bytes.as_deref().unwrap_or_default(),
                &signed_headers,
                AwsSigV4Credentials {
                    access_key: &interpolate(access_key, vars),
                    secret_key: &interpolate(secret_key, vars),
                    region: &interpolate(region, vars),
                    service: &interpolate(service, vars),
                    session_token: &session_token,
                },
                *add_to_query,
                *expires_sec,
            )?;
            if let Some(query) = output.query {
                url.set_query(Some(&query));
                req = client.request(method.clone(), url.clone());
            } else if let Some(authorization) = output.authorization {
                header_map.insert(
                    reqwest::header::AUTHORIZATION,
                    HeaderValue::from_str(&authorization)?,
                );
                header_map.insert(
                    HeaderName::from_static("x-amz-date"),
                    HeaderValue::from_str(&output.amz_date)?,
                );
                header_map.insert(
                    HeaderName::from_static("x-amz-content-sha256"),
                    HeaderValue::from_str(&output.payload_hash)?,
                );
                if !session_token.is_empty() {
                    header_map.insert(
                        HeaderName::from_static("x-amz-security-token"),
                        HeaderValue::from_str(&session_token)?,
                    );
                }
            }
        }
    }

    if let Some(AuthSpec::Hawk {
        id,
        key,
        algorithm,
        ext,
        app,
        dlg,
        include_payload_hash,
    }) = spec.auth.as_ref()
    {
        if !header_map.contains_key(reqwest::header::AUTHORIZATION) {
            if header_map.contains_key(reqwest::header::HOST) {
                anyhow::bail!("Hawk 使用 URL 生成 MAC，不能同时手写 Host 请求头");
            }
            let content_type = header_map
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok());
            let authorization = build_hawk_authorization(
                method.as_str(),
                &url,
                body_bytes.as_deref().unwrap_or_default(),
                content_type,
                HawkCredentials {
                    id: &interpolate(id, vars),
                    key: &interpolate(key, vars),
                    algorithm: *algorithm,
                    ext: &interpolate(ext, vars),
                    app: &interpolate(app, vars),
                    dlg: &interpolate(dlg, vars),
                    include_payload_hash: *include_payload_hash,
                },
            )?;
            header_map.insert(
                reqwest::header::AUTHORIZATION,
                HeaderValue::from_str(&authorization)?,
            );
        }
    }
    if let Some(AuthSpec::Ntlm {
        username,
        password,
        domain,
        workstation,
    }) = spec.auth.as_ref()
    {
        if !header_map.contains_key(reqwest::header::AUTHORIZATION) {
            return execute_ntlm_bound(
                spec.exec_id.clone(),
                method.clone(),
                url.clone(),
                header_map,
                body_bytes,
                body_preview,
                &spec.options,
                jar,
                interpolate(username, vars),
                interpolate(password, vars),
                interpolate(domain, vars),
                interpolate(workstation, vars),
                &mut cancel_rx,
            )
            .await;
        }
    }
    if let Some(bytes) = body_bytes.as_ref() {
        req = req.body(bytes.clone());
    }

    let has_authorization = header_map.contains_key(reqwest::header::AUTHORIZATION);
    let mut sent_headers = collect_headers(&header_map);
    req = req.headers(header_map);

    let digest_template =
        if matches!(spec.auth.as_ref(), Some(AuthSpec::Digest { .. })) && !has_authorization {
            Some(
                req.try_clone()
                    .ok_or_else(|| anyhow::anyhow!("Digest 认证无法重放当前请求"))?,
            )
        } else {
            None
        };
    let started = Instant::now();
    let mut response = tokio::select! {
        biased;
        _ = &mut cancel_rx => anyhow::bail!("已取消"),
        r = req.send() => r.map_err(|e| anyhow::anyhow!(describe_send_error(&e)))?,
    };
    let mut ttfb = started.elapsed();
    let mut sent_url = url.to_string();

    if let (Some(template), Some(AuthSpec::Digest { username, password })) =
        (digest_template.as_ref(), spec.auth.as_ref())
    {
        let username = interpolate(username, vars);
        let password = interpolate(password, vars);
        for attempt in 0..2 {
            if response.status() != reqwest::StatusCode::UNAUTHORIZED {
                break;
            }
            let Some(challenge) = find_digest_challenge(response.headers()) else {
                break;
            };
            if attempt > 0 && !is_stale_challenge(&challenge) {
                break;
            }

            let target_url = response.url().clone();
            // Digest 凭据只允许用于最初的 Origin；跨域 challenge 不自动响应。
            if !same_origin(&url, &target_url) {
                break;
            }
            // reqwest 对 301/302/303 可能把写请求改为 GET。原模板无法可靠还原
            // 最终有效方法和正文，因此仅对重定向后的 GET/HEAD 自动重放。
            if target_url != url
                && method != reqwest::Method::GET
                && method != reqwest::Method::HEAD
            {
                break;
            }
            let uri = match target_url.query() {
                Some(query) => format!("{}?{query}", target_url.path()),
                None => target_url.path().to_string(),
            };
            let authorization = build_digest_authorization(
                &challenge,
                DigestCredentials {
                    username: &username,
                    password: &password,
                    method: method.as_str(),
                    uri: &uri,
                    entity_body: body_bytes.as_deref().unwrap_or_default(),
                },
            )?;
            let mut retry = template
                .try_clone()
                .ok_or_else(|| anyhow::anyhow!("Digest 认证无法重放当前请求"))?
                .build()?;
            *retry.url_mut() = target_url.clone();
            retry.headers_mut().insert(
                reqwest::header::AUTHORIZATION,
                HeaderValue::from_str(&authorization)?,
            );
            sent_headers.retain(|header| !header.name.eq_ignore_ascii_case("authorization"));
            sent_headers.push(HeaderPair {
                name: "authorization".into(),
                value: authorization,
                ..Default::default()
            });
            sent_url = target_url.to_string();
            drop(response);

            let remaining =
                Duration::from_millis(spec.options.timeout_ms).saturating_sub(started.elapsed());
            response = tokio::select! {
                biased;
                _ = &mut cancel_rx => anyhow::bail!("已取消"),
                result = tokio::time::timeout(remaining, client.execute(retry)) => {
                    match result {
                        Ok(Ok(response)) => response,
                        Ok(Err(error)) => anyhow::bail!(describe_send_error(&error)),
                        Err(_) => anyhow::bail!("请求超时: Digest 认证流程超过 {} ms", spec.options.timeout_ms),
                    }
                },
            };
            ttfb = started.elapsed();
        }
    }

    let status = response.status();
    let http_version = version_label(response.version());
    let res_headers = collect_headers(response.headers());
    let cookies = parse_set_cookie(response.headers());
    let remote_ip = response.remote_addr().map(|a| a.to_string());
    let final_url = response.url().to_string();

    let bytes = tokio::select! {
        biased;
        _ = &mut cancel_rx => anyhow::bail!("已取消"),
        result = read_response_body(response) => result?,
    };
    let total = started.elapsed();

    // 先取出来，避免 MutexGuard 的临时借用活到函数尾表达式之后
    let redirect_chain = redirects.lock().clone();

    let (body_text, body_b64) = prepare_captured_body(&res_headers, &bytes);

    Ok(ResponseResult {
        exec_id: spec.exec_id,
        status: status.as_u16(),
        status_text: status.canonical_reason().unwrap_or_default().to_string(),
        http_version,
        final_url,
        headers: res_headers,
        cookies,
        body_text,
        body_b64,
        body_size: bytes.len() as u64,
        timings: ResponseTimings {
            ttfb_ms: ttfb.as_secs_f64() * 1000.0,
            download_ms: (total.saturating_sub(ttfb)).as_secs_f64() * 1000.0,
            total_ms: total.as_secs_f64() * 1000.0,
        },
        remote_ip,
        redirects: redirect_chain,
        sent_url,
        sent_headers,
        sent_body_preview: body_preview,
        tests: Vec::new(),
        script_logs: Vec::new(),
        script_error: None,
    })
}

fn unix_time_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

async fn build_multipart_body(
    fields: &[MultipartField],
    vars: &HashMap<String, String>,
    cancel_rx: &mut tokio::sync::oneshot::Receiver<()>,
) -> anyhow::Result<(Bytes, String, String)> {
    let boundary = format!("----PulseCapFormBoundary{}", uuid::Uuid::new_v4().simple());
    let mut body = Vec::new();
    let mut names = Vec::new();
    for field in fields
        .iter()
        .filter(|field| field.enabled && !field.name.is_empty())
    {
        let name = safe_multipart_token(&interpolate(&field.name, vars));
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        match field.path.as_deref().map(str::trim) {
            Some(path) if !path.is_empty() => {
                let path = interpolate(path, vars);
                let bytes = read_request_file(&path, cancel_rx).await?;
                let filename = std::path::Path::new(&path)
                    .file_name()
                    .map(|value| safe_multipart_token(&value.to_string_lossy()))
                    .unwrap_or_else(|| "file".into());
                body.extend_from_slice(
                    format!(
                        "Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\n"
                    )
                    .as_bytes(),
                );
                let content_type = field
                    .content_type
                    .as_deref()
                    .filter(|value| !value.trim().is_empty())
                    .unwrap_or("application/octet-stream");
                HeaderValue::from_str(content_type)
                    .map_err(|_| anyhow::anyhow!("非法 multipart Content-Type: {content_type}"))?;
                body.extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
                body.extend_from_slice(&bytes);
                body.extend_from_slice(b"\r\n");
                names.push(format!("{name}=@{filename}"));
            }
            _ => {
                let value = interpolate(&field.value, vars);
                body.extend_from_slice(
                    format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
                );
                body.extend_from_slice(value.as_bytes());
                body.extend_from_slice(b"\r\n");
                names.push(format!("{name}={}", truncate_preview(&value)));
            }
        }
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok((
        Bytes::from(body),
        boundary,
        format!("multipart: {}", names.join(", ")),
    ))
}

async fn read_request_file(
    path: &str,
    cancel_rx: &mut tokio::sync::oneshot::Receiver<()>,
) -> anyhow::Result<Vec<u8>> {
    tokio::select! {
        biased;
        _ = cancel_rx => anyhow::bail!("已取消"),
        result = read_request_file_limited(path) => result
    }
}

/// 请求体文件读取硬上限：防止误选超大文件耗尽内存。
const MAX_REQUEST_FILE_BYTES: u64 = 100 * 1024 * 1024;

/// 限量读取请求文件：先查元数据再读，读后复核（防 TOCTOU 换文件）。
///
/// @author duanwei
async fn read_request_file_limited(path: &str) -> anyhow::Result<Vec<u8>> {
    let metadata = tokio::fs::metadata(path)
        .await
        .map_err(|error| anyhow::anyhow!("读取文件失败 {path}: {error}"))?;
    anyhow::ensure!(
        metadata.len() <= MAX_REQUEST_FILE_BYTES,
        "文件超过 100MB 上限: {path}"
    );
    let bytes = tokio::fs::read(path)
        .await
        .map_err(|error| anyhow::anyhow!("读取文件失败 {path}: {error}"))?;
    anyhow::ensure!(
        bytes.len() as u64 <= MAX_REQUEST_FILE_BYTES,
        "文件超过 100MB 上限: {path}"
    );
    Ok(bytes)
}

/// 响应体读取硬上限：防止异常服务端返回超大 body 耗尽内存。
const MAX_RESPONSE_BODY_BYTES: usize = 100 * 1024 * 1024;

/// 限量流式读取响应体：超限即中断报错，不做全量缓存。
///
/// @author duanwei
async fn read_response_body(mut response: reqwest::Response) -> anyhow::Result<Bytes> {
    let mut buffer = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| anyhow::anyhow!("读取响应体失败: {error}"))?
    {
        if buffer.len() + chunk.len() > MAX_RESPONSE_BODY_BYTES {
            anyhow::bail!(
                "响应体超过 {}MB 上限",
                MAX_RESPONSE_BODY_BYTES / 1024 / 1024
            );
        }
        buffer.extend_from_slice(&chunk);
    }
    Ok(Bytes::from(buffer))
}

/// hyper Incoming 版本的限量读取（NTLM 手工路径用）。
///
/// @author duanwei
async fn read_hyper_body_limited(mut body: hyper::body::Incoming) -> anyhow::Result<Bytes> {
    use http_body_util::BodyExt;
    let mut buffer = Vec::new();
    loop {
        match body.frame().await {
            Some(Ok(frame)) => {
                if let Some(data) = frame.data_ref() {
                    if buffer.len() + data.len() > MAX_RESPONSE_BODY_BYTES {
                        anyhow::bail!(
                            "响应体超过 {}MB 上限",
                            MAX_RESPONSE_BODY_BYTES / 1024 / 1024
                        );
                    }
                    buffer.extend_from_slice(data);
                }
            }
            Some(Err(error)) => {
                anyhow::bail!("读取响应体失败: {error}");
            }
            None => break,
        }
    }
    Ok(Bytes::from(buffer))
}

fn same_origin(left: &url::Url, right: &url::Url) -> bool {
    left.scheme().eq_ignore_ascii_case(right.scheme())
        && left
            .host_str()
            .zip(right.host_str())
            .is_some_and(|(left, right)| left.eq_ignore_ascii_case(right))
        && left.port_or_known_default() == right.port_or_known_default()
}

fn find_ntlm_challenge(headers: &HeaderMap) -> Option<&str> {
    for value in headers
        .get_all(reqwest::header::WWW_AUTHENTICATE)
        .iter()
        .filter_map(|value| value.to_str().ok())
    {
        let bytes = value.as_bytes();
        let mut start = 0;
        let mut quoted = false;
        let mut escaped = false;
        for index in 0..=bytes.len() {
            let byte = bytes.get(index).copied();
            match byte {
                Some(b'\\') if quoted && !escaped => escaped = true,
                Some(b'"') if !escaped => quoted = !quoted,
                Some(b',') if !quoted => {
                    if let Some(token) = parse_ntlm_challenge_segment(&value[start..index]) {
                        return Some(token);
                    }
                    start = index + 1;
                }
                None => {
                    if let Some(token) = parse_ntlm_challenge_segment(&value[start..]) {
                        return Some(token);
                    }
                }
                _ => escaped = false,
            }
        }
    }
    None
}

fn parse_ntlm_challenge_segment(segment: &str) -> Option<&str> {
    let mut parts = segment.split_whitespace();
    match (parts.next(), parts.next()) {
        (Some(scheme), Some(token)) if scheme.eq_ignore_ascii_case("NTLM") => Some(token),
        _ => None,
    }
}

fn aws_signed_user_headers(headers: &HeaderMap) -> anyhow::Result<Vec<(String, String)>> {
    let mut signed = Vec::new();
    for name in headers.keys() {
        let name_text = name.as_str();
        if name != reqwest::header::CONTENT_TYPE
            && (!name_text.starts_with("x-amz-")
                || matches!(
                    name_text,
                    "x-amz-date" | "x-amz-content-sha256" | "x-amz-security-token"
                ))
        {
            continue;
        }
        let values = headers
            .get_all(name)
            .iter()
            .map(|value| {
                value
                    .to_str()
                    .map(str::to_string)
                    .map_err(|_| anyhow::anyhow!("AWS SigV4 无法签名非 UTF-8 Header: {name_text}"))
            })
            .collect::<anyhow::Result<Vec<_>>>()?
            .join(",");
        signed.push((name_text.to_string(), values));
    }
    Ok(signed)
}

fn safe_multipart_token(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], "_")
}

fn truncate_preview(s: &str) -> String {
    const LIMIT: usize = 2000;
    if s.len() <= LIMIT {
        return s.to_string();
    }
    let mut end = LIMIT;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… (共 {} 字节)", &s[..end], s.len())
}

/// reqwest 的错误信息对用户不够直白，这里补一层人话解释。
fn describe_send_error(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        return format!("请求超时: {e}");
    }
    if e.is_connect() {
        return format!("连接失败（服务未启动或地址不可达）: {e}");
    }
    if e.is_redirect() {
        return format!("重定向异常: {e}");
    }
    if e.is_body() || e.is_decode() {
        return format!("响应解析失败: {e}");
    }
    format!("请求失败: {e}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> HashMap<String, String> {
        let mut m = HashMap::new();
        m.insert("baseUrl".into(), "http://localhost:8080".into());
        m.insert("token".into(), "abc123".into());
        m
    }

    #[test]
    fn replaces_known_vars() {
        assert_eq!(
            interpolate("{{baseUrl}}/jobManage/v1/add", &vars()),
            "http://localhost:8080/jobManage/v1/add"
        );
    }

    #[test]
    fn keeps_unknown_vars_visible() {
        // 未定义的变量原样保留，让用户看出漏配了什么
        assert_eq!(interpolate("{{missing}}/x", &vars()), "{{missing}}/x");
    }

    #[test]
    fn tolerates_inner_whitespace() {
        assert_eq!(interpolate("{{ token }}", &vars()), "abc123");
    }

    #[test]
    fn handles_multiple_and_adjacent() {
        assert_eq!(
            interpolate("{{baseUrl}}?t={{token}}", &vars()),
            "http://localhost:8080?t=abc123"
        );
    }

    #[test]
    fn preserves_multibyte_text() {
        // 中文注释与中文参数值不能被按字节截断
        let mut v = vars();
        v.insert("名称".into(), "刷新策略".into());
        assert_eq!(
            interpolate("查询「{{名称}}」列表", &v),
            "查询「刷新策略」列表"
        );
    }

    #[test]
    fn leaves_unclosed_braces_alone() {
        assert_eq!(interpolate("{{oops", &vars()), "{{oops");
        assert_eq!(interpolate("no vars here", &vars()), "no vars here");
    }

    #[test]
    fn passthrough_without_braces_is_cheap() {
        let s = "http://plain.example.com/path";
        assert_eq!(interpolate(s, &vars()), s);
    }
}
