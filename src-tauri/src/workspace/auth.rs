use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use hmac::{Hmac, Mac};
use md5::{Digest as _, Md5};
use reqwest::header::HeaderMap;
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Sha256, Sha512_256};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OAuth1SignatureMethod {
    HmacSha1,
    HmacSha256,
    Plaintext,
}

impl OAuth1SignatureMethod {
    fn protocol_name(self) -> &'static str {
        match self {
            Self::HmacSha1 => "HMAC-SHA1",
            Self::HmacSha256 => "HMAC-SHA256",
            Self::Plaintext => "PLAINTEXT",
        }
    }
}

pub struct OAuth1Credentials<'a> {
    pub consumer_key: &'a str,
    pub consumer_secret: &'a str,
    pub token: &'a str,
    pub token_secret: &'a str,
    pub signature_method: OAuth1SignatureMethod,
    pub realm: &'a str,
}

pub struct OAuth1Output {
    pub authorization: String,
    pub query: String,
}

pub struct AwsSigV4Credentials<'a> {
    pub access_key: &'a str,
    pub secret_key: &'a str,
    pub region: &'a str,
    pub service: &'a str,
    pub session_token: &'a str,
}

pub struct AwsSigV4Output {
    pub authorization: Option<String>,
    pub amz_date: String,
    pub payload_hash: String,
    pub query: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HawkAlgorithm {
    Sha1,
    Sha256,
}

pub struct HawkCredentials<'a> {
    pub id: &'a str,
    pub key: &'a str,
    pub algorithm: HawkAlgorithm,
    pub ext: &'a str,
    pub app: &'a str,
    pub dlg: &'a str,
    pub include_payload_hash: bool,
}

pub fn build_hawk_authorization(
    method: &str,
    url: &url::Url,
    payload: &[u8],
    content_type: Option<&str>,
    credentials: HawkCredentials<'_>,
) -> anyhow::Result<String> {
    if credentials.id.is_empty() || credentials.key.is_empty() {
        anyhow::bail!("Hawk Auth ID 和 Auth Key 不能为空");
    }
    if [
        credentials.id,
        credentials.ext,
        credentials.app,
        credentials.dlg,
    ]
    .iter()
    .any(|value| value.contains(['\r', '\n']))
    {
        anyhow::bail!("Hawk id/ext/app/dlg 不能包含换行符");
    }
    if !credentials.dlg.is_empty() && credentials.app.is_empty() {
        anyhow::bail!("Hawk 配置 dlg 时必须同时配置 app");
    }

    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| anyhow::anyhow!("系统时间早于 Unix Epoch，无法生成 Hawk 时间戳"))?
        .as_secs()
        .to_string();
    let nonce = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
    let host = match url.host() {
        Some(url::Host::Domain(host)) => host.to_ascii_lowercase(),
        Some(url::Host::Ipv4(host)) => host.to_string(),
        Some(url::Host::Ipv6(host)) => host.to_string(),
        None => anyhow::bail!("Hawk 请求 URL 缺少主机名"),
    };
    let port = url
        .port_or_known_default()
        .ok_or_else(|| anyhow::anyhow!("Hawk 无法确定请求端口"))?;
    let resource = match url.query() {
        Some(query) => format!("{}?{query}", url.path()),
        None => url.path().to_string(),
    };
    let payload_hash = if credentials.include_payload_hash {
        let mime = content_type
            .and_then(|value| value.split(';').next())
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let mut normalized = format!("hawk.1.payload\n{mime}\n").into_bytes();
        normalized.extend_from_slice(payload);
        normalized.push(b'\n');
        hawk_digest(credentials.algorithm, &normalized)
    } else {
        String::new()
    };

    let mut normalized = format!(
        "hawk.1.header\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n",
        timestamp,
        nonce,
        method.to_ascii_uppercase(),
        resource,
        host,
        port,
        payload_hash
    );
    normalized.push_str(&normalize_hawk_ext(credentials.ext));
    normalized.push('\n');
    if !credentials.app.is_empty() {
        normalized.push_str(credentials.app);
        normalized.push('\n');
        normalized.push_str(credentials.dlg);
        normalized.push('\n');
    }
    let mac = hawk_hmac(
        credentials.algorithm,
        credentials.key.as_bytes(),
        normalized.as_bytes(),
    )?;

    let mut fields = vec![
        format!("id=\"{}\"", escape_hawk_attribute(credentials.id)),
        format!("ts=\"{timestamp}\""),
        format!("nonce=\"{nonce}\""),
    ];
    if !payload_hash.is_empty() {
        fields.push(format!("hash=\"{payload_hash}\""));
    }
    if !credentials.ext.is_empty() {
        fields.push(format!(
            "ext=\"{}\"",
            escape_hawk_attribute(credentials.ext)
        ));
    }
    fields.push(format!("mac=\"{mac}\""));
    if !credentials.app.is_empty() {
        fields.push(format!(
            "app=\"{}\"",
            escape_hawk_attribute(credentials.app)
        ));
        if !credentials.dlg.is_empty() {
            fields.push(format!(
                "dlg=\"{}\"",
                escape_hawk_attribute(credentials.dlg)
            ));
        }
    }
    Ok(format!("Hawk {}", fields.join(", ")))
}

fn hawk_digest(algorithm: HawkAlgorithm, value: &[u8]) -> String {
    match algorithm {
        HawkAlgorithm::Sha1 => BASE64.encode(Sha1::digest(value)),
        HawkAlgorithm::Sha256 => BASE64.encode(Sha256::digest(value)),
    }
}

fn hawk_hmac(algorithm: HawkAlgorithm, key: &[u8], value: &[u8]) -> anyhow::Result<String> {
    let bytes = match algorithm {
        HawkAlgorithm::Sha1 => {
            let mut mac = Hmac::<Sha1>::new_from_slice(key)?;
            mac.update(value);
            mac.finalize().into_bytes().to_vec()
        }
        HawkAlgorithm::Sha256 => {
            let mut mac = Hmac::<Sha256>::new_from_slice(key)?;
            mac.update(value);
            mac.finalize().into_bytes().to_vec()
        }
    };
    Ok(BASE64.encode(bytes))
}

fn normalize_hawk_ext(value: &str) -> String {
    value.replace('\\', "\\\\").replace('\n', "\\n")
}

fn escape_hawk_attribute(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], " ")
}

/// 生成 AWS Signature Version 4 Header 或预签名 Query。
pub fn build_aws_sigv4(
    method: &str,
    url: &url::Url,
    payload: &[u8],
    extra_headers: &[(String, String)],
    credentials: AwsSigV4Credentials<'_>,
    query_auth: bool,
    expires_sec: u32,
) -> anyhow::Result<AwsSigV4Output> {
    if credentials.access_key.is_empty()
        || credentials.secret_key.is_empty()
        || credentials.region.is_empty()
        || credentials.service.is_empty()
    {
        anyhow::bail!("AWS SigV4 的 Access Key、Secret Key、Region 和 Service 均不能为空");
    }
    if url
        .query_pairs()
        .any(|(key, _)| key.to_ascii_lowercase().starts_with("x-amz-"))
    {
        anyhow::bail!("AWS SigV4 请求 URL 不能预置 X-Amz-* 签名参数");
    }

    let now = time::OffsetDateTime::now_utc();
    let date = format!("{:04}{:02}{:02}", now.year(), now.month() as u8, now.day());
    let amz_date = format!(
        "{}T{:02}{:02}{:02}Z",
        date,
        now.hour(),
        now.minute(),
        now.second()
    );
    let scope = format!(
        "{}/{}/{}/aws4_request",
        date, credentials.region, credentials.service
    );
    let host = canonical_host(url)?;
    let payload_hash = hex::encode(Sha256::digest(payload));
    let mut signing_headers = vec![("host".to_string(), host)];
    signing_headers.extend(extra_headers.iter().cloned());

    let mut query_params: Vec<(String, String)> = url
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    let canonical_payload_hash = if query_auth {
        let signed_headers = aws_signed_header_names(&signing_headers);
        query_params.extend([
            (
                "X-Amz-Algorithm".to_string(),
                "AWS4-HMAC-SHA256".to_string(),
            ),
            (
                "X-Amz-Credential".to_string(),
                format!("{}/{}", credentials.access_key, scope),
            ),
            ("X-Amz-Date".to_string(), amz_date.clone()),
            (
                "X-Amz-Expires".to_string(),
                expires_sec.clamp(1, 604_800).to_string(),
            ),
            ("X-Amz-SignedHeaders".to_string(), signed_headers),
        ]);
        if !credentials.session_token.is_empty() {
            query_params.push((
                "X-Amz-Security-Token".to_string(),
                credentials.session_token.to_string(),
            ));
        }
        "UNSIGNED-PAYLOAD"
    } else {
        signing_headers.extend([
            ("x-amz-content-sha256".to_string(), payload_hash.clone()),
            ("x-amz-date".to_string(), amz_date.clone()),
        ]);
        if !credentials.session_token.is_empty() {
            signing_headers.push((
                "x-amz-security-token".to_string(),
                credentials.session_token.to_string(),
            ));
        }
        payload_hash.as_str()
    };
    signing_headers.sort_by(|left, right| left.0.cmp(&right.0));
    let canonical_headers = signing_headers
        .iter()
        .map(|(name, value)| format!("{}:{}\n", name, normalize_aws_header_value(value)))
        .collect::<String>();
    let signed_headers = aws_signed_header_names(&signing_headers);
    let canonical_query = canonical_aws_query(&query_params);
    let canonical_request = format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        method.to_ascii_uppercase(),
        canonical_aws_uri(url.path(), credentials.service.eq_ignore_ascii_case("s3")),
        canonical_query,
        canonical_headers,
        signed_headers,
        canonical_payload_hash
    );
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{}\n{}\n{}",
        amz_date,
        scope,
        hex::encode(Sha256::digest(canonical_request.as_bytes()))
    );
    let date_key = hmac_sha256(format!("AWS4{}", credentials.secret_key).as_bytes(), &date)?;
    let region_key = hmac_sha256(&date_key, credentials.region)?;
    let service_key = hmac_sha256(&region_key, credentials.service)?;
    let signing_key = hmac_sha256(&service_key, "aws4_request")?;
    let signature = hex::encode(hmac_sha256(&signing_key, &string_to_sign)?);

    let (authorization, query) = if query_auth {
        query_params.push(("X-Amz-Signature".to_string(), signature));
        (None, Some(canonical_aws_query(&query_params)))
    } else {
        (
            Some(format!(
                "AWS4-HMAC-SHA256 Credential={}/{}, SignedHeaders={}, Signature={}",
                credentials.access_key, scope, signed_headers, signature
            )),
            None,
        )
    };
    Ok(AwsSigV4Output {
        authorization,
        amz_date,
        payload_hash,
        query,
    })
}

fn aws_signed_header_names(headers: &[(String, String)]) -> String {
    let mut names = headers
        .iter()
        .map(|(name, _)| name.to_ascii_lowercase())
        .collect::<Vec<_>>();
    names.sort();
    names.dedup();
    names.join(";")
}

fn normalize_aws_header_value(value: &str) -> String {
    value.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
}

fn canonical_host(url: &url::Url) -> anyhow::Result<String> {
    let host = match url.host() {
        Some(url::Host::Domain(host)) => host.to_ascii_lowercase(),
        Some(url::Host::Ipv4(host)) => host.to_string(),
        Some(url::Host::Ipv6(host)) => format!("[{host}]"),
        None => anyhow::bail!("签名请求 URL 缺少主机名"),
    };
    Ok(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host,
    })
}

fn canonical_aws_query(params: &[(String, String)]) -> String {
    let mut params = params
        .iter()
        .map(|(key, value)| {
            (
                aws_percent_encode(key.as_bytes(), false),
                aws_percent_encode(value.as_bytes(), false),
            )
        })
        .collect::<Vec<_>>();
    params.sort();
    params
        .into_iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&")
}

fn canonical_aws_uri(path: &str, single_encode: bool) -> String {
    if path.is_empty() {
        return "/".to_string();
    }
    if !single_encode {
        return aws_percent_encode(path.as_bytes(), true);
    }
    let mut decoded = Vec::with_capacity(path.len());
    let bytes = path.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) =
                (hex_nibble(bytes[index + 1]), hex_nibble(bytes[index + 2]))
            {
                decoded.push((high << 4) | low);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    aws_percent_encode(&decoded, true)
}

fn aws_percent_encode(value: &[u8], preserve_slash: bool) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value {
        if byte.is_ascii_alphanumeric()
            || matches!(*byte, b'-' | b'.' | b'_' | b'~')
            || (preserve_slash && *byte == b'/')
        {
            encoded.push(*byte as char);
        } else {
            encoded.push('%');
            encoded.push_str(&format!("{byte:02X}"));
        }
    }
    encoded
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn hmac_sha256(key: &[u8], value: &str) -> anyhow::Result<Vec<u8>> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key)?;
    mac.update(value.as_bytes());
    Ok(mac.finalize().into_bytes().to_vec())
}

/// 构建 RFC 5849 OAuth 1.0 签名，同时返回 Header 与 Query 两种载体所需的数据。
pub fn build_oauth1_authorization(
    method: &str,
    url: &url::Url,
    form_params: &[(String, String)],
    credentials: OAuth1Credentials<'_>,
) -> anyhow::Result<OAuth1Output> {
    if credentials.consumer_key.is_empty() {
        anyhow::bail!("OAuth 1.0 Consumer Key 为空");
    }
    if matches!(
        credentials.signature_method,
        OAuth1SignatureMethod::Plaintext
    ) && !url.scheme().eq_ignore_ascii_case("https")
    {
        anyhow::bail!("OAuth 1.0 PLAINTEXT 会直接暴露 Secret，仅允许用于 HTTPS");
    }
    if url.query_pairs().any(|(key, _)| key.starts_with("oauth_")) {
        anyhow::bail!("OAuth 1.0 请求 URL 不能预置 oauth_* 协议参数");
    }
    if form_params.iter().any(|(key, _)| key.starts_with("oauth_")) {
        anyhow::bail!("OAuth 1.0 form body 不能预置 oauth_* 协议参数");
    }

    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| anyhow::anyhow!("系统时间早于 Unix Epoch，无法生成 OAuth 时间戳"))?
        .as_secs()
        .to_string();
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let mut oauth_params = vec![
        (
            "oauth_consumer_key".to_string(),
            credentials.consumer_key.to_string(),
        ),
        ("oauth_nonce".to_string(), nonce),
        (
            "oauth_signature_method".to_string(),
            credentials.signature_method.protocol_name().to_string(),
        ),
        ("oauth_timestamp".to_string(), timestamp),
        ("oauth_version".to_string(), "1.0".to_string()),
    ];
    if !credentials.token.is_empty() {
        oauth_params.push(("oauth_token".to_string(), credentials.token.to_string()));
    }

    let mut signature_params: Vec<(String, String)> = url
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    signature_params.extend(form_params.iter().cloned());
    signature_params.extend(oauth_params.iter().cloned());
    signature_params.sort_by(|left, right| {
        oauth_percent_encode(&left.0)
            .cmp(&oauth_percent_encode(&right.0))
            .then_with(|| oauth_percent_encode(&left.1).cmp(&oauth_percent_encode(&right.1)))
    });
    let normalized = signature_params
        .iter()
        .map(|(key, value)| {
            format!(
                "{}={}",
                oauth_percent_encode(key),
                oauth_percent_encode(value)
            )
        })
        .collect::<Vec<_>>()
        .join("&");
    let base_string = format!(
        "{}&{}&{}",
        method.to_ascii_uppercase(),
        oauth_percent_encode(&oauth_base_uri(url)?),
        oauth_percent_encode(&normalized)
    );
    let signing_key = format!(
        "{}&{}",
        oauth_percent_encode(credentials.consumer_secret),
        oauth_percent_encode(credentials.token_secret)
    );
    let signature = match credentials.signature_method {
        OAuth1SignatureMethod::HmacSha1 => {
            let mut mac = Hmac::<Sha1>::new_from_slice(signing_key.as_bytes())?;
            mac.update(base_string.as_bytes());
            BASE64.encode(mac.finalize().into_bytes())
        }
        OAuth1SignatureMethod::HmacSha256 => {
            let mut mac = Hmac::<Sha256>::new_from_slice(signing_key.as_bytes())?;
            mac.update(base_string.as_bytes());
            BASE64.encode(mac.finalize().into_bytes())
        }
        OAuth1SignatureMethod::Plaintext => signing_key,
    };
    oauth_params.push(("oauth_signature".to_string(), signature));

    let mut header_params = oauth_params.clone();
    if !credentials.realm.is_empty() {
        header_params.insert(0, ("realm".to_string(), credentials.realm.to_string()));
    }
    let authorization = format!(
        "OAuth {}",
        header_params
            .iter()
            .map(|(key, value)| format!(
                "{}=\"{}\"",
                oauth_percent_encode(key),
                oauth_percent_encode(value)
            ))
            .collect::<Vec<_>>()
            .join(", ")
    );

    let query = oauth_params
        .iter()
        .map(|(key, value)| {
            format!(
                "{}={}",
                oauth_percent_encode(key),
                oauth_percent_encode(value)
            )
        })
        .collect::<Vec<_>>()
        .join("&");

    Ok(OAuth1Output {
        authorization,
        query,
    })
}

fn oauth_base_uri(url: &url::Url) -> anyhow::Result<String> {
    let host = match url.host() {
        Some(url::Host::Domain(host)) => host.to_ascii_lowercase(),
        Some(url::Host::Ipv4(host)) => host.to_string(),
        Some(url::Host::Ipv6(host)) => format!("[{host}]"),
        None => anyhow::bail!("OAuth 1.0 请求 URL 缺少主机名"),
    };
    let port = url
        .port()
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    let path = if url.path().is_empty() {
        "/"
    } else {
        url.path()
    };
    Ok(format!(
        "{}://{}{}{}",
        url.scheme().to_ascii_lowercase(),
        host,
        port,
        path
    ))
}

fn oauth_percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(*byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(*byte as char);
        } else {
            encoded.push('%');
            encoded.push_str(&format!("{byte:02X}"));
        }
    }
    encoded
}

pub struct DigestCredentials<'a> {
    pub username: &'a str,
    pub password: &'a str,
    pub method: &'a str,
    pub uri: &'a str,
    pub entity_body: &'a [u8],
}

#[derive(Clone, Copy)]
enum DigestAlgorithm {
    Md5,
    Md5Sess,
    Sha256,
    Sha256Sess,
    Sha512_256,
    Sha512_256Sess,
}

impl DigestAlgorithm {
    fn parse(value: Option<&str>) -> anyhow::Result<Self> {
        match value.unwrap_or("MD5").trim().to_ascii_uppercase().as_str() {
            "MD5" => Ok(Self::Md5),
            "MD5-SESS" => Ok(Self::Md5Sess),
            "SHA-256" => Ok(Self::Sha256),
            "SHA-256-SESS" => Ok(Self::Sha256Sess),
            "SHA-512-256" => Ok(Self::Sha512_256),
            "SHA-512-256-SESS" => Ok(Self::Sha512_256Sess),
            value => anyhow::bail!("Digest 不支持服务端要求的算法: {value}"),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Md5 => "MD5",
            Self::Md5Sess => "MD5-sess",
            Self::Sha256 => "SHA-256",
            Self::Sha256Sess => "SHA-256-sess",
            Self::Sha512_256 => "SHA-512-256",
            Self::Sha512_256Sess => "SHA-512-256-sess",
        }
    }

    fn is_session(self) -> bool {
        matches!(
            self,
            Self::Md5Sess | Self::Sha256Sess | Self::Sha512_256Sess
        )
    }

    fn strength(self) -> u8 {
        match self {
            Self::Md5 | Self::Md5Sess => 1,
            Self::Sha256 | Self::Sha256Sess => 2,
            Self::Sha512_256 | Self::Sha512_256Sess => 3,
        }
    }

    fn hash(self, value: &str) -> String {
        match self {
            Self::Md5 | Self::Md5Sess => hex::encode(Md5::digest(value.as_bytes())),
            Self::Sha256 | Self::Sha256Sess => hex::encode(Sha256::digest(value.as_bytes())),
            Self::Sha512_256 | Self::Sha512_256Sess => {
                hex::encode(Sha512_256::digest(value.as_bytes()))
            }
        }
    }

    fn hash_bytes(self, value: &[u8]) -> String {
        match self {
            Self::Md5 | Self::Md5Sess => hex::encode(Md5::digest(value)),
            Self::Sha256 | Self::Sha256Sess => hex::encode(Sha256::digest(value)),
            Self::Sha512_256 | Self::Sha512_256Sess => hex::encode(Sha512_256::digest(value)),
        }
    }
}

/// 根据 RFC 7616 challenge 生成单次 Digest Authorization。
/// nonce count 固定为首次使用的 1；stale nonce 会作为新的 challenge 重新计数。
pub fn build_digest_authorization(
    challenge: &str,
    credentials: DigestCredentials<'_>,
) -> anyhow::Result<String> {
    let challenge = challenge.trim();
    let scheme_end = challenge
        .find(char::is_whitespace)
        .unwrap_or(challenge.len());
    if !challenge[..scheme_end].eq_ignore_ascii_case("digest") {
        anyhow::bail!("服务端未返回 Digest 认证挑战");
    }

    let params = parse_parameters(challenge[scheme_end..].trim())?;
    let realm = required(&params, "realm")?;
    let nonce = required(&params, "nonce")?;
    let algorithm = DigestAlgorithm::parse(params.get("algorithm").map(String::as_str))?;
    let qop = select_qop(params.get("qop").map(String::as_str))?;
    let cnonce = uuid::Uuid::new_v4().simple().to_string();
    let nonce_count = "00000001";

    let mut ha1 = algorithm.hash(&format!(
        "{}:{realm}:{}",
        credentials.username, credentials.password
    ));
    if algorithm.is_session() {
        ha1 = algorithm.hash(&format!("{ha1}:{nonce}:{cnonce}"));
    }
    let ha2 = if qop == Some("auth-int") {
        algorithm.hash(&format!(
            "{}:{}:{}",
            credentials.method,
            credentials.uri,
            algorithm.hash_bytes(credentials.entity_body)
        ))
    } else {
        algorithm.hash(&format!("{}:{}", credentials.method, credentials.uri))
    };
    let response = match qop {
        Some(qop) => algorithm.hash(&format!("{ha1}:{nonce}:{nonce_count}:{cnonce}:{qop}:{ha2}")),
        None => algorithm.hash(&format!("{ha1}:{nonce}:{ha2}")),
    };

    let mut fields = vec![
        format!("username=\"{}\"", escape_quoted(credentials.username)),
        format!("realm=\"{}\"", escape_quoted(realm)),
        format!("nonce=\"{}\"", escape_quoted(nonce)),
        format!("uri=\"{}\"", escape_quoted(credentials.uri)),
        format!("response=\"{response}\""),
        format!("algorithm={}", algorithm.name()),
    ];
    if let Some(opaque) = params.get("opaque") {
        fields.push(format!("opaque=\"{}\"", escape_quoted(opaque)));
    }
    if let Some(qop) = qop {
        fields.push(format!("qop={qop}"));
        fields.push(format!("nc={nonce_count}"));
        fields.push(format!("cnonce=\"{cnonce}\""));
    } else if algorithm.is_session() {
        fields.push(format!("cnonce=\"{cnonce}\""));
    }
    Ok(format!("Digest {}", fields.join(", ")))
}

pub fn find_digest_challenge(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(reqwest::header::WWW_AUTHENTICATE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(split_auth_challenges)
        .filter_map(|challenge| {
            digest_challenge_strength(challenge).map(|strength| (strength, challenge))
        })
        .max_by_key(|(strength, _)| *strength)
        .map(|(_, challenge)| challenge.to_string())
}

pub fn is_stale_challenge(challenge: &str) -> bool {
    let Some(params) = challenge
        .find(char::is_whitespace)
        .and_then(|index| parse_parameters(challenge[index..].trim()).ok())
    else {
        return false;
    };
    params
        .get("stale")
        .is_some_and(|value| value.eq_ignore_ascii_case("true"))
}

fn required<'a>(params: &'a HashMap<String, String>, key: &str) -> anyhow::Result<&'a str> {
    params
        .get(key)
        .map(String::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow::anyhow!("Digest challenge 缺少 {key}"))
}

fn select_qop(value: Option<&str>) -> anyhow::Result<Option<&'static str>> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value
        .split(',')
        .any(|item| item.trim().eq_ignore_ascii_case("auth"))
    {
        return Ok(Some("auth"));
    }
    if value
        .split(',')
        .any(|item| item.trim().eq_ignore_ascii_case("auth-int"))
    {
        return Ok(Some("auth-int"));
    }
    anyhow::bail!("Digest challenge 没有可支持的 qop")
}

fn digest_challenge_strength(challenge: &str) -> Option<u8> {
    let challenge = challenge.trim();
    let scheme_end = challenge.find(char::is_whitespace)?;
    if !challenge[..scheme_end].eq_ignore_ascii_case("digest") {
        return None;
    }
    let params = parse_parameters(challenge[scheme_end..].trim()).ok()?;
    required(&params, "realm").ok()?;
    required(&params, "nonce").ok()?;
    select_qop(params.get("qop").map(String::as_str)).ok()?;
    DigestAlgorithm::parse(params.get("algorithm").map(String::as_str))
        .ok()
        .map(DigestAlgorithm::strength)
}

fn split_auth_challenges(value: &str) -> Vec<&str> {
    let bytes = value.as_bytes();
    let mut quoted = false;
    let mut escaped = false;
    let mut start = 0;
    let mut index = 0;
    let mut challenges = Vec::new();
    while index < bytes.len() {
        match bytes[index] {
            b'\\' if quoted => escaped = !escaped,
            b'"' if !escaped => quoted = !quoted,
            _ => escaped = false,
        }
        if bytes[index] == b',' && !quoted && starts_new_challenge(bytes, index + 1) {
            let challenge = value[start..index].trim();
            if !challenge.is_empty() {
                challenges.push(challenge);
            }
            start = index + 1;
        }
        index += 1;
    }
    let challenge = value[start..].trim();
    if !challenge.is_empty() {
        challenges.push(challenge);
    }
    challenges
}

fn starts_new_challenge(bytes: &[u8], mut index: usize) -> bool {
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    let token_start = index;
    while index < bytes.len() && is_token_char(bytes[index]) {
        index += 1;
    }
    if index == token_start {
        return false;
    }
    if index == bytes.len() {
        return true;
    }
    if !bytes[index].is_ascii_whitespace() {
        return false;
    }
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    index == bytes.len() || bytes[index] != b'='
}

fn is_token_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

fn escape_quoted(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn parse_parameters(input: &str) -> anyhow::Result<HashMap<String, String>> {
    let bytes = input.as_bytes();
    let mut index = 0;
    let mut params = HashMap::new();
    while index < bytes.len() {
        while index < bytes.len() && (bytes[index].is_ascii_whitespace() || bytes[index] == b',') {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        let key_start = index;
        while index < bytes.len() && bytes[index] != b'=' && bytes[index] != b',' {
            index += 1;
        }
        if index >= bytes.len() || bytes[index] != b'=' {
            anyhow::bail!("Digest challenge 参数格式错误");
        }
        let key = input[key_start..index].trim().to_ascii_lowercase();
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }

        let value = if index < bytes.len() && bytes[index] == b'"' {
            index += 1;
            let mut value = String::new();
            let mut closed = false;
            while index < bytes.len() {
                match bytes[index] {
                    b'\\' if index + 1 < bytes.len() => {
                        index += 1;
                        value.push(bytes[index] as char);
                        index += 1;
                    }
                    b'"' => {
                        index += 1;
                        closed = true;
                        break;
                    }
                    _ => {
                        let ch = input[index..]
                            .chars()
                            .next()
                            .ok_or_else(|| anyhow::anyhow!("Digest challenge 参数格式错误"))?;
                        value.push(ch);
                        index += ch.len_utf8();
                    }
                }
            }
            if !closed {
                anyhow::bail!("Digest challenge 引号未闭合");
            }
            value
        } else {
            let value_start = index;
            while index < bytes.len() && bytes[index] != b',' {
                index += 1;
            }
            input[value_start..index].trim().to_string()
        };
        if key.is_empty() {
            anyhow::bail!("Digest challenge 包含空参数名");
        }
        params.insert(key, value);
    }
    Ok(params)
}
