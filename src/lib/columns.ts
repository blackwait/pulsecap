export type ColumnKey =
  | "index"
  | "method"
  | "status"
  | "host"
  | "path"
  | "process"
  | "remote"
  | "time"
  | "size"
  | "source"
  | "at";

export interface ColumnDef {
  key: ColumnKey;
  label: string;
  /** 默认像素宽度，可拖拽调整 */
  defaultWidth: number;
  minWidth: number;
  align?: "left" | "right" | "center";
  mandatory?: boolean;
}

/** 对齐 Reqable 列表头：方法/状态码/主机/路径/应用程序/服务器IP/时长/大小 */
export const ALL_COLUMNS: ColumnDef[] = [
  { key: "index", label: "#", defaultWidth: 40, minWidth: 32, mandatory: true },
  { key: "method", label: "方法", defaultWidth: 58, minWidth: 48, mandatory: true },
  { key: "status", label: "状态码", defaultWidth: 56, minWidth: 48, align: "right", mandatory: true },
  { key: "host", label: "主机", defaultWidth: 140, minWidth: 80, mandatory: true },
  { key: "path", label: "路径", defaultWidth: 220, minWidth: 100, mandatory: true },
  { key: "process", label: "应用程序", defaultWidth: 120, minWidth: 72 },
  { key: "remote", label: "服务器IP", defaultWidth: 110, minWidth: 80 },
  { key: "time", label: "时长", defaultWidth: 64, minWidth: 48, align: "right" },
  { key: "size", label: "大小", defaultWidth: 64, minWidth: 48, align: "right" },
  { key: "source", label: "来源", defaultWidth: 56, minWidth: 48 },
  { key: "at", label: "时间", defaultWidth: 70, minWidth: 56, align: "right" },
];

const VISIBLE_KEY = "pulsecap.columns.v3.visible";
const WIDTHS_KEY = "pulsecap.columns.v3.widths";

const DEFAULT_VISIBLE: ColumnKey[] = [
  "index",
  "method",
  "status",
  "host",
  "path",
  "process",
  "remote",
  "time",
  "size",
];

export function loadVisibleColumns(): ColumnKey[] {
  try {
    // migrate v2 if present
    const raw = localStorage.getItem(VISIBLE_KEY) || localStorage.getItem("pulsecap.columns.v2");
    if (!raw) return [...DEFAULT_VISIBLE];
    const parsed = JSON.parse(raw) as ColumnKey[];
    const allowed = new Set(ALL_COLUMNS.map((c) => c.key));
    const next = parsed.filter((k) => allowed.has(k));
    for (const c of ALL_COLUMNS) {
      if (c.mandatory && !next.includes(c.key)) next.unshift(c.key);
    }
    return next.length ? next : [...DEFAULT_VISIBLE];
  } catch {
    return [...DEFAULT_VISIBLE];
  }
}

export function saveVisibleColumns(keys: ColumnKey[]) {
  localStorage.setItem(VISIBLE_KEY, JSON.stringify(keys));
}

export function loadColumnWidths(): Partial<Record<ColumnKey, number>> {
  try {
    const raw = localStorage.getItem(WIDTHS_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as Record<string, number>;
    const out: Partial<Record<ColumnKey, number>> = {};
    for (const c of ALL_COLUMNS) {
      const w = parsed[c.key];
      if (typeof w === "number" && w >= c.minWidth) out[c.key] = w;
    }
    return out;
  } catch {
    return {};
  }
}

export function saveColumnWidths(widths: Partial<Record<ColumnKey, number>>) {
  localStorage.setItem(WIDTHS_KEY, JSON.stringify(widths));
}

export function resolveWidth(
  key: ColumnKey,
  widths: Partial<Record<ColumnKey, number>>,
): number {
  const def = ALL_COLUMNS.find((c) => c.key === key);
  const w = widths[key] ?? def?.defaultWidth ?? 80;
  return Math.max(def?.minWidth ?? 40, w);
}

export function gridTemplate(
  keys: ColumnKey[],
  widths: Partial<Record<ColumnKey, number>>,
): string {
  return keys.map((k) => `${resolveWidth(k, widths)}px`).join(" ");
}
