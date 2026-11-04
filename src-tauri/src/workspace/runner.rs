//! Collection Runner 的配置、目标展开、数据驱动与报告渲染。

use crate::workspace::model::{ApiSummary, WorkspaceTree};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const MAX_DATA_BYTES: usize = 5 * 1024 * 1024;
const MAX_DATA_ROWS: usize = 10_000;
pub const MAX_ITERATIONS: u32 = 1_000;
pub const MAX_DELAY_MS: u64 = 60_000;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunnerDataFormat {
    #[default]
    None,
    Csv,
    Json,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerConfig {
    pub run_id: String,
    pub collection_id: String,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default = "default_iterations")]
    pub iterations: u32,
    #[serde(default)]
    pub delay_ms: u64,
    #[serde(default)]
    pub stop_on_failure: bool,
    #[serde(default)]
    pub data_format: RunnerDataFormat,
    #[serde(default)]
    pub data_text: String,
}

fn default_iterations() -> u32 {
    1
}

impl RunnerConfig {
    pub fn normalize(&mut self) -> anyhow::Result<()> {
        if self.run_id.trim().is_empty() {
            anyhow::bail!("Runner 执行 ID 为空");
        }
        if self.collection_id.trim().is_empty() {
            anyhow::bail!("Runner 集合 ID 为空");
        }
        if self.data_text.len() > MAX_DATA_BYTES {
            anyhow::bail!("数据文件超过 5 MiB 限制");
        }
        self.iterations = self.iterations.clamp(1, MAX_ITERATIONS);
        self.delay_ms = self.delay_ms.min(MAX_DELAY_MS);
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerItemResult {
    pub iteration: u32,
    pub api_id: String,
    pub name: String,
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub status: Option<u16>,
    #[serde(default)]
    pub duration_ms: Option<f64>,
    pub assertions: usize,
    pub passed_assertions: usize,
    pub failed_assertions: usize,
    pub passed: bool,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerReport {
    pub run_id: String,
    pub target_name: String,
    pub started_at: u64,
    pub finished_at: u64,
    pub iterations: u32,
    pub data_rows: usize,
    pub total_requests: usize,
    pub completed_requests: usize,
    pub passed_requests: usize,
    pub failed_requests: usize,
    pub assertions: usize,
    pub passed_assertions: usize,
    pub failed_assertions: usize,
    pub cancelled: bool,
    pub stopped_early: bool,
    pub items: Vec<RunnerItemResult>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunnerProgress {
    pub run_id: String,
    pub completed: usize,
    pub total: usize,
    pub iteration: u32,
    pub current_name: String,
}

#[derive(Default)]
pub struct RunnerRegistry {
    inner: Mutex<HashMap<String, RunnerTaskState>>,
}

#[derive(Default)]
struct RunnerTaskState {
    current_exec_id: Option<String>,
    cancelled: bool,
}

impl RunnerRegistry {
    pub fn start(&self, run_id: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock();
        if inner.contains_key(run_id) {
            anyhow::bail!("Runner 已在执行");
        }
        inner.insert(run_id.to_string(), RunnerTaskState::default());
        Ok(())
    }

    pub fn set_current(&self, run_id: &str, exec_id: Option<String>) {
        if let Some(state) = self.inner.lock().get_mut(run_id) {
            state.current_exec_id = exec_id;
        }
    }

    pub fn cancel(&self, run_id: &str) -> (bool, Option<String>) {
        let mut inner = self.inner.lock();
        let Some(state) = inner.get_mut(run_id) else {
            return (false, None);
        };
        state.cancelled = true;
        (true, state.current_exec_id.clone())
    }

    pub fn is_cancelled(&self, run_id: &str) -> bool {
        self.inner
            .lock()
            .get(run_id)
            .is_none_or(|state| state.cancelled)
    }

    pub fn finish(&self, run_id: &str) {
        self.inner.lock().remove(run_id);
    }
}

pub fn parse_data_rows(config: &RunnerConfig) -> anyhow::Result<Vec<HashMap<String, String>>> {
    let text = config.data_text.trim();
    if text.is_empty() || matches!(config.data_format, RunnerDataFormat::None) {
        return Ok(Vec::new());
    }
    let rows = match config.data_format {
        RunnerDataFormat::None => Vec::new(),
        RunnerDataFormat::Csv => parse_csv(text)?,
        RunnerDataFormat::Json => parse_json(text)?,
    };
    if rows.len() > MAX_DATA_ROWS {
        anyhow::bail!("数据行数超过 {MAX_DATA_ROWS} 行限制");
    }
    Ok(rows)
}

fn parse_csv(text: &str) -> anyhow::Result<Vec<HashMap<String, String>>> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(text.as_bytes());
    let headers = reader.headers()?.clone();
    if headers.iter().any(|header| header.trim().is_empty()) {
        anyhow::bail!("CSV 表头不能为空");
    }
    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record?;
        let mut row = HashMap::new();
        for (header, value) in headers.iter().zip(record.iter()) {
            row.insert(header.trim().to_string(), value.to_string());
        }
        rows.push(row);
    }
    Ok(rows)
}

fn parse_json(text: &str) -> anyhow::Result<Vec<HashMap<String, String>>> {
    let value: serde_json::Value = serde_json::from_str(text)?;
    let values = match value {
        serde_json::Value::Array(values) => values,
        serde_json::Value::Object(_) => vec![value],
        _ => anyhow::bail!("JSON 数据必须是对象或对象数组"),
    };
    values
        .into_iter()
        .map(|value| {
            let serde_json::Value::Object(values) = value else {
                anyhow::bail!("JSON 数据数组中的每一项都必须是对象");
            };
            Ok(values
                .into_iter()
                .map(|(key, value)| {
                    let value = match value {
                        serde_json::Value::String(value) => value,
                        serde_json::Value::Null => String::new(),
                        value => value.to_string(),
                    };
                    (key, value)
                })
                .collect())
        })
        .collect()
}

pub fn select_apis(
    tree: &WorkspaceTree,
    config: &RunnerConfig,
) -> anyhow::Result<(String, Vec<ApiSummary>)> {
    let collection = tree
        .collections
        .iter()
        .find(|collection| collection.id == config.collection_id)
        .ok_or_else(|| anyhow::anyhow!("Runner 集合不存在"))?;

    let mut selected = Vec::new();
    let target_name = if let Some(folder_id) = config.folder_id.as_deref() {
        let folder = tree
            .folders
            .iter()
            .find(|folder| folder.id == folder_id && folder.collection_id == collection.id)
            .ok_or_else(|| anyhow::anyhow!("Runner 文件夹不存在"))?;
        append_folder_apis(tree, folder_id, &mut selected);
        format!("{} / {}", collection.name, folder.name)
    } else {
        let mut folders: Vec<_> = tree
            .folders
            .iter()
            .filter(|folder| folder.collection_id == collection.id && folder.parent_id.is_none())
            .collect();
        folders.sort_by_key(|folder| (folder.sort, folder.name.clone()));
        for folder in folders {
            append_folder_apis(tree, &folder.id, &mut selected);
        }
        append_direct_apis(tree, &collection.id, None, &mut selected);
        collection.name.clone()
    };
    if selected.is_empty() {
        anyhow::bail!("所选范围内没有可执行接口");
    }
    Ok((target_name, selected))
}

fn append_folder_apis(tree: &WorkspaceTree, folder_id: &str, selected: &mut Vec<ApiSummary>) {
    let mut visited = HashSet::new();
    append_folder_apis_inner(tree, folder_id, selected, &mut visited);
}

fn append_folder_apis_inner(
    tree: &WorkspaceTree,
    folder_id: &str,
    selected: &mut Vec<ApiSummary>,
    visited: &mut HashSet<String>,
) {
    if !visited.insert(folder_id.to_string()) {
        return;
    }
    let mut children: Vec<_> = tree
        .folders
        .iter()
        .filter(|folder| folder.parent_id.as_deref() == Some(folder_id))
        .collect();
    children.sort_by_key(|folder| (folder.sort, folder.name.clone()));
    for child in children {
        append_folder_apis_inner(tree, &child.id, selected, visited);
    }
    let collection_id = tree
        .folders
        .iter()
        .find(|folder| folder.id == folder_id)
        .map(|folder| folder.collection_id.as_str())
        .unwrap_or_default();
    append_direct_apis(tree, collection_id, Some(folder_id), selected);
}

fn append_direct_apis(
    tree: &WorkspaceTree,
    collection_id: &str,
    folder_id: Option<&str>,
    selected: &mut Vec<ApiSummary>,
) {
    let mut apis: Vec<_> = tree
        .apis
        .iter()
        .filter(|api| api.collection_id == collection_id && api.folder_id.as_deref() == folder_id)
        .cloned()
        .collect();
    apis.sort_by_key(|api| (api.sort, api.name.clone()));
    selected.extend(apis);
}

pub fn decode_cli_config(encoded: &str) -> anyhow::Result<RunnerConfig> {
    let bytes = URL_SAFE_NO_PAD.decode(encoded.trim())?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn render_html(report: &RunnerReport) -> String {
    let rows = report
        .items
        .iter()
        .map(|item| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{:.0} ms</td><td>{}/{}</td><td>{}</td></tr>",
                item.iteration,
                escape_html(&item.name),
                escape_html(&item.method),
                escape_html(&item.url),
                item.status.map(|value| value.to_string()).unwrap_or_else(|| "-".into()),
                item.duration_ms.unwrap_or_default(),
                item.passed_assertions,
                item.assertions,
                escape_html(item.error.as_deref().unwrap_or(if item.passed { "通过" } else { "失败" })),
            )
        })
        .collect::<String>();
    format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>PulseCap Runner</title><style>body{{font:14px system-ui;margin:32px;color:#202124}}h1{{font-size:20px}}.summary{{display:flex;gap:20px;margin:16px 0}}table{{border-collapse:collapse;width:100%}}th,td{{border:1px solid #ddd;padding:7px;text-align:left;vertical-align:top}}th{{background:#f5f5f5}}tr:nth-child(even){{background:#fafafa}}</style></head><body><h1>{}</h1><div class=\"summary\"><b>请求 {}/{}</b><span>通过 {}</span><span>失败 {}</span><span>断言 {}/{}</span></div><table><thead><tr><th>迭代</th><th>请求</th><th>方法</th><th>URL</th><th>状态</th><th>耗时</th><th>断言</th><th>结果</th></tr></thead><tbody>{}</tbody></table></body></html>",
        escape_html(&report.target_name),
        report.completed_requests,
        report.total_requests,
        report.passed_requests,
        report.failed_requests,
        report.passed_assertions,
        report.assertions,
        rows
    )
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::model::{ApiItem, Collection, FolderItem};

    #[test]
    fn cyclic_folders_do_not_recurse_forever_or_duplicate_apis() {
        let collection = Collection::new("demo".into());
        let collection_id = collection.id.clone();
        let folder = |id: &str, parent_id: &str| FolderItem {
            id: id.into(),
            collection_id: collection_id.clone(),
            parent_id: Some(parent_id.into()),
            name: id.into(),
            source_path: None,
            java_ref: None,
            description: String::new(),
            sort: 0,
        };
        let api_a = ApiItem::new_manual(collection.id.clone(), Some("a".into()), "A".into());
        let api_b = ApiItem::new_manual(collection.id.clone(), Some("b".into()), "B".into());
        let tree = WorkspaceTree {
            projects: Vec::new(),
            collections: vec![collection],
            folders: vec![folder("a", "b"), folder("b", "a")],
            apis: vec![ApiSummary::from(&api_a), ApiSummary::from(&api_b)],
            environments: Vec::new(),
            active_env_id: None,
            globals: Vec::new(),
            scripts: Vec::new(),
        };
        let mut selected = Vec::new();

        append_folder_apis(&tree, "a", &mut selected);

        assert_eq!(selected.len(), 2);
    }
}
