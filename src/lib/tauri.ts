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

export async function startProxy(): Promise<ProxyStatus> {
  return call("start_proxy");
}

export async function stopProxy(): Promise<ProxyStatus> {
  return call("stop_proxy");
}

export async function getProxyStatus(): Promise<ProxyStatus> {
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
  return call("list_sessions");
}

export async function getSession(id: string): Promise<SessionDetail> {
  return call("get_session", { id });
}

export async function clearSessions(): Promise<void> {
  return call("clear_sessions");
}

export async function setCapturing(capturing: boolean): Promise<ProxyStatus> {
  return call("set_capturing", { capturing });
}

export async function getSettings(): Promise<AppSettings> {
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
