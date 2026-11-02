use crate::state::AppState;
use crate::workspace::model::FieldDoc;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tauri::State;

const DEEPSEEK_API_URL: &str = "https://api.deepseek.com/chat/completions";
/// 默认模型：官方稳定型号，不硬编码猜测型号；可在设置中改为 deepseek-reasoner 等。
const DEFAULT_MODEL: &str = "deepseek-chat";
const KEY_FILE: &str = "deepseek-api-key";
const SETTINGS_FILE: &str = "deepseek-settings.json";

#[derive(Debug, Clone, Serialize)]
pub struct DeepSeekSettings {
    pub configured: bool,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DeepSeekModelConfig {
    model: String,
}

impl Default for DeepSeekModelConfig {
    fn default() -> Self {
        Self {
            model: DEFAULT_MODEL.into(),
        }
    }
}

fn settings_path(state: &AppState) -> PathBuf {
    state.app_dir.join(SETTINGS_FILE)
}

fn load_model(state: &AppState) -> String {
    std::fs::read_to_string(settings_path(state))
        .ok()
        .and_then(|text| serde_json::from_str::<DeepSeekModelConfig>(&text).ok())
        .map(|config| config.model)
        .filter(|model| !model.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_MODEL.into())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeepSeekMockInput {
    pub api_name: String,
    #[serde(default)]
    pub request_fields: Vec<FieldDoc>,
    #[serde(default)]
    pub current_body: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeepSeekMockResult {
    pub body: String,
}

#[tauri::command]
pub fn deepseek_get_settings(state: State<Arc<AppState>>) -> DeepSeekSettings {
    DeepSeekSettings {
        configured: read_api_key(&key_path(&state)).is_ok(),
        model: load_model(&state),
    }
}

/// 保存模型名（如 deepseek-chat / deepseek-reasoner）。
///
/// @author duanwei
#[tauri::command]
pub fn deepseek_save_model(
    state: State<Arc<AppState>>,
    model: String,
) -> Result<DeepSeekSettings, String> {
    let model = model.trim();
    if model.is_empty() || model.len() > 64 || !model.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') {
        return Err("模型名无效（仅允许字母数字、-、.，最长 64）".into());
    }
    let config = DeepSeekModelConfig {
        model: model.to_string(),
    };
    std::fs::write(
        settings_path(&state),
        serde_json::to_vec_pretty(&config).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    Ok(DeepSeekSettings {
        configured: read_api_key(&key_path(&state)).is_ok(),
        model: model.to_string(),
    })
}

#[tauri::command]
pub fn deepseek_save_api_key(
    state: State<Arc<AppState>>,
    api_key: String,
) -> Result<DeepSeekSettings, String> {
    let path = key_path(&state);
    let api_key = api_key.trim();
    if api_key.is_empty() {
        if path.exists() {
            std::fs::remove_file(&path).map_err(|error| error.to_string())?;
        }
    } else {
        // 先写后改权限存在窗口期，直接用 OpenOptions 带 mode 创建（仅 unix）
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&path)
                .and_then(|mut file| file.write_all(api_key.as_bytes()))
                .map_err(|error| error.to_string())?;
        }
        #[cfg(not(unix))]
        {
            std::fs::write(&path, api_key).map_err(|error| error.to_string())?;
        }
    }
    Ok(DeepSeekSettings {
        configured: !api_key.is_empty(),
        model: load_model(&state),
    })
}

#[tauri::command]
pub async fn deepseek_generate_json_mock(
    state: State<'_, Arc<AppState>>,
    input: DeepSeekMockInput,
) -> Result<DeepSeekMockResult, String> {
    if input.request_fields.len() > 2_000 {
        return Err("请求字段数量超过 2000，无法生成 Mock".into());
    }
    if input.current_body.len() > 1024 * 1024 {
        return Err("当前 JSON Body 超过 1 MiB，无法生成 Mock".into());
    }
    let current_body = if input.current_body.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str::<serde_json::Value>(&input.current_body)
            .map_err(|error| format!("当前 Body 不是合法 JSON：{error}"))?
    };
    let api_key = read_api_key(&key_path(&state)).map_err(|_| "请先在设置中配置 DeepSeek API Key".to_string())?;
    let model = load_model(&state);
    let schema = serde_json::to_value(&input.request_fields).map_err(|error| error.to_string())?;
    let user_prompt = serde_json::to_string_pretty(&serde_json::json!({
        "api_name": input.api_name,
        "request_fields": schema,
        "current_body": current_body,
    }))
    .map_err(|error| error.to_string())?;
    let payload = serde_json::json!({
        "model": model,
        "stream": false,
        "temperature": 0.7,
        "response_format": { "type": "json_object" },
        "messages": [
            {
                "role": "system",
                "content": "你是 API 测试数据生成器。根据接口请求字段、Java 类型、注释、枚举和校验约束生成一份真实合理的 JSON 请求对象。保留 current_body 中已有且有效的值，补齐或修正其余字段。必须只返回一个严格合法的 JSON 对象，不要 Markdown、代码围栏、解释或额外文字。"
            },
            { "role": "user", "content": user_prompt }
        ]
    });
    let response = reqwest::Client::builder()
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|error| error.to_string())?
        .post(DEEPSEEK_API_URL)
        .bearer_auth(api_key)
        .json(&payload)
        .send()
        .await
        .map_err(|error| format!("连接 DeepSeek 失败：{error}"))?;
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|error| format!("读取 DeepSeek 响应失败：{error}"))?;
    if !status.is_success() {
        let message = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|value| value.pointer("/error/message").and_then(|item| item.as_str()).map(str::to_string))
            .unwrap_or_else(|| body.chars().take(300).collect());
        return Err(format!(
            "DeepSeek 返回 HTTP {}（模型 {model}）：{message}",
            status.as_u16()
        ));
    }
    let response: serde_json::Value =
        serde_json::from_str(&body).map_err(|error| format!("DeepSeek 响应格式错误：{error}"))?;
    let content = response
        .pointer("/choices/0/message/content")
        .and_then(|value| value.as_str())
        .ok_or_else(|| "DeepSeek 未返回 JSON 内容".to_string())?;
    let value = parse_json_content(content)?;
    if !value.is_object() {
        return Err("DeepSeek 返回的内容不是 JSON 对象".into());
    }
    Ok(DeepSeekMockResult {
        body: serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?,
    })
}

fn key_path(state: &AppState) -> PathBuf {
    state.app_dir.join(KEY_FILE)
}

fn read_api_key(path: &PathBuf) -> anyhow::Result<String> {
    let value = std::fs::read_to_string(path)?.trim().to_string();
    if value.is_empty() {
        anyhow::bail!("DeepSeek API Key 为空");
    }
    Ok(value)
}

fn parse_json_content(content: &str) -> Result<serde_json::Value, String> {
    let trimmed = content.trim();
    let json = if trimmed.starts_with("```") {
        let mut lines = trimmed.lines();
        lines.next();
        let mut remaining = lines.collect::<Vec<_>>();
        if remaining.last().is_some_and(|line| line.trim() == "```") {
            remaining.pop();
        }
        remaining.join("\n")
    } else {
        trimmed.to_string()
    };
    serde_json::from_str(&json).map_err(|error| format!("DeepSeek 返回的 JSON 无法解析：{error}"))
}
