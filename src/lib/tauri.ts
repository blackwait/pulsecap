import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppSettings,
  CertInstallStatus,
  CloudSyncResult,
  CloudSyncSettings,
  LanInfo,
  ProxyStatus,
  RuleSet,
  SessionDetail,
  SessionSummary,
  TokenGenerationResult,
  TokenRedisConfigInput,
  TokenRedisSettings,
} from "../types";

const isTauri = () =>
  typeof window !== "undefined" &&
  // @ts-expect-error tauri global
  (window.__TAURI_INTERNALS__ != null || window.__TAURI__ != null);

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri()) {
    throw new Error("NOT_TAURI");
  }
  return invoke<T>(cmd, args);
}

/* ============================================================
 * 浏览器预览 mock（仅非 Tauri 环境；Tauri App 内始终走真实命令）
 * 用于 pixel-perfect 设计预览：列表 / 详情 / JSON 高亮可见
 * ==========================================================*/
const MOCK_HOSTS = [
  "yupao-test.yupaowang.com",
  "192.168.66.163",
  "cdn.yupaowang.com",
  "cn.bing.com",
  "fonts.gstatic.com",
  "snssdk.yupaowang.com",
  "goss-master.yupaowang.com",
  "nav-edge.smartscreen.microsoft.com",
  "self.events.data.microsoft.com",
  "cdn1.yupaowang.com",
  "yupao-master-backend.yupaowang.com",
  "edge.microsoft.com",
];
const MOCK_METHODS = ["GET", "POST", "PUT", "CONNECT", "DELETE"];
const MOCK_STATUS = [200, 200, 200, 204, 101, 301, 404, 500];

function mockSessions(): SessionSummary[] {
  const now = Date.now();
  return Array.from({ length: 28 }).map((_, i) => {
    const host = MOCK_HOSTS[i % MOCK_HOSTS.length];
    const method = MOCK_METHODS[i % MOCK_METHODS.length];
    const status = MOCK_STATUS[i % MOCK_STATUS.length];
    const path = i % 3 === 0 ? "/app.js" : i % 3 === 1 ? `/api/manage_ja/list?p=${i}` : "/v1/track";
    return {
      id: `mock-${i}`,
      index: i + 1,
      method,
      url: `https://${host}${path}`,
      host,
      path,
      status,
      protocol: i % 5 === 3 ? "HTTP/1.1" : "HTTP/2",
      http_version: i % 5 === 3 ? "HTTP/1.1" : "HTTP/2",
      is_websocket: false,
      source: "local" as const,
      remote_ip: `104.19.${i}.${(i * 7) % 255}`,
      process_name: "Microsoft Edge",
      req_size: 200 + i * 13,
      res_size: 900 + i * 137,
      res_content_type: "application/json",
      res_body_kind: "json" as const,
      started_at: now - (28 - i) * 800,
      ended_at: now - (28 - i) * 800 + 60 + i,
      error: null,
      timings: {
        dns_ms: 3 + (i % 5),
        connect_ms: 8 + (i % 7),
        tls_ms: 12 + (i % 9),
        ttfb_ms: 30 + (i % 40),
        download_ms: 5 + (i % 20),
        total_ms: 60 + (i % 80),
      },
    };
  });
}

function mockDetail(id: string): SessionDetail {
  const base = mockSessions().find((s) => s.id === id) || mockSessions()[0];
  const bodyObj = {
    code: 0,
    message: "success",
    data: {
      id: base.index,
      host: base.host,
      list: [
        { name: "PulseCap", enabled: true, score: 98.5 },
        { name: "reqable-like", enabled: false, score: null },
      ],
      tags: ["mitm", "https", "har"],
    },
  };
  return {
    ...base,
    req_headers: [
      { name: "Host", value: base.host },
      { name: "User-Agent", value: "Mozilla/5.0 (Macintosh) Edge/126.0" },
      { name: "Accept", value: "application/json, text/plain, */*" },
      { name: "Cookie", value: "sid=abc123; theme=dark" },
    ],
    res_headers: [
      { name: "Content-Type", value: "application/json; charset=utf-8" },
      { name: "Cache-Control", value: "no-store" },
      { name: "Server", value: "nginx" },
    ],
    req_body_text: base.method === "POST" ? JSON.stringify({ page: 1, size: 20 }) : null,
    res_body_text: JSON.stringify(bodyObj),
    req_body_truncated: false,
    res_body_truncated: false,
    req_body_b64: null,
    res_body_b64: null,
  };
}

export async function startProxy(): Promise<ProxyStatus> {
  return call("start_proxy");
}

export async function stopProxy(): Promise<ProxyStatus> {
  return call("stop_proxy");
}

export async function getProxyStatus(): Promise<ProxyStatus> {
  if (!isTauri()) {
    return {
      running: true,
      port: 9080,
      listen_addr: "0.0.0.0",
      system_proxy: false,
      system_proxy_pending: false,
      enhanced_capture: false,
      enhanced_capture_pending: false,
      enhanced_capture_supported: false,
      enhanced_capture_message: "增强抓包仅在桌面客户端中可用",
      session_count: 28,
      capturing: true,
      cert_ready: true,
      lan_ips: ["192.168.66.163"],
      host_rule_count: 0,
      rewrite_rule_count: 0,
      ssl_enabled: true,
    };
  }
  return call("get_proxy_status");
}

export async function enableSystemProxy(): Promise<ProxyStatus> {
  return call("enable_system_proxy");
}

export async function disableSystemProxy(): Promise<ProxyStatus> {
  return call("disable_system_proxy");
}

export async function restoreSystemProxySafe(): Promise<ProxyStatus> {
  return call("restore_system_proxy_safe");
}

export async function enableEnhancedCapture(): Promise<ProxyStatus> {
  return call("enable_enhanced_capture");
}

export async function disableEnhancedCapture(): Promise<ProxyStatus> {
  return call("disable_enhanced_capture");
}

export async function restoreEnhancedCaptureSafe(): Promise<ProxyStatus> {
  return call("restore_enhanced_capture_safe");
}

export async function listSessions(): Promise<SessionSummary[]> {
  if (!isTauri()) return mockSessions();
  return call("list_sessions");
}

export async function getSession(id: string): Promise<SessionDetail> {
  if (!isTauri()) return mockDetail(id);
  return call("get_session", { id });
}

export async function clearSessions(): Promise<void> {
  return call("clear_sessions");
}

export async function removeSessions(ids: string[]): Promise<number> {
  return call("remove_sessions", { ids });
}

export async function setCapturing(capturing: boolean): Promise<ProxyStatus> {
  return call("set_capturing", { capturing });
}

export async function getSettings(): Promise<AppSettings> {
  if (!isTauri()) {
    return {
      port: 9080,
      listen_addr: "0.0.0.0",
      max_sessions: 5000,
      body_limit_bytes: 2 * 1024 * 1024,
      auto_scroll: false,
      theme: "dark",
      ssl_enabled: true,
      ssl_bypass_hosts: [],
    };
  }
  return call("get_settings");
}

export async function setSettings(settings: AppSettings): Promise<AppSettings> {
  return call("set_settings", { settings });
}

export async function cloudGetSettings(): Promise<CloudSyncSettings> {
  if (!isTauri()) {
    return {
      server_url: "http://118.24.80.208:8080",
      project_name: "pulsecap.workspace",
      username: "",
      logged_in: false,
      last_sync_at: null,
    };
  }
  return call("cloud_get_settings");
}

export async function cloudSaveSettings(
  serverUrl: string,
  projectName: string,
): Promise<CloudSyncSettings> {
  return call("cloud_save_settings", { serverUrl, projectName });
}

export async function cloudLogin(
  serverUrl: string,
  projectName: string,
  username: string,
  password: string,
): Promise<CloudSyncSettings> {
  return call("cloud_login", { serverUrl, projectName, username, password });
}

export async function cloudLogout(): Promise<CloudSyncSettings> {
  return call("cloud_logout");
}

export async function cloudPush(
  preferences: Record<string, string>,
): Promise<CloudSyncResult> {
  return call("cloud_push", { preferences });
}

export async function cloudPull(): Promise<CloudSyncResult> {
  return call("cloud_pull");
}

export async function exportRootCert(): Promise<string> {
  return call("export_root_cert");
}

export async function getCertPem(): Promise<string> {
  return call("get_cert_pem");
}

export async function getCertFingerprint(): Promise<string> {
  return call("get_cert_fingerprint");
}

export async function getCertInstallStatus(): Promise<CertInstallStatus> {
  return call("get_cert_install_status");
}

export async function installRootCert(): Promise<CertInstallStatus> {
  return call("install_root_cert");
}

export async function uninstallRootCert(): Promise<CertInstallStatus> {
  return call("uninstall_root_cert");
}

export async function openRootCertKeychain(): Promise<string> {
  return call("open_root_cert_keychain");
}

export async function exportRootCertFile(
  format: "pem" | "der" | "cer" | "crt",
  destDir?: string | null,
): Promise<string> {
  return call("export_root_cert_file", { format, destDir: destDir ?? null });
}

export async function revealCertDir(): Promise<string> {
  return call("reveal_cert_dir");
}

export async function revealAppDir(): Promise<string> {
  return call("reveal_app_dir");
}

export async function copyAsCurl(id: string): Promise<string> {
  if (!isTauri()) {
    const d = mockDetail(id);
    return `curl -X ${d.method} '${d.url}'`;
  }
  return call("copy_as_curl", { id });
}

export async function getLanInfo(): Promise<LanInfo> {
  return call("get_lan_info");
}

export async function getRules(): Promise<RuleSet> {
  return call("get_rules");
}

export async function saveRules(rules: RuleSet): Promise<RuleSet> {
  return call("save_rules", { rules });
}

export async function generateUserTokens(uid: string): Promise<TokenGenerationResult> {
  return call("generate_user_tokens", { uid });
}

export async function getTokenRedisSettings(): Promise<TokenRedisSettings> {
  return call("token_get_redis_settings");
}

export async function saveTokenRedisConfig(
  config: TokenRedisConfigInput,
): Promise<TokenRedisSettings> {
  return call("token_save_redis_config", { config });
}

export async function connectTokenRedis(
  config: TokenRedisConfigInput,
): Promise<TokenRedisSettings> {
  return call("token_connect_redis", { config });
}

export async function exportHar(ids?: string[]): Promise<string> {
  return call("export_har", { ids: ids ?? null });
}

export async function exportHarText(ids?: string[]): Promise<string> {
  return call("export_har_text", { ids: ids ?? null });
}

export async function exportSessionContent(
  ids: string[],
  kind: "request" | "response" | "csv",
): Promise<string> {
  return call("export_session_content", { ids, kind });
}

export async function diagnoseCapture(): Promise<Record<string, unknown>> {
  return call("diagnose_capture");
}

export function onSessionUpsert(handler: (s: SessionSummary) => void): Promise<UnlistenFn> {
  if (!isTauri()) return Promise.resolve(() => undefined);
  return listen<SessionSummary>("proxy://session_upsert", (e) => handler(e.payload));
}

export function onProxyStatus(handler: (s: ProxyStatus) => void): Promise<UnlistenFn> {
  if (!isTauri()) return Promise.resolve(() => undefined);
  return listen<ProxyStatus>("proxy://status", (e) => handler(e.payload));
}

export function onProxyError(handler: (msg: string) => void): Promise<UnlistenFn> {
  if (!isTauri()) return Promise.resolve(() => undefined);
  return listen<string>("proxy://error", (e) => handler(e.payload));
}

export { isTauri };

/* ============================================================
 * 工作台（Postman 能力）
 * ==========================================================*/
import type {
  ApiItem,
  AuthSpec,
  Collection,
  CodeSnippet,
  DeepSeekMockInput,
  DeepSeekMockResult,
  DeepSeekSettings,
  Environment,
  EnvVar,
  FolderItem,
  HistoryEntry,
  ImportResult,
  PcasApplyResult,
  PcasDiffSummary,
  PcasDocument,
  PcasServerConfig,
  RequestSpec,
  RpcResponseResult,
  RpcSpec,
  ResponseResult,
  RunnerConfig,
  RunnerProgress,
  RunnerReport,
  SessionImportResult,
  SessionMatchResult,
  SourceOpenResult,
  StoredCookie,
  ScriptLibraryItem,
  PreRequestOperation,
  WorkspaceTree,
  WorkspaceProject,
  GrpcSchema,
  GrpcWorkspaceImportResult,
  GrpcSpec,
  MqttSpec,
  ProtoSource,
  ProtocolResult,
  SseSpec,
  WebSocketSpec,
  WorkspaceReplaceResult,
  WorkspaceSearchMatch,
  MockRequestLog,
  MockServerConfig,
  MockServerStatus,
} from "../workspaceTypes";
import { emptyTree } from "../workspaceTypes";

export async function wsGetTree(): Promise<WorkspaceTree> {
  if (!isTauri()) return emptyTree;
  return call("ws_get_tree");
}

export async function wsSearchWorkspace(
  query: string,
  collectionId?: string | null,
  caseSensitive = false,
): Promise<WorkspaceSearchMatch[]> {
  return call("ws_search_workspace", {
    query,
    collectionId: collectionId ?? null,
    caseSensitive,
  });
}

export async function wsReplaceWorkspace(
  query: string,
  replacement: string,
  collectionId?: string | null,
  caseSensitive = false,
): Promise<WorkspaceReplaceResult> {
  return call("ws_replace_workspace", {
    query,
    replacement,
    collectionId: collectionId ?? null,
    caseSensitive,
  });
}

export async function wsExportWorkspaceBackup(collectionId: string): Promise<string> {
  return call("ws_export_workspace_backup", { collectionId });
}

export async function wsImportWorkspaceBackup(content: string): Promise<string> {
  return call("ws_import_workspace_backup", { content });
}

export async function wsStartMockServer(config: MockServerConfig): Promise<MockServerStatus> {
  return call("ws_start_mock_server", { config });
}

export async function wsStopMockServer(): Promise<boolean> {
  return call("ws_stop_mock_server");
}

export async function wsGetMockStatus(): Promise<MockServerStatus> {
  return call("ws_get_mock_status");
}

export async function wsListMockLogs(): Promise<MockRequestLog[]> {
  return call("ws_list_mock_logs");
}

export async function wsClearMockLogs(): Promise<number> {
  return call("ws_clear_mock_logs");
}

export async function wsExportCollectionDocs(
  collectionId: string,
  format: "markdown" | "html",
): Promise<string> {
  return call("ws_export_collection_docs", { collectionId, format });
}

export async function wsImportContent(
  fileName: string,
  content: string,
  format = "auto",
): Promise<ImportResult> {
  return call("ws_import_content", { fileName, content, format });
}

export async function wsImportCurl(
  content: string,
  collectionId?: string | null,
): Promise<ImportResult> {
  return call("ws_import_curl", { content, collectionId: collectionId ?? null });
}

export async function wsExportCollection(
  collectionId: string,
  format: "postman" | "openapi",
): Promise<string> {
  return call("ws_export_collection", { collectionId, format });
}

export async function wsExportRequest(apiId: string, format: "curl"): Promise<string> {
  return call("ws_export_request", { apiId, format });
}

export async function wsGenerateCodeSnippets(apiId: string): Promise<CodeSnippet[]> {
  return call("ws_generate_code_snippets", { apiId });
}

export async function wsSessionsToRequests(
  sessionIds: string[],
  collectionId?: string | null,
): Promise<SessionImportResult> {
  return call("ws_sessions_to_requests", {
    sessionIds,
    collectionId: collectionId ?? null,
  });
}

export async function wsMatchSessionToApi(sessionId: string): Promise<SessionMatchResult> {
  return call("ws_match_session_to_api", { sessionId });
}

export async function wsGetApi(id: string): Promise<ApiItem> {
  return call("ws_get_api", { id });
}

export async function wsCreateProject(name: string): Promise<WorkspaceProject> {
  return call("ws_create_project", { name });
}

export async function wsSaveScript(script: ScriptLibraryItem): Promise<ScriptLibraryItem> {
  return call("ws_save_script", { script });
}

export async function wsDeleteScript(id: string): Promise<void> {
  return call("ws_delete_script", { id });
}

export async function wsReorderScripts(
  projectId: string | null,
  orderedIds: string[],
): Promise<ScriptLibraryItem[]> {
  return call("ws_reorder_scripts", { projectId, orderedIds });
}

export async function wsSetPreRequestScript(
  scope: "project" | "collection" | "api",
  id: string,
  script: string,
): Promise<void> {
  return call("ws_set_pre_request_script", { scope, id, script });
}

export async function wsSetPreRequestOperations(
  scope: "project" | "collection" | "api",
  id: string,
  operations: PreRequestOperation[],
): Promise<void> {
  return call("ws_set_pre_request_operations", { scope, id, operations });
}

export async function wsRenameProject(id: string, name: string): Promise<void> {
  return call("ws_rename_project", { id, name });
}

export async function wsDeleteProject(id: string): Promise<void> {
  return call("ws_delete_project", { id });
}

export async function wsCreateCollection(
  name: string,
  projectId?: string | null,
): Promise<Collection> {
  return call("ws_create_collection", { name, projectId: projectId ?? null });
}

export async function wsRenameCollection(id: string, name: string): Promise<void> {
  return call("ws_rename_collection", { id, name });
}

export async function wsSaveCollection(collection: Collection): Promise<Collection> {
  return call("ws_save_collection", { collection });
}

export async function wsDeleteCollection(id: string): Promise<void> {
  return call("ws_delete_collection", { id });
}

export async function wsMoveCollection(id: string, targetIndex: number): Promise<void> {
  return call("ws_move_collection", { id, targetIndex });
}

export async function wsCreateFolder(
  collectionId: string,
  parentId: string | null,
  name: string,
): Promise<FolderItem> {
  return call("ws_create_folder", { collectionId, parentId, name });
}

export async function wsRenameFolder(id: string, name: string): Promise<void> {
  return call("ws_rename_folder", { id, name });
}

export async function wsDeleteFolder(id: string): Promise<void> {
  return call("ws_delete_folder", { id });
}

export async function wsCreateApi(
  collectionId: string,
  folderId: string | null,
  name: string,
  method?: string,
  url?: string,
): Promise<ApiItem> {
  return call("ws_create_api", { collectionId, folderId, name, method, url });
}

export async function wsSaveApi(api: ApiItem): Promise<ApiItem> {
  return call("ws_save_api", { api });
}

export async function wsDeleteApis(ids: string[]): Promise<number> {
  return call("ws_delete_apis", { ids });
}

export async function wsMoveApi(
  id: string,
  collectionId: string,
  folderId: string | null,
  targetIndex: number,
): Promise<void> {
  return call("ws_move_api", { id, collectionId, folderId, targetIndex });
}

export async function wsMoveFolder(
  id: string,
  collectionId: string,
  parentId: string | null,
  targetIndex: number,
): Promise<void> {
  return call("ws_move_folder", { id, collectionId, parentId, targetIndex });
}

export async function wsDuplicateApi(
  id: string,
  collectionId?: string | null,
  folderId?: string | null,
): Promise<ApiItem> {
  return call("ws_duplicate_api", {
    id,
    collectionId: collectionId ?? null,
    folderId: folderId ?? null,
  });
}

export async function wsDuplicateFolder(
  id: string,
  collectionId?: string | null,
  parentId?: string | null,
): Promise<FolderItem> {
  return call("ws_duplicate_folder", {
    id,
    collectionId: collectionId ?? null,
    parentId: parentId ?? null,
  });
}

export async function wsDuplicateCollection(id: string): Promise<Collection> {
  return call("ws_duplicate_collection", { id });
}

export async function wsSaveEnvironment(env: Environment): Promise<Environment> {
  return call("ws_save_environment", { env });
}

export async function wsDeleteEnvironment(id: string): Promise<void> {
  return call("ws_delete_environment", { id });
}

export async function wsSetActiveEnv(id: string | null): Promise<void> {
  return call("ws_set_active_env", { id });
}

export async function wsSaveGlobals(globals: EnvVar[]): Promise<void> {
  return call("ws_save_globals", { globals });
}

export async function wsResolveVars(
  collectionId?: string | null,
): Promise<Record<string, string>> {
  if (!isTauri()) return {};
  return call("ws_resolve_vars", { collectionId: collectionId ?? null });
}

export async function wsListHistory(query = "", limit = 200): Promise<HistoryEntry[]> {
  if (!isTauri()) return [];
  return call("ws_list_history", { query, limit });
}

export async function wsClearHistory(): Promise<number> {
  return call("ws_clear_history");
}

export async function deepSeekGetSettings(): Promise<DeepSeekSettings> {
  if (!isTauri()) return { configured: false, model: "deepseek-v4-flash" };
  return call("deepseek_get_settings");
}

export async function deepSeekSaveApiKey(apiKey: string): Promise<DeepSeekSettings> {
  return call("deepseek_save_api_key", { apiKey });
}

export async function deepSeekGenerateJsonMock(
  input: DeepSeekMockInput,
): Promise<DeepSeekMockResult> {
  return call("deepseek_generate_json_mock", { input });
}

export async function wsListCookies(): Promise<StoredCookie[]> {
  if (!isTauri()) return [];
  return call("ws_list_cookies");
}

export async function wsSaveCookie(cookie: StoredCookie): Promise<StoredCookie> {
  return call("ws_save_cookie", { cookie });
}

export async function wsDeleteCookie(id: string): Promise<void> {
  return call("ws_delete_cookie", { id });
}

export async function wsClearCookies(): Promise<number> {
  return call("ws_clear_cookies");
}

export async function wsGetPcasConfig(): Promise<PcasServerConfig> {
  return call("ws_get_pcas_config");
}

export async function wsPreviewPcasImport(document: PcasDocument): Promise<PcasDiffSummary> {
  return call("ws_preview_pcas_import", { document });
}

export async function wsApplyPcasImport(
  document: PcasDocument,
  selectedJavaRefs?: string[] | null,
): Promise<PcasApplyResult> {
  return call("ws_apply_pcas_import", {
    request: { document, selected_java_refs: selectedJavaRefs ?? null },
  });
}

export async function wsOpenSource(apiId: string): Promise<SourceOpenResult> {
  return call("ws_open_source", { apiId });
}

export function onPcasImported(
  handler: (result: PcasApplyResult) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) return Promise.resolve(() => undefined);
  return listen<PcasApplyResult>("pcas://imported", (event) => handler(event.payload));
}

export async function wsSendRequest(
  spec: RequestSpec,
  collectionId?: string | null,
  apiId?: string | null,
  runTests = true,
  preRequestScript?: string,
  testScript?: string,
  preRequestOperations?: PreRequestOperation[],
): Promise<ResponseResult> {
  return call("ws_send_request", {
    spec,
    collectionId: collectionId ?? null,
    apiId: apiId ?? null,
    runTests,
    preRequestScript,
    preRequestOperations,
    testScript,
  });
}

export async function wsOAuth2Authorize(
  flowId: string,
  auth: AuthSpec,
  timeoutSecs = 180,
): Promise<AuthSpec> {
  return call("ws_oauth2_authorize", { flowId, auth, timeoutSecs });
}

export async function wsOAuth2Acquire(auth: AuthSpec): Promise<AuthSpec> {
  return call("ws_oauth2_acquire", { auth });
}

export async function wsOAuth2Refresh(auth: AuthSpec): Promise<AuthSpec> {
  return call("ws_oauth2_refresh", { auth });
}

export async function wsOAuth2Cancel(flowId: string): Promise<boolean> {
  return call("ws_oauth2_cancel", { flowId });
}

export async function wsCancelRequest(execId: string): Promise<boolean> {
  if (!isTauri()) return false;
  return call("ws_cancel_request", { execId });
}

export async function wsRunCollection(config: RunnerConfig): Promise<RunnerReport> {
  return call("ws_run_collection", { config });
}

export async function wsCancelRunner(runId: string): Promise<boolean> {
  return call("ws_cancel_runner", { runId });
}

export async function wsExportRunnerReport(
  report: RunnerReport,
  format: "json" | "html",
): Promise<string> {
  return call("ws_export_runner_report", { report, format });
}

export async function wsRunnerCliCommand(config: RunnerConfig): Promise<string> {
  return call("ws_runner_cli_command", { config });
}

export function onRunnerProgress(
  handler: (progress: RunnerProgress) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) return Promise.resolve(() => undefined);
  return listen<RunnerProgress>("workspace://runner-progress", (event) => handler(event.payload));
}

export async function wsProtocolWebSocket(spec: WebSocketSpec): Promise<ProtocolResult> {
  return call("ws_protocol_websocket", { spec });
}

export async function wsProtocolSse(spec: SseSpec): Promise<ProtocolResult> {
  return call("ws_protocol_sse", { spec });
}

export async function wsProtocolMqtt(spec: MqttSpec): Promise<ProtocolResult> {
  return call("ws_protocol_mqtt", { spec });
}

export async function wsProtocolGrpc(spec: GrpcSpec): Promise<ProtocolResult> {
  return call("ws_protocol_grpc", { spec });
}

export async function wsSendRpc(spec: RpcSpec, timeoutMs = 30_000): Promise<RpcResponseResult> {
  return call("ws_send_rpc", { spec, timeoutMs });
}

export async function wsGrpcImportProto(sources: ProtoSource[]): Promise<GrpcSchema> {
  return call("ws_grpc_import_proto", { sources });
}

export async function wsImportGrpcSchema(schema: GrpcSchema, endpoint: string, collectionId?: string | null): Promise<GrpcWorkspaceImportResult> {
  return call("ws_import_grpc_schema", { schema, endpoint, collectionId: collectionId ?? null });
}

export async function wsGrpcReflect(endpoint: string, timeoutMs = 10_000): Promise<GrpcSchema> {
  return call("ws_grpc_reflect", { endpoint, timeoutMs });
}
