//! 工作台相关的 Tauri 命令。
//! 单独一个文件，避免和抓包命令（commands.rs）混在一起。

use crate::state::AppState;
use crate::store::HeaderPair;
use crate::workspace::http_client::{self, AuthSpec, RequestBody, RequestSpec, ResponseResult};
use crate::workspace::maintenance::{self, ReplaceResult, SearchMatch};
use crate::workspace::mock_server::{MockRequestLog, MockServerConfig, MockServerStatus};
use crate::workspace::model::*;
use crate::workspace::pcas::{PcasApplyRequest, PcasApplyResult, PcasDiffSummary, PcasDocument};
use crate::workspace::protocols::{
    self, GrpcSchema, GrpcSpec, MqttSpec, ProtoSource, ProtocolResult, SseSpec, WebSocketSpec,
};
use crate::workspace::rpc::{self, RpcResponseResult};
use crate::workspace::runner::{
    self, RunnerConfig, RunnerItemResult, RunnerProgress, RunnerReport,
};
use crate::workspace::script_engine::{self, ScriptInput, ScriptOutput, ScriptSendResult};
use crate::workspace::snippets::{self, CodeSnippet};
use crate::workspace::transfer::{self, ImportFormat, ImportResult};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};

#[derive(serde::Serialize)]
pub struct SessionImportResult {
    pub collection_id: String,
    pub api_ids: Vec<String>,
}

#[derive(serde::Serialize)]
pub struct SessionMatchResult {
    pub api_id: String,
    pub java_ref: String,
    pub missing_in_response: Vec<String>,
    pub undefined_in_dto: Vec<String>,
}

#[derive(serde::Serialize)]
pub struct SourceOpenResult {
    pub opened: bool,
    pub fallback: String,
}

#[tauri::command]
pub async fn ws_protocol_websocket(spec: WebSocketSpec) -> Result<ProtocolResult, String> {
    protocols::websocket(spec)
        .await
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub async fn ws_protocol_sse(spec: SseSpec) -> Result<ProtocolResult, String> {
    protocols::sse(spec)
        .await
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub async fn ws_protocol_mqtt(spec: MqttSpec) -> Result<ProtocolResult, String> {
    protocols::mqtt(spec)
        .await
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub async fn ws_protocol_grpc(spec: GrpcSpec) -> Result<ProtocolResult, String> {
    protocols::grpc_unary(spec)
        .await
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub async fn ws_send_rpc(spec: RpcSpec, timeout_ms: Option<u64>) -> Result<RpcResponseResult, String> {
    rpc::invoke(spec, timeout_ms.unwrap_or(30_000))
        .await
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command(async)]
pub fn ws_grpc_import_proto(sources: Vec<ProtoSource>) -> Result<GrpcSchema, String> {
    protocols::import_proto(sources).map_err(|error| format!("{error:#}"))
}

#[derive(serde::Serialize)]
pub struct GrpcWorkspaceImportResult {
    pub collection_id: String,
    pub api_ids: Vec<String>,
}

#[tauri::command(async)]
pub fn ws_import_grpc_schema(
    state: State<Arc<AppState>>,
    schema: GrpcSchema,
    endpoint: String,
    collection_id: Option<String>,
) -> Result<GrpcWorkspaceImportResult, String> {
    if schema.services.is_empty() {
        return Err("Proto/反射结果中没有服务".into());
    }
    let collection_id = match collection_id {
        Some(id) => id,
        None => state
            .workspace
            .create_collection("Protobuf RPC".into(), None)
            .map_err(|error| error.to_string())?
            .id,
    };
    let mut api_ids = Vec::new();
    for service in schema.services {
        for method in service.methods {
            let mut api = state
                .workspace
                .create_api(
                    collection_id.clone(),
                    None,
                    method.name.clone(),
                    Some("DUBBO".into()),
                    Some(format!("rpc://{}/{}", service.name, method.name)),
                )
                .map_err(|error| error.to_string())?;
            api.transport = ApiTransport::Dubbo;
            api.rpc = Some(RpcSpec {
                protocol: RpcProtocol::Triple,
                serialization: RpcSerialization::Protobuf,
                endpoint: endpoint.clone(),
                interface_name: service.name.clone(),
                method_name: method.name,
                parameter_types: vec![method.input_type],
                group: None,
                version: None,
                application: Some("pulsecap".into()),
                registry: None,
                metadata: HashMap::new(),
                descriptor_b64: Some(schema.descriptor_b64.clone()),
                streaming: method.client_streaming || method.server_streaming,
                request_json: if method.client_streaming { "[{}]".into() } else { "{}".into() },
            });
            let saved = state.workspace.save_api(api).map_err(|error| error.to_string())?;
            api_ids.push(saved.id);
        }
    }
    Ok(GrpcWorkspaceImportResult { collection_id, api_ids })
}

#[tauri::command]
pub async fn ws_grpc_reflect(endpoint: String, timeout_ms: u64) -> Result<GrpcSchema, String> {
    protocols::reflect_grpc(endpoint, timeout_ms)
        .await
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command(async)]
pub fn ws_get_tree(state: State<Arc<AppState>>) -> WorkspaceTree {
    state.workspace.tree()
}

#[tauri::command(async)]
pub fn ws_search_workspace(
    state: State<Arc<AppState>>,
    collection_id: Option<String>,
    query: String,
    case_sensitive: bool,
) -> Result<Vec<SearchMatch>, String> {
    maintenance::search(
        &state.workspace.snapshot(),
        collection_id.as_deref(),
        &query,
        case_sensitive,
    )
    .map_err(|error| format!("{error:#}"))
}

#[tauri::command(async)]
pub fn ws_replace_workspace(
    state: State<Arc<AppState>>,
    collection_id: Option<String>,
    query: String,
    replacement: String,
    case_sensitive: bool,
) -> Result<ReplaceResult, String> {
    state
        .workspace
        .with_data_mut(|data| {
            maintenance::replace(
                data,
                collection_id.as_deref(),
                &query,
                &replacement,
                case_sensitive,
            )
        })
        .map_err(|error| format!("{error:#}"))?
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command(async)]
pub fn ws_export_workspace_backup(
    state: State<Arc<AppState>>,
    collection_id: String,
) -> Result<String, String> {
    let content = maintenance::export_collection(&state.workspace.snapshot(), &collection_id)
        .map_err(|error| format!("{error:#}"))?;
    write_workspace_export(&state, "pulsecap.json", &content)
}

#[tauri::command(async)]
pub fn ws_import_workspace_backup(
    state: State<Arc<AppState>>,
    content: String,
) -> Result<String, String> {
    state
        .workspace
        .with_data_mut(|data| maintenance::import_collection(data, &content))
        .map_err(|error| format!("{error:#}"))?
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub async fn ws_start_mock_server(
    state: State<'_, Arc<AppState>>,
    config: MockServerConfig,
) -> Result<MockServerStatus, String> {
    let vars = state
        .workspace
        .resolve_vars(config.collection_id.as_deref());
    let snapshot = state.workspace.snapshot();
    let registry = state.mock_registry.clone();
    registry
        .start(config, snapshot, vars)
        .await
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub async fn ws_stop_mock_server(state: State<'_, Arc<AppState>>) -> Result<bool, String> {
    let registry = state.mock_registry.clone();
    Ok(registry.stop().await)
}

#[tauri::command(async)]
pub fn ws_get_mock_status(state: State<Arc<AppState>>) -> MockServerStatus {
    state.mock_registry.status()
}

#[tauri::command(async)]
pub fn ws_list_mock_logs(state: State<Arc<AppState>>) -> Vec<MockRequestLog> {
    state.mock_registry.logs()
}

#[tauri::command(async)]
pub fn ws_clear_mock_logs(state: State<Arc<AppState>>) -> usize {
    state.mock_registry.clear_logs()
}

#[tauri::command(async)]
pub fn ws_export_collection_docs(
    state: State<Arc<AppState>>,
    collection_id: String,
    format: String,
) -> Result<String, String> {
    let snapshot = state.workspace.snapshot();
    let collection = snapshot
        .collections
        .iter()
        .find(|item| item.id == collection_id)
        .ok_or_else(|| "集合不存在".to_string())?;
    let folders = snapshot
        .folders
        .iter()
        .filter(|item| item.collection_id == collection_id)
        .cloned()
        .collect::<Vec<_>>();
    let apis = snapshot
        .apis
        .iter()
        .filter(|item| item.collection_id == collection_id)
        .cloned()
        .collect::<Vec<_>>();
    let (extension, content) = match format.as_str() {
        "markdown" | "md" => (
            "docs.md",
            crate::workspace::documentation::markdown(collection, &folders, &apis),
        ),
        "html" => (
            "docs.html",
            crate::workspace::documentation::html(collection, &folders, &apis),
        ),
        _ => return Err("文档仅支持 Markdown 或 HTML".into()),
    };
    write_workspace_export(&state, extension, &content)
}

#[tauri::command(async)]
pub fn ws_import_content(
    state: State<Arc<AppState>>,
    format: String,
    file_name: String,
    content: String,
) -> Result<ImportResult, String> {
    let format = ImportFormat::parse(&format).map_err(|error| error.to_string())?;
    state
        .workspace
        .with_data_mut(|data| transfer::import_into(data, format, &file_name, &content))
        .map_err(|error| format!("{error:#}"))?
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command(async)]
pub fn ws_import_curl(
    state: State<Arc<AppState>>,
    content: String,
    collection_id: Option<String>,
) -> Result<ImportResult, String> {
    state
        .workspace
        .with_data_mut(|data| transfer::import_curl_into(data, &content, collection_id))
        .map_err(|error| format!("{error:#}"))?
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command(async)]
pub fn ws_export_collection(
    state: State<Arc<AppState>>,
    collection_id: String,
    format: String,
) -> Result<String, String> {
    let tree = state.workspace.tree();
    let collection = tree
        .collections
        .iter()
        .find(|item| item.id == collection_id)
        .ok_or_else(|| "集合不存在".to_string())?;
    let folders = tree
        .folders
        .iter()
        .filter(|item| item.collection_id == collection_id)
        .cloned()
        .collect::<Vec<_>>();
    let apis = tree
        .apis
        .iter()
        .filter(|item| item.collection_id == collection_id)
        .map(|item| {
            state
                .workspace
                .get_api(&item.id)
                .ok_or_else(|| format!("接口不存在: {}", item.id))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let (extension, content) = match format.trim().to_ascii_lowercase().as_str() {
        "postman" | "postman_collection" => (
            "postman_collection.json",
            serde_json::to_string_pretty(&transfer::export_postman(collection, &folders, &apis))
                .map_err(|error| error.to_string())?,
        ),
        "openapi" => (
            "openapi.json",
            serde_json::to_string_pretty(&transfer::export_openapi(collection, &folders, &apis))
                .map_err(|error| error.to_string())?,
        ),
        _ => return Err("集合仅支持导出 Postman 或 OpenAPI".into()),
    };
    write_workspace_export(&state, extension, &content)
}

#[tauri::command(async)]
pub fn ws_export_request(
    state: State<Arc<AppState>>,
    api_id: String,
    format: String,
) -> Result<String, String> {
    let api = state
        .workspace
        .get_api(&api_id)
        .ok_or_else(|| "接口不存在".to_string())?;
    match format.trim().to_ascii_lowercase().as_str() {
        "curl" => write_workspace_export(&state, "curl.sh", &transfer::export_curl(&api)),
        _ => Err("单请求当前仅支持导出 cURL".into()),
    }
}

#[tauri::command(async)]
pub fn ws_generate_code_snippets(
    state: State<Arc<AppState>>,
    api_id: String,
) -> Result<Vec<CodeSnippet>, String> {
    let api = state
        .workspace
        .get_api(&api_id)
        .ok_or_else(|| "接口不存在".to_string())?;
    Ok(snippets::generate(&api))
}

fn write_workspace_export(
    state: &State<Arc<AppState>>,
    extension: &str,
    content: &str,
) -> Result<String, String> {
    let export_dir = state.app_dir.join("exports");
    std::fs::create_dir_all(&export_dir).map_err(|error| error.to_string())?;
    let path = export_dir.join(format!("workspace-{}.{}", unix_time_ms(), extension));
    std::fs::write(&path, content).map_err(|error| error.to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command(async)]
pub fn ws_sessions_to_requests(
    state: State<Arc<AppState>>,
    session_ids: Vec<String>,
    collection_id: Option<String>,
) -> Result<SessionImportResult, String> {
    if session_ids.is_empty() || session_ids.len() > 500 {
        return Err("请选择 1 到 500 条抓包会话".into());
    }
    let sessions = session_ids
        .iter()
        .map(|id| {
            state
                .store
                .get(id)
                .ok_or_else(|| format!("抓包会话不存在: {id}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    state
        .workspace
        .with_data_mut(|data| -> anyhow::Result<SessionImportResult> {
            let target_id = match collection_id.as_deref() {
                Some(id) if data.collections.iter().any(|item| item.id == id) => id.to_string(),
                Some(_) => return Err(anyhow::anyhow!("目标集合不存在")),
                None => ensure_capture_collection(data),
            };
            let mut next_sort = data
                .apis
                .iter()
                .filter(|api| api.collection_id == target_id && api.folder_id.is_none())
                .map(|api| api.sort)
                .max()
                .unwrap_or(0);
            let mut api_ids = Vec::with_capacity(sessions.len());
            for session in &sessions {
                let mut api = api_from_session(session, &target_id);
                let existing = data.apis.iter().position(|item| {
                    item.collection_id == target_id
                        && captured_api_key(item) == captured_api_key(&api)
                });
                if let Some(index) = existing {
                    let current = &mut data.apis[index];
                    current.method = api.method;
                    current.url = api.url;
                    current.headers = api.headers;
                    current.query = api.query;
                    current.body = api.body;
                    current.schema = api.schema;
                    current.updated_at = api.updated_at;
                    api_ids.push(current.id.clone());
                } else {
                    next_sort += 1;
                    api.sort = next_sort;
                    api_ids.push(api.id.clone());
                    data.apis.push(api);
                }
            }
            Ok(SessionImportResult {
                collection_id: target_id,
                api_ids,
            })
        })
        .map_err(|error| format!("{error:#}"))?
        .map_err(|error| format!("{error:#}"))
}

const CAPTURE_COLLECTION_NAME: &str = "抓包会话";

fn captured_api_key(api: &ApiItem) -> String {
    let normalized_url = url::Url::parse(&api.url)
        .map(|url| {
            let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
            let port = url.port().map(|value| format!(":{value}")).unwrap_or_default();
            let path = if url.path().len() > 1 {
                url.path().trim_end_matches('/')
            } else {
                url.path()
            };
            format!("{host}{port}{path}")
        })
        .unwrap_or_else(|_| api.url.split('?').next().unwrap_or(&api.url).trim_end_matches('/').into());
    format!("{} {normalized_url}", api.method.to_ascii_uppercase())
}

fn ensure_capture_collection(data: &mut WorkspaceData) -> String {
    let candidates: Vec<String> = data
        .collections
        .iter()
        .filter(|collection| is_auto_capture_collection(&collection.name))
        .map(|collection| collection.id.clone())
        .collect();
    let target_id = data
        .collections
        .iter()
        .find(|collection| collection.name == CAPTURE_COLLECTION_NAME)
        .map(|collection| collection.id.clone())
        .or_else(|| candidates.first().cloned())
        .unwrap_or_else(|| {
            let mut collection = Collection::new(CAPTURE_COLLECTION_NAME.into());
            collection.sort = data
                .collections
                .iter()
                .filter(|item| item.project_id.is_none())
                .map(|item| item.sort)
                .max()
                .unwrap_or(0)
                + 1;
            let id = collection.id.clone();
            data.collections.push(collection);
            id
        });
    if let Some(collection) = data.collections.iter_mut().find(|item| item.id == target_id) {
        collection.name = CAPTURE_COLLECTION_NAME.into();
        collection.updated_at = unix_time_ms();
    }

    let duplicate_ids: std::collections::HashSet<String> = candidates
        .into_iter()
        .filter(|id| id != &target_id)
        .collect();
    let duplicate_collections: Vec<Collection> = data
        .collections
        .iter()
        .filter(|collection| duplicate_ids.contains(&collection.id))
        .cloned()
        .collect();
    if let Some(target) = data.collections.iter_mut().find(|item| item.id == target_id) {
        for duplicate in &duplicate_collections {
            merge_capture_collection(target, duplicate);
        }
    }

    let mut capture_ids = duplicate_ids.clone();
    capture_ids.insert(target_id.clone());
    let mut merged_apis = Vec::with_capacity(data.apis.len());
    let mut api_by_key: HashMap<String, usize> = HashMap::new();
    for mut api in std::mem::take(&mut data.apis) {
        if !capture_ids.contains(&api.collection_id) {
            merged_apis.push(api);
            continue;
        }
        api.collection_id = target_id.clone();
        let key = captured_api_key(&api);
        if let Some(index) = api_by_key.get(&key).copied() {
            merge_capture_api(&mut merged_apis[index], api);
        } else {
            api_by_key.insert(key, merged_apis.len());
            merged_apis.push(api);
        }
    }
    data.apis = merged_apis;
    for folder in data
        .folders
        .iter_mut()
        .filter(|folder| duplicate_ids.contains(&folder.collection_id))
    {
        folder.collection_id = target_id.clone();
    }
    for environment in data.environments.iter_mut().filter(|environment| {
        environment
            .collection_id
            .as_ref()
            .is_some_and(|id| duplicate_ids.contains(id))
    }) {
        environment.collection_id = Some(target_id.clone());
    }
    data.collections
        .retain(|collection| !duplicate_ids.contains(&collection.id));
    target_id
}

fn merge_capture_collection(target: &mut Collection, duplicate: &Collection) {
    merge_text(&mut target.description, &duplicate.description);
    merge_text(&mut target.pre_request_script, &duplicate.pre_request_script);
    if target.auth.is_none() {
        target.auth = duplicate.auth.clone();
    }
    if target.project_id.is_none() {
        target.project_id = duplicate.project_id.clone();
    }
    for (name, value) in &duplicate.variables {
        target.variables.entry(name.clone()).or_insert_with(|| value.clone());
    }
    for operation in &duplicate.pre_request_operations {
        if !target
            .pre_request_operations
            .iter()
            .any(|item| item.id == operation.id)
        {
            target.pre_request_operations.push(operation.clone());
        }
    }
    target.created_at = target.created_at.min(duplicate.created_at);
    target.updated_at = target.updated_at.max(duplicate.updated_at);
}

fn merge_capture_api(target: &mut ApiItem, duplicate: ApiItem) {
    let duplicate_is_newer = duplicate.updated_at > target.updated_at;
    let mut duplicate_schema = duplicate.schema.clone();
    if duplicate_is_newer {
        target.method = duplicate.method.clone();
        target.url = duplicate.url.clone();
        target.headers = duplicate.headers.clone();
        target.query = duplicate.query.clone();
        target.body = duplicate.body.clone();
        if is_default_capture_api_name(&target.name, &target.method) {
            target.name = duplicate.name.clone();
        }
    }
    merge_text(&mut target.description, &duplicate.description);
    merge_text(&mut target.pre_request_script, &duplicate.pre_request_script);
    merge_text(&mut target.test_script, &duplicate.test_script);
    if target.auth.is_none() {
        target.auth = duplicate.auth;
    }
    if target.options.is_none() {
        target.options = duplicate.options;
    }
    for operation in duplicate.pre_request_operations {
        if !target
            .pre_request_operations
            .iter()
            .any(|item| item.id == operation.id)
        {
            target.pre_request_operations.push(operation);
        }
    }
    match (&mut target.schema, &mut duplicate_schema) {
        (None, Some(schema)) => target.schema = Some(std::mem::take(schema)),
        (Some(target_schema), Some(schema)) => {
            if schema.request_example.is_some()
                && (duplicate_is_newer || target_schema.request_example.is_none())
            {
                target_schema.request_example = schema.request_example.clone();
            }
            if schema.response_example.is_some()
                && (duplicate_is_newer || target_schema.response_example.is_none())
            {
                target_schema.response_example = schema.response_example.clone();
            }
            if target_schema.request_fields.is_empty() {
                target_schema.request_fields = std::mem::take(&mut schema.request_fields);
            }
            if target_schema.response_fields.is_empty() {
                target_schema.response_fields = std::mem::take(&mut schema.response_fields);
            }
            for example in std::mem::take(&mut schema.examples) {
                if !target_schema.examples.iter().any(|item| item.id == example.id) {
                    target_schema.examples.push(example);
                }
            }
        }
        _ => {}
    }
    target.created_at = target.created_at.min(duplicate.created_at);
    target.updated_at = target.updated_at.max(duplicate.updated_at);
}

fn merge_text(target: &mut String, incoming: &str) {
    let incoming = incoming.trim();
    if incoming.is_empty() || target.contains(incoming) {
        return;
    }
    if !target.trim().is_empty() {
        target.push_str("\n\n");
    }
    target.push_str(incoming);
}

fn is_default_capture_api_name(name: &str, method: &str) -> bool {
    name.starts_with(&format!("{} ", method.to_ascii_uppercase()))
}

fn is_auto_capture_collection(name: &str) -> bool {
    name == CAPTURE_COLLECTION_NAME
        || name
            .strip_prefix(&format!("{CAPTURE_COLLECTION_NAME} "))
            .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit()))
}

#[tauri::command(async)]
pub fn ws_match_session_to_api(
    state: State<Arc<AppState>>,
    session_id: String,
) -> Result<SessionMatchResult, String> {
    let session = state
        .store
        .get(&session_id)
        .ok_or_else(|| "抓包会话不存在".to_string())?;
    state
        .workspace
        .with_data_mut(|data| -> anyhow::Result<SessionMatchResult> {
            let session_path = url::Url::parse(&session.url)
                .map(|url| url.path().to_string())
                .unwrap_or_else(|_| session.path.clone());
            let api = data
                .apis
                .iter_mut()
                .filter(|api| {
                    api.java_ref.is_some()
                        && api.method.eq_ignore_ascii_case(&session.method)
                        && path_matches(&api.url, &session_path)
                })
                .max_by_key(|api| path_specificity(&api.url))
                .ok_or_else(|| anyhow::anyhow!("未找到 method/path 匹配且带 java_ref 的接口"))?;
            let request_example =
                redact_captured_body(&session.req_headers, session.req_body_text.as_deref());
            let response_example =
                redact_captured_body(&session.res_headers, session.res_body_text.as_deref());
            api.headers = session_request_headers(&session.req_headers);
            api.body = session_request_body(&session.req_headers, request_example.as_deref());
            let schema = api.schema.get_or_insert_with(ApiSchema::default);
            schema.request_example = request_example;
            schema.response_example = response_example;
            let actual_fields = session
                .res_body_text
                .as_deref()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
                .map(|value| json_field_paths(&value))
                .unwrap_or_default();
            let dto_fields = schema
                .response_fields
                .iter()
                .filter(|field| !field.deprecated)
                .map(|field| field.path.clone())
                .collect::<std::collections::HashSet<_>>();
            let missing_in_response = dto_fields
                .difference(&actual_fields)
                .cloned()
                .collect::<Vec<_>>();
            let undefined_in_dto = actual_fields
                .difference(&dto_fields)
                .cloned()
                .collect::<Vec<_>>();
            Ok(SessionMatchResult {
                api_id: api.id.clone(),
                java_ref: api.java_ref.clone().unwrap_or_default(),
                missing_in_response,
                undefined_in_dto,
            })
        })
        .map_err(|error| format!("{error:#}"))?
        .map_err(|error| format!("{error:#}"))
}

fn api_from_session(session: &crate::store::SessionDetail, collection_id: &str) -> ApiItem {
    let mut api = ApiItem::new_manual(
        collection_id.into(),
        None,
        format!("{} {}", session.method, session.path),
    );
    api.method = session.method.to_ascii_uppercase();
    if let Ok(mut url) = url::Url::parse(&session.url) {
        api.query = url
            .query_pairs()
            .map(|(name, value)| http_client::QueryParam {
                name: name.into_owned(),
                value: value.into_owned(),
                enabled: true,
                required: false,
                sync_state: None,
            })
            .collect();
        url.set_query(None);
        api.url = url.to_string();
    } else {
        api.url = session.url.clone();
    }
    let request_example =
        redact_captured_body(&session.req_headers, session.req_body_text.as_deref());
    let response_example =
        redact_captured_body(&session.res_headers, session.res_body_text.as_deref());
    api.headers = session_request_headers(&session.req_headers);
    api.body = session_request_body(&session.req_headers, request_example.as_deref());
    let mut schema = ApiSchema::default();
    schema.request_example = request_example;
    schema.response_example = response_example;
    api.schema = Some(schema);
    api
}

fn session_request_headers(headers: &[crate::store::HeaderPair]) -> Vec<crate::store::HeaderPair> {
    headers
        .iter()
        .filter(|header| {
            ![
                "host",
                "content-length",
                "connection",
                "proxy-connection",
                "accept-encoding",
                "authorization",
                "proxy-authorization",
                "cookie",
                "set-cookie",
                "x-api-key",
                "api-key",
                "x-auth-token",
            ]
            .iter()
            .any(|name| header.name.eq_ignore_ascii_case(name))
        })
        .cloned()
        .collect()
}

fn redact_captured_body(
    headers: &[crate::store::HeaderPair],
    body: Option<&str>,
) -> Option<String> {
    const REDACTED: &str = "***REDACTED***";
    let body = body?;
    let content_type = headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case("content-type"))
        .map(|header| header.value.to_ascii_lowercase())
        .unwrap_or_default();

    if content_type.contains("json") || body.trim_start().starts_with(['{', '[']) {
        if let Ok(mut value) = serde_json::from_str::<serde_json::Value>(body) {
            fn redact(value: &mut serde_json::Value) {
                match value {
                    serde_json::Value::Object(object) => {
                        for (name, value) in object {
                            if is_sensitive_field_name(name) {
                                *value = serde_json::Value::String(REDACTED.into());
                            } else {
                                redact(value);
                            }
                        }
                    }
                    serde_json::Value::Array(values) => values.iter_mut().for_each(redact),
                    _ => {}
                }
            }
            redact(&mut value);
            return serde_json::to_string_pretty(&value).ok();
        }
    }

    if content_type.contains("application/x-www-form-urlencoded") {
        let mut serializer = url::form_urlencoded::Serializer::new(String::new());
        for (name, value) in url::form_urlencoded::parse(body.as_bytes()) {
            serializer.append_pair(
                &name,
                if is_sensitive_field_name(&name) {
                    REDACTED
                } else {
                    &value
                },
            );
        }
        return Some(serializer.finish());
    }

    Some(body.into())
}

fn is_sensitive_field_name(name: &str) -> bool {
    let normalized = name.trim().to_ascii_lowercase().replace(['-', '.'], "_");
    normalized == "authorization"
        || normalized == "cookie"
        || normalized == "password"
        || normalized == "passwd"
        || normalized == "secret"
        || normalized == "token"
        || normalized.ends_with("_token")
        || normalized == "api_key"
        || normalized.ends_with("_secret")
        || normalized.ends_with("_password")
}

fn session_request_body(headers: &[crate::store::HeaderPair], body: Option<&str>) -> RequestBody {
    let Some(text) = body.filter(|value| !value.is_empty()) else {
        return RequestBody::None;
    };
    let content_type = headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case("content-type"))
        .map(|header| header.value.clone())
        .unwrap_or_else(|| "text/plain".into());
    RequestBody::Raw {
        content_type,
        text: text.into(),
    }
}

fn path_matches(api_url: &str, actual_path: &str) -> bool {
    let api_path = api_path(api_url);
    let expected = api_path.trim_matches('/').split('/').collect::<Vec<_>>();
    let actual = actual_path.trim_matches('/').split('/').collect::<Vec<_>>();
    expected.len() == actual.len()
        && expected.iter().zip(actual).all(|(left, right)| {
            (left.starts_with('{') && left.ends_with('}'))
                || left.starts_with(':')
                || left == &right
        })
}

fn path_specificity(api_url: &str) -> usize {
    api_path(api_url)
        .split('/')
        .filter(|part| {
            !part.is_empty()
                && !(part.starts_with('{') && part.ends_with('}'))
                && !part.starts_with(':')
        })
        .count()
}

fn api_path(api_url: &str) -> String {
    if let Some(index) = api_url.find("}}") {
        return api_url[index + 2..]
            .split('?')
            .next()
            .unwrap_or("/")
            .to_string();
    }
    url::Url::parse(api_url)
        .map(|url| url.path().to_string())
        .unwrap_or_else(|_| api_url.split('?').next().unwrap_or(api_url).into())
        .replace("%7B", "{")
        .replace("%7D", "}")
}

fn json_field_paths(value: &serde_json::Value) -> std::collections::HashSet<String> {
    fn walk(value: &serde_json::Value, path: &str, output: &mut std::collections::HashSet<String>) {
        match value {
            serde_json::Value::Object(object) => {
                for (name, value) in object {
                    let child = if path.is_empty() {
                        name.clone()
                    } else {
                        format!("{path}.{name}")
                    };
                    walk(value, &child, output);
                }
            }
            serde_json::Value::Array(values) => {
                let child = format!("{path}[]");
                if let Some(value) = values.first() {
                    walk(value, &child, output);
                } else {
                    output.insert(child);
                }
            }
            _ if !path.is_empty() => {
                output.insert(path.into());
            }
            _ => {}
        }
    }
    let mut output = std::collections::HashSet::new();
    walk(value, "", &mut output);
    output
}

#[tauri::command(async)]
pub fn ws_get_api(state: State<Arc<AppState>>, id: String) -> Result<ApiItem, String> {
    state
        .workspace
        .get_api(&id)
        .ok_or_else(|| "接口不存在".to_string())
}

#[tauri::command(async)]
pub fn ws_create_project(
    state: State<Arc<AppState>>,
    name: String,
) -> Result<WorkspaceProject, String> {
    state
        .workspace
        .create_project(name)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_rename_project(
    state: State<Arc<AppState>>,
    id: String,
    name: String,
) -> Result<(), String> {
    state
        .workspace
        .rename_project(&id, name)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_delete_project(state: State<Arc<AppState>>, id: String) -> Result<(), String> {
    state
        .workspace
        .delete_project(&id)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_save_script(
    state: State<Arc<AppState>>,
    script: ScriptLibraryItem,
) -> Result<ScriptLibraryItem, String> {
    state
        .workspace
        .save_script(script)
        .map_err(|error| error.to_string())
}

#[tauri::command(async)]
pub fn ws_delete_script(state: State<Arc<AppState>>, id: String) -> Result<(), String> {
    state
        .workspace
        .delete_script(&id)
        .map_err(|error| error.to_string())
}

#[tauri::command(async)]
pub fn ws_reorder_scripts(
    state: State<Arc<AppState>>,
    project_id: Option<String>,
    ordered_ids: Vec<String>,
) -> Result<Vec<ScriptLibraryItem>, String> {
    state
        .workspace
        .reorder_scripts(project_id.as_deref(), &ordered_ids)
        .map_err(|error| error.to_string())
}

#[tauri::command(async)]
pub fn ws_set_pre_request_script(
    state: State<Arc<AppState>>,
    scope: String,
    id: String,
    script: String,
) -> Result<(), String> {
    state
        .workspace
        .set_pre_request_script(&scope, &id, script)
        .map_err(|error| error.to_string())
}

#[tauri::command(async)]
pub fn ws_set_pre_request_operations(
    state: State<Arc<AppState>>,
    scope: String,
    id: String,
    operations: Vec<PreRequestOperation>,
) -> Result<(), String> {
    state
        .workspace
        .set_pre_request_operations(&scope, &id, operations)
        .map_err(|error| error.to_string())
}

#[tauri::command(async)]
pub fn ws_create_collection(
    state: State<Arc<AppState>>,
    name: String,
    project_id: Option<String>,
) -> Result<Collection, String> {
    let project_id = project_id
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    state
        .workspace
        .create_collection(name, project_id)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_rename_collection(
    state: State<Arc<AppState>>,
    id: String,
    name: String,
) -> Result<(), String> {
    state
        .workspace
        .rename_collection(&id, name)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_move_collection(
    state: State<Arc<AppState>>,
    id: String,
    target_index: usize,
) -> Result<(), String> {
    state
        .workspace
        .move_collection(&id, target_index)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_save_collection(
    state: State<Arc<AppState>>,
    collection: Collection,
) -> Result<Collection, String> {
    state
        .workspace
        .save_collection(collection)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_delete_collection(state: State<Arc<AppState>>, id: String) -> Result<(), String> {
    state
        .workspace
        .delete_collection(&id)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_create_folder(
    state: State<Arc<AppState>>,
    collection_id: String,
    parent_id: Option<String>,
    name: String,
) -> Result<FolderItem, String> {
    state
        .workspace
        .create_folder(collection_id, parent_id, name)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_rename_folder(
    state: State<Arc<AppState>>,
    id: String,
    name: String,
) -> Result<(), String> {
    state
        .workspace
        .rename_folder(&id, name)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_delete_folder(state: State<Arc<AppState>>, id: String) -> Result<(), String> {
    state
        .workspace
        .delete_folder(&id)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_create_api(
    state: State<Arc<AppState>>,
    collection_id: String,
    folder_id: Option<String>,
    name: String,
    method: Option<String>,
    url: Option<String>,
) -> Result<ApiItem, String> {
    state
        .workspace
        .create_api(collection_id, folder_id, name, method, url)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_save_api(state: State<Arc<AppState>>, api: ApiItem) -> Result<ApiItem, String> {
    state.workspace.save_api(api).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_delete_apis(state: State<Arc<AppState>>, ids: Vec<String>) -> Result<usize, String> {
    state.workspace.delete_apis(&ids).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_move_api(
    state: State<Arc<AppState>>,
    id: String,
    collection_id: String,
    folder_id: Option<String>,
    target_index: usize,
) -> Result<(), String> {
    state
        .workspace
        .move_api(&id, collection_id, folder_id, target_index)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_move_folder(
    state: State<Arc<AppState>>,
    id: String,
    collection_id: String,
    parent_id: Option<String>,
    target_index: usize,
) -> Result<(), String> {
    state
        .workspace
        .move_folder(&id, collection_id, parent_id, target_index)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_duplicate_api(
    state: State<Arc<AppState>>,
    id: String,
    collection_id: Option<String>,
    folder_id: Option<String>,
) -> Result<ApiItem, String> {
    state
        .workspace
        .duplicate_api(&id, collection_id, folder_id)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_duplicate_folder(
    state: State<Arc<AppState>>,
    id: String,
    collection_id: Option<String>,
    parent_id: Option<String>,
) -> Result<FolderItem, String> {
    state
        .workspace
        .duplicate_folder(&id, collection_id, parent_id)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_duplicate_collection(
    state: State<Arc<AppState>>,
    id: String,
) -> Result<Collection, String> {
    state
        .workspace
        .duplicate_collection(&id)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_save_environment(
    state: State<Arc<AppState>>,
    env: Environment,
) -> Result<Environment, String> {
    state
        .workspace
        .save_environment(env)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_delete_environment(state: State<Arc<AppState>>, id: String) -> Result<(), String> {
    state
        .workspace
        .delete_environment(&id)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_set_active_env(state: State<Arc<AppState>>, id: Option<String>) -> Result<(), String> {
    state
        .workspace
        .set_active_env(id)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_save_globals(state: State<Arc<AppState>>, globals: Vec<EnvVar>) -> Result<(), String> {
    state
        .workspace
        .save_globals(globals)
        .map_err(|e| e.to_string())
}

/// 返回当前生效的变量表，供前端做 {{var}} 高亮与未定义提示。
#[tauri::command(async)]
pub fn ws_resolve_vars(
    state: State<Arc<AppState>>,
    collection_id: Option<String>,
) -> std::collections::HashMap<String, String> {
    state.workspace.resolve_vars(collection_id.as_deref())
}

#[tauri::command(async)]
pub fn ws_list_history(
    state: State<Arc<AppState>>,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<HistoryEntry>, String> {
    state
        .workspace
        .list_history(&query, limit.unwrap_or(200))
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_clear_history(state: State<Arc<AppState>>) -> Result<usize, String> {
    state.workspace.clear_history().map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_list_cookies(state: State<Arc<AppState>>) -> Result<Vec<StoredCookie>, String> {
    state.workspace.list_cookies().map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_save_cookie(
    state: State<Arc<AppState>>,
    cookie: StoredCookie,
) -> Result<StoredCookie, String> {
    let saved = state
        .workspace
        .save_cookie(cookie)
        .map_err(|e| e.to_string())?;
    state.refresh_cookie_jar().map_err(|e| e.to_string())?;
    Ok(saved)
}

#[tauri::command(async)]
pub fn ws_delete_cookie(state: State<Arc<AppState>>, id: String) -> Result<(), String> {
    state
        .workspace
        .delete_cookie(&id)
        .map_err(|e| e.to_string())?;
    state.refresh_cookie_jar().map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn ws_clear_cookies(state: State<Arc<AppState>>) -> Result<usize, String> {
    let removed = state.workspace.clear_cookies().map_err(|e| e.to_string())?;
    state.refresh_cookie_jar().map_err(|e| e.to_string())?;
    Ok(removed)
}

#[tauri::command(async)]
pub fn ws_get_pcas_config(state: State<Arc<AppState>>) -> crate::pcas_server::PcasServerConfig {
    crate::pcas_server::PcasServerConfig {
        address: format!("http://127.0.0.1:{}", crate::pcas_server::PCAS_PORT),
        token: state.pcas_token.clone(),
        protocol_version: crate::workspace::pcas::PCAS_VERSION,
    }
}

#[tauri::command(async)]
pub fn ws_preview_pcas_import(
    state: State<Arc<AppState>>,
    document: PcasDocument,
) -> Result<PcasDiffSummary, String> {
    state
        .workspace
        .preview_pcas_import(&document)
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command(async)]
pub fn ws_apply_pcas_import(
    state: State<Arc<AppState>>,
    request: PcasApplyRequest,
) -> Result<PcasApplyResult, String> {
    state
        .workspace
        .apply_pcas_import(&request.document, request.selected_java_refs.as_deref())
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub async fn ws_open_source(
    state: State<'_, Arc<AppState>>,
    api_id: String,
) -> Result<SourceOpenResult, String> {
    let api = state
        .workspace
        .get_api(&api_id)
        .ok_or_else(|| "接口不存在".to_string())?;
    let java_ref = api
        .java_ref
        .clone()
        .ok_or_else(|| "手写接口没有源码定位信息".to_string())?;
    let source = api.source.ok_or_else(|| "接口缺少源码位置".to_string())?;
    let project_root = state
        .workspace
        .tree()
        .collections
        .into_iter()
        .find(|collection| collection.id == api.collection_id)
        .and_then(|collection| collection.project_root)
        .ok_or_else(|| "集合缺少 Java 项目路径".to_string())?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        // 本地 IDEA 桥接，绝不走环境变量代理
        .no_proxy()
        .build()
        .map_err(|error| error.to_string())?;
    let payload = serde_json::to_string(&serde_json::json!({
        "project_root": project_root,
        "file": source.file,
        "line": source.line,
        "java_ref": java_ref,
    }))
    .map_err(|error| error.to_string())?;
    let opened = client
        .post("http://127.0.0.1:9082/v1/pcas/open")
        .bearer_auth(&state.pcas_token)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(payload)
        .send()
        .await
        .is_ok_and(|response| response.status().is_success());
    Ok(SourceOpenResult {
        opened,
        fallback: java_ref,
    })
}

/// 发送请求。前端传 exec_id，可用 ws_cancel_request 取消。
#[tauri::command]
pub async fn ws_send_request(
    state: State<'_, Arc<AppState>>,
    spec: RequestSpec,
    collection_id: Option<String>,
    api_id: Option<String>,
    run_tests: Option<bool>,
    pre_request_script: Option<String>,
    pre_request_operations: Option<Vec<PreRequestOperation>>,
    inherit_parent_pre_request_operations: Option<bool>,
    test_script: Option<String>,
) -> Result<ResponseResult, String> {
    send_workspace_request(
        state.inner().clone(),
        spec,
        collection_id,
        api_id,
        pre_request_script,
        pre_request_operations,
        inherit_parent_pre_request_operations,
        test_script,
        run_tests.unwrap_or(true),
    )
    .await
}

#[tauri::command]
pub async fn ws_oauth2_authorize(
    flow_id: String,
    auth: AuthSpec,
    timeout_secs: Option<u64>,
) -> Result<AuthSpec, String> {
    crate::workspace::oauth2::authorize(&flow_id, auth, timeout_secs.unwrap_or(180))
        .await
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub async fn ws_oauth2_acquire(auth: AuthSpec) -> Result<AuthSpec, String> {
    crate::workspace::oauth2::acquire(auth)
        .await
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub async fn ws_oauth2_refresh(auth: AuthSpec) -> Result<AuthSpec, String> {
    crate::workspace::oauth2::refresh(auth)
        .await
        .map_err(|error| format!("{error:#}"))
}

#[tauri::command(async)]
pub fn ws_oauth2_cancel(flow_id: String) -> bool {
    crate::workspace::oauth2::cancel(&flow_id)
}

async fn send_workspace_request(
    state: Arc<AppState>,
    mut spec: RequestSpec,
    collection_id: Option<String>,
    api_id: Option<String>,
    draft_pre_request_script: Option<String>,
    draft_pre_request_operations: Option<Vec<PreRequestOperation>>,
    draft_inherit_parent_pre_request_operations: Option<bool>,
    draft_test_script: Option<String>,
    run_tests: bool,
) -> Result<ResponseResult, String> {
    let started_at = unix_time_ms();
    let root_exec_id = spec.exec_id.clone();
    let mut history_request = spec.clone();
    history_request.vars.clear();
    let api = api_id.as_deref().and_then(|id| state.workspace.get_api(id));
    let history_name = api
        .as_ref()
        .map(|item| item.name.clone())
        .unwrap_or_else(|| spec.url.clone());
    let api_pre_request_script = draft_pre_request_script.unwrap_or_else(|| {
        api.as_ref()
            .map(|item| item.pre_request_script.clone())
            .unwrap_or_default()
    });
    let api_pre_request_operations = draft_pre_request_operations.unwrap_or_else(|| {
        api.as_ref()
            .map(|item| item.pre_request_operations.clone())
            .unwrap_or_default()
    });
    let inherit_parent_pre_request_operations = draft_inherit_parent_pre_request_operations
        .unwrap_or_else(|| {
            api.as_ref()
                .map(|item| item.inherit_parent_pre_request_operations)
                .unwrap_or(true)
        });
    let mut pre_request_scripts = if inherit_parent_pre_request_operations {
        state
            .workspace
            .inherited_pre_request_scripts(collection_id.as_deref())
            .map_err(|error| error.to_string())?
    } else {
        Vec::new()
    };
    pre_request_scripts.extend(
        state
            .workspace
            .resolve_pre_request_operations(
                &api_pre_request_script,
                &api_pre_request_operations,
            )
            .map_err(|error| error.to_string())?,
    );
    let test_script = draft_test_script.unwrap_or_else(|| {
        api.as_ref()
            .map(|item| item.test_script.clone())
            .unwrap_or_default()
    });

    // 前端可以只传增量变量，其余从工作台作用域补齐
    let resolved = state.workspace.resolve_vars(collection_id.as_deref());
    for (k, v) in resolved {
        spec.vars.entry(k).or_insert(v);
    }
    apply_global_params(&mut spec, &state.workspace.tree().globals);
    if spec.auth.is_none() {
        spec.auth = state.workspace.collection_auth(collection_id.as_deref());
    }

    let app_state = state.clone();
    let execution = async {
        let mut script_logs = Vec::new();
        let mut local_variables = HashMap::new();
        for pre_request_script in pre_request_scripts {
            let (environment, globals) = script_scope_maps(&app_state);
            let initial_variables = spec.vars.clone();
            let input = ScriptInput::new(
                spec.clone(),
                None,
                environment,
                globals,
                initial_variables.clone(),
                Vec::new(),
            );
            let output = run_script_phase(&app_state, &pre_request_script, input).await?;
            if let Some(error) = output.error.as_deref() {
                anyhow::bail!("Pre-request Script 执行失败: {error}");
            }
            validate_script_request_mutation(&spec, &output.request)?;
            persist_script_scopes(&app_state, &output.environment, &output.globals)?;
            local_variables.extend(changed_variables(&initial_variables, &output.variables));
            spec = output.request;
            spec.exec_id = root_exec_id.clone();
            spec.vars = app_state.workspace.resolve_vars(collection_id.as_deref());
            spec.vars.extend(local_variables.clone());
            script_logs.extend(output.logs);
        }

        let exec_id = spec.exec_id.clone();
        history_request = spec.clone();
        history_request.vars.clear();
        let cancel_rx = app_state.exec_registry.register(&exec_id);
        let jar = app_state.cookie_jar.read().clone();
        let result = http_client::execute(spec.clone(), jar, cancel_rx).await;
        app_state.exec_registry.finish(&exec_id);
        let mut response = result?;

        if run_tests && !test_script.trim().is_empty() {
            let (environment, globals) = script_scope_maps(&app_state);
            let input = ScriptInput::new(
                spec,
                Some(response.clone()),
                environment,
                globals,
                app_state.workspace.resolve_vars(collection_id.as_deref()),
                Vec::new(),
            );
            match run_script_phase(&app_state, &test_script, input).await {
                Ok(output) => {
                    persist_script_scopes(&app_state, &output.environment, &output.globals)?;
                    response.tests = output.tests;
                    response.script_error = output.error;
                    script_logs.extend(output.logs);
                }
                Err(error) => response.script_error = Some(format!("{error:#}")),
            }
        }
        response.script_logs = script_logs;
        Ok::<_, anyhow::Error>(response)
    }
    .await;

    let result = execution;
    if let Ok(response) = &result {
        if let Err(error) = state
            .workspace
            .record_response_cookies(&response.final_url, &response.cookies)
        {
            tracing::warn!("保存 Cookie Jar 失败: {error:#}");
        }
    }
    let entry = HistoryEntry {
        id: uid(),
        api_id,
        collection_id,
        name: history_name,
        method: history_request.method.clone(),
        url: history_request.url.clone(),
        status: result.as_ref().ok().map(|response| response.status),
        total_ms: result
            .as_ref()
            .ok()
            .map(|response| response.timings.total_ms),
        body_size: result.as_ref().ok().map(|response| response.body_size),
        error: result.as_ref().err().map(|error| format!("{error:#}")),
        started_at,
        request: history_request,
    };
    if let Err(error) = state.workspace.record_history(&entry) {
        tracing::warn!("保存请求历史失败: {error:#}");
    }
    result.map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn ws_run_collection(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    config: RunnerConfig,
) -> Result<RunnerReport, String> {
    run_collection_internal(state.inner().clone(), config, Some(app))
        .await
        .map_err(|error| format!("{error:#}"))
}

pub(crate) async fn run_collection_internal(
    state: Arc<AppState>,
    mut config: RunnerConfig,
    app: Option<AppHandle>,
) -> anyhow::Result<RunnerReport> {
    config.normalize()?;
    state.runner_registry.start(&config.run_id)?;
    let run_id = config.run_id.clone();
    let result = run_collection_registered(&state, &config, app.as_ref()).await;
    state.runner_registry.finish(&run_id);
    result
}

async fn run_collection_registered(
    state: &Arc<AppState>,
    config: &RunnerConfig,
    app: Option<&AppHandle>,
) -> anyhow::Result<RunnerReport> {
    let tree = state.workspace.tree();
    let (target_name, apis) = runner::select_apis(&tree, config)?;
    let data_rows = runner::parse_data_rows(config)?;
    let total = apis
        .len()
        .checked_mul(config.iterations as usize)
        .ok_or_else(|| anyhow::anyhow!("Runner 请求数量溢出"))?;
    if total > 100_000 {
        anyhow::bail!("Runner 单次最多执行 100000 个请求");
    }

    let started_at = unix_time_ms();
    let mut items = Vec::with_capacity(total.min(10_000));
    let mut cancelled = false;
    let mut stopped_early = false;

    'iterations: for iteration in 1..=config.iterations {
        let iteration_vars = if data_rows.is_empty() {
            HashMap::new()
        } else {
            data_rows[(iteration as usize - 1) % data_rows.len()].clone()
        };
        for api_summary in &apis {
            if state.runner_registry.is_cancelled(&config.run_id) {
                cancelled = true;
                break 'iterations;
            }
            let api = state
                .workspace
                .get_api(&api_summary.id)
                .ok_or_else(|| anyhow::anyhow!("接口已不存在: {}", api_summary.name))?;
            let exec_id = format!("runner-{}-{iteration}-{}", config.run_id, api.id);
            state
                .runner_registry
                .set_current(&config.run_id, Some(exec_id.clone()));
            if let Some(app) = app {
                let _ = app.emit(
                    "workspace://runner-progress",
                    RunnerProgress {
                        run_id: config.run_id.clone(),
                        completed: items.len(),
                        total,
                        iteration,
                        current_name: api.name.clone(),
                    },
                );
            }
            let spec = RequestSpec {
                exec_id,
                method: api.method.clone(),
                url: api.url.clone(),
                headers: api.headers.clone(),
                query: api.query.clone(),
                body: api.body.clone(),
                auth: api.auth.clone(),
                options: api.options.clone().unwrap_or_default(),
                vars: iteration_vars.clone(),
            };
            let result = send_workspace_request(
                state.clone(),
                spec,
                Some(api.collection_id.clone()),
                Some(api.id.clone()),
                None,
                None,
                None,
                None,
                true,
            )
            .await;
            state.runner_registry.set_current(&config.run_id, None);

            let item = match result {
                Ok(response) => {
                    let assertions = response.tests.len();
                    let passed_assertions =
                        response.tests.iter().filter(|test| test.passed).count();
                    let failed_assertions = assertions - passed_assertions;
                    let error = response.script_error.clone();
                    RunnerItemResult {
                        iteration,
                        api_id: api.id.clone(),
                        name: api.name.clone(),
                        method: api.method.clone(),
                        url: response.sent_url,
                        status: Some(response.status),
                        duration_ms: Some(response.timings.total_ms),
                        assertions,
                        passed_assertions,
                        failed_assertions,
                        passed: failed_assertions == 0 && error.is_none(),
                        error,
                    }
                }
                Err(error) => RunnerItemResult {
                    iteration,
                    api_id: api.id.clone(),
                    name: api.name.clone(),
                    method: api.method.clone(),
                    url: api.url.clone(),
                    status: None,
                    duration_ms: None,
                    assertions: 0,
                    passed_assertions: 0,
                    failed_assertions: 0,
                    passed: false,
                    error: Some(error),
                },
            };
            let failed = !item.passed;
            items.push(item);
            if state.runner_registry.is_cancelled(&config.run_id) {
                cancelled = true;
                break 'iterations;
            }
            if failed && config.stop_on_failure {
                stopped_early = true;
                break 'iterations;
            }
            if items.len() < total && config.delay_ms > 0 {
                let mut remaining = config.delay_ms;
                while remaining > 0 && !state.runner_registry.is_cancelled(&config.run_id) {
                    let slice = remaining.min(50);
                    tokio::time::sleep(Duration::from_millis(slice)).await;
                    remaining -= slice;
                }
            }
        }
    }

    let passed_requests = items.iter().filter(|item| item.passed).count();
    let assertions = items.iter().map(|item| item.assertions).sum();
    let passed_assertions = items.iter().map(|item| item.passed_assertions).sum();
    let report = RunnerReport {
        run_id: config.run_id.clone(),
        target_name,
        started_at,
        finished_at: unix_time_ms(),
        iterations: config.iterations,
        data_rows: data_rows.len(),
        total_requests: total,
        completed_requests: items.len(),
        passed_requests,
        failed_requests: items.len() - passed_requests,
        assertions,
        passed_assertions,
        failed_assertions: assertions - passed_assertions,
        cancelled,
        stopped_early,
        items,
    };
    if let Some(app) = app {
        let _ = app.emit(
            "workspace://runner-progress",
            RunnerProgress {
                run_id: config.run_id.clone(),
                completed: report.completed_requests,
                total,
                iteration: config.iterations,
                current_name: String::new(),
            },
        );
    }
    Ok(report)
}

#[tauri::command(async)]
pub fn ws_cancel_runner(state: State<Arc<AppState>>, run_id: String) -> bool {
    let (running, exec_id) = state.runner_registry.cancel(&run_id);
    if !running {
        return false;
    }
    if let Some(exec_id) = exec_id {
        let _ = state.exec_registry.cancel(&exec_id);
    }
    true
}

#[tauri::command(async)]
pub fn ws_export_runner_report(
    state: State<Arc<AppState>>,
    report: RunnerReport,
    format: String,
) -> Result<String, String> {
    let format = format.trim().to_ascii_lowercase();
    let (extension, content) = match format.as_str() {
        "json" => (
            "json",
            serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?,
        ),
        "html" => ("html", runner::render_html(&report)),
        _ => return Err("Runner 报告仅支持 JSON 或 HTML".into()),
    };
    let export_dir = state.app_dir.join("exports");
    std::fs::create_dir_all(&export_dir).map_err(|error| error.to_string())?;
    let path = export_dir.join(format!("runner-{}.{}", unix_time_ms(), extension));
    std::fs::write(&path, content).map_err(|error| error.to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command(async)]
pub fn ws_runner_cli_command(
    state: State<Arc<AppState>>,
    mut config: RunnerConfig,
) -> Result<String, String> {
    config.normalize().map_err(|error| error.to_string())?;
    let export_dir = state.app_dir.join("exports");
    std::fs::create_dir_all(&export_dir).map_err(|error| error.to_string())?;
    let path = export_dir.join(format!("runner-config-{}.json", unix_time_ms()));
    let content = serde_json::to_string_pretty(&config).map_err(|error| error.to_string())?;
    std::fs::write(&path, content).map_err(|error| error.to_string())?;

    #[cfg(target_os = "windows")]
    {
        let executable = std::env::current_exe().map_err(|error| error.to_string())?;
        return Ok(format!(
            "& {} --runner-cli --config-file {}",
            powershell_cli_arg(&executable.to_string_lossy()),
            powershell_cli_arg(&path.to_string_lossy())
        ));
    }

    #[cfg(not(target_os = "windows"))]
    Ok(format!(
        "pulsecap-runner --config-file \"{}\"",
        path.display()
    ))
}

#[cfg(target_os = "windows")]
fn powershell_cli_arg(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

const MAX_SCRIPT_REQUESTS: usize = 5;
const SCRIPT_TIMEOUT: Duration = Duration::from_secs(2);

async fn run_script_phase(
    state: &Arc<AppState>,
    script: &str,
    mut input: ScriptInput,
) -> anyhow::Result<ScriptOutput> {
    let mut responses = Vec::new();
    loop {
        input.send_responses = responses.clone();
        let script = script.to_string();
        let run_input = input.clone();
        let task = tokio::task::spawn_blocking(move || script_engine::execute(&script, &run_input));
        let output = tokio::time::timeout(SCRIPT_TIMEOUT, task)
            .await
            .map_err(|_| anyhow::anyhow!("脚本执行超过 2 秒限制"))?
            .map_err(|error| anyhow::anyhow!("脚本执行线程异常: {error}"))??;
        if output.error.is_some() || output.pending_requests.is_empty() {
            return Ok(output);
        }
        if responses.len() + output.pending_requests.len() > MAX_SCRIPT_REQUESTS {
            anyhow::bail!("pm.sendRequest 单次最多执行 {MAX_SCRIPT_REQUESTS} 个请求");
        }
        for mut request in output.pending_requests {
            request.exec_id = format!("script-{}", uuid::Uuid::new_v4());
            if let Err(error) = prepare_script_request(&mut request) {
                responses.push(ScriptSendResult {
                    response: None,
                    error: Some(error.to_string()),
                });
                continue;
            }
            let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel();
            let jar = state.cookie_jar.read().clone();
            let result = http_client::execute(request, jar, cancel_rx).await;
            drop(cancel_tx);
            match result {
                Ok(response) => {
                    if let Err(error) = state
                        .workspace
                        .record_response_cookies(&response.final_url, &response.cookies)
                    {
                        tracing::warn!("保存脚本请求 Cookie 失败: {error:#}");
                    }
                    responses.push(ScriptSendResult {
                        response: Some(response),
                        error: None,
                    });
                }
                Err(error) => responses.push(ScriptSendResult {
                    response: None,
                    error: Some(format!("{error:#}")),
                }),
            }
        }
    }
}

fn prepare_script_request(request: &mut RequestSpec) -> anyhow::Result<()> {
    if request_body_uses_file(&request.body) {
        anyhow::bail!("pm.sendRequest 不允许读取本地文件");
    }
    request.options.timeout_ms = request.options.timeout_ms.clamp(100, 30_000);
    request.options.max_redirects = request.options.max_redirects.min(10);
    Ok(())
}

fn validate_script_request_mutation(
    original: &RequestSpec,
    output: &RequestSpec,
) -> anyhow::Result<()> {
    let output_files = request_body_file_refs(&output.body);
    if !output_files.is_empty() && request_body_file_refs(&original.body) != output_files {
        anyhow::bail!("Pre-request Script 不允许新增或修改本地文件路径");
    }
    Ok(())
}

fn apply_global_params(spec: &mut RequestSpec, globals: &[EnvVar]) {
    for item in globals
        .iter()
        .filter(|item| item.enabled && item.kind != "variable")
    {
        let name = item.name.trim();
        if name.is_empty() {
            continue;
        }
        let value = item
            .local_value
            .as_deref()
            .unwrap_or(&item.value)
            .to_string();
        match item.kind.as_str() {
            "header"
                if !spec
                    .headers
                    .iter()
                    .any(|header| header.name.eq_ignore_ascii_case(name)) =>
            {
                spec.headers.push(HeaderPair {
                    name: name.into(),
                    value,
                    ..Default::default()
                });
            }
            "query" if !spec.query.iter().any(|query| query.name == name) => {
                spec.query.push(crate::workspace::http_client::QueryParam {
                    name: name.into(),
                    value,
                    enabled: true,
                    required: false,
                    sync_state: None,
                });
            }
            "cookie" => {
                if let Some(cookie) = spec
                    .headers
                    .iter_mut()
                    .find(|header| header.name.eq_ignore_ascii_case("cookie"))
                {
                    if !cookie.value.is_empty() {
                        cookie.value.push_str("; ");
                    }
                    cookie.value.push_str(&format!("{name}={value}"));
                } else {
                    spec.headers.push(HeaderPair {
                        name: "Cookie".into(),
                        value: format!("{name}={value}"),
                        ..Default::default()
                    });
                }
            }
            "body" => {
                if let RequestBody::Raw { content_type, text } = &mut spec.body {
                    if content_type.to_ascii_lowercase().contains("json") {
                        if let Ok(serde_json::Value::Object(mut map)) = serde_json::from_str(text) {
                            map.entry(name.to_string())
                                .or_insert(serde_json::Value::String(value));
                            if let Ok(next) = serde_json::to_string_pretty(&map) {
                                *text = next;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn request_body_uses_file(body: &RequestBody) -> bool {
    !request_body_file_refs(body).is_empty()
}

fn request_body_file_refs(body: &RequestBody) -> Vec<String> {
    match body {
        RequestBody::Binary { path, .. } => vec![path.clone()],
        RequestBody::Multipart { fields } => fields
            .iter()
            .filter_map(|field| field.path.as_deref())
            .filter(|path| !path.trim().is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

fn script_scope_maps(state: &Arc<AppState>) -> (HashMap<String, String>, HashMap<String, String>) {
    let tree = state.workspace.tree();
    let globals = tree
        .globals
        .iter()
        .filter(|item| item.enabled && item.kind == "variable")
        .map(|item| {
            (
                item.name.clone(),
                item.local_value
                    .clone()
                    .unwrap_or_else(|| item.value.clone()),
            )
        })
        .collect();
    let environment = tree
        .active_env_id
        .as_deref()
        .and_then(|id| tree.environments.iter().find(|item| item.id == id))
        .map(|environment| {
            environment
                .variables
                .iter()
                .filter(|item| item.enabled)
                .map(|item| {
                    (
                        item.name.clone(),
                        item.local_value
                            .clone()
                            .unwrap_or_else(|| item.value.clone()),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    (environment, globals)
}

fn persist_script_scopes(
    state: &Arc<AppState>,
    environment: &HashMap<String, String>,
    globals: &HashMap<String, String>,
) -> anyhow::Result<()> {
    let tree = state.workspace.tree();
    if let Some(active_id) = tree.active_env_id.as_deref() {
        if let Some(active) = tree.environments.iter().find(|item| item.id == active_id) {
            let mut active = active.clone();
            active.variables = merge_scope_variables(active.variables, environment);
            state.workspace.save_environment(active)?;
        }
    }
    state
        .workspace
        .save_globals(merge_scope_variables(tree.globals, globals))
}

fn merge_scope_variables(existing: Vec<EnvVar>, values: &HashMap<String, String>) -> Vec<EnvVar> {
    let mut merged: Vec<EnvVar> = existing
        .into_iter()
        .filter(|item| item.kind != "variable" || !item.enabled || values.contains_key(&item.name))
        .collect();
    for (name, value) in values {
        if let Some(item) = merged
            .iter_mut()
            .find(|item| item.kind == "variable" && item.name == *name)
        {
            item.value = value.clone();
            item.enabled = true;
        } else {
            merged.push(EnvVar {
                name: name.clone(),
                value: value.clone(),
                enabled: true,
                secret: false,
                kind: "variable".into(),
                description: String::new(),
                share_scope: "project".into(),
                local_value: None,
            });
        }
    }
    merged
}

fn changed_variables(
    initial: &HashMap<String, String>,
    output: &HashMap<String, String>,
) -> HashMap<String, String> {
    output
        .iter()
        .filter(|(name, value)| initial.get(*name) != Some(*value))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

#[tauri::command(async)]
pub fn ws_cancel_request(state: State<Arc<AppState>>, exec_id: String) -> bool {
    state.exec_registry.cancel(&exec_id)
}

#[tauri::command(async)]
pub fn ws_cancel_all_requests(state: State<Arc<AppState>>) -> usize {
    state.exec_registry.cancel_all()
}

fn unix_time_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}
