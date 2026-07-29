export type ColumnKey =
  | "index"
  | "method"
  | "status"
  | "host"
  | "path"
  | "time"
  | "size"
  | "source"
  | "at";

export interface ColumnDef {
  key: ColumnKey;
  label: string;
  width: string; // grid fr or px
  align?: "left" | "right" | "center";
  mandatory?: boolean;
}

export const ALL_COLUMNS: ColumnDef[] = [
  { key: "index", label: "#", width: "44px", mandatory: true },
  { key: "method", label: "Method", width: "64px", mandatory: true },
  { key: "status", label: "Code", width: "52px", align: "right", mandatory: true },
  { key: "host", label: "Host", width: "minmax(100px,1.3fr)", mandatory: true },
  { key: "path", label: "Path", width: "minmax(120px,1.8fr)", mandatory: true },
  { key: "time", label: "Time", width: "64px", align: "right" },
  { key: "size", label: "Size", width: "58px", align: "right" },
  { key: "source", label: "Source", width: "70px" },
  { key: "at", label: "At", width: "70px", align: "right" },
];

const STORAGE_KEY = "pulsecap.columns.v1";

export function loadVisibleColumns(): ColumnKey[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return ALL_COLUMNS.map((c) => c.key);
    const parsed = JSON.parse(raw) as ColumnKey[];
    const allowed = new Set(ALL_COLUMNS.map((c) => c.key));
    const next = parsed.filter((k) => allowed.has(k));
    // 保证必选列
    for (const c of ALL_COLUMNS) {
      if (c.mandatory && !next.includes(c.key)) next.unshift(c.key);
    }
    return next.length ? next : ALL_COLUMNS.map((c) => c.key);
  } catch {
    return ALL_COLUMNS.map((c) => c.key);
  }
}

export function saveVisibleColumns(keys: ColumnKey[]) {
  localStorage.setItem(STORAGE_KEY, JSON.stringify(keys));
}

export function gridTemplate(keys: ColumnKey[]): string {
  const map = new Map(ALL_COLUMNS.map((c) => [c.key, c]));
  return keys
    .map((k) => map.get(k)?.width ?? "80px")
    .join(" ");
}
