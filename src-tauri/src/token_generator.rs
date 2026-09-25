use crate::state::AppState;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use hmac::{Hmac, Mac};
use redis::{
    AsyncCommands, AsyncConnectionConfig, Client, ConnectionAddr, ConnectionInfo,
    RedisConnectionInfo,
};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::State;

/// 默认 FAT Redis（本机隧道）
const DEFAULT_HOST: &str = "127.0.0.1";
const DEFAULT_PORT: u16 = 16379;
const DEFAULT_PASSWORD: &str = "redis";
const DEFAULT_DB: i64 = 13;
const CONFIG_FILE: &str = "token-redis.json";
const LEGACY_CONFIG_FILE: &str = "token-redis-url";
const JWT_SECRET: &str = "Yupao*666";
const TOKEN_LIFETIME_SECS: u64 = 10_368_000;
const TOKEN_SOURCES: [&str; 2] = ["app", "pc"];
const REDIS_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const REDIS_RESPONSE_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TokenRedisConfig {
    /// 主机地址，不含端口
    pub host: String,
    pub port: u16,
    /// 账号，可为空
    pub username: String,
    pub password: String,
    pub db: i64,
}

impl Default for TokenRedisConfig {
    fn default() -> Self {
        Self {
            host: DEFAULT_HOST.into(),
            port: DEFAULT_PORT,
            username: String::new(),
            password: DEFAULT_PASSWORD.into(),
            db: DEFAULT_DB,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TokenRedisSettings {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub db: i64,
    /// 展示用地址：host:port
    pub address: String,
    pub is_default: bool,
}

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

#[derive(Debug, Deserialize)]
pub struct TokenRedisConfigInput {
    /// 主机地址（不含端口；若误填 `host:port` 会剥掉端口部分）
    pub host: String,
    /// 独立端口字段
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    pub db: i64,
}

#[tauri::command(async)]
pub fn token_get_redis_settings(state: State<Arc<AppState>>) -> TokenRedisSettings {
    to_settings(load_config(&state.app_dir))
}

/// 保存 Redis 配置（不测连）
#[tauri::command(async)]
pub fn token_save_redis_config(
    state: State<Arc<AppState>>,
    config: TokenRedisConfigInput,
) -> Result<TokenRedisSettings, String> {
    let normalized = normalize_config(config)?;
    save_config(&state.app_dir, &normalized)?;
    Ok(to_settings(normalized))
}

/// 测试连接并保存配置
#[tauri::command]
pub async fn token_connect_redis(
    state: State<'_, Arc<AppState>>,
    config: TokenRedisConfigInput,
) -> Result<TokenRedisSettings, String> {
    let normalized = normalize_config(config)?;
    let mut connection = open_connection(&normalized).await?;
    let pong: String = redis::cmd("PING")
        .query_async(&mut connection)
        .await
        .map_err(|error| format!("Redis PING 失败: {error}"))?;
    if !pong.eq_ignore_ascii_case("PONG") {
        return Err(format!("Redis 响应异常: {pong}"));
    }
    save_config(&state.app_dir, &normalized)?;
    Ok(to_settings(normalized))
}

pub async fn generate(
    state: &AppState,
    uid: &str,
) -> Result<TokenGenerationResult, String> {
    let uid = uid.trim();
    if uid.is_empty() {
        return Err("请输入 UID".into());
    }
    let uid_num = uid
        .parse::<u64>()
        .map_err(|_| "UID 必须是数字".to_string())?;

    let config = load_config(&state.app_dir);
    let mut connection = open_connection(&config).await?;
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

fn to_settings(config: TokenRedisConfig) -> TokenRedisSettings {
    let is_default = config == TokenRedisConfig::default();
    TokenRedisSettings {
        address: format!("{}:{}", config.host, config.port),
        host: config.host,
        port: config.port,
        username: config.username,
        password: config.password,
        db: config.db,
        is_default,
    }
}

fn normalize_config(input: TokenRedisConfigInput) -> Result<TokenRedisConfig, String> {
    let host_raw = input.host.trim();
    if host_raw.is_empty() {
        return Err("请填写 Redis 地址".into());
    }
    if host_raw.len() > 256 {
        return Err("Redis 地址过长".into());
    }
    if input.port == 0 {
        return Err("端口不能为 0".into());
    }
    // 地址若误带 :port，只取主机名；端口一律用独立字段
    let (host, _) = split_host_port(host_raw)?;
    let port = input.port;
    if !(0..=255).contains(&input.db) {
        return Err("库号需在 0~255".into());
    }
    Ok(TokenRedisConfig {
        host,
        port,
        username: input.username.trim().to_string(),
        password: input.password,
        db: input.db,
    })
}

/// 解析主机；若包含 `:port` 则一并拆出端口
fn split_host_port(raw: &str) -> Result<(String, Option<u16>), String> {
    let value = raw
        .trim()
        .trim_start_matches("redis://")
        .trim_start_matches("rediss://");
    let hostport = value.rsplit('@').next().unwrap_or(value);
    let hostport = hostport.split('/').next().unwrap_or(hostport).trim();
    if hostport.is_empty() {
        return Err("地址格式无效".into());
    }
    // IPv6 形如 [::1]:6379 暂不特殊处理；常见是 hostname / IPv4
    if let Some((host, port_text)) = hostport.rsplit_once(':') {
        if !host.is_empty() && port_text.chars().all(|c| c.is_ascii_digit()) {
            let port: u16 = port_text
                .parse()
                .map_err(|_| "端口必须是 1~65535 的数字".to_string())?;
            if port == 0 {
                return Err("端口不能为 0".into());
            }
            return Ok((host.to_string(), Some(port)));
        }
    }
    Ok((hostport.to_string(), None))
}

fn build_client(config: &TokenRedisConfig) -> Result<Client, String> {
    let info = ConnectionInfo {
        addr: ConnectionAddr::Tcp(config.host.clone(), config.port),
        redis: RedisConnectionInfo {
            db: config.db,
            username: if config.username.is_empty() {
                None
            } else {
                Some(config.username.clone())
            },
            password: if config.password.is_empty() {
                None
            } else {
                Some(config.password.clone())
            },
            ..Default::default()
        },
    };
    Client::open(info).map_err(|error| format!("Redis 连接创建失败: {error}"))
}

async fn open_connection(
    config: &TokenRedisConfig,
) -> Result<redis::aio::MultiplexedConnection, String> {
    let client = build_client(config)?;
    let cfg = AsyncConnectionConfig::new()
        .set_connection_timeout(REDIS_CONNECT_TIMEOUT)
        .set_response_timeout(REDIS_RESPONSE_TIMEOUT);
    client
        .get_multiplexed_async_connection_with_config(&cfg)
        .await
        .map_err(|error| {
            format!(
                "Redis 连接失败: {error}。目标 {}:{}。\
若长时间超时，多半是本机访问不到该端口（需公司 VPN / 内网 / SSH 隧道），不是账号密码问题",
                config.host, config.port
            )
        })
}

fn config_path(app_dir: &PathBuf) -> PathBuf {
    app_dir.join(CONFIG_FILE)
}

fn legacy_config_path(app_dir: &PathBuf) -> PathBuf {
    app_dir.join(LEGACY_CONFIG_FILE)
}

fn load_config(app_dir: &PathBuf) -> TokenRedisConfig {
    let path = config_path(app_dir);
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(config) = serde_json::from_str::<TokenRedisConfig>(&text) {
            if !config.host.trim().is_empty() && config.port > 0 {
                return config;
            }
        }
    }
    // 兼容旧版纯 URL 文件
    let legacy = legacy_config_path(app_dir);
    if let Ok(text) = std::fs::read_to_string(&legacy) {
        if let Some(config) = parse_legacy_url(text.trim()) {
            let _ = save_config(app_dir, &config);
            let _ = std::fs::remove_file(&legacy);
            return config;
        }
    }
    TokenRedisConfig::default()
}

fn save_config(app_dir: &PathBuf, config: &TokenRedisConfig) -> Result<(), String> {
    let path = config_path(app_dir);
    let text = serde_json::to_string_pretty(config).map_err(|error| error.to_string())?;
    std::fs::write(&path, text).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
            .map_err(|error| error.to_string())?;
    }
    // 清理旧文件
    let legacy = legacy_config_path(app_dir);
    if legacy.exists() {
        let _ = std::fs::remove_file(legacy);
    }
    Ok(())
}

fn parse_legacy_url(url: &str) -> Option<TokenRedisConfig> {
    if url.is_empty() {
        return None;
    }
    let client = Client::open(url).ok()?;
    let info = client.get_connection_info();
    let (host, port) = match &info.addr {
        ConnectionAddr::Tcp(host, port) | ConnectionAddr::TcpTls { host, port, .. } => {
            (host.clone(), *port)
        }
        _ => return None,
    };
    Some(TokenRedisConfig {
        host,
        port,
        username: info.redis.username.clone().unwrap_or_default(),
        password: info.redis.password.clone().unwrap_or_default(),
        db: info.redis.db,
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
