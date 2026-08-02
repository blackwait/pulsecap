import { useEffect, useMemo, useState } from "react";
import { Boxes, Braces, ChevronDown, ChevronUp, Loader2, RefreshCw, Search, X } from "lucide-react";
import * as api from "../../lib/tauri";
import type { ApiItem, FieldDoc, WorkspaceTree } from "../../workspaceTypes";

type CatalogMode = "models" | "components";

export function SchemaCatalogDialog(props: {
  mode: CatalogMode;
  tree: WorkspaceTree;
  onClose: () => void;
  onOpenApi: (id: string) => void;
}) {
  const [items, setItems] = useState<ApiItem[]>([]);
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [warning, setWarning] = useState<string | null>(null);
  const [reloadVersion, setReloadVersion] = useState(0);
  const [expandedTypes, setExpandedTypes] = useState<Set<string>>(() => new Set());

  useEffect(() => {
    let disposed = false;
    setLoading(true);
    setError(null);
    setWarning(null);
    Promise.allSettled(props.tree.apis.map((item) => api.wsGetApi(item.id)))
      .then((results) => {
        if (disposed) return;
        const loaded = results.flatMap((result) => result.status === "fulfilled" && result.value.schema ? [result.value] : []);
        const failed = results.filter((result) => result.status === "rejected");
        setItems(loaded);
        if (failed.length === results.length && failed.length > 0) {
          const first = failed[0] as PromiseRejectedResult;
          setError(`Schema 读取失败：${String(first.reason)}`);
        } else if (failed.length > 0) {
          setWarning(`${failed.length} 个接口读取失败，其余 Schema 已正常展示`);
        }
      })
      .finally(() => {
        if (!disposed) setLoading(false);
      });
    return () => {
      disposed = true;
    };
  }, [props.tree.apis, reloadVersion]);

  const needle = query.trim().toLocaleLowerCase();
  const models = useMemo(
    () => items.filter((item) => !needle || modelText(item).includes(needle)),
    [items, needle],
  );
  const components = useMemo(() => {
    const grouped = new Map<string, Array<{ api: ApiItem; field: FieldDoc; side: string }>>();
    for (const item of items) {
      for (const [side, fields] of [
        ["请求", item.schema?.request_fields ?? []],
        ["响应", item.schema?.response_fields ?? []],
      ] as const) {
        for (const field of fields) {
          const key = field.java_type.trim() || "unknown";
          const rows = grouped.get(key) ?? [];
          rows.push({ api: item, field, side });
          grouped.set(key, rows);
        }
      }
    }
    return [...grouped.entries()]
      .filter(([type, rows]) => !needle || `${type} ${rows.map((row) => `${row.field.path} ${row.api.name}`).join(" ")}`.toLocaleLowerCase().includes(needle))
      .sort((left, right) => right[1].length - left[1].length || left[0].localeCompare(right[0]));
  }, [items, needle]);

  const title = props.mode === "models" ? "数据模型" : "组件库";
  return (
    <div className="fixed inset-0 z-[155] flex items-center justify-center bg-[#f6f7fb]/80 p-5 backdrop-blur-[2px]" onMouseDown={props.onClose}>
      <section className="flex h-[min(760px,88vh)] w-[min(1040px,92vw)] flex-col overflow-hidden rounded-[16px] border border-[#e4e8ef] bg-white shadow-[0_28px_90px_rgba(30,39,56,0.22)]" onMouseDown={(event) => event.stopPropagation()}>
        <header className="flex h-12 shrink-0 items-center gap-2 border-b border-line-soft px-4">
          {props.mode === "models" ? <Braces size={17} className="text-[#0f766e]" /> : <Boxes size={17} className="text-[#0f766e]" />}
          <h2 className="text-[14px] font-semibold text-[#263142]">{title}</h2>
          <span className="text-[11px] text-[#8a94a6]">{props.mode === "models" ? `${models.length} 个接口模型` : `${components.length} 种字段类型`}</span>
          <div className="relative ml-auto w-[260px]">
            <Search size={13} className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-[#98a2b3]" />
            <input className="pc-input !h-7 !pl-8 !text-[11px]" value={query} onChange={(event) => setQuery(event.target.value)} placeholder="搜索模型、字段或类型" autoFocus />
          </div>
          <button className="pc-btn-icon !h-7 !w-7" title="关闭" onClick={props.onClose}><X size={15} /></button>
        </header>
        <div className="min-h-0 flex-1 overflow-auto p-3">
          {loading ? <div className="pc-empty h-full"><Loader2 size={20} className="animate-spin text-[#0f766e]" /> 正在读取 Schema</div> : null}
          {error ? <div className="pc-empty h-full text-rose-500">{error}<button className="pc-btn-secondary mt-3 !h-7" onClick={() => setReloadVersion((value) => value + 1)}><RefreshCw size={12} />重新读取</button></div> : null}
          {!loading && !error && warning ? <div className="mb-2 flex h-8 items-center rounded-[6px] bg-amber-50 px-3 text-[10px] text-amber-700">{warning}<button className="ml-auto hover:underline" onClick={() => setReloadVersion((value) => value + 1)}>重试</button></div> : null}
          {!loading && !error && props.mode === "models" ? models.map((item) => (
            <ModelRow key={item.id} item={item} onOpen={() => { props.onOpenApi(item.id); props.onClose(); }} />
          )) : null}
          {!loading && !error && props.mode === "components" ? components.map(([type, rows]) => (
            <div key={type} className="mb-2 overflow-hidden rounded-[8px] border border-line-soft">
              <div className="flex h-8 items-center bg-[#f8fafc] px-3"><code className="text-[11px] font-semibold text-[#0f766e]">{type}</code><span className="ml-auto text-[10px] text-[#98a2b3]">引用 {rows.length}</span></div>
              {rows.slice(0, expandedTypes.has(type) ? rows.length : 20).map((row, index) => (
                <button key={`${row.api.id}-${row.field.path}-${index}`} className="grid min-h-8 w-full grid-cols-[1fr_90px_1fr] items-center border-t border-line-soft px-3 text-left text-[11px] hover:bg-[#f0fdfa]" onClick={() => { props.onOpenApi(row.api.id); props.onClose(); }}>
                  <span className="truncate font-mono text-[#344054]">{row.field.path}</span><span className="text-[#8a94a6]">{row.side}</span><span className="truncate text-[#667085]">{row.api.name}</span>
                </button>
              ))}
              {rows.length > 20 ? (
                <button className="flex h-8 w-full items-center justify-center gap-1 border-t border-line-soft text-[10px] text-[#0f766e] hover:bg-[#f0fdfa]" onClick={() => setExpandedTypes((current) => {
                  const next = new Set(current);
                  if (next.has(type)) next.delete(type);
                  else next.add(type);
                  return next;
                })}>
                  {expandedTypes.has(type) ? <ChevronUp size={12} /> : <ChevronDown size={12} />}
                  {expandedTypes.has(type) ? "收起" : `显示其余 ${rows.length - 20} 项`}
                </button>
              ) : null}
            </div>
          )) : null}
          {!loading && !error && ((props.mode === "models" && models.length === 0) || (props.mode === "components" && components.length === 0)) ? <div className="pc-empty h-full">没有可展示的 Schema。可从 OpenAPI、PCAS 导入或在接口中提取字段。</div> : null}
        </div>
      </section>
    </div>
  );
}

function ModelRow(props: { item: ApiItem; onOpen: () => void }) {
  const schema = props.item.schema!;
  return (
    <button className="mb-2 grid min-h-[64px] w-full grid-cols-[minmax(0,1fr)_120px_120px] items-center rounded-[8px] border border-line-soft px-3 text-left hover:border-[#b9ded8] hover:bg-[#f0fdfa]" onClick={props.onOpen}>
      <span className="min-w-0"><span className="block truncate text-[12px] font-semibold text-[#344054]">{props.item.name}</span><span className="mt-1 block truncate font-mono text-[10px] text-[#8a94a6]">{props.item.method} {props.item.url}</span></span>
      <span className="text-[11px] text-[#667085]">请求字段 {schema.request_fields.length}</span>
      <span className="text-[11px] text-[#667085]">响应字段 {schema.response_fields.length}</span>
    </button>
  );
}

function modelText(item: ApiItem): string {
  const schema = item.schema;
  return `${item.name} ${item.method} ${item.url} ${schema?.request_fields.map((field) => `${field.path} ${field.java_type}`).join(" ")} ${schema?.response_fields.map((field) => `${field.path} ${field.java_type}`).join(" ")}`.toLocaleLowerCase();
}
