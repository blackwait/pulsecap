import { useMemo, useState } from "react";
import { Search } from "lucide-react";
import type { ApiSchema, FieldDoc } from "../../workspaceTypes";

/** 展示接口 Schema：字段名 + 字段说明（Javadoc），不依赖请求结果 */
export function SchemaView(props: { schema: ApiSchema }) {
  const [side, setSide] = useState<"request" | "response">("request");
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<"all" | "required" | "changed">("all");
  const fields =
    side === "request" ? props.schema.request_fields : props.schema.response_fields;
  const visibleFields = useMemo(() => {
    const keyword = query.trim().toLocaleLowerCase();
    return fields.filter((field) => {
      if (filter === "required" && !field.required) return false;
      if (filter === "changed" && !["added", "removed"].includes(field.sync_state ?? "")) {
        return false;
      }
      if (!keyword) return true;
      return [field.path, field.name, field.java_type, field.doc, ...field.constraints]
        .join(" ")
        .toLocaleLowerCase()
        .includes(keyword);
    });
  }, [fields, filter, query]);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex shrink-0 items-center gap-1.5 border-b border-line-soft px-3 py-1.5">
        <button
          className={`pc-proto-chip ${side === "request" ? "pc-proto-chip-active" : ""}`}
          onClick={() => setSide("request")}
        >
          请求 {props.schema.request_fields.length}
        </button>
        <button
          className={`pc-proto-chip ${side === "response" ? "pc-proto-chip-active" : ""}`}
          onClick={() => setSide("response")}
        >
          响应 {props.schema.response_fields.length}
        </button>
        <div className="relative ml-auto min-w-0 w-[150px]">
          <Search
            size={11}
            className="pointer-events-none absolute left-1.5 top-1/2 -translate-y-1/2 text-ink-faint"
          />
          <input
            className="pc-input !h-6 !w-full !pl-5.5 !text-[10px]"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="搜索字段"
          />
        </div>
        <select
          className="pc-select !h-6 !w-[72px] !text-[10px]"
          value={filter}
          onChange={(event) => setFilter(event.target.value as typeof filter)}
        >
          <option value="all">全部</option>
          <option value="required">必填</option>
          <option value="changed">有变更</option>
        </select>
      </div>

      <div className="grid shrink-0 grid-cols-[minmax(140px,1.1fr)_minmax(120px,1fr)_110px_1fr] gap-2 border-b border-line-soft bg-[#f8f9fc] px-3 py-1.5 text-[10px] font-semibold text-ink-faint">
        <span>字段</span>
        <span>字段名称</span>
        <span>类型</span>
        <span>约束 / 说明</span>
      </div>

      {visibleFields.length === 0 ? (
        <div className="pc-empty !min-h-[100px] text-[11px]">
          {fields.length === 0
            ? "该侧没有字段信息。从 IDEA 导出或导入 OpenAPI 后会显示。"
            : "没有匹配的字段。"}
        </div>
      ) : (
        <div className="min-h-0 flex-1 overflow-auto">
          {visibleFields.map((field) => (
            <FieldRow key={field.path} field={field} />
          ))}
        </div>
      )}
    </div>
  );
}

function FieldRow(props: { field: FieldDoc }) {
  const f = props.field;
  const depth = Math.max(0, f.path.split(".").length - 1);
  const title = f.doc.trim();
  return (
    <div
      className={`grid grid-cols-[minmax(140px,1.1fr)_minmax(120px,1fr)_110px_1fr] items-start gap-2 border-b border-line-soft/60 px-3 py-1.5 hover:bg-[#f0fdfa] ${
        f.sync_state === "added"
          ? "bg-emerald-50/70"
          : f.sync_state === "removed"
            ? "bg-[#f8f9fc] opacity-60"
            : ""
      }`}
    >
      <div className="min-w-0" style={{ paddingLeft: depth * 12 }}>
        <div
          className={`truncate font-mono text-[12px] ${
            f.deprecated ? "text-ink-faint line-through" : "text-[#0f766e]"
          }`}
          title={f.path || f.name}
        >
          {f.name || f.path}
        </div>
        {f.path && f.path !== f.name ? (
          <div className="truncate font-mono text-[10px] text-ink-faint" title={f.path}>
            {f.path}
          </div>
        ) : null}
      </div>
      <div className="min-w-0 text-[12px] text-[#4f5b6f]" title={title || undefined}>
        {title || <span className="text-ink-faint">—</span>}
      </div>
      <div className="min-w-0 truncate font-mono text-[11px] text-ink-faint" title={f.java_type}>
        {f.java_type || "—"}
      </div>
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-1">
          {f.required ? <Badge text="必填" tone="warn" /> : null}
          {f.sync_state === "added" ? <Badge text="新增" /> : null}
          {f.sync_state === "removed" ? <Badge text="源码已删" tone="danger" /> : null}
          {f.deprecated ? <Badge text="已废弃" tone="danger" /> : null}
          {f.constraints.map((item, index) => (
            <Badge key={`${item}-${index}`} text={item} />
          ))}
        </div>
        {f.enum_values.length > 0 ? (
          <div className="mt-1 flex flex-wrap gap-1.5 font-mono text-[10px] text-ink-faint">
            {f.enum_values.map((item) => (
              <span key={item.code} title={item.doc || item.name}>
                {item.code}
                {item.name ? `=${item.name}` : ""}
              </span>
            ))}
          </div>
        ) : null}
      </div>
    </div>
  );
}

function Badge(props: { text: string; tone?: "warn" | "danger" }) {
  const cls =
    props.tone === "warn"
      ? "border-amber-500/30 bg-amber-50 text-amber-700"
      : props.tone === "danger"
        ? "border-rose-500/30 bg-rose-50 text-rose-600"
        : "border-line-soft bg-white text-[#667085]";
  return (
    <span className={`whitespace-nowrap rounded border px-1 py-px text-[9px] ${cls}`}>
      {props.text}
    </span>
  );
}

export function schemaFieldCount(schema: ApiSchema | null | undefined): number {
  if (!schema) return 0;
  return (schema.request_fields?.length ?? 0) + (schema.response_fields?.length ?? 0);
}
