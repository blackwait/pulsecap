import type { HeaderPair } from "./types";

/* ============================================================
 * 工作台类型：与 Rust src-tauri/src/workspace/*.rs 一一对应
 * ==========================================================*/

export interface QueryParam {
  name: string;
  value: string;
  enabled: boolean;
  required?: boolean;
  sync_state?: SourceFieldState | null;
}

export type SourceFieldState = "synced" | "added" | "removed";

export interface FormField {
  name: string;
  value: string;
  enabled: boolean;
}

export interface MultipartField {
  name: string;
  value: string;
  path?: string | null;
  content_type?: string | null;
  enabled: boolean;
}

/** serde 内部标签 enum：{ mode: "raw", content_type, text } */
export type RequestBody =
  | { mode: "none" }
  | { mode: "raw"; content_type: string; text: string }
  | { mode: "url_encoded"; fields: FormField[] }
  | { mode: "multipart"; fields: MultipartField[] }
  | { mode: "binary"; path: string; content_type?: string | null }
  | { mode: "graph_ql"; query: string; variables: string };

export type BodyMode = RequestBody["mode"];

export type AuthSpec =
  | { type: "none" }
  | { type: "basic"; username: string; password: string }
  | { type: "bearer"; token: string }
  | { type: "digest"; username: string; password: string }
  | {
      type: "ntlm";
      username: string;
      password: string;
      domain: string;
      workstation: string;
    }
  | {
      type: "oauth1";
      consumer_key: string;
      consumer_secret: string;
      token: string;
      token_secret: string;
      signature_method: "hmac_sha1" | "hmac_sha256" | "plaintext";
      realm: string;
      add_to_query: boolean;
    }
  | {
      type: "oauth2";
      grant_type: "authorization_code" | "client_credentials" | "password";
      auth_url: string;
      token_url: string;
      client_id: string;
      client_secret: string;
      scope: string;
      username: string;
      password: string;
      pkce: boolean;
      callback_port: number;
      client_auth: "basic" | "body";
      auth_params: FormField[];
      token_params: FormField[];
      access_token: string;
      refresh_token: string;
      token_type: string;
      expires_at?: number | null;
      add_to_query: boolean;
    }
  | {
      type: "aws_sig_v4";
      access_key: string;
      secret_key: string;
      region: string;
      service: string;
      session_token: string;
      add_to_query: boolean;
      expires_sec: number;
    }
  | {
      type: "hawk";
      id: string;
      key: string;
      algorithm: "sha1" | "sha256";
      ext: string;
      app: string;
      dlg: string;
      include_payload_hash: boolean;
    }
  | { type: "api_key"; key: string; value: string; in_query: boolean };

export interface RequestOptions {
  timeout_ms: number;
  follow_redirects: boolean;
  max_redirects: number;
  verify_ssl: boolean;
  proxy?: string | null;
  ca_cert_path?: string | null;
  client_identity_path?: string | null;
}

export interface RequestSpec {
  exec_id: string;
  method: string;
  url: string;
  headers: HeaderPair[];
  query: QueryParam[];
  body: RequestBody;
  /** null 表示继承集合认证；No Auth 使用 { type: "none" }。 */
  auth?: AuthSpec | null;
  options: RequestOptions;
  vars: Record<string, string>;
}

export interface ResponseTimings {
  ttfb_ms: number;
  download_ms: number;
  total_ms: number;
}

export interface CookieItem {
  name: string;
  value: string;
  domain?: string | null;
  path?: string | null;
  expires?: string | null;
  http_only: boolean;
  secure: boolean;
}

export interface ResponseResult {
  exec_id: string;
  status: number;
  status_text: string;
  http_version: string;
  final_url: string;
  headers: HeaderPair[];
  cookies: CookieItem[];
  body_text?: string | null;
  body_b64?: string | null;
  body_size: number;
  timings: ResponseTimings;
  remote_ip?: string | null;
  redirects: string[];
  sent_url: string;
  sent_headers: HeaderPair[];
  sent_body_preview?: string | null;
  body_truncated?: boolean;
  tests: ScriptTestResult[];
  script_logs: ScriptLog[];
  script_error?: string | null;
}

export interface ScriptTestResult {
  name: string;
  passed: boolean;
  error?: string | null;
  duration_ms: number;
}

export interface ScriptLog {
  level: "log" | "info" | "warn" | "error" | string;
  message: string;
}

export interface EnumValue {
  code: string;
  name: string;
  doc: string;
}

/** 来自 Java Javadoc + 校验注解的字段说明 */
export interface FieldDoc {
  path: string;
  name: string;
  java_type: string;
  required: boolean;
  constraints: string[];
  doc: string;
  enum_values: EnumValue[];
  deprecated: boolean;
  sync_state?: SourceFieldState | null;
}

export interface ApiSchema {
  request_fields: FieldDoc[];
  response_fields: FieldDoc[];
  request_example?: string | null;
  response_example?: string | null;
  examples?: ApiExample[];
}

export interface ApiExample {
  id: string;
  name: string;
  status: number;
  headers: HeaderPair[];
  body: string;
  enabled: boolean;
}

export interface SourceRef {
  file: string;
  line: number;
  class_name: string;
  method_name: string;
}

export type SyncState = "manual" | "synced" | "updated" | "orphaned";

export type PreRequestOperationKind =
  | "script_ref"
  | "set_variable"
  | "assertion"
  | "sub_request";

export interface PreRequestOperation {
  id: string;
  enabled: boolean;
  kind: PreRequestOperationKind;
  script_id?: string | null;
  name: string;
  value: string;
  method: string;
  url: string;
}

export type ApiTransport = "http" | "dubbo";
export type RpcProtocol = "dubbo2" | "triple" | "grpc";
export type RpcSerialization = "protobuf" | "hessian2" | "fastjson2" | "java" | "kryo" | "fst";

export interface RpcSpec {
  protocol: RpcProtocol;
  serialization: RpcSerialization;
  endpoint: string;
  interface_name: string;
  method_name: string;
  parameter_types: string[];
  group?: string | null;
  version?: string | null;
  application?: string | null;
  registry?: string | null;
  metadata: Record<string, string>;
  descriptor_b64?: string | null;
  streaming: boolean;
  request_json: string;
}

export interface ApiItem {
  id: string;
  collection_id: string;
  folder_id?: string | null;
  name: string;
  transport: ApiTransport;
  method: string;
  url: string;
  headers: HeaderPair[];
  query: QueryParam[];
  body: RequestBody;
  auth?: AuthSpec | null;
  options?: RequestOptions | null;
  description: string;
  pre_request_script: string;
  inherit_parent_pre_request_operations: boolean;
  pre_request_operations: PreRequestOperation[];
  test_script: string;
  rpc?: RpcSpec | null;
  java_ref?: string | null;
  schema?: ApiSchema | null;
  source?: SourceRef | null;
  sync_state: SyncState;
  source_hash?: string | null;
  sort: number;
  created_at: number;
  updated_at: number;
}

export interface ApiSummary {
  id: string;
  collection_id: string;
  folder_id?: string | null;
  name: string;
  transport: ApiTransport;
  rpc_protocol?: RpcProtocol | null;
  method: string;
  url: string;
  sync_state: SyncState;
  has_java_ref: boolean;
  cases: ApiCaseSummary[];
  sort: number;
}

export interface ApiCaseSummary {
  id: string;
  name: string;
  status: number;
}

export interface ProtocolMessage {
  direction: "in" | "out" | "system" | string;
  kind: string;
  data: string;
  timestamp_ms: number;
}

export interface ProtocolResult {
  connected: boolean;
  elapsed_ms: number;
  messages: ProtocolMessage[];
  metadata: Record<string, string>;
}

export interface WebSocketSpec {
  url: string;
  headers: Record<string, string>;
  messages: string[];
  socket_io: boolean;
  max_messages: number;
  timeout_ms: number;
}

export interface SseSpec {
  url: string;
  headers: Record<string, string>;
  max_events: number;
  timeout_ms: number;
}

export interface MqttSpec {
  host: string;
  port: number;
  client_id: string;
  username: string;
  password: string;
  tls: boolean;
  topic: string;
  payload: string;
  qos: number;
  subscribe: boolean;
  timeout_ms: number;
}

export interface GrpcSpec {
  endpoint: string;
  method: string;
  request_json: string;
  descriptor_b64: string;
  metadata: Record<string, string>;
  timeout_ms: number;
}

export interface ProtoSource {
  name: string;
  content: string;
}

export interface GrpcMethod {
  name: string;
  path: string;
  input_type: string;
  output_type: string;
  client_streaming: boolean;
  server_streaming: boolean;
}

export interface GrpcService {
  name: string;
  methods: GrpcMethod[];
}

export interface GrpcSchema {
  source: "proto" | "reflection" | string;
  services: GrpcService[];
  descriptor_b64: string;
}

export interface GrpcWorkspaceImportResult {
  collection_id: string;
  api_ids: string[];
}

export interface WorkspaceSearchMatch {
  kind: "collection" | "folder" | "api" | string;
  id: string;
  name: string;
  field: string;
  preview: string;
}

export interface WorkspaceReplaceResult {
  matched: number;
  changed: number;
}

export interface MockServerConfig {
  port: number;
  collection_id?: string | null;
}

export interface MockServerStatus {
  running: boolean;
  address: string;
  collection_id?: string | null;
  log_count: number;
}

export interface MockRequestLog {
  id: string;
  timestamp_ms: number;
  method: string;
  path: string;
  status: number;
  api_id?: string | null;
  api_name?: string | null;
  example_name?: string | null;
  elapsed_ms: number;
}

export interface FolderItem {
  id: string;
  collection_id: string;
  parent_id?: string | null;
  name: string;
  source_path?: string | null;
  java_ref?: string | null;
  description: string;
  sort: number;
}

export interface Collection {
  id: string;
  project_id?: string | null;
  name: string;
  description: string;
  java_ref?: string | null;
  project_root?: string | null;
  vcs_branch?: string | null;
  auth?: AuthSpec | null;
  variables: Record<string, string>;
  pre_request_script: string;
  pre_request_operations: PreRequestOperation[];
  sort: number;
  created_at: number;
  updated_at: number;
}

/** 工作台项目是集合的顶层容器，可独立于 IDEA 项目手工创建。 */
export interface WorkspaceProject {
  id: string;
  name: string;
  description: string;
  pre_request_script: string;
  pre_request_operations: PreRequestOperation[];
  created_at: number;
  updated_at: number;
}

export type ScriptLibraryKind = "pre" | "post" | "common";

export interface ScriptLibraryItem {
  id: string;
  project_id?: string | null;
  name: string;
  description: string;
  kind: ScriptLibraryKind;
  code: string;
  enabled: boolean;
  sort: number;
  created_at: number;
  updated_at: number;
}

export interface EnvVar {
  name: string;
  value: string;
  enabled: boolean;
  secret: boolean;
  kind?: "variable" | "header" | "cookie" | "query" | "body";
  description?: string;
  share_scope?: "project" | "team";
  local_value?: string | null;
}

export interface Environment {
  id: string;
  name: string;
  variables: EnvVar[];
  collection_id?: string | null;
}

export interface WorkspaceTree {
  projects: WorkspaceProject[];
  collections: Collection[];
  folders: FolderItem[];
  apis: ApiSummary[];
  environments: Environment[];
  active_env_id?: string | null;
  globals: EnvVar[];
  scripts: ScriptLibraryItem[];
}

export interface ImportResult {
  format: string;
  collections: number;
  folders: number;
  requests: number;
  environments: number;
  first_collection_id?: string | null;
  first_api_id?: string | null;
}

export interface SessionImportResult {
  collection_id: string;
  api_ids: string[];
}

export interface SessionMatchResult {
  api_id: string;
  java_ref: string;
  missing_in_response: string[];
  undefined_in_dto: string[];
}

export interface CodeSnippet {
  id: string;
  name: string;
  code: string;
}

export interface HistoryEntry {
  id: string;
  api_id?: string | null;
  collection_id?: string | null;
  name: string;
  method: string;
  url: string;
  status?: number | null;
  total_ms?: number | null;
  body_size?: number | null;
  error?: string | null;
  started_at: number;
  request: RequestSpec;
}

export interface DeepSeekSettings {
  configured: boolean;
  model: string;
}

export interface DeepSeekMockInput {
  api_name: string;
  request_fields: FieldDoc[];
  current_body: string;
  target_shape?: "object" | "array" | "value";
  parameter_types?: string[];
}

export interface DeepSeekMockResult {
  body: string;
}

export type RunnerDataFormat = "none" | "csv" | "json";

export interface RunnerConfig {
  run_id: string;
  collection_id: string;
  folder_id?: string | null;
  iterations: number;
  delay_ms: number;
  stop_on_failure: boolean;
  data_format: RunnerDataFormat;
  data_text: string;
}

export interface RunnerItemResult {
  iteration: number;
  api_id: string;
  name: string;
  method: string;
  url: string;
  status?: number | null;
  duration_ms?: number | null;
  assertions: number;
  passed_assertions: number;
  failed_assertions: number;
  passed: boolean;
  error?: string | null;
}

export interface RunnerReport {
  run_id: string;
  target_name: string;
  started_at: number;
  finished_at: number;
  iterations: number;
  data_rows: number;
  total_requests: number;
  completed_requests: number;
  passed_requests: number;
  failed_requests: number;
  assertions: number;
  passed_assertions: number;
  failed_assertions: number;
  cancelled: boolean;
  stopped_early: boolean;
  items: RunnerItemResult[];
}

export interface RunnerProgress {
  run_id: string;
  completed: number;
  total: number;
  iteration: number;
  current_name: string;
}

export interface StoredCookie {
  id: string;
  name: string;
  value: string;
  domain: string;
  path: string;
  expires?: string | null;
  http_only: boolean;
  secure: boolean;
  host_only: boolean;
  enabled: boolean;
}

export type PcasScopeKind = "project" | "directory" | "controller" | "method";
export type PcasChangeKind = "added" | "changed" | "removed" | "unchanged";

export interface PcasDocument {
  pcas_version: "1.0";
  project: { name: string; root: string; vcs_branch?: string | null };
  collection: {
    java_ref?: string | null;
    name: string;
    description?: string;
    variables?: Record<string, string>;
  };
  scope: { kind: PcasScopeKind; complete: boolean; java_refs: string[] };
  environments?: Array<{
    name: string;
    profile?: string | null;
    source: string;
    variables: Record<string, string>;
  }>;
  folders: Array<{
    java_ref: string;
    parent_java_ref?: string | null;
    name: string;
    source_path?: string | null;
    description?: string;
  }>;
  apis: Array<{
    java_ref: string;
    hash: string;
    folder_java_ref?: string | null;
    name: string;
    method: string;
    url: string;
    description?: string;
    query: QueryParam[];
    headers?: HeaderPair[];
    body: RequestBody;
    rpc?: RpcSpec | null;
    schema: ApiSchema;
    source: SourceRef;
  }>;
}

export interface PcasDiffSummary {
  collection_id?: string | null;
  added: number;
  changed: number;
  removed: number;
  unchanged: number;
  items: Array<{
    java_ref: string;
    name: string;
    kind: PcasChangeKind;
    existing_id?: string | null;
  }>;
}

export interface PcasApplyResult {
  collection_id: string;
  applied: number;
  open_api_id?: string | null;
  diff: PcasDiffSummary;
}

export interface PcasServerConfig {
  address: string;
  token: string;
  protocol_version: string;
}

export interface SourceOpenResult {
  opened: boolean;
  fallback: string;
}

export const defaultRequestOptions: RequestOptions = {
  timeout_ms: 30000,
  follow_redirects: true,
  max_redirects: 10,
  verify_ssl: true,
  proxy: null,
  ca_cert_path: null,
  client_identity_path: null,
};

export const emptyTree: WorkspaceTree = {
  projects: [],
  collections: [],
  folders: [],
  apis: [],
  environments: [],
  active_env_id: null,
  globals: [],
  scripts: [],
};

export const HTTP_METHODS = [
  "GET",
  "POST",
  "PUT",
  "PATCH",
  "DELETE",
  "HEAD",
  "OPTIONS",
] as const;

export const DYNAMIC_VARIABLE_NAMES = new Set([
  "$randomInt",
  "$guid",
  "$randomUUID",
  "$timestamp",
  "$isoTimestamp",
  "$randomEmail",
  "$randomBoolean",
  "$randomAlphaNumeric",
]);

export function isDynamicVariable(name: string): boolean {
  return DYNAMIC_VARIABLE_NAMES.has(name);
}

/** 方法对应的颜色，和 Postman 的语义一致 */
export const METHOD_COLORS: Record<string, string> = {
  GET: "#18a058",
  POST: "#ff6b1a",
  PUT: "#1677ff",
  PATCH: "#0f766e",
  DELETE: "#ef4444",
  HEAD: "#98a2b3",
  OPTIONS: "#98a2b3",
  DUBBO: "#c2410c",
  TRI: "#0369a1",
  PB: "#7c3aed",
};

/** 编辑器里打开的标签页 */
export interface OpenTab {
  /** 已保存接口的 id；草稿页为 null */
  apiId: string | null;
  /** 标签唯一键 */
  key: string;
  draft: ApiItem;
  dirty: boolean;
  /** 最近一次响应 */
  response?: ResponseResult | null;
  rpcResponse?: RpcResponseResult | null;
  /** 上一次响应，供当前响应做差异对比。 */
  previousResponse?: ResponseResult | null;
  error?: string | null;
  loading?: boolean;
  execId?: string | null;
  pinned?: boolean;
}

export interface RpcResponseResult {
  success: boolean;
  protocol: RpcProtocol;
  serialization: RpcSerialization;
  endpoint: string;
  service: string;
  method: string;
  elapsed_ms: number;
  result_json?: string | null;
  result_b64?: string | null;
  attachments: Record<string, string>;
  error?: string | null;
  error_stage?: string | null;
}
