import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppSettings,
  CertInstallStatus,
  LanInfo,
  ProxyStatus,
  RuleSet,
  SessionDetail,
  SessionSummary,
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
      source: "local" as const,
      remote_ip: `104.19.${i}.${(i * 7) % 255}`,
      process_name: "Microsoft Edge",
      req_size: 200 + i * 13,
      res_size: 900 + i * 137,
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
      session_count: 28,
      capturing: true,
      cert_ready: true,
      lan_ips: ["192.168.66.163"],
      host_rule_count: 0,
      rewrite_rule_count: 0,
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
    };
  }
  return call("get_settings");
}

export async function setSettings(settings: AppSettings): Promise<AppSettings> {
  return call("set_settings", { settings });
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

export async function exportHar(ids?: string[]): Promise<string> {
  return call("export_har", { ids: ids ?? null });
}

export async function exportHarText(ids?: string[]): Promise<string> {
  return call("export_har_text", { ids: ids ?? null });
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
