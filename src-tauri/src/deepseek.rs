use crate::state::AppState;
use crate::workspace::model::FieldDoc;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tauri::State;

const DEEPSEEK_API_URL: &str = "https://api.deepseek.com/chat/completions";
const DEEPSEEK_MODEL: &str = "deepseek-v4-flash";
const KEY_FILE: &str = "deepseek-api-key";

#[derive(Debug, Clone, Serialize)]
pub struct DeepSeekSettings {
    pub configured: bool,
    pub model: &'static str,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeepSeekMockInput {
    pub api_name: String,
    #[serde(default)]
    pub request_fields: Vec<FieldDoc>,
    #[serde(default)]
    pub current_body: String,
    #[serde(default)]
    pub target_shape: Option<String>,
    #[serde(default)]
    pub parameter_types: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeepSeekMockResult {
    pub body: String,
}

#[tauri::command(async)]
pub fn deepseek_get_settings(state: State<Arc<AppState>>) -> DeepSeekSettings {
    DeepSeekSettings {
        configured: read_api_key(&key_path(&state)).is_ok(),
        model: DEEPSEEK_MODEL,
    }
}

#[tauri::command(async)]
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
        std::fs::write(&path, api_key).map_err(|error| error.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(DeepSeekSettings {
        configured: !api_key.is_empty(),
        model: DEEPSEEK_MODEL,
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
    let target_shape = input.target_shape.as_deref().unwrap_or("object");
    if !matches!(target_shape, "object" | "array" | "value") {
        return Err("不支持的 AI Mock JSON 根类型".into());
    }
    let current_body = if input.current_body.trim().is_empty() {
        match target_shape {
            "array" => serde_json::json!([]),
            "value" => serde_json::Value::Null,
            _ => serde_json::json!({}),
        }
    } else {
        serde_json::from_str::<serde_json::Value>(&input.current_body)
            .map_err(|error| format!("当前 Body 不是合法 JSON：{error}"))?
    };
    let api_key = read_api_key(&key_path(&state)).map_err(|_| "请先在设置中配置 DeepSeek API Key".to_string())?;
    let schema = serde_json::to_value(&input.request_fields).map_err(|error| error.to_string())?;
    let user_prompt = serde_json::to_string_pretty(&serde_json::json!({
        "api_name": input.api_name,
        "request_fields": schema,
        "current_body": current_body,
        "target_shape": target_shape,
        "parameter_types": input.parameter_types,
    }))
    .map_err(|error| error.to_string())?;
    let output_instruction = match target_shape {
        "array" => "目标是 RPC 多参数数组。请返回 JSON 对象 {\"arguments\":[...]}，arguments 数组元素必须严格按 parameter_types 的顺序和数量生成。",
        "value" => "目标是 RPC 单标量或集合参数。请返回 JSON 对象 {\"value\":...}，value 的类型必须与 parameter_types[0] 一致。",
        _ => "请直接返回生成后的 JSON 请求对象。",
    };
    let payload = serde_json::json!({
        "model": DEEPSEEK_MODEL,
        "stream": false,
        "temperature": 0.7,
        "response_format": { "type": "json_object" },
        "messages": [
            {
                "role": "system",
                "content": format!("你是 API 测试数据生成器。根据接口请求字段、Java 类型、注释、枚举和校验约束生成一份真实合理的 JSON 测试数据。保留 current_body 中已有且有效的值，补齐或修正其余字段。{output_instruction} 必须只返回一个严格合法的 JSON 对象，不要 Markdown、代码围栏、解释或额外文字。")
            },
            { "role": "user", "content": user_prompt }
        ]
    });
    let response = reqwest::Client::builder()
        .timeout(Duration::from_secs(45))
        // 不继承进程环境变量中的代理，避免开着系统代理时自我回环或走失效代理
        .no_proxy()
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
        return Err(format!("DeepSeek 返回 HTTP {}：{message}", status.as_u16()));
    }
    let response: serde_json::Value =
        serde_json::from_str(&body).map_err(|error| format!("DeepSeek 响应格式错误：{error}"))?;
    let content = response
        .pointer("/choices/0/message/content")
        .and_then(|value| value.as_str())
        .ok_or_else(|| "DeepSeek 未返回 JSON 内容".to_string())?;
    let response_value = parse_json_content(content)?;
    if !response_value.is_object() {
        return Err("DeepSeek 返回的内容不是 JSON 对象".into());
    }
    let value = match target_shape {
        "array" => response_value
            .get("arguments")
            .filter(|value| value.is_array())
            .cloned()
            .ok_or_else(|| "DeepSeek 返回结果缺少 arguments 数组".to_string())?,
        "value" => response_value
            .get("value")
            .cloned()
            .ok_or_else(|| "DeepSeek 返回结果缺少 value".to_string())?,
        _ => response_value,
    };
    if target_shape == "array" && !input.parameter_types.is_empty() {
        let actual = value.as_array().map(Vec::len).unwrap_or_default();
        if actual != input.parameter_types.len() {
            return Err(format!(
                "DeepSeek 返回 {actual} 个参数，接口需要 {} 个",
                input.parameter_types.len()
            ));
        }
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
