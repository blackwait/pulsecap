import type { RpcSerialization, RpcSpec } from "../workspaceTypes";

const STORAGE_KEY = "pulsecap.workspace.dubbo-preferences.v1";

export type DubboConnectionMode = "registry" | "direct";

export interface DubboPreferences {
  connectionMode: DubboConnectionMode;
  registry: string;
  endpoint: string;
  group: string;
  version: string;
  application: string;
  serialization: RpcSerialization;
  timeoutMs: number;
  propertiesText: string;
}

const defaults: DubboPreferences = {
  connectionMode: "registry",
  registry: "",
  endpoint: "",
  group: "",
  version: "",
  application: "pulsecap-rpc-client",
  serialization: "hessian2",
  timeoutMs: 30_000,
  propertiesText: "",
};

const serializations = new Set<RpcSerialization>([
  "protobuf",
  "hessian2",
  "fastjson2",
  "java",
  "kryo",
  "fst",
]);

export function loadDubboPreferences(): DubboPreferences {
  try {
    const value = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "{}") as Partial<DubboPreferences>;
    return {
      connectionMode: value.connectionMode === "direct" ? "direct" : "registry",
      registry: text(value.registry),
      endpoint: text(value.endpoint),
      group: text(value.group),
      version: text(value.version),
      application: text(value.application) || defaults.application,
      serialization: serializations.has(value.serialization as RpcSerialization)
        ? value.serialization as RpcSerialization
        : defaults.serialization,
      timeoutMs: timeout(value.timeoutMs),
      propertiesText: text(value.propertiesText),
    };
  } catch {
    return { ...defaults };
  }
}

export function saveDubboPreferences(
  rpc: RpcSpec,
  timeoutMs: number,
  propertiesText?: string,
): void {
  const previous = loadDubboPreferences();
  const next: DubboPreferences = {
    connectionMode: rpc.registry !== null && rpc.registry !== undefined ? "registry" : "direct",
    registry: rpc.registry?.trim() || previous.registry,
    endpoint: rpc.endpoint.trim() || previous.endpoint,
    group: rpc.group?.trim() || "",
    version: rpc.version?.trim() || "",
    application: rpc.application?.trim() || defaults.application,
    serialization: rpc.serialization,
    timeoutMs: timeout(timeoutMs),
    propertiesText: propertiesText ?? previous.propertiesText,
  };
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
  } catch {
    // Local persistence is best-effort; request editing must remain available.
  }
}

export function saveDubboPropertiesText(propertiesText: string): void {
  const previous = loadDubboPreferences();
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ ...previous, propertiesText }));
  } catch {
    // Local persistence is best-effort; request editing must remain available.
  }
}

function text(value: unknown): string {
  return typeof value === "string" ? value : "";
}

function timeout(value: unknown): number {
  const parsed = typeof value === "number" ? value : Number(value);
  return Number.isFinite(parsed)
    ? Math.max(100, Math.min(300_000, Math.round(parsed)))
    : defaults.timeoutMs;
}
