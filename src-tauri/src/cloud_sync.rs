use crate::rules::RuleSet;
use crate::state::{AppSettings, AppState};
use crate::workspace::http_client::RequestBody;
use crate::workspace::model::{StoredCookie, WorkspaceData};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::State;

const DEFAULT_SERVER_URL: &str = "http://118.24.80.208:8080";
const DEFAULT_PROJECT_NAME: &str = "pulsecap.workspace";
const SYNC_FORMAT: &str = "pulsecap-cloud-workspace";
const SYNC_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CloudSyncConfig {
    server_url: String,
    project_name: String,
    /// 强制 HTTPS：开启后非回环 http 地址被拒绝（自建无证书服务请勿开启）
    #[serde(default)]
    require_https: bool,
    #[serde(default)]
    user_id: Option<u64>,
    #[serde(default)]
    username: String,
    #[serde(default)]
    token: String,
    #[serde(default)]
    last_sync_at: Option<u64>,
}

impl Default for CloudSyncConfig {
    fn default() -> Self {
        Self {
            server_url: DEFAULT_SERVER_URL.into(),
            project_name: DEFAULT_PROJECT_NAME.into(),
            require_https: false,
            user_id: None,
            username: String::new(),
            token: String::new(),
            last_sync_at: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CloudSyncSettings {
    pub server_url: String,
    pub project_name: String,
    pub require_https: bool,
    pub username: String,
    pub logged_in: bool,
    pub last_sync_at: Option<u64>,
}

impl From<&CloudSyncConfig> for CloudSyncSettings {
    fn from(config: &CloudSyncConfig) -> Self {
        Self {
            server_url: config.server_url.clone(),
            project_name: config.project_name.clone(),
            require_https: config.require_https,
            username: config.username.clone(),
            logged_in: !config.token.trim().is_empty(),
            last_sync_at: config.last_sync_at,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CloudSyncResult {
    pub message: String,
    pub project_name: String,
    pub synced_at: u64,
    pub projects: usize,
    pub collections: usize,
    pub apis: usize,
    pub scripts: usize,
    pub environments: usize,
    pub cookies: usize,
    pub rules: usize,
    pub preferences: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CloudSyncPayload {
    format: String,
    version: u32,
    exported_at: u64,
    settings: AppSettings,
    rules: RuleSet,
    workspace: WorkspaceData,
    #[serde(default)]
    cookies: Vec<StoredCookie>,
    #[serde(default)]
    preferences: HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct LoginResponse {
    #[serde(default, rename = "userId")]
    user_id: Option<u64>,
    #[serde(default)]
    username: String,
    token: String,
}

#[derive(Debug, Deserialize)]
struct ApiResponse {
    code: i32,
    #[serde(default)]
    message: String,
    #[serde(default)]
    data: Option<serde_json::Value>,
}

#[tauri::command]
pub fn cloud_get_settings(state: State<Arc<AppState>>) -> CloudSyncSettings {
    let config = load_config(&config_path(&state)).unwrap_or_default();
    CloudSyncSettings::from(&config)
}

#[tauri::command]
pub fn cloud_save_settings(
    state: State<Arc<AppState>>,
    server_url: String,
    project_name: String,
    require_https: Option<bool>,
) -> Result<CloudSyncSettings, String> {
    let path = config_path(&state);
    let mut config = load_config(&path).unwrap_or_default();
    let require_https = require_https.unwrap_or(config.require_https);
    let normalized_server =
        normalize_server_url(&server_url, require_https).map_err(|error| error.to_string())?;
    let normalized_project =
        normalize_project_name(&project_name).map_err(|error| error.to_string())?;
    if config.server_url != normalized_server {
        clear_auth(&mut config);
    }
    config.server_url = normalized_server;
    config.project_name = normalized_project;
    config.require_https = require_https;
    save_config(&path, &config).map_err(|error| error.to_string())?;
    Ok(CloudSyncSettings::from(&config))
}

#[tauri::command]
pub async fn cloud_login(
    state: State<'_, Arc<AppState>>,
    server_url: String,
    project_name: String,
    username: String,
    password: String,
    require_https: Option<bool>,
) -> Result<CloudSyncSettings, String> {
    login(
        state.inner(),
        server_url,
        project_name,
        username,
        password,
        require_https,
    )
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn cloud_logout(state: State<Arc<AppState>>) -> Result<CloudSyncSettings, String> {
    let path = config_path(&state);
    let mut config = load_config(&path).unwrap_or_default();
    clear_auth(&mut config);
    save_config(&path, &config).map_err(|error| error.to_string())?;
    Ok(CloudSyncSettings::from(&config))
}

#[tauri::command]
pub async fn cloud_push(
    state: State<'_, Arc<AppState>>,
    preferences: HashMap<String, String>,
) -> Result<CloudSyncResult, String> {
    push(state.inner(), preferences)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn cloud_pull(state: State<'_, Arc<AppState>>) -> Result<CloudSyncResult, String> {
    pull(state.inner()).await.map_err(|error| error.to_string())
}

async fn login(
    state: &Arc<AppState>,
    server_url: String,
    project_name: String,
    username: String,
    password: String,
    require_https: Option<bool>,
) -> Result<CloudSyncSettings> {
    let require_https = require_https.unwrap_or(false);
    let server_url = normalize_server_url(&server_url, require_https)?;
    let project_name = normalize_project_name(&project_name)?;
    let username = username.trim();
    anyhow::ensure!(!username.is_empty(), "用户名不能为空");
    anyhow::ensure!(!password.is_empty(), "密码不能为空");

    let response = client()?
        .post(format!("{server_url}/api/auth/login"))
        .json(&serde_json::json!({ "username": username, "password": password }))
        .send()
        .await
        .context("无法连接云端服务")?;
    let status = response.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        anyhow::bail!("用户名或密码错误");
    }
    anyhow::ensure!(status.is_success(), "登录失败，服务端返回 {status}");
    let body: LoginResponse = response.json().await.context("登录响应格式错误")?;
    anyhow::ensure!(!body.token.trim().is_empty(), "登录响应缺少 token");

    let config = CloudSyncConfig {
        server_url,
        project_name,
        require_https,
        user_id: body.user_id,
        username: if body.username.trim().is_empty() {
            username.to_string()
        } else {
            body.username
        },
        token: body.token,
        last_sync_at: None,
    };
    save_config(&config_path(state), &config)?;
    Ok(CloudSyncSettings::from(&config))
}

async fn push(
    state: &Arc<AppState>,
    preferences: HashMap<String, String>,
) -> Result<CloudSyncResult> {
    let path = config_path(state);
    let config = authenticated_config(&path)?;
    let payload = CloudSyncPayload {
        format: SYNC_FORMAT.into(),
        version: SYNC_VERSION,
        exported_at: now_ms(),
        settings: state.settings.lock().clone(),
        rules: state.rules.snapshot(),
        workspace: cloud_workspace(state.workspace.snapshot()),
        cookies: state.workspace.list_cookies()?,
        preferences,
    };
    let response = client()?
        .post(sync_url(&config))
        .bearer_auth(&config.token)
        .json(&serde_json::json!({ "data": payload }))
        .send()
        .await
        .context("无法连接云端服务")?;
    ensure_sync_response(response).await?;
    let synced_at = now_ms();
    update_last_sync_at(&path, &config, synced_at)?;
    Ok(sync_result(
        "推送完成",
        &config.project_name,
        synced_at,
        &payload,
    ))
}

async fn pull(state: &Arc<AppState>) -> Result<CloudSyncResult> {
    let path = config_path(state);
    let config = authenticated_config(&path)?;
    let response = client()?
        .get(sync_url(&config))
        .bearer_auth(&config.token)
        .send()
        .await
        .context("无法连接云端服务")?;
    let data = ensure_sync_response(response)
        .await?
        .context("云端没有可拉取的数据")?;
    let mut payload: CloudSyncPayload =
        serde_json::from_value(data).context("云端同步包格式不兼容")?;
    validate_payload(&payload)?;

    // 覆盖前备份四类本地数据，应用失败时按同一份快照回滚
    let (previous_workspace, previous_cookies, previous_rules, previous_settings) =
        backup_before_pull(state)?;

    restore_local_workspace_fields(&previous_workspace, &mut payload.workspace);

    let apply_result = (|| -> Result<()> {
        state
            .workspace
            .replace_snapshot(payload.workspace.clone())?;
        state.workspace.replace_cookies(payload.cookies.clone())?;
        state.rules.save(payload.rules.clone())?;
        *state.settings.lock() = payload.settings.clone();
        state.save_settings()?;
        state.refresh_cookie_jar()?;
        Ok(())
    })();
    if let Err(error) = apply_result {
        let rollback_result = (|| -> Result<()> {
            state.workspace.replace_snapshot(previous_workspace)?;
            state.workspace.replace_cookies(previous_cookies)?;
            state.rules.save(previous_rules)?;
            *state.settings.lock() = previous_settings;
            state.save_settings()?;
            state.refresh_cookie_jar()?;
            Ok(())
        })();
        if let Err(rollback_error) = rollback_result {
            return Err(anyhow::anyhow!(
                "拉取应用失败：{error:#}；回滚本地数据失败：{rollback_error:#}"
            ));
        }
        return Err(error);
    }

    let synced_at = now_ms();
    update_last_sync_at(&path, &config, synced_at)?;
    Ok(sync_result(
        "拉取完成",
        &config.project_name,
        synced_at,
        &payload,
    ))
}

fn validate_payload(payload: &CloudSyncPayload) -> Result<()> {
    anyhow::ensure!(
        payload.format == SYNC_FORMAT,
        "云端数据不是 PulseCap 同步包"
    );
    anyhow::ensure!(payload.version == SYNC_VERSION, "云端同步包版本不受支持");
    anyhow::ensure!(payload.settings.port > 0, "云端抓包端口无效");
    // 条数硬上限：防止异常/被篡改的服务端用超大 payload 撑爆本地
    const MAX_ITEMS: usize = 50_000;
    anyhow::ensure!(
        payload.workspace.projects.len() <= MAX_ITEMS
            && payload.workspace.collections.len() <= MAX_ITEMS
            && payload.workspace.apis.len() <= MAX_ITEMS
            && payload.workspace.scripts.len() <= MAX_ITEMS
            && payload.workspace.environments.len() <= MAX_ITEMS
            && payload.cookies.len() <= MAX_ITEMS,
        "云端同步包条目数超过上限"
    );
    Ok(())
}

/// pull 覆盖前备份本地工作区、cookies、规则和设置到 app_dir/backups/。
///
/// @author duanwei
fn backup_before_pull(
    state: &AppState,
) -> Result<(WorkspaceData, Vec<StoredCookie>, RuleSet, AppSettings)> {
    let backup_dir = state.app_dir.join("backups");
    std::fs::create_dir_all(&backup_dir)?;
    let stamp = now_ms();
    let workspace = state.workspace.snapshot();
    let cookies = state.workspace.list_cookies()?;
    let rules = state.rules.snapshot();
    let settings = state.settings.lock().clone();

    let workspace_path = backup_dir.join(format!("workspace-before-pull-{stamp}.json"));
    std::fs::write(&workspace_path, serde_json::to_vec_pretty(&workspace)?)
        .with_context(|| format!("无法写入备份 {}", workspace_path.display()))?;
    let cookies_path = backup_dir.join(format!("cookies-before-pull-{stamp}.json"));
    std::fs::write(&cookies_path, serde_json::to_vec_pretty(&cookies)?)
        .with_context(|| format!("无法写入备份 {}", cookies_path.display()))?;
    let rules_path = backup_dir.join(format!("rules-before-pull-{stamp}.json"));
    std::fs::write(&rules_path, serde_json::to_vec_pretty(&rules)?)
        .with_context(|| format!("无法写入备份 {}", rules_path.display()))?;
    let settings_path = backup_dir.join(format!("settings-before-pull-{stamp}.json"));
    std::fs::write(&settings_path, serde_json::to_vec_pretty(&settings)?)
        .with_context(|| format!("无法写入备份 {}", settings_path.display()))?;
    Ok((workspace, cookies, rules, settings))
}

async fn ensure_sync_response(response: reqwest::Response) -> Result<Option<serde_json::Value>> {
    let status = response.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        anyhow::bail!("登录已失效，请重新登录");
    }
    anyhow::ensure!(status.is_success(), "云端服务返回 {status}");
    let body: ApiResponse = response.json().await.context("云端响应格式错误")?;
    anyhow::ensure!(
        body.code == 0,
        "{}",
        if body.message.trim().is_empty() {
            "云端同步失败"
        } else {
            body.message.as_str()
        }
    );
    Ok(body.data)
}

fn sync_result(
    action: &str,
    project_name: &str,
    synced_at: u64,
    payload: &CloudSyncPayload,
) -> CloudSyncResult {
    CloudSyncResult {
        message: format!(
            "{action}：{} 个项目、{} 个集合、{} 个接口、{} 个脚本",
            payload.workspace.projects.len(),
            payload.workspace.collections.len(),
            payload.workspace.apis.len(),
            payload.workspace.scripts.len()
        ),
        project_name: project_name.to_string(),
        synced_at,
        projects: payload.workspace.projects.len(),
        collections: payload.workspace.collections.len(),
        apis: payload.workspace.apis.len(),
        scripts: payload.workspace.scripts.len(),
        environments: payload.workspace.environments.len(),
        cookies: payload.cookies.len(),
        rules: payload.rules.hosts.len() + payload.rules.rewrites.len(),
        preferences: payload.preferences.clone(),
    }
}

fn cloud_workspace(mut workspace: WorkspaceData) -> WorkspaceData {
    for variable in &mut workspace.globals {
        variable.local_value = None;
    }
    for environment in &mut workspace.environments {
        for variable in &mut environment.variables {
            variable.local_value = None;
        }
    }
    for collection in &mut workspace.collections {
        collection.project_root = None;
    }
    for api in &mut workspace.apis {
        if let Some(options) = &mut api.options {
            options.ca_cert_path = None;
            options.client_identity_path = None;
        }
        match &mut api.body {
            RequestBody::Binary { path, .. } => path.clear(),
            RequestBody::Multipart { fields } => {
                for field in fields {
                    field.path = None;
                }
            }
            _ => {}
        }
        if let Some(source) = &mut api.source {
            source.file.clear();
        }
    }
    workspace
}

fn restore_local_workspace_fields(local: &WorkspaceData, incoming: &mut WorkspaceData) {
    for variable in &mut incoming.globals {
        variable.local_value = local
            .globals
            .iter()
            .find(|saved| saved.name == variable.name)
            .and_then(|saved| saved.local_value.clone());
    }
    for environment in &mut incoming.environments {
        if let Some(saved_environment) = local
            .environments
            .iter()
            .find(|saved| saved.id == environment.id)
        {
            for variable in &mut environment.variables {
                variable.local_value = saved_environment
                    .variables
                    .iter()
                    .find(|saved| saved.name == variable.name)
                    .and_then(|saved| saved.local_value.clone());
            }
        }
    }
    for collection in &mut incoming.collections {
        collection.project_root = local
            .collections
            .iter()
            .find(|saved| saved.id == collection.id)
            .and_then(|saved| saved.project_root.clone());
    }
    for api in &mut incoming.apis {
        let Some(saved) = local.apis.iter().find(|saved| saved.id == api.id) else {
            continue;
        };
        if let (Some(options), Some(saved_options)) = (&mut api.options, &saved.options) {
            options.ca_cert_path = saved_options.ca_cert_path.clone();
            options.client_identity_path = saved_options.client_identity_path.clone();
        }
        match (&mut api.body, &saved.body) {
            (
                RequestBody::Binary { path, .. },
                RequestBody::Binary {
                    path: saved_path, ..
                },
            ) => *path = saved_path.clone(),
            (
                RequestBody::Multipart { fields },
                RequestBody::Multipart {
                    fields: saved_fields,
                },
            ) => {
                for field in fields {
                    field.path = saved_fields
                        .iter()
                        .find(|saved_field| saved_field.name == field.name)
                        .and_then(|saved_field| saved_field.path.clone());
                }
            }
            _ => {}
        }
        if let (Some(source), Some(saved_source)) = (&mut api.source, &saved.source) {
            source.file = saved_source.file.clone();
        }
    }
}

fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent("PulseCap/0.2 CloudSync")
        .build()?)
}

fn sync_url(config: &CloudSyncConfig) -> String {
    let encoded: String =
        url::form_urlencoded::byte_serialize(config.project_name.as_bytes()).collect();
    format!("{}/api/sync/{encoded}", config.server_url)
}

fn authenticated_config(path: &Path) -> Result<CloudSyncConfig> {
    let config = load_config(path)?;
    anyhow::ensure!(!config.token.trim().is_empty(), "请先登录云端账号");
    Ok(config)
}

fn update_last_sync_at(path: &Path, expected: &CloudSyncConfig, synced_at: u64) -> Result<()> {
    let mut current = load_config(path)?;
    if current.token == expected.token
        && current.server_url == expected.server_url
        && current.project_name == expected.project_name
        && current.user_id == expected.user_id
        && current.username == expected.username
    {
        current.last_sync_at = Some(synced_at);
        save_config(path, &current)?;
    }
    Ok(())
}

fn normalize_server_url(value: &str, require_https: bool) -> Result<String> {
    let value = value.trim().trim_end_matches('/');
    anyhow::ensure!(!value.is_empty(), "服务端地址不能为空");
    let normalized = if value.contains("://") {
        value.to_string()
    } else if require_https {
        format!("https://{value}")
    } else {
        format!("http://{value}")
    };
    let parsed = url::Url::parse(&normalized).context("服务端地址格式错误")?;
    anyhow::ensure!(
        matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some(),
        "服务端地址仅支持 http 或 https"
    );
    if parsed.scheme() == "http" {
        let is_loopback = parsed
            .host_str()
            .map(|host| {
                host.eq_ignore_ascii_case("localhost")
                    || host
                        .parse::<std::net::IpAddr>()
                        .map(|ip| ip.is_loopback())
                        .unwrap_or(false)
            })
            .unwrap_or(false);
        if !is_loopback {
            anyhow::ensure!(
                !require_https,
                "已开启「使用 HTTPS」：http:// 明文地址被拒绝。自建服务无证书时请关闭该开关或配置证书"
            );
            // 未强制时给出醒目告警（自建服务兼容保留）
            tracing::warn!(
                "云同步使用明文 http（{}），登录密码与 token 将明文传输，建议改用 https",
                parsed.host_str().unwrap_or_default()
            );
        }
    }
    Ok(normalized)
}

fn normalize_project_name(value: &str) -> Result<String> {
    let normalized = value.trim();
    anyhow::ensure!(!normalized.is_empty(), "远端项目名称不能为空");
    anyhow::ensure!(normalized.len() <= 128, "远端项目名称不能超过 128 个字符");
    Ok(normalized.to_string())
}

fn config_path(state: &AppState) -> PathBuf {
    state.app_dir.join("cloud_sync.json")
}

fn load_config(path: &Path) -> Result<CloudSyncConfig> {
    if !path.exists() {
        return Ok(CloudSyncConfig::default());
    }
    let text = std::fs::read_to_string(path).context("无法读取云同步配置")?;
    serde_json::from_str(&text).context("云同步配置格式错误")
}

fn save_config(path: &Path, config: &CloudSyncConfig) -> Result<()> {
    // 先写后改权限存在窗口期，直接用 OpenOptions 带 mode 创建（仅 unix；Windows 说明见报告）
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(&serde_json::to_vec_pretty(config)?)
            .context("无法保存云同步配置")?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, serde_json::to_vec_pretty(config)?).context("无法保存云同步配置")?;
        Ok(())
    }
}

fn clear_auth(config: &mut CloudSyncConfig) {
    config.user_id = None;
    config.username.clear();
    config.token.clear();
    config.last_sync_at = None;
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> CloudSyncConfig {
        CloudSyncConfig {
            server_url: "https://sync.example.com".into(),
            project_name: "project-a".into(),
            require_https: true,
            user_id: Some(7),
            username: "alice".into(),
            token: "token-a".into(),
            last_sync_at: None,
        }
    }

    fn temp_config_path(test_name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pulsecap-cloud-sync-{test_name}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("cloud_sync.json")
    }

    #[test]
    fn update_last_sync_at_does_not_restore_logged_out_account() {
        let path = temp_config_path("logout");
        let original = test_config();
        save_config(&path, &original).unwrap();

        let mut current = load_config(&path).unwrap();
        clear_auth(&mut current);
        save_config(&path, &current).unwrap();

        update_last_sync_at(&path, &original, 123).unwrap();

        let saved = load_config(&path).unwrap();
        assert!(saved.token.is_empty());
        assert_eq!(saved.user_id, None);
        assert!(saved.username.is_empty());
        assert_eq!(saved.last_sync_at, None);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn update_last_sync_at_updates_matching_account() {
        let path = temp_config_path("matching");
        let original = test_config();
        save_config(&path, &original).unwrap();

        update_last_sync_at(&path, &original, 456).unwrap();

        let saved = load_config(&path).unwrap();
        assert_eq!(saved.last_sync_at, Some(456));
        assert_eq!(saved.token, original.token);
        assert_eq!(saved.server_url, original.server_url);
        assert_eq!(saved.project_name, original.project_name);
        assert_eq!(saved.user_id, original.user_id);
        assert_eq!(saved.username, original.username);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
