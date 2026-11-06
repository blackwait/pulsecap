export type NavKey =
  | "capture"
  | "workspace"
  | "cert"
  | "device"
  | "token"
  | "rules"
  | "settings";

export type TrafficSource = "local" | "android" | "unknown";
export type ResponseBodyKind = "json" | "text" | "html" | "image" | "media" | "binary";

export interface HeaderPair {
  name: string;
  value: string;
  /** 文档用类型（string/number/...），发请求不用 */
  value_type?: string;
  /** Header 说明/备注，发请求不用 */
  description?: string;
}

export interface SessionTimings {
  dns_ms?: number | null;
  connect_ms?: number | null;
  tls_ms?: number | null;
  ttfb_ms?: number | null;
  download_ms?: number | null;
  total_ms?: number | null;
}

export interface SessionSummary {
  id: string;
  index: number;
  method: string;
  url: string;
  host: string;
  path: string;
  status?: number | null;
  protocol: string;
  /** 实际 HTTP 版本，例如 HTTP/1.1、HTTP/2 */
  http_version?: string | null;
  /** 请求是否为 WebSocket Upgrade 握手 */
  is_websocket?: boolean;
  source: TrafficSource;
  remote_ip?: string | null;
  process_name?: string | null;
  req_size: number;
  res_size: number;
  /** 标准化后的响应 Content-Type（不含 charset 等参数） */
  res_content_type?: string | null;
  /** 后端基于响应文件特征、Content-Type 和字节内容判定的正文类型 */
  res_body_kind?: ResponseBodyKind | null;
  started_at: number;
  ended_at?: number | null;
  error?: string | null;
  timings: SessionTimings;
}

export interface SessionDetail extends SessionSummary {
  req_headers: HeaderPair[];
  res_headers: HeaderPair[];
  req_body_text?: string | null;
  res_body_text?: string | null;
  req_body_truncated: boolean;
  res_body_truncated: boolean;
  /** 二进制正文的 base64（文本正文时为 null） */
  req_body_b64?: string | null;
  res_body_b64?: string | null;
}

/** WebSocket 中继旁路解析出的单帧元数据（只读）。 */
export interface WsFrame {
  /** send = 客户端 → 上游；recv = 上游 → 客户端 */
  direction: "send" | "recv" | string;
  opcode: number;
  payload_len: number;
  /** 文本帧的截断预览；二进制/控制帧为 null */
  preview?: string | null;
  timestamp_ms: number;
}

export interface ProxyStatus {
  running: boolean;
  port: number;
  listen_addr: string;
  system_proxy: boolean;
  system_proxy_pending: boolean;
  enhanced_capture: boolean;
  enhanced_capture_pending: boolean;
  enhanced_capture_supported: boolean;
  enhanced_capture_message: string | null;
  session_count: number;
  capturing: boolean;
  cert_ready: boolean;
  lan_ips: string[];
  host_rule_count?: number;
  rewrite_rule_count?: number;
  ssl_enabled: boolean;
}

export interface AppSettings {
  port: number;
  listen_addr: string;
  max_sessions: number;
  body_limit_bytes: number;
  auto_scroll: boolean;
  theme: "dark";
  ssl_enabled: boolean;
  ssl_bypass_hosts: string[];
  http2_enabled: boolean;
}

export interface CloudSyncSettings {
  server_url: string;
  project_name: string;
  /** 强制 HTTPS：开启后非回环 http 地址被拒绝 */
  require_https: boolean;
  username: string;
  logged_in: boolean;
  last_sync_at?: number | null;
}

export interface CloudSyncResult {
  message: string;
  project_name: string;
  synced_at: number;
  projects: number;
  collections: number;
  apis: number;
  scripts: number;
  environments: number;
  cookies: number;
  rules: number;
  preferences: Record<string, string>;
}

export type TokenSource = "app" | "pc";

export interface GeneratedToken {
  source: TokenSource;
  token: string;
  short_token: string;
  tenant_key: string;
  package_name: string;
  expire_at: number;
  reg_rt: string;
}

export interface TokenGenerationResult {
  uid: number;
  tokens: GeneratedToken[];
}

export type RewriteAction =
  | { replace_url: { value: string } }
  | { set_request_header: { name: string; value: string } }
  | { remove_request_header: { name: string } }
  | { set_response_header: { name: string; value: string } }
  | { mock_response: { status: number; content_type: string; body: string } };

// serde externally tagged enum with snake_case -> actually we used #[serde(rename_all = "snake_case")]
// on enum with struct variants, default is externally tagged:
// {"replace_url":{"value":"..."}}

export interface HostRule {
  id: string;
  enabled: boolean;
  host: string;
  target: string;
  comment: string;
}

export interface RewriteRule {
  id: string;
  enabled: boolean;
  name: string;
  match_url: string;
  actions: RewriteAction[];
}

export interface RuleSet {
  hosts: HostRule[];
  rewrites: RewriteRule[];
}

export interface LanInfo {
  ips: string[];
  port: number;
  cert_url: string;
  setup_url: string;
  ios_url: string;
  android_url: string;
}

export const defaultSettings: AppSettings = {
  port: 9080,
  listen_addr: "0.0.0.0",
  max_sessions: 5000,
  body_limit_bytes: 2 * 1024 * 1024,
  auto_scroll: true,
  theme: "dark",
  ssl_enabled: true,
  ssl_bypass_hosts: [],
  http2_enabled: true,
};

export const emptyRules: RuleSet = { hosts: [], rewrites: [] };

export interface CertInstallStatus {
  platform: string;
  installed: boolean;
  trusted: boolean;
  keychain?: string | null;
  message: string;
  can_auto_install: boolean;
}
