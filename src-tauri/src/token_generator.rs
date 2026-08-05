use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use hmac::{Hmac, Mac};
use redis::AsyncCommands;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

const REDIS_URL: &str = "redis://:redis@127.0.0.1:16379/13";
const JWT_SECRET: &str = "Yupao*666";
const TOKEN_LIFETIME_SECS: u64 = 10_368_000;
const TOKEN_SOURCES: [&str; 2] = ["app", "pc"];

#[derive(Debug, Clone, Serialize)]
pub struct GeneratedToken {
    pub source: String,
    pub token: String,
    pub short_token: String,
    pub tenant_key: String,
    pub package_name: String,
    pub expire_at: u64,
    pub reg_rt: String,
}

#[derive(Debug, Serialize)]
pub struct TokenGenerationResult {
    pub uid: u64,
    pub tokens: Vec<GeneratedToken>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RedisTokenValue {
    token: Option<String>,
    tenant_key: Option<String>,
    source: Option<String>,
    package_name: Option<String>,
    expire_at: Option<u64>,
    reg_rt: Option<String>,
}

#[derive(Debug, Serialize)]
struct JwtDataField {
    single: String,
    uid: u64,
    business: String,
    system_type: String,
    mini_token: String,
    id: u64,
    uuid: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct JwtTokenField {
    reg_rt: String,
    tenant_key: String,
    tenant_id: u64,
    package_name: String,
    user_id: u64,
    token: String,
}

#[derive(Debug, Serialize)]
struct JwtPayload {
    iat: u64,
    exp: u64,
    data: JwtDataField,
    token: JwtTokenField,
}

pub async fn generate(uid: &str) -> Result<TokenGenerationResult, String> {
    let uid = uid.trim();
    if uid.is_empty() {
        return Err("请输入 UID".into());
    }
    let uid_num = uid
        .parse::<u64>()
        .map_err(|_| "UID 必须是数字".to_string())?;

    let client =
        redis::Client::open(REDIS_URL).map_err(|error| format!("Redis 连接创建失败: {error}"))?;
    let mut connection = client
        .get_multiplexed_async_connection()
        .await
        .map_err(|error| {
            format!("Redis 连接失败: {error}。请确认 FAT 隧道已启动 (127.0.0.1:16379)")
        })?;
    let keys: Vec<String> = redis::cmd("KEYS")
        .arg(format!("token:{uid}:*"))
        .query_async(&mut connection)
        .await
        .map_err(|error| format!("查询 Token 失败: {error}"))?;

    let mut latest_by_source = HashMap::<String, GeneratedToken>::new();
    for key in keys {
        let value: Option<String> = connection
            .get(&key)
            .await
            .map_err(|error| format!("读取 Token 失败: {error}"))?;
        let Some(value) = value else { continue };
        let Ok(value) = serde_json::from_str::<RedisTokenValue>(&value) else {
            continue;
        };
        let source = value.source.unwrap_or_default().to_ascii_lowercase();
        if !TOKEN_SOURCES.contains(&source.as_str()) {
            continue;
        }
        let short_token = value.token.unwrap_or_default();
        if short_token.is_empty() {
            continue;
        }
        let tenant_key = value.tenant_key.unwrap_or_else(|| "YPZP".into());
        let reg_rt = value.reg_rt.unwrap_or_else(|| "android".into());
        let package_name = value.package_name.unwrap_or_default();
        let expire_at = value.expire_at.unwrap_or_default();
        let token = sign_jwt_token(uid_num, &tenant_key, &short_token, &reg_rt, &package_name)?;
        let generated = GeneratedToken {
            source: source.clone(),
            token,
            short_token,
            tenant_key,
            package_name,
            expire_at,
            reg_rt,
        };
        let should_replace = latest_by_source
            .get(&source)
            .is_none_or(|current| generated.expire_at > current.expire_at);
        if should_replace {
            latest_by_source.insert(source, generated);
        }
    }

    let tokens = TOKEN_SOURCES
        .into_iter()
        .filter_map(|source| latest_by_source.remove(source))
        .collect::<Vec<_>>();
    if tokens.is_empty() {
        return Err("未找到该用户的 App 或 PC Token".into());
    }
    Ok(TokenGenerationResult {
        uid: uid_num,
        tokens,
    })
}

fn sign_jwt_token(
    uid: u64,
    tenant_key: &str,
    short_token: &str,
    reg_rt: &str,
    package_name: &str,
) -> Result<String, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("读取系统时间失败: {error}"))?
        .as_secs();
    let payload = JwtPayload {
        iat: now,
        exp: now + TOKEN_LIFETIME_SECS,
        data: JwtDataField {
            single: short_token.into(),
            uid,
            business: tenant_key_to_business(tenant_key).into(),
            system_type: reg_rt.into(),
            mini_token: short_token.into(),
            id: uid,
            uuid: uid,
        },
        token: JwtTokenField {
            reg_rt: reg_rt.into(),
            tenant_key: tenant_key.into(),
            tenant_id: uid,
            package_name: package_name.into(),
            user_id: uid,
            token: short_token.into(),
        },
    };
    let header = URL_SAFE_NO_PAD.encode(br#"{"typ":"JWT","alg":"HS256"}"#);
    let payload =
        serde_json::to_vec(&payload).map_err(|error| format!("JWT 序列化失败: {error}"))?;
    let payload = URL_SAFE_NO_PAD.encode(payload);
    let signing_input = format!("{header}.{payload}");
    let mut mac = Hmac::<Sha256>::new_from_slice(JWT_SECRET.as_bytes())
        .map_err(|error| format!("JWT 签名初始化失败: {error}"))?;
    mac.update(signing_input.as_bytes());
    let signature = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    Ok(format!("{signing_input}.{signature}"))
}

fn tenant_key_to_business(tenant_key: &str) -> &'static str {
    match tenant_key {
        "YPZP" => "1",
        "JGJZ" => "2",
        "SYXJ" => "3",
        "GDXT" => "4",
        "YPHT" => "5",
        _ => "1",
    }
}
