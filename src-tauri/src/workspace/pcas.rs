//! PCAS v1 传输模型与增量同步规则。

use crate::store::HeaderPair;
use crate::workspace::http_client::{QueryParam, RequestBody};
use crate::workspace::model::{ApiSchema, SourceRef};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const PCAS_VERSION: &str = "1.0";
pub const MAX_DOCUMENT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_JSON_DEPTH: usize = 64;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PcasDocument {
    pub pcas_version: String,
    pub project: PcasProject,
    /// 目标 PulseCap 项目。旧版插件不传时保持原有未归类行为。
    #[serde(default)]
    pub project_id: Option<String>,
    pub collection: PcasCollection,
    pub scope: PcasScope,
    #[serde(default)]
    pub environments: Vec<PcasEnvironment>,
    pub folders: Vec<PcasFolder>,
    pub apis: Vec<PcasApi>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PcasProject {
    pub name: String,
    pub root: String,
    #[serde(default)]
    pub vcs_branch: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PcasCollection {
    #[serde(default)]
    pub java_ref: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub variables: std::collections::HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PcasEnvironment {
    pub name: String,
    #[serde(default)]
    pub profile: Option<String>,
    pub source: String,
    #[serde(default)]
    pub variables: std::collections::HashMap<String, String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PcasScopeKind {
    Project,
    Directory,
    Controller,
    Method,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PcasScope {
    pub kind: PcasScopeKind,
    pub complete: bool,
    #[serde(default)]
    pub java_refs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PcasFolder {
    pub java_ref: String,
    #[serde(default)]
    pub parent_java_ref: Option<String>,
    pub name: String,
    #[serde(default)]
    pub source_path: Option<String>,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PcasApi {
    pub java_ref: String,
    pub hash: String,
    #[serde(default)]
    pub folder_java_ref: Option<String>,
    pub name: String,
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub query: Vec<QueryParam>,
    #[serde(default)]
    pub headers: Vec<HeaderPair>,
    #[serde(default)]
    pub body: RequestBody,
    #[serde(default)]
    pub schema: ApiSchema,
    pub source: SourceRef,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PcasApplyRequest {
    pub document: PcasDocument,
    #[serde(default)]
    pub selected_java_refs: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PcasChangeKind {
    Added,
    Changed,
    Removed,
    Unchanged,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PcasDiffItem {
    pub java_ref: String,
    pub name: String,
    pub kind: PcasChangeKind,
    pub existing_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PcasDiffSummary {
    pub collection_id: Option<String>,
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
    pub unchanged: usize,
    pub items: Vec<PcasDiffItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PcasApplyResult {
    pub collection_id: String,
    pub applied: usize,
    pub open_api_id: Option<String>,
    pub diff: PcasDiffSummary,
}

impl PcasDocument {
    pub fn validate(&self) -> anyhow::Result<()> {
        if self.pcas_version != PCAS_VERSION {
            anyhow::bail!("不支持的 PCAS 版本：{}", self.pcas_version);
        }
        validate_text("项目名", &self.project.name, 256, false)?;
        validate_text("项目根目录", &self.project.root, 4096, false)?;
        if let Some(project_id) = self.project_id.as_deref() {
            validate_text("目标项目 ID", project_id, 256, false)?;
        }
        validate_text("集合名", &self.collection.name, 256, false)?;
        if let Some(java_ref) = self.collection.java_ref.as_deref() {
            validate_class_ref(java_ref)?;
        }
        if self.folders.len() > 10_000 || self.apis.len() > 50_000 {
            anyhow::bail!("PCAS 文档项目数量超过限制");
        }
        if self.environments.len() > 256 {
            anyhow::bail!("PCAS 环境数量超过限制");
        }
        for environment in &self.environments {
            validate_text("环境名", &environment.name, 256, false)?;
            validate_text("环境来源", &environment.source, 4096, false)?;
            if environment.variables.len() > 512 {
                anyhow::bail!("PCAS 环境变量数量超过限制");
            }
        }

        let mut folder_refs = HashSet::new();
        let mut folder_parents = HashMap::new();
        for folder in &self.folders {
            validate_class_ref(&folder.java_ref)?;
            validate_text("文件夹名", &folder.name, 512, false)?;
            if !folder_refs.insert(folder.java_ref.as_str()) {
                anyhow::bail!("文件夹 java_ref 重复：{}", folder.java_ref);
            }
            folder_parents.insert(folder.java_ref.as_str(), folder.parent_java_ref.as_deref());
        }
        for folder in &self.folders {
            if folder
                .parent_java_ref
                .as_deref()
                .is_some_and(|parent| !folder_refs.contains(parent))
            {
                anyhow::bail!("文件夹父级不存在：{}", folder.java_ref);
            }
            if folder.parent_java_ref.as_deref() == Some(folder.java_ref.as_str()) {
                anyhow::bail!("文件夹不能以自身为父级：{}", folder.java_ref);
            }
            let mut visited = HashSet::from([folder.java_ref.as_str()]);
            let mut parent = folder.parent_java_ref.as_deref();
            while let Some(reference) = parent {
                if !visited.insert(reference) {
                    anyhow::bail!("文件夹父级存在循环：{}", folder.java_ref);
                }
                parent = folder_parents.get(reference).copied().flatten();
            }
        }

        let mut api_refs = HashSet::new();
        for api in &self.apis {
            validate_java_ref(&api.java_ref)?;
            validate_hash(&api.hash)?;
            validate_text("接口名", &api.name, 512, false)?;
            validate_text("接口 URL", &api.url, 16_384, false)?;
            if !matches!(
                api.method.as_str(),
                "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
            ) {
                anyhow::bail!("不支持的 HTTP 方法：{}", api.method);
            }
            if api
                .folder_java_ref
                .as_deref()
                .is_some_and(|folder| !folder_refs.contains(folder))
            {
                anyhow::bail!("接口引用的文件夹不存在：{}", api.java_ref);
            }
            if !api_refs.insert(api.java_ref.as_str()) {
                anyhow::bail!("接口 java_ref 重复：{}", api.java_ref);
            }
        }
        if self.scope.java_refs.len() > 10_000 {
            anyhow::bail!("同步 scope 超过限制");
        }
        Ok(())
    }
}

pub fn json_depth(value: &serde_json::Value) -> usize {
    match value {
        serde_json::Value::Array(items) => 1 + items.iter().map(json_depth).max().unwrap_or(0),
        serde_json::Value::Object(map) => 1 + map.values().map(json_depth).max().unwrap_or(0),
        _ => 1,
    }
}

pub fn is_in_scope(java_ref: &str, scope: &PcasScope) -> bool {
    if !scope.complete {
        return false;
    }
    if matches!(scope.kind, PcasScopeKind::Project) && scope.java_refs.is_empty() {
        return true;
    }
    let class_ref = java_ref.split_once('#').map(|(class, _)| class);
    scope
        .java_refs
        .iter()
        .any(|candidate| candidate == java_ref || class_ref.is_some_and(|class| candidate == class))
}

fn validate_java_ref(value: &str) -> anyhow::Result<()> {
    validate_text("java_ref", value, 2048, false)?;
    let (class, signature) = value
        .split_once('#')
        .ok_or_else(|| anyhow::anyhow!("java_ref 缺少 #：{value}"))?;
    if class.is_empty()
        || !signature.ends_with(')')
        || !signature.contains('(')
        || value.chars().any(char::is_whitespace)
    {
        anyhow::bail!("java_ref 格式无效：{value}");
    }
    Ok(())
}

fn validate_class_ref(value: &str) -> anyhow::Result<()> {
    validate_text("类 java_ref", value, 2048, false)?;
    if value.contains('#') || value.chars().any(char::is_whitespace) {
        anyhow::bail!("类 java_ref 格式无效：{value}");
    }
    Ok(())
}

fn validate_hash(value: &str) -> anyhow::Result<()> {
    let Some(hex) = value.strip_prefix("sha256:") else {
        anyhow::bail!("hash 必须使用 sha256 前缀");
    };
    if hex.len() != 64
        || !hex
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        anyhow::bail!("hash 必须是 64 位小写十六进制");
    }
    Ok(())
}

fn validate_text(label: &str, value: &str, max: usize, allow_empty: bool) -> anyhow::Result<()> {
    if (!allow_empty && value.trim().is_empty()) || value.len() > max || value.contains('\0') {
        anyhow::bail!("{label}无效");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document_with_folders(folders: serde_json::Value) -> PcasDocument {
        serde_json::from_value(serde_json::json!({
            "pcas_version": "1.0",
            "project": { "name": "demo", "root": "/demo" },
            "collection": { "name": "demo" },
            "scope": { "kind": "project", "complete": false },
            "folders": folders,
            "apis": []
        }))
        .expect("valid test document")
    }

    #[test]
    fn rejects_self_parent_and_folder_cycles() {
        let self_parent = document_with_folders(serde_json::json!([{
            "java_ref": "demo.A",
            "parent_java_ref": "demo.A",
            "name": "A"
        }]));
        assert!(self_parent.validate().is_err());

        let cycle = document_with_folders(serde_json::json!([
            { "java_ref": "demo.A", "parent_java_ref": "demo.B", "name": "A" },
            { "java_ref": "demo.B", "parent_java_ref": "demo.A", "name": "B" }
        ]));
        assert!(cycle.validate().is_err());
    }
}
