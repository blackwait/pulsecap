export type NavKey =
  | "capture"
  | "workspace"
  | "cert"
  | "device"
  | "rules"
  | "settings";

export type TrafficSource = "local" | "android" | "unknown";

export interface HeaderPair {
  name: string;
  value: string;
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
  source: TrafficSource;
  remote_ip?: string | null;
  process_name?: string | null;
  req_size: number;
  res_size: number;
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

export interface ProxyStatus {
  running: boolean;
  port: number;
  listen_addr: string;
  system_proxy: boolean;
  session_count: number;
  capturing: boolean;
  cert_ready: boolean;
  lan_ips: string[];
  host_rule_count?: number;
  rewrite_rule_count?: number;
}

export interface AppSettings {
  port: number;
  listen_addr: string;
  max_sessions: number;
  body_limit_bytes: number;
  auto_scroll: boolean;
  theme: "dark";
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
