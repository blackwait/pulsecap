//! 工作台数据模型：集合 / 文件夹 / 接口 / 环境。
//!
//! 设计要点：`java_ref` 是来自 IDEA 插件的稳定标识（全限定类名#方法签名）。
//! 同步时按它匹配，从而做到「源码变了更新结构，用户填的值一律保留」。

use crate::store::HeaderPair;
use crate::workspace::http_client::{
    AuthSpec, QueryParam, RequestBody, RequestOptions, RequestSpec, SourceFieldState,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// API 的传输类型。缺省值保持旧工作区的 HTTP 行为。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiTransport {
    Http,
    Dubbo,
}

impl Default for ApiTransport {
    fn default() -> Self {
        Self::Http
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RpcProtocol {
    Dubbo2,
    Triple,
    Grpc,
}

impl Default for RpcProtocol {
    fn default() -> Self {
        Self::Triple
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RpcSerialization {
    Protobuf,
    Hessian2,
    Fastjson2,
    Java,
    Kryo,
    Fst,
}

impl Default for RpcSerialization {
    fn default() -> Self {
        Self::Protobuf
    }
}

/// Dubbo/Triple 调用配置。所有字段均为可选兼容插件旧版本和手工 API。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcSpec {
    #[serde(default)]
    pub protocol: RpcProtocol,
    #[serde(default)]
    pub serialization: RpcSerialization,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub interface_name: String,
    #[serde(default)]
    pub method_name: String,
    #[serde(default)]
    pub parameter_types: Vec<String>,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub application: Option<String>,
    #[serde(default)]
    pub registry: Option<String>,
    #[serde(default)]
    pub metadata: HashMap<String, String>,
    #[serde(default)]
    pub descriptor_b64: Option<String>,
    #[serde(default)]
    pub streaming: bool,
    #[serde(default)]
    pub request_json: String,
}

impl Default for RpcSpec {
    fn default() -> Self {
        Self {
            protocol: RpcProtocol::default(),
            serialization: RpcSerialization::default(),
            endpoint: String::new(),
            interface_name: String::new(),
            method_name: String::new(),
            parameter_types: Vec::new(),
            group: None,
            version: None,
            application: None,
            registry: None,
            metadata: HashMap::new(),
            descriptor_b64: None,
            streaming: false,
            request_json: "{}".into(),
        }
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn uid() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// 字段级说明，来自 Java 的 Javadoc + 校验注解 + 枚举。
/// Postman 没有这层信息，是本工具与 Java 项目联动的核心价值。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FieldDoc {
    /// 点号路径，如 `eventExt.timeType`
    pub path: String,
    pub name: String,
    pub java_type: String,
    #[serde(default)]
    pub required: bool,
    /// 由 @Size/@Range/@Min/@Max/@Pattern 等推导出的可读约束
    #[serde(default)]
    pub constraints: Vec<String>,
    /// Javadoc 正文
    #[serde(default)]
    pub doc: String,
    /// @see XxxEnum 解析出的取值
    #[serde(default)]
    pub enum_values: Vec<EnumValue>,
    #[serde(default)]
    pub deprecated: bool,
    /// 增量同步时用于高亮新增字段、标灰已删除字段。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_state: Option<SourceFieldState>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EnumValue {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub doc: String,
}

/// 接口的结构化 schema，请求与响应各一份。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ApiSchema {
    #[serde(default)]
    pub request_fields: Vec<FieldDoc>,
    #[serde(default)]
    pub response_fields: Vec<FieldDoc>,
    /// 插件生成的请求体示例（JSON），作为「源码基线」保存
    #[serde(default)]
    pub request_example: Option<String>,
    #[serde(default)]
    pub response_example: Option<String>,
    /// Mock Server 可按名称或状态选择的响应样例。
    #[serde(default)]
    pub examples: Vec<ApiExample>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiExample {
    pub id: String,
    pub name: String,
    #[serde(default = "default_example_status")]
    pub status: u16,
    #[serde(default)]
    pub headers: Vec<HeaderPair>,
    #[serde(default)]
    pub body: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_example_status() -> u16 {
    200
}

/// 源码定位信息，支撑「跳回 IDEA」。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SourceRef {
    pub file: String,
    #[serde(default)]
    pub line: u32,
    #[serde(default)]
    pub class_name: String,
    #[serde(default)]
    pub method_name: String,
}

/// 同步状态：让用户一眼看出哪些接口源码已经变了或被删了。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncState {
    /// 手工创建，同步永不触碰
    Manual,
    /// 与源码一致
    Synced,
    /// 源码有更新，结构已刷新
    Updated,
    /// 源码里已经找不到了
    Orphaned,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreRequestOperation {
    pub id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub kind: String,
    #[serde(default)]
    pub script_id: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub url: String,
}

impl Default for SyncState {
    fn default() -> Self {
        Self::Manual
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiItem {
    pub id: String,
    pub collection_id: String,
    /// 所属文件夹，None 表示挂在集合根
    #[serde(default)]
    pub folder_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub transport: ApiTransport,
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: Vec<HeaderPair>,
    #[serde(default)]
    pub query: Vec<QueryParam>,
    #[serde(default)]
    pub body: RequestBody,
    #[serde(default)]
    pub auth: Option<AuthSpec>,
    #[serde(default)]
    pub options: Option<RequestOptions>,
    #[serde(default)]
    pub description: String,
    /// 预请求脚本 / 响应测试脚本，由工作台脚本沙箱执行。
    #[serde(default)]
    pub pre_request_script: String,
    #[serde(default = "default_true")]
    pub inherit_parent_pre_request_operations: bool,
    #[serde(default)]
    pub pre_request_operations: Vec<PreRequestOperation>,
    #[serde(default)]
    pub test_script: String,
    #[serde(default)]
    pub rpc: Option<RpcSpec>,
    #[serde(default)]
    pub java_ref: Option<String>,
    #[serde(default)]
    pub schema: Option<ApiSchema>,
    #[serde(default)]
    pub source: Option<SourceRef>,
    #[serde(default)]
    pub sync_state: SyncState,
    /// 源码指纹，用于判断是否需要更新
    #[serde(default)]
    pub source_hash: Option<String>,
    #[serde(default)]
    pub sort: i32,
    pub created_at: u64,
    pub updated_at: u64,
}

impl ApiItem {
    pub fn new_manual(collection_id: String, folder_id: Option<String>, name: String) -> Self {
        let t = now_ms();
        Self {
            id: uid(),
            collection_id,
            folder_id,
            name,
            transport: ApiTransport::Http,
            method: "GET".into(),
            url: "{{baseUrl}}/".into(),
            headers: vec![],
            query: vec![],
            body: RequestBody::None,
            auth: None,
            options: None,
            description: String::new(),
            pre_request_script: String::new(),
            inherit_parent_pre_request_operations: true,
            pre_request_operations: vec![],
            test_script: String::new(),
            rpc: None,
            java_ref: None,
            schema: None,
            source: None,
            sync_state: SyncState::Manual,
            source_hash: None,
            sort: 0,
            created_at: t,
            updated_at: t,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderItem {
    pub id: String,
    pub collection_id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub name: String,
    /// 插件给的包路径，如 `controller/v1/refresh`，用于同步时定位
    #[serde(default)]
    pub source_path: Option<String>,
    #[serde(default)]
    pub java_ref: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub sort: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Collection {
    pub id: String,
    /// 手工项目容器；None 兼容旧数据与尚未归类的插件导入集合。
    #[serde(default)]
    pub project_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// 插件同步集合的稳定来源标识；Controller 集合使用类全限定名。
    #[serde(default)]
    pub java_ref: Option<String>,
    /// Java 项目根目录，插件推送时带上，用于识别是同一个项目
    #[serde(default)]
    pub project_root: Option<String>,
    #[serde(default)]
    pub vcs_branch: Option<String>,
    /// 集合级 Auth，接口未单独配置时继承
    #[serde(default)]
    pub auth: Option<AuthSpec>,
    #[serde(default)]
    pub variables: HashMap<String, String>,
    /// 集合内接口发送前统一执行的脚本。
    #[serde(default)]
    pub pre_request_script: String,
    #[serde(default)]
    pub pre_request_operations: Vec<PreRequestOperation>,
    /// 同级集合（同一项目或未分组）内的排序值，支持拖拽/上下移动。
    #[serde(default)]
    pub sort: i32,
    pub created_at: u64,
    pub updated_at: u64,
}

impl Collection {
    pub fn new(name: String) -> Self {
        let t = now_ms();
        Self {
            id: uid(),
            project_id: None,
            name,
            description: String::new(),
            java_ref: None,
            project_root: None,
            vcs_branch: None,
            auth: None,
            variables: HashMap::new(),
            pre_request_script: String::new(),
            pre_request_operations: vec![],
            sort: 0,
            created_at: t,
            updated_at: t,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceProject {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// 项目内所有集合发送请求前统一执行的脚本。
    #[serde(default)]
    pub pre_request_script: String,
    #[serde(default)]
    pub pre_request_operations: Vec<PreRequestOperation>,
    pub created_at: u64,
    pub updated_at: u64,
}

impl WorkspaceProject {
    pub fn new(name: String) -> Self {
        let timestamp = now_ms();
        Self {
            id: uid(),
            name,
            description: String::new(),
            pre_request_script: String::new(),
            pre_request_operations: vec![],
            created_at: timestamp,
            updated_at: timestamp,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptLibraryItem {
    pub id: String,
    #[serde(default)]
    pub project_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// pre / post / common
    pub kind: String,
    #[serde(default)]
    pub code: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub sort: i32,
    pub created_at: u64,
    pub updated_at: u64,
}

impl ScriptLibraryItem {
    pub fn normalize(mut self) -> anyhow::Result<Self> {
        self.name = self.name.trim().to_string();
        if self.name.is_empty() {
            anyhow::bail!("脚本名称不能为空");
        }
        if self.code.len() > 256 * 1024 {
            anyhow::bail!("脚本超过 256 KiB 限制");
        }
        self.kind = self.kind.trim().to_ascii_lowercase();
        if !matches!(self.kind.as_str(), "pre" | "post" | "common") {
            anyhow::bail!("脚本类型仅支持 pre、post 或 common");
        }
        if self.id.trim().is_empty() {
            self.id = uid();
        }
        let timestamp = now_ms();
        if self.created_at == 0 {
            self.created_at = timestamp;
        }
        self.updated_at = timestamp;
        Ok(self)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Environment {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub variables: Vec<EnvVar>,
    /// 归属集合，None 为全局环境
    #[serde(default)]
    pub collection_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvVar {
    pub name: String,
    pub value: String,
    #[serde(default = "crate::workspace::model::default_true")]
    pub enabled: bool,
    /// 敏感值，UI 里打码显示
    #[serde(default)]
    pub secret: bool,
    /// 普通变量或发送时自动注入的全局参数。
    #[serde(default = "default_env_var_kind")]
    pub kind: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_share_scope")]
    pub share_scope: String,
    #[serde(default)]
    pub local_value: Option<String>,
}

impl Default for EnvVar {
    fn default() -> Self {
        Self {
            name: String::new(),
            value: String::new(),
            enabled: true,
            secret: false,
            kind: default_env_var_kind(),
            description: String::new(),
            share_scope: default_share_scope(),
            local_value: None,
        }
    }
}

fn default_env_var_kind() -> String {
    "variable".into()
}

fn default_share_scope() -> String {
    "project".into()
}

pub fn default_true() -> bool {
    true
}

/// 整个工作台的持久化快照，也用于旧版 JSON 数据迁移。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WorkspaceData {
    #[serde(default)]
    pub projects: Vec<WorkspaceProject>,
    #[serde(default)]
    pub collections: Vec<Collection>,
    #[serde(default)]
    pub folders: Vec<FolderItem>,
    #[serde(default)]
    pub apis: Vec<ApiItem>,
    #[serde(default)]
    pub environments: Vec<Environment>,
    /// 当前激活的环境
    #[serde(default)]
    pub active_env_id: Option<String>,
    /// 全局变量
    #[serde(default)]
    pub globals: Vec<EnvVar>,
    #[serde(default)]
    pub scripts: Vec<ScriptLibraryItem>,
}

/// 前端一次性拿到的树结构视图。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceTree {
    pub projects: Vec<WorkspaceProject>,
    pub collections: Vec<Collection>,
    pub folders: Vec<FolderItem>,
    /// 列表页只需要摘要，正文与 schema 按需取
    pub apis: Vec<ApiSummary>,
    pub environments: Vec<Environment>,
    pub active_env_id: Option<String>,
    pub globals: Vec<EnvVar>,
    pub scripts: Vec<ScriptLibraryItem>,
}

/// 请求历史只保存重发所需请求与响应摘要，不复制完整响应正文。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: String,
    #[serde(default)]
    pub api_id: Option<String>,
    #[serde(default)]
    pub collection_id: Option<String>,
    pub name: String,
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub status: Option<u16>,
    #[serde(default)]
    pub total_ms: Option<f64>,
    #[serde(default)]
    pub body_size: Option<u64>,
    #[serde(default)]
    pub error: Option<String>,
    pub started_at: u64,
    pub request: RequestSpec,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredCookie {
    pub id: String,
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    #[serde(default)]
    pub expires: Option<String>,
    #[serde(default)]
    pub http_only: bool,
    #[serde(default)]
    pub secure: bool,
    #[serde(default)]
    pub host_only: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiSummary {
    pub id: String,
    pub collection_id: String,
    pub folder_id: Option<String>,
    pub name: String,
    pub transport: ApiTransport,
    #[serde(default)]
    pub rpc_protocol: Option<RpcProtocol>,
    pub method: String,
    pub url: String,
    pub sync_state: SyncState,
    pub has_java_ref: bool,
    pub cases: Vec<ApiCaseSummary>,
    pub sort: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiCaseSummary {
    pub id: String,
    pub name: String,
    pub status: u16,
}

impl From<&ApiItem> for ApiSummary {
    fn from(a: &ApiItem) -> Self {
        Self {
            id: a.id.clone(),
            collection_id: a.collection_id.clone(),
            folder_id: a.folder_id.clone(),
            name: a.name.clone(),
            transport: a.transport,
            rpc_protocol: a.rpc.as_ref().map(|rpc| rpc.protocol),
            method: a.method.clone(),
            url: a.url.clone(),
            sync_state: a.sync_state,
            has_java_ref: a.java_ref.is_some(),
            cases: a
                .schema
                .as_ref()
                .map(|schema| {
                    schema
                        .examples
                        .iter()
                        .map(|example| ApiCaseSummary {
                            id: example.id.clone(),
                            name: example.name.clone(),
                            status: example.status,
                        })
                        .collect()
                })
                .unwrap_or_default(),
            sort: a.sort,
        }
    }
}
