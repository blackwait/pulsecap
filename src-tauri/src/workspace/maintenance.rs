//! 跨集合维护能力：搜索替换与单文件备份迁移。

use crate::workspace::http_client::RequestBody;
use crate::workspace::model::{uid, ApiItem, Collection, Environment, FolderItem, WorkspaceData};
use regex::{NoExpand, Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize)]
pub struct SearchMatch {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub field: String,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReplaceResult {
    pub matched: usize,
    pub changed: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceArchive {
    pub format: String,
    pub version: u32,
    pub exported_at: u64,
    pub collection: Collection,
    pub folders: Vec<FolderItem>,
    pub apis: Vec<ApiItem>,
    pub environments: Vec<Environment>,
}

pub fn search(
    data: &WorkspaceData,
    collection_id: Option<&str>,
    query: &str,
    case_sensitive: bool,
) -> anyhow::Result<Vec<SearchMatch>> {
    let matcher = matcher(query, case_sensitive)?;
    let mut output = Vec::new();
    for collection in data
        .collections
        .iter()
        .filter(|item| collection_id.is_none() || collection_id == Some(item.id.as_str()))
    {
        collect_match(
            &mut output,
            &matcher,
            "collection",
            &collection.id,
            &collection.name,
            "name",
            &collection.name,
        );
        collect_match(
            &mut output,
            &matcher,
            "collection",
            &collection.id,
            &collection.name,
            "description",
            &collection.description,
        );
        for (name, value) in &collection.variables {
            collect_match(
                &mut output,
                &matcher,
                "collection",
                &collection.id,
                &collection.name,
                "variable.name",
                name,
            );
            collect_match(
                &mut output,
                &matcher,
                "collection",
                &collection.id,
                &collection.name,
                "variable.value",
                value,
            );
        }
        if let Some(auth) = &collection.auth {
            collect_serialized_matches(
                &mut output,
                &matcher,
                "collection",
                &collection.id,
                &collection.name,
                "auth",
                auth,
            );
        }
    }
    for folder in data.folders.iter().filter(|item| {
        collection_id.is_none() || collection_id == Some(item.collection_id.as_str())
    }) {
        collect_match(
            &mut output,
            &matcher,
            "folder",
            &folder.id,
            &folder.name,
            "name",
            &folder.name,
        );
        collect_match(
            &mut output,
            &matcher,
            "folder",
            &folder.id,
            &folder.name,
            "description",
            &folder.description,
        );
    }
    for api in data.apis.iter().filter(|item| {
        collection_id.is_none() || collection_id == Some(item.collection_id.as_str())
    }) {
        for (field, value) in api_strings(api) {
            collect_match(
                &mut output,
                &matcher,
                "api",
                &api.id,
                &api.name,
                field,
                value,
            );
            if output.len() >= 10_000 {
                return Ok(output);
            }
        }
        if let Some(auth) = &api.auth {
            collect_serialized_matches(
                &mut output,
                &matcher,
                "api",
                &api.id,
                &api.name,
                "auth",
                auth,
            );
        }
        if let Some(options) = &api.options {
            collect_serialized_matches(
                &mut output,
                &matcher,
                "api",
                &api.id,
                &api.name,
                "options",
                options,
            );
        }
        if let Some(schema) = &api.schema {
            collect_serialized_matches(
                &mut output,
                &matcher,
                "api",
                &api.id,
                &api.name,
                "schema",
                schema,
            );
        }
    }
    for environment in data
        .environments
        .iter()
        .filter(|item| collection_id.is_none() || item.collection_id.as_deref() == collection_id)
    {
        collect_match(
            &mut output,
            &matcher,
            "environment",
            &environment.id,
            &environment.name,
            "name",
            &environment.name,
        );
        for variable in &environment.variables {
            collect_match(
                &mut output,
                &matcher,
                "environment",
                &environment.id,
                &environment.name,
                "variable.name",
                &variable.name,
            );
            if variable.secret {
                collect_masked_match(
                    &mut output,
                    &matcher,
                    "environment",
                    &environment.id,
                    &environment.name,
                    "variable.value",
                    &variable.value,
                );
            } else {
                collect_match(
                    &mut output,
                    &matcher,
                    "environment",
                    &environment.id,
                    &environment.name,
                    "variable.value",
                    &variable.value,
                );
            }
        }
    }
    if collection_id.is_none() {
        for variable in &data.globals {
            collect_match(
                &mut output,
                &matcher,
                "global",
                "globals",
                "全局变量",
                "variable.name",
                &variable.name,
            );
            if variable.secret {
                collect_masked_match(
                    &mut output,
                    &matcher,
                    "global",
                    "globals",
                    "全局变量",
                    "variable.value",
                    &variable.value,
                );
            } else {
                collect_match(
                    &mut output,
                    &matcher,
                    "global",
                    "globals",
                    "全局变量",
                    "variable.value",
                    &variable.value,
                );
            }
        }
    }
    Ok(output)
}

pub fn replace(
    data: &mut WorkspaceData,
    collection_id: Option<&str>,
    query: &str,
    replacement: &str,
    case_sensitive: bool,
) -> anyhow::Result<ReplaceResult> {
    let matcher = matcher(query, case_sensitive)?;
    let matched = search(data, collection_id, query, case_sensitive)?.len();
    let mut changed = 0;
    for collection in data
        .collections
        .iter_mut()
        .filter(|item| collection_id.is_none() || collection_id == Some(item.id.as_str()))
    {
        changed += replace_one(&matcher, &mut collection.name, replacement);
        changed += replace_one(&matcher, &mut collection.description, replacement);
        let variables = std::mem::take(&mut collection.variables);
        collection.variables = variables
            .into_iter()
            .map(|(mut name, mut value)| {
                changed += replace_one(&matcher, &mut name, replacement);
                changed += replace_one(&matcher, &mut value, replacement);
                (name, value)
            })
            .collect();
        if let Some(auth) = &mut collection.auth {
            changed += replace_serialized(&matcher, auth, replacement);
        }
    }
    for folder in data.folders.iter_mut().filter(|item| {
        collection_id.is_none() || collection_id == Some(item.collection_id.as_str())
    }) {
        changed += replace_one(&matcher, &mut folder.name, replacement);
        changed += replace_one(&matcher, &mut folder.description, replacement);
    }
    for api in data.apis.iter_mut().filter(|item| {
        collection_id.is_none() || collection_id == Some(item.collection_id.as_str())
    }) {
        changed += replace_api(&matcher, api, replacement);
    }
    for environment in data
        .environments
        .iter_mut()
        .filter(|item| collection_id.is_none() || item.collection_id.as_deref() == collection_id)
    {
        changed += replace_one(&matcher, &mut environment.name, replacement);
        for variable in &mut environment.variables {
            changed += replace_one(&matcher, &mut variable.name, replacement);
            changed += replace_one(&matcher, &mut variable.value, replacement);
        }
    }
    if collection_id.is_none() {
        for variable in &mut data.globals {
            changed += replace_one(&matcher, &mut variable.name, replacement);
            changed += replace_one(&matcher, &mut variable.value, replacement);
        }
    }
    Ok(ReplaceResult { matched, changed })
}

pub fn export_collection(data: &WorkspaceData, collection_id: &str) -> anyhow::Result<String> {
    let collection = data
        .collections
        .iter()
        .find(|item| item.id == collection_id)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("集合不存在"))?;
    let archive = WorkspaceArchive {
        format: "pulsecap-workspace".into(),
        version: 1,
        exported_at: now_ms(),
        folders: data
            .folders
            .iter()
            .filter(|item| item.collection_id == collection_id)
            .cloned()
            .collect(),
        apis: data
            .apis
            .iter()
            .filter(|item| item.collection_id == collection_id)
            .cloned()
            .collect(),
        environments: data
            .environments
            .iter()
            .filter(|item| item.collection_id.as_deref() == Some(collection_id))
            .cloned()
            .collect(),
        collection,
    };
    Ok(serde_json::to_string_pretty(&archive)?)
}

pub fn import_collection(data: &mut WorkspaceData, content: &str) -> anyhow::Result<String> {
    // 上限降到 32MB 并校验 JSON 嵌套深度：serde_json 全量解析的内存放大明显
    anyhow::ensure!(content.len() <= 32 * 1024 * 1024, "备份文件不能超过 32 MB");
    let archive_value: serde_json::Value = serde_json::from_str(content)?;
    anyhow::ensure!(
        crate::workspace::pcas::json_depth(&archive_value) <= 64,
        "备份 JSON 嵌套超过 64 层"
    );
    let mut archive: WorkspaceArchive = serde_json::from_value(archive_value)?;
    anyhow::ensure!(
        archive.format == "pulsecap-workspace" && archive.version == 1,
        "不是受支持的 PulseCap 工作台备份"
    );
    anyhow::ensure!(archive.folders.len() <= 20_000, "备份中的文件夹过多");
    anyhow::ensure!(archive.apis.len() <= 100_000, "备份中的接口过多");

    let old_collection_id = archive.collection.id.clone();
    anyhow::ensure!(!old_collection_id.is_empty(), "备份集合 ID 为空");
    let collection_id = uid();
    archive.collection.id = collection_id.clone();
    archive.collection.name = unique_collection_name(data, &archive.collection.name);
    archive.collection.created_at = now_ms();
    archive.collection.updated_at = archive.collection.created_at;

    let folder_ids = archive
        .folders
        .iter()
        .map(|folder| (folder.id.clone(), uid()))
        .collect::<HashMap<_, _>>();
    for folder in &mut archive.folders {
        folder.id = folder_ids.get(&folder.id).cloned().unwrap_or_else(uid);
        folder.collection_id = collection_id.clone();
        folder.parent_id = folder
            .parent_id
            .as_ref()
            .and_then(|id| folder_ids.get(id).cloned());
    }
    for api in &mut archive.apis {
        api.id = uid();
        api.collection_id = collection_id.clone();
        api.folder_id = api
            .folder_id
            .as_ref()
            .and_then(|id| folder_ids.get(id).cloned());
        api.created_at = now_ms();
        api.updated_at = api.created_at;
    }
    for environment in &mut archive.environments {
        environment.id = uid();
        environment.collection_id = Some(collection_id.clone());
    }
    data.collections.push(archive.collection);
    data.folders.extend(archive.folders);
    data.apis.extend(archive.apis);
    data.environments.extend(archive.environments);
    Ok(collection_id)
}

fn matcher(query: &str, case_sensitive: bool) -> anyhow::Result<Regex> {
    anyhow::ensure!(!query.is_empty(), "搜索内容不能为空");
    anyhow::ensure!(query.len() <= 10_000, "搜索内容过长");
    Ok(RegexBuilder::new(&regex::escape(query))
        .case_insensitive(!case_sensitive)
        .build()?)
}

fn collect_match(
    output: &mut Vec<SearchMatch>,
    matcher: &Regex,
    kind: &str,
    id: &str,
    name: &str,
    field: &str,
    value: &str,
) {
    if let Some(found) = matcher.find(value) {
        let start = value[..found.start()]
            .char_indices()
            .rev()
            .nth(40)
            .map(|(index, _)| index)
            .unwrap_or(0);
        let end = value[found.end()..]
            .char_indices()
            .nth(80)
            .map(|(index, _)| found.end() + index)
            .unwrap_or(value.len());
        output.push(SearchMatch {
            kind: kind.into(),
            id: id.into(),
            name: name.into(),
            field: field.into(),
            preview: value[start..end].into(),
        });
    }
}

fn collect_masked_match(
    output: &mut Vec<SearchMatch>,
    matcher: &Regex,
    kind: &str,
    id: &str,
    name: &str,
    field: &str,
    value: &str,
) {
    if matcher.is_match(value) {
        output.push(SearchMatch {
            kind: kind.into(),
            id: id.into(),
            name: name.into(),
            field: field.into(),
            preview: "********".into(),
        });
    }
}

fn collect_serialized_matches<T: Serialize>(
    output: &mut Vec<SearchMatch>,
    matcher: &Regex,
    kind: &str,
    id: &str,
    name: &str,
    prefix: &str,
    value: &T,
) {
    let Ok(value) = serde_json::to_value(value) else {
        return;
    };
    collect_json_matches(output, matcher, kind, id, name, prefix, &value);
}

fn collect_json_matches(
    output: &mut Vec<SearchMatch>,
    matcher: &Regex,
    kind: &str,
    id: &str,
    name: &str,
    path: &str,
    value: &serde_json::Value,
) {
    match value {
        serde_json::Value::String(value) => {
            let sensitive = ["password", "secret", "token", "access_key", "api_key"]
                .iter()
                .any(|needle| path.to_ascii_lowercase().contains(needle));
            if sensitive {
                collect_masked_match(output, matcher, kind, id, name, path, value);
            } else {
                collect_match(output, matcher, kind, id, name, path, value);
            }
        }
        serde_json::Value::Array(values) => {
            for (index, value) in values.iter().enumerate() {
                collect_json_matches(
                    output,
                    matcher,
                    kind,
                    id,
                    name,
                    &format!("{path}[{index}]"),
                    value,
                );
            }
        }
        serde_json::Value::Object(values) => {
            for (key, value) in values {
                collect_json_matches(
                    output,
                    matcher,
                    kind,
                    id,
                    name,
                    &format!("{path}.{key}"),
                    value,
                );
            }
        }
        _ => {}
    }
}

fn api_strings(api: &ApiItem) -> Vec<(&'static str, &str)> {
    let mut output = vec![
        ("name", api.name.as_str()),
        ("url", api.url.as_str()),
        ("description", api.description.as_str()),
        ("pre_request_script", api.pre_request_script.as_str()),
        ("test_script", api.test_script.as_str()),
    ];
    for header in &api.headers {
        output.push(("header.name", &header.name));
        output.push(("header.value", &header.value));
    }
    for query in &api.query {
        output.push(("query.name", &query.name));
        output.push(("query.value", &query.value));
    }
    match &api.body {
        RequestBody::Raw { text, .. } => output.push(("body", text)),
        RequestBody::UrlEncoded { fields } => {
            for field in fields {
                output.push(("body.name", &field.name));
                output.push(("body.value", &field.value));
            }
        }
        RequestBody::Multipart { fields } => {
            for field in fields {
                output.push(("body.name", &field.name));
                output.push(("body.value", &field.value));
            }
        }
        RequestBody::GraphQl { query, variables } => {
            output.push(("body.query", query));
            output.push(("body.variables", variables));
        }
        RequestBody::Binary { path, .. } => output.push(("body.path", path)),
        RequestBody::None => {}
    }
    output
}

fn replace_api(matcher: &Regex, api: &mut ApiItem, replacement: &str) -> usize {
    let mut changed = 0;
    changed += replace_one(matcher, &mut api.name, replacement);
    changed += replace_one(matcher, &mut api.url, replacement);
    changed += replace_one(matcher, &mut api.description, replacement);
    changed += replace_one(matcher, &mut api.pre_request_script, replacement);
    changed += replace_one(matcher, &mut api.test_script, replacement);
    for header in &mut api.headers {
        changed += replace_one(matcher, &mut header.name, replacement);
        changed += replace_one(matcher, &mut header.value, replacement);
    }
    for query in &mut api.query {
        changed += replace_one(matcher, &mut query.name, replacement);
        changed += replace_one(matcher, &mut query.value, replacement);
    }
    match &mut api.body {
        RequestBody::Raw { text, .. } => changed += replace_one(matcher, text, replacement),
        RequestBody::UrlEncoded { fields } => {
            for field in fields {
                changed += replace_one(matcher, &mut field.name, replacement);
                changed += replace_one(matcher, &mut field.value, replacement);
            }
        }
        RequestBody::Multipart { fields } => {
            for field in fields {
                changed += replace_one(matcher, &mut field.name, replacement);
                changed += replace_one(matcher, &mut field.value, replacement);
            }
        }
        RequestBody::GraphQl { query, variables } => {
            changed += replace_one(matcher, query, replacement);
            changed += replace_one(matcher, variables, replacement);
        }
        RequestBody::Binary { path, .. } => changed += replace_one(matcher, path, replacement),
        RequestBody::None => {}
    }
    if let Some(auth) = &mut api.auth {
        changed += replace_serialized(matcher, auth, replacement);
    }
    if let Some(options) = &mut api.options {
        changed += replace_serialized(matcher, options, replacement);
    }
    if let Some(schema) = &mut api.schema {
        changed += replace_serialized(matcher, schema, replacement);
    }
    changed
}

fn replace_serialized<T>(matcher: &Regex, value: &mut T, replacement: &str) -> usize
where
    T: Serialize + for<'de> Deserialize<'de>,
{
    let Ok(mut json) = serde_json::to_value(&*value) else {
        return 0;
    };
    let changed = replace_json_strings(matcher, &mut json, replacement);
    if changed > 0 {
        if let Ok(next) = serde_json::from_value(json) {
            *value = next;
        } else {
            return 0;
        }
    }
    changed
}

fn replace_json_strings(
    matcher: &Regex,
    value: &mut serde_json::Value,
    replacement: &str,
) -> usize {
    match value {
        serde_json::Value::String(value) => replace_one(matcher, value, replacement),
        serde_json::Value::Array(values) => values
            .iter_mut()
            .map(|value| replace_json_strings(matcher, value, replacement))
            .sum(),
        serde_json::Value::Object(values) => values
            .values_mut()
            .map(|value| replace_json_strings(matcher, value, replacement))
            .sum(),
        _ => 0,
    }
}

fn replace_one(matcher: &Regex, value: &mut String, replacement: &str) -> usize {
    let count = matcher.find_iter(value).count();
    if count > 0 {
        *value = matcher
            .replace_all(value, NoExpand(replacement))
            .into_owned();
    }
    count
}

fn unique_collection_name(data: &WorkspaceData, requested: &str) -> String {
    if !data.collections.iter().any(|item| item.name == requested) {
        return requested.into();
    }
    for suffix in 2..=10_000 {
        let candidate = format!("{requested} ({suffix})");
        if !data.collections.iter().any(|item| item.name == candidate) {
            return candidate;
        }
    }
    format!("{requested} ({})", uid())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or(0)
}
