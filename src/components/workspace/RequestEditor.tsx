import { useEffect, useMemo, useState } from "react";
import { Clock3, Database, Download, FileCode2, FilePlus2, LibraryBig, Loader2, Plus, RefreshCw, Send, Square, Trash2, X } from "lucide-react";
import type { HeaderPair } from "../../types";
import type {
  ApiItem,
  ApiExample,
  AuthSpec,
  BodyMode,
  FormField,
  FieldDoc,
  MultipartField,
  QueryParam,
  RequestBody,
  ScriptLibraryItem,
} from "../../workspaceTypes";
import {
  HTTP_METHODS,
  METHOD_COLORS,
  defaultRequestOptions,
  isDynamicVariable,
} from "../../workspaceTypes";
import {
  wsOAuth2Acquire,
  wsOAuth2Authorize,
  wsOAuth2Cancel,
  wsOAuth2Refresh,
} from "../../lib/tauri";
import { CodeTextEditor } from "./CodeTextEditor";
import { formatJsonBodyText, isJsonContentType, tryFormatJson } from "../../lib/jsonFormat";
import {
  PreRequestOperationsEditor,
  type InheritedOperationGroup,
} from "./PreRequestOperationsEditor";

export type EditorTab = "params" | "body" | "headers" | "cookies" | "auth" | "examples" | "pre" | "tests" | "settings";

const RAW_TYPES: { label: string; ct: string }[] = [
  { label: "JSON", ct: "application/json" },
  { label: "XML", ct: "application/xml" },
  { label: "Text", ct: "text/plain" },
  { label: "HTML", ct: "text/html" },
  { label: "JavaScript", ct: "application/javascript" },
];

const BODY_MODES: { mode: BodyMode; label: string }[] = [
  { mode: "none", label: "none" },
  { mode: "multipart", label: "form-data" },
  { mode: "url_encoded", label: "x-www-form-urlencoded" },
  { mode: "raw", label: "JSON" },
  { mode: "binary", label: "Binary" },
  { mode: "graph_ql", label: "GraphQL" },
];

export function RequestEditor(props: {
  draft: ApiItem;
  dirty: boolean;
  loading: boolean;
  /** 当前生效变量表，用于提示未定义的 {{var}} */
  vars: Record<string, string>;
  collectionAuth: AuthSpec | null;
  onChange: (patch: Partial<ApiItem>) => void;
  onSend: () => void;
  onCancel: () => void;
  onSave: () => void;
  onSaveAs: () => void;
  onCreateSibling?: () => void;
  onDelete?: () => void;
  isQuickRequest?: boolean;
  focusTab?: EditorTab | null;
  focusTabVersion?: number;
  onOpenScriptLibrary?: (target: "pre" | "post") => void;
  onNotify?: (message: string) => void;
  scripts?: ScriptLibraryItem[];
  inheritedPreRequestGroups?: InheritedOperationGroup[];
}) {
  const [tab, setTab] = useState<EditorTab>("body");
  const d = props.draft;
  useEffect(() => {
    if (props.focusTab) setTab(props.focusTab);
  }, [props.focusTab, props.focusTabVersion]);
  const saveLabel = props.isQuickRequest ? "保存为接口" : "保存";

  /** URL 里引用了但没定义的变量，直接在输入框下方提示 */
  const missingVars = useMemo(() => {
    const found = new Set<string>();
    const scan = (text: string) => {
      const re = /\{\{\s*([^}]+?)\s*\}\}/g;
      let m: RegExpExecArray | null;
      while ((m = re.exec(text))) {
        const name = m[1].trim();
        if (!(name in props.vars) && !isDynamicVariable(name)) found.add(name);
      }
    };
    scan(d.url);
    d.headers.forEach((h) => scan(h.value));
    return [...found];
  }, [d.url, d.headers, props.vars]);

  const counts = {
    params: d.query.filter((q) => q.enabled && q.name).length,
    headers: d.headers.filter((h) => h.name).length,
    body: d.body.mode === "none" ? 0 : 1,
  };

  return (
    <div className="flex flex-col h-full min-h-0">
      {/* URL 行 */}
      <div className="flex shrink-0 items-center gap-2 border-b border-line-soft px-4 py-3">
        <input
          className="h-9 w-[clamp(120px,18vw,210px)] shrink-0 rounded-[9px] border border-[#dfe4ee] bg-white px-3 text-[12px] font-semibold text-[#344054] outline-none focus:border-[#0f766e]"
          value={d.name}
          maxLength={120}
          placeholder="接口名称"
          aria-label="接口名称"
          onChange={(event) => props.onChange({ name: event.target.value })}
        />
        <div className="flex h-9 min-w-0 flex-1 overflow-hidden rounded-[9px] border border-[#dfe4ee] bg-[#fafbff]">
          <select
            className="w-[72px] shrink-0 border-0 bg-[#fff3eb] px-2 text-[12px] font-bold outline-none cursor-pointer"
            style={{ color: METHOD_COLORS[d.method] || undefined }}
            value={d.method}
            onChange={(e) => props.onChange({ method: e.target.value })}
          >
            {HTTP_METHODS.map((m) => (
              <option key={m} value={m}>
                {m}
              </option>
            ))}
          </select>
          <div className="flex w-8 shrink-0 items-center justify-center border-l border-r border-[#e9edf5] text-[#98a2b3]">
            <span className="text-[13px]">↔</span>
          </div>
          <input
            className="min-w-0 flex-1 bg-transparent px-3 font-mono text-[12px] text-[#344054] outline-none placeholder:text-[#98a2b3]"
            placeholder="/app/c1_v3/zhiwei/zhiwei/miniProgramQrCode"
            value={d.url}
            onChange={(e) => props.onChange({ url: e.target.value })}
            onKeyDown={(e) => {
              if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) props.onSend();
            }}
          />
        </div>
        {props.loading ? (
          <button className="flex h-9 items-center gap-1.5 whitespace-nowrap rounded-[9px] bg-rose-500 px-3 text-[12px] font-semibold text-white shadow-[0_8px_18px_rgba(244,63,94,0.18)]" onClick={props.onCancel}>
            <Square size={14} /> 取消
          </button>
        ) : (
          <button className="flex h-9 items-center gap-1.5 whitespace-nowrap rounded-[9px] bg-[#0f766e] px-3 text-[12px] font-semibold text-white shadow-[0_10px_22px_rgba(15,118,110,0.22)] hover:bg-[#0d9488]" onClick={props.onSend}>
            发送
          </button>
        )}
        <button
          className="flex h-9 items-center whitespace-nowrap rounded-[9px] border border-[#e5e8f0] bg-white px-3 text-[12px] font-semibold text-[#4f5b6f] hover:bg-[#f0fdfa] hover:text-[#0f766e]"
          onClick={props.isQuickRequest ? props.onSaveAs : props.onSave}
          disabled={!props.isQuickRequest && !props.dirty}
          title={`${saveLabel} (Cmd+S)`}
        >
          {saveLabel}
        </button>
        {!props.isQuickRequest ? (
          <>
            <button
              className="flex h-9 items-center whitespace-nowrap rounded-[9px] border border-[#e5e8f0] bg-white px-3 text-[12px] font-semibold text-[#4f5b6f] hover:bg-[#f0fdfa] hover:text-[#0f766e]"
              onClick={props.onSaveAs}
              title="把当前响应保存为用例"
            >
              保存为用例
            </button>
            <button className="pc-btn-icon !h-9 !w-9" onClick={props.onCreateSibling} title="新建同级接口">
              <FilePlus2 size={15} />
            </button>
            <button className="pc-btn-icon !h-9 !w-9 hover:!border-rose-200 hover:!bg-rose-50 hover:!text-rose-500" onClick={props.onDelete} title="删除当前接口">
              <Trash2 size={15} />
            </button>
          </>
        ) : null}
      </div>

      {missingVars.length > 0 && (
        <div className="px-2.5 py-1 text-[10px] text-amber-300/90 bg-amber-500/[0.08] border-b border-line-soft shrink-0">
          未定义变量：{missingVars.map((v) => `{{${v}}}`).join(" ")}
        </div>
      )}

      {/* 编辑器 Tab */}
      <div className="flex h-10 shrink-0 items-center gap-5 overflow-x-auto border-b border-line-soft px-4">
        <Tab active={tab === "params"} onClick={() => setTab("params")} label="Params" count={counts.params} />
        <Tab active={tab === "body"} onClick={() => setTab("body")} label="Body" dot={counts.body > 0} />
        <Tab active={tab === "headers"} onClick={() => setTab("headers")} label="Headers" count={counts.headers} />
        <Tab active={tab === "cookies"} onClick={() => setTab("cookies")} label="Cookies" />
        <Tab active={tab === "auth"} onClick={() => setTab("auth")} label="Auth" dot={!!d.auth && d.auth.type !== "none"} />
        <Tab active={tab === "examples"} onClick={() => setTab("examples")} label="Examples" count={d.schema?.examples?.length ?? 0} />
        <Tab active={tab === "pre"} onClick={() => setTab("pre")} label="前置操作" dot={!!d.pre_request_script || d.pre_request_operations.length > 0} />
        <Tab active={tab === "tests"} onClick={() => setTab("tests")} label="后置操作" dot={!!d.test_script} />
        <Tab active={tab === "settings"} onClick={() => setTab("settings")} label="设置" />
      </div>

      <div className="flex-1 min-h-0 overflow-auto">
        {tab === "params" && (
          <KeyValueTable
            rows={d.query}
            onChange={(query) => props.onChange({ query })}
            namePlaceholder="参数名"
            valuePlaceholder="值"
            emptyHint="Query 参数会自动拼到 URL 上。"
          />
        )}

        {tab === "headers" && (
          <HeaderTable
            rows={d.headers}
            onChange={(headers) => props.onChange({ headers })}
          />
        )}

        {tab === "cookies" && (
          <CookieRequestTable
            headers={d.headers}
            onChange={(headers) => props.onChange({ headers })}
          />
        )}

        {tab === "auth" && (
          <AuthEditor
            auth={d.auth ?? null}
            allowInherit
            inheritedAuth={props.collectionAuth}
            onChange={(auth) => props.onChange({ auth })}
          />
        )}

        {tab === "body" && (
          <BodyEditor
            body={d.body}
            requestFields={d.schema?.request_fields ?? []}
            requestExample={d.schema?.request_example ?? null}
            onNotify={props.onNotify}
            onChange={(body) => props.onChange({ body })}
            onExtractFields={(requestFields) =>
              props.onChange({
                schema: {
                  request_fields: requestFields,
                  response_fields: d.schema?.response_fields ?? [],
                  request_example: d.body.mode === "raw" ? d.body.text : null,
                  response_example: d.schema?.response_example ?? null,
                  examples: d.schema?.examples ?? [],
                },
              })
            }
          />
        )}

        {tab === "examples" && (
          <ExampleEditor
            examples={d.schema?.examples ?? []}
            fallbackBody={d.schema?.response_example ?? ""}
            onChange={(examples) =>
              props.onChange({
                schema: {
                  request_fields: d.schema?.request_fields ?? [],
                  response_fields: d.schema?.response_fields ?? [],
                  request_example: d.schema?.request_example ?? null,
                  response_example: d.schema?.response_example ?? null,
                  examples,
                },
              })
            }
          />
        )}

        {tab === "pre" && (
          <PreRequestOperationsEditor
            operations={d.pre_request_operations}
            scripts={props.scripts ?? []}
            legacyScript={d.pre_request_script}
            inheritedGroups={props.inheritedPreRequestGroups}
            onChange={(pre_request_operations) => props.onChange({ pre_request_operations })}
            onOpenScriptLibrary={() => props.onOpenScriptLibrary?.("pre")}
            onClearLegacy={() => props.onChange({ pre_request_script: "" })}
          />
        )}

        {tab === "tests" && (
          <OperationEditor
            kind="post"
            value={d.test_script}
            onChange={(test_script) => props.onChange({ test_script })}
            onOpenScriptLibrary={props.onOpenScriptLibrary}
          />
        )}

        {tab === "settings" && (
          <SettingsEditor
            api={d}
            onChange={props.onChange}
          />
        )}
      </div>
    </div>
  );
}

function Tab(props: {
  active: boolean;
  label: string;
  count?: number;
  dot?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      onClick={props.onClick}
      className={`relative h-full shrink-0 text-[13px] font-semibold transition-colors ${
        props.active
          ? "text-[#0f766e] after:absolute after:bottom-0 after:left-0 after:right-0 after:h-[2px] after:rounded-full after:bg-[#0f766e]"
          : "text-[#667085] hover:text-[#0f766e]"
      }`}
    >
      {props.label}
      {props.count ? (
        <span className="ml-2 rounded-full bg-emerald-50 px-1.5 text-[13px] text-emerald-600 tabular-nums">{props.count}</span>
      ) : props.dot ? (
        <span className="ml-2 inline-block h-2 w-2 rounded-full bg-emerald-400 align-middle" />
      ) : null}
    </button>
  );
}

/** Query 参数表格 */
function KeyValueTable(props: {
  rows: QueryParam[];
  onChange: (rows: QueryParam[]) => void;
  namePlaceholder: string;
  valuePlaceholder: string;
  emptyHint: string;
}) {
  const update = (i: number, patch: Partial<QueryParam>) => {
    const next = props.rows.slice();
    next[i] = { ...next[i], ...patch };
    props.onChange(next);
  };
  return (
    <div className="min-h-full bg-white px-4 py-3">
      <div className="mb-2 flex items-center gap-2">
        <span className="text-[14px] font-semibold text-[#4f5b6f]">Params</span>
        <span className="rounded-[8px] bg-[#f3f5f9] px-2 py-0.5 text-[11px] text-[#667085]">
          {props.emptyHint}
        </span>
      </div>
      <div className="overflow-hidden rounded-[12px] border border-line-soft bg-white">
        <ParamGridHeader withCheck />
        {props.rows.map((r, i) => (
          <div key={i} className="grid min-h-9 grid-cols-[34px_0.8fr_1.2fr_90px_1fr_34px] items-center border-t border-line-soft text-[12px]">
            <div className="flex justify-center">
              <input
                type="checkbox"
                checked={r.enabled}
                onChange={(e) => update(i, { enabled: e.target.checked })}
                className="h-4 w-4 accent-[#22c55e]"
              />
            </div>
            <input
              className="h-full min-w-0 border-0 bg-transparent px-2.5 font-mono text-[#344054] outline-none placeholder:text-[#c5cad5]"
              placeholder={props.namePlaceholder}
              value={r.name}
              onChange={(e) => update(i, { name: e.target.value })}
            />
            <input
              className="h-full min-w-0 border-0 bg-transparent px-2.5 font-mono text-[#344054] outline-none placeholder:text-[#c5cad5]"
              placeholder={props.valuePlaceholder}
              value={r.value}
              onChange={(e) => update(i, { value: e.target.value })}
            />
            <span className="px-2.5 font-mono text-[#18a058]">string</span>
            <span className="px-2.5 text-[#98a2b3]">{r.required ? "必填参数" : ""}</span>
            <button
              className="mx-auto rounded p-1 text-ink-faint hover:bg-[#fff1f2] hover:text-rose-500"
              onClick={() => props.onChange(props.rows.filter((_, x) => x !== i))}
              title="删除参数"
            >
              <Trash2 size={16} />
            </button>
          </div>
        ))}
        <button
          className="grid min-h-9 w-full grid-cols-[34px_0.8fr_1.2fr_90px_1fr_34px] items-center border-t border-line-soft text-left text-[12px] text-[#c5cad5] hover:bg-[#fafbff]"
          onClick={() => props.onChange([...props.rows, { name: "", value: "", enabled: true }])}
        >
          <span />
          <span className="px-2.5">添加参数</span>
          <span />
          <span />
          <span />
          <Plus size={16} />
        </button>
      </div>
    </div>
  );
}

/** 请求头表格（HeaderPair 没有 enabled 字段，单独一个组件） */
function HeaderTable(props: {
  rows: HeaderPair[];
  onChange: (rows: HeaderPair[]) => void;
}) {
  const update = (i: number, patch: Partial<HeaderPair>) => {
    const next = props.rows.slice();
    next[i] = { ...next[i], ...patch };
    props.onChange(next);
  };
  return (
    <div className="min-h-full bg-white px-4 py-3">
      <div className="mb-2 flex items-center gap-2">
        <span className="text-[14px] font-semibold text-[#4f5b6f]">Headers</span>
      </div>
      <div className="overflow-hidden rounded-[12px] border border-line-soft bg-white">
        <ParamGridHeader withCheck />
        {props.rows.map((r, i) => (
          <div key={i} className="grid min-h-9 grid-cols-[34px_0.8fr_1.2fr_90px_1fr_34px] items-center border-t border-line-soft text-[12px]">
            <div />
            <input
              className="h-full min-w-0 border-0 bg-transparent px-2.5 font-mono text-[#344054] outline-none placeholder:text-[#c5cad5]"
              placeholder="参数名"
              value={r.name}
              onChange={(e) => update(i, { name: e.target.value })}
            />
            <input
              className="h-full min-w-0 border-0 bg-transparent px-2.5 font-mono text-[#344054] outline-none placeholder:text-[#c5cad5]"
              placeholder="参数值"
              value={r.value}
              onChange={(e) => update(i, { value: e.target.value })}
            />
            <input
              className="h-full min-w-0 border-0 bg-transparent px-2 font-mono text-[#18a058] outline-none placeholder:text-[#c5cad5]"
              placeholder="string"
              list="header-value-types"
              value={r.value_type ?? ""}
              onChange={(e) => update(i, { value_type: e.target.value })}
              title="类型"
            />
            <input
              className="h-full min-w-0 border-0 bg-transparent px-2.5 text-[#4f5b6f] outline-none placeholder:text-[#c5cad5]"
              placeholder="说明"
              value={r.description ?? ""}
              onChange={(e) => update(i, { description: e.target.value })}
              title="说明"
            />
            <button
              className="mx-auto rounded p-1 text-ink-faint hover:bg-[#fff1f2] hover:text-rose-500"
              onClick={() => props.onChange(props.rows.filter((_, x) => x !== i))}
              title="删除 Header"
            >
              <Trash2 size={16} />
            </button>
          </div>
        ))}
        <datalist id="header-value-types">
          <option value="string" />
          <option value="number" />
          <option value="boolean" />
          <option value="integer" />
          <option value="array" />
          <option value="object" />
        </datalist>
        <button
          className="grid min-h-9 w-full grid-cols-[34px_0.8fr_1.2fr_90px_1fr_34px] items-center border-t border-line-soft text-left text-[12px] text-[#c5cad5] hover:bg-[#fafbff]"
          onClick={() => props.onChange([...props.rows, { name: "", value: "", value_type: "string", description: "" }])}
        >
          <span />
          <span className="px-2.5">添加参数</span>
          <span />
          <span />
          <span>Content-Type 留空时会按 Body 类型自动补上</span>
          <Plus size={16} />
        </button>
      </div>
    </div>
  );
}

function CookieRequestTable(props: {
  headers: HeaderPair[];
  onChange: (headers: HeaderPair[]) => void;
}) {
  const cookieIndex = props.headers.findIndex((header) => header.name.toLowerCase() === "cookie");
  const rows = parseCookieHeader(cookieIndex >= 0 ? props.headers[cookieIndex].value : "");
  const updateRows = (nextRows: HeaderPair[]) => {
    const nextHeaders = props.headers.filter((_, index) => index !== cookieIndex);
    const value = nextRows
      .filter((row) => row.name.trim())
      .map((row) => `${row.name.trim()}=${row.value}`)
      .join("; ");
    if (value) nextHeaders.push({ name: "Cookie", value });
    props.onChange(nextHeaders);
  };
  return (
    <div className="min-h-full bg-white px-4 py-3">
      <div className="overflow-hidden rounded-[12px] border border-line-soft bg-white">
        <ParamGridHeader />
        {rows.map((row, index) => (
          <div key={index} className="grid min-h-9 grid-cols-[0.8fr_1.2fr_90px_1fr] items-center border-t border-line-soft text-[12px]">
            <input className="h-full min-w-0 border-0 bg-transparent px-2.5 font-mono outline-none" value={row.name} onChange={(event) => updateRows(rows.map((item, itemIndex) => itemIndex === index ? { ...item, name: event.target.value } : item))} placeholder="Cookie 名称" />
            <input className="h-full min-w-0 border-0 bg-transparent px-2.5 font-mono outline-none" value={row.value} onChange={(event) => updateRows(rows.map((item, itemIndex) => itemIndex === index ? { ...item, value: event.target.value } : item))} placeholder="Cookie 值" />
            <span className="px-2.5 font-mono text-[#18a058]">string</span>
            <button className="justify-self-start px-2.5 text-[#98a2b3] hover:text-rose-500" onClick={() => updateRows(rows.filter((_, itemIndex) => itemIndex !== index))}>删除</button>
          </div>
        ))}
        <button className="grid min-h-9 w-full grid-cols-[0.8fr_1.2fr_90px_1fr] items-center border-t border-line-soft text-left text-[12px] text-[#c5cad5] hover:bg-[#fafbff]" onClick={() => updateRows([...rows, { name: "cookie", value: "" }])}>
          <span className="px-2.5">添加参数</span>
          <span />
          <span />
          <span>Cookie Jar 会在发送时自动合并同域 Cookie</span>
        </button>
      </div>
    </div>
  );
}

function parseCookieHeader(value: string): HeaderPair[] {
  return value
    .split(";")
    .map((part) => part.trim())
    .filter(Boolean)
    .map((part) => {
      const separator = part.indexOf("=");
      return separator < 0
        ? { name: part, value: "" }
        : { name: part.slice(0, separator).trim(), value: part.slice(separator + 1).trim() };
    });
}

function ParamGridHeader(props: { withCheck?: boolean }) {
  const cls = props.withCheck
    ? "grid h-9 grid-cols-[34px_0.8fr_1.2fr_90px_1fr_34px] items-center bg-white text-[12px] font-semibold text-[#667085]"
    : "grid h-9 grid-cols-[0.8fr_1.2fr_90px_1fr] items-center bg-white text-[12px] font-semibold text-[#667085]";
  return (
    <div className={cls}>
      {props.withCheck ? <span /> : null}
      <span className="px-2.5">参数名</span>
      <span className="px-2.5">参数值</span>
      <span className="px-2.5">类型</span>
      <span className="px-2.5">说明</span>
      {props.withCheck ? <span /> : null}
    </div>
  );
}

export function AuthEditor(props: {
  auth: AuthSpec | null;
  allowInherit?: boolean;
  inheritedAuth?: AuthSpec | null;
  onChange: (auth: AuthSpec | null) => void;
}) {
  const a = props.auth;
  const [oauthBusy, setOauthBusy] = useState(false);
  const [oauthFlowId, setOauthFlowId] = useState<string | null>(null);
  const [oauthError, setOauthError] = useState("");

  const runOAuth2 = async (refresh: boolean) => {
    if (!a || a.type !== "oauth2" || oauthBusy) return;
    setOauthBusy(true);
    setOauthError("");
    try {
      let updated: AuthSpec;
      if (refresh) {
        updated = await wsOAuth2Refresh(a);
      } else if (a.grant_type === "authorization_code") {
        const flowId =
          typeof crypto !== "undefined" && "randomUUID" in crypto
            ? crypto.randomUUID()
            : `${Date.now()}-${Math.random().toString(36).slice(2)}`;
        setOauthFlowId(flowId);
        updated = await wsOAuth2Authorize(flowId, a);
      } else {
        updated = await wsOAuth2Acquire(a);
      }
      props.onChange(updated);
    } catch (error) {
      setOauthError(error instanceof Error ? error.message : String(error));
    } finally {
      setOauthBusy(false);
      setOauthFlowId(null);
    }
  };

  return (
    <div className="p-2.5 space-y-2.5 max-w-xl">
      <label className="block">
        <span className="text-[10px] text-ink-muted">类型</span>
        <select
          className="pc-input !h-7 !text-[11px] mt-1"
          value={a?.type ?? "inherit"}
          onChange={(e) => {
            const t = e.target.value as AuthSpec["type"] | "inherit";
            if (t === "inherit") props.onChange(null);
            else if (t === "none") props.onChange({ type: "none" });
            else if (t === "basic")
              props.onChange({ type: "basic", username: "", password: "" });
            else if (t === "bearer") props.onChange({ type: "bearer", token: "" });
            else if (t === "digest")
              props.onChange({ type: "digest", username: "", password: "" });
            else if (t === "ntlm")
              props.onChange({
                type: "ntlm",
                username: "",
                password: "",
                domain: "",
                workstation: "",
              });
            else if (t === "oauth1")
              props.onChange({
                type: "oauth1",
                consumer_key: "",
                consumer_secret: "",
                token: "",
                token_secret: "",
                signature_method: "hmac_sha1",
                realm: "",
                add_to_query: false,
              });
            else if (t === "oauth2")
              props.onChange({
                type: "oauth2",
                grant_type: "authorization_code",
                auth_url: "",
                token_url: "",
                client_id: "",
                client_secret: "",
                scope: "",
                username: "",
                password: "",
                pkce: true,
                callback_port: 0,
                client_auth: "basic",
                auth_params: [],
                token_params: [],
                access_token: "",
                refresh_token: "",
                token_type: "Bearer",
                expires_at: null,
                add_to_query: false,
              });
            else if (t === "aws_sig_v4")
              props.onChange({
                type: "aws_sig_v4",
                access_key: "",
                secret_key: "",
                region: "us-east-1",
                service: "execute-api",
                session_token: "",
                add_to_query: false,
                expires_sec: 900,
              });
            else if (t === "hawk")
              props.onChange({
                type: "hawk",
                id: "",
                key: "",
                algorithm: "sha256",
                ext: "",
                app: "",
                dlg: "",
                include_payload_hash: true,
              });
            else props.onChange({ type: "api_key", key: "", value: "", in_query: false });
          }}
        >
          {props.allowInherit ? <option value="inherit">继承集合</option> : null}
          <option value="none">No Auth</option>
          <option value="basic">Basic</option>
          <option value="bearer">Bearer Token</option>
          <option value="digest">Digest Auth</option>
          <option value="ntlm">NTLM</option>
          <option value="oauth1">OAuth 1.0</option>
          <option value="oauth2">OAuth 2.0</option>
          <option value="aws_sig_v4">AWS Signature</option>
          <option value="hawk">Hawk</option>
          <option value="api_key">API Key</option>
        </select>
      </label>

      {!a && props.allowInherit ? (
        <div className="text-[10px] text-ink-faint leading-relaxed">
          当前继承：{authLabel(props.inheritedAuth)}
        </div>
      ) : null}

      {a?.type === "basic" && (
        <>
          <Field label="用户名">
            <input
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.username}
              onChange={(e) => props.onChange({ ...a, username: e.target.value })}
            />
          </Field>
          <Field label="密码">
            <input
              type="password"
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.password}
              onChange={(e) => props.onChange({ ...a, password: e.target.value })}
            />
          </Field>
        </>
      )}

      {a?.type === "bearer" && (
        <Field label="Token">
          <input
            className="pc-input !h-7 !text-[11px] font-mono"
            placeholder="{{token}}"
            value={a.token}
            onChange={(e) => props.onChange({ ...a, token: e.target.value })}
          />
        </Field>
      )}

      {a?.type === "digest" && (
        <>
          <Field label="用户名">
            <input
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.username}
              onChange={(e) => props.onChange({ ...a, username: e.target.value })}
            />
          </Field>
          <Field label="密码">
            <input
              type="password"
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.password}
              onChange={(e) => props.onChange({ ...a, password: e.target.value })}
            />
          </Field>
          <div className="text-[10px] text-ink-faint leading-relaxed">
            自动响应服务端 challenge，支持 RFC 7616 常用算法及 auth-int。
          </div>
        </>
      )}

      {a?.type === "ntlm" && (
        <>
          <div className="grid grid-cols-2 gap-2">
            <Field label="用户名">
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                value={a.username}
                onChange={(event) => props.onChange({ ...a, username: event.target.value })}
              />
            </Field>
            <Field label="密码">
              <input
                type="password"
                className="pc-input !h-7 !text-[11px] font-mono"
                value={a.password}
                onChange={(event) => props.onChange({ ...a, password: event.target.value })}
              />
            </Field>
          </div>
          <div className="grid grid-cols-2 gap-2">
            <Field label="Domain">
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                value={a.domain}
                onChange={(event) => props.onChange({ ...a, domain: event.target.value })}
              />
            </Field>
            <Field label="Workstation">
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                placeholder="PULSECAP"
                value={a.workstation}
                onChange={(event) => props.onChange({ ...a, workstation: event.target.value })}
              />
            </Field>
          </div>
        </>
      )}

      {a?.type === "oauth1" && (
        <>
          <Field label="Consumer Key">
            <input
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.consumer_key}
              onChange={(e) => props.onChange({ ...a, consumer_key: e.target.value })}
            />
          </Field>
          <Field label="Consumer Secret">
            <input
              type="password"
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.consumer_secret}
              onChange={(e) => props.onChange({ ...a, consumer_secret: e.target.value })}
            />
          </Field>
          <Field label="Access Token">
            <input
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.token}
              onChange={(e) => props.onChange({ ...a, token: e.target.value })}
            />
          </Field>
          <Field label="Token Secret">
            <input
              type="password"
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.token_secret}
              onChange={(e) => props.onChange({ ...a, token_secret: e.target.value })}
            />
          </Field>
          <Field label="签名方式">
            <select
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.signature_method}
              onChange={(e) =>
                props.onChange({
                  ...a,
                  signature_method: e.target.value as typeof a.signature_method,
                })
              }
            >
              <option value="hmac_sha1">HMAC-SHA1</option>
              <option value="hmac_sha256">HMAC-SHA256</option>
              <option value="plaintext">PLAINTEXT</option>
            </select>
          </Field>
          <Field label="Realm">
            <input
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.realm}
              onChange={(e) => props.onChange({ ...a, realm: e.target.value })}
            />
          </Field>
          <label className="flex items-center gap-2 text-[11px] text-ink-secondary">
            <input
              type="checkbox"
              checked={a.add_to_query}
              onChange={(e) => props.onChange({ ...a, add_to_query: e.target.checked })}
            />
            添加到 Query 参数
          </label>
        </>
      )}

      {a?.type === "oauth2" && (
        <>
          <Field label="Grant Type">
            <select
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.grant_type}
              onChange={(event) =>
                props.onChange({
                  ...a,
                  grant_type: event.target.value as typeof a.grant_type,
                })
              }
            >
              <option value="authorization_code">Authorization Code</option>
              <option value="client_credentials">Client Credentials</option>
              <option value="password">Password Credentials</option>
            </select>
          </Field>
          {a.grant_type === "authorization_code" && (
            <Field label="Authorization URL">
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                placeholder="https://example.com/oauth/authorize"
                value={a.auth_url}
                onChange={(event) => props.onChange({ ...a, auth_url: event.target.value })}
              />
            </Field>
          )}
          <Field label="Token URL">
            <input
              className="pc-input !h-7 !text-[11px] font-mono"
              placeholder="https://example.com/oauth/token"
              value={a.token_url}
              onChange={(event) => props.onChange({ ...a, token_url: event.target.value })}
            />
          </Field>
          <div className="grid grid-cols-2 gap-2">
            <Field label="Client ID">
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                value={a.client_id}
                onChange={(event) => props.onChange({ ...a, client_id: event.target.value })}
              />
            </Field>
            <Field label="Client Secret">
              <input
                type="password"
                className="pc-input !h-7 !text-[11px] font-mono"
                value={a.client_secret}
                onChange={(event) => props.onChange({ ...a, client_secret: event.target.value })}
              />
            </Field>
          </div>
          <div className="grid grid-cols-2 gap-2">
            <Field label="Scope">
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                placeholder="openid profile"
                value={a.scope}
                onChange={(event) => props.onChange({ ...a, scope: event.target.value })}
              />
            </Field>
            <Field label="Client Authentication">
              <select
                className="pc-input !h-7 !text-[11px] font-mono"
                value={a.client_auth}
                onChange={(event) =>
                  props.onChange({ ...a, client_auth: event.target.value as typeof a.client_auth })
                }
              >
                <option value="basic">Basic Auth Header</option>
                <option value="body">Request Body</option>
              </select>
            </Field>
          </div>
          {a.grant_type === "password" && (
            <div className="grid grid-cols-2 gap-2">
              <Field label="用户名">
                <input
                  className="pc-input !h-7 !text-[11px] font-mono"
                  value={a.username}
                  onChange={(event) => props.onChange({ ...a, username: event.target.value })}
                />
              </Field>
              <Field label="密码">
                <input
                  type="password"
                  className="pc-input !h-7 !text-[11px] font-mono"
                  value={a.password}
                  onChange={(event) => props.onChange({ ...a, password: event.target.value })}
                />
              </Field>
            </div>
          )}
          {a.grant_type === "authorization_code" && (
            <div className="grid grid-cols-2 gap-2">
              <label className="flex items-end gap-2 pb-1 text-[11px] text-ink-secondary">
                <input
                  type="checkbox"
                  checked={a.pkce}
                  onChange={(event) => props.onChange({ ...a, pkce: event.target.checked })}
                />
                PKCE (S256)
              </label>
              <Field label="Callback Port">
                <input
                  type="number"
                  min={0}
                  max={65535}
                  className="pc-input !h-7 !text-[11px] font-mono"
                  value={a.callback_port}
                  onChange={(event) =>
                    props.onChange({ ...a, callback_port: Number(event.target.value) || 0 })
                  }
                />
              </Field>
            </div>
          )}
          {a.grant_type === "authorization_code" && (
            <OAuth2ParamsEditor
              label="Authorization Parameters"
              rows={a.auth_params}
              onChange={(auth_params) => props.onChange({ ...a, auth_params })}
            />
          )}
          <OAuth2ParamsEditor
            label="Token Parameters"
            rows={a.token_params}
            onChange={(token_params) => props.onChange({ ...a, token_params })}
          />
          <div className="grid grid-cols-2 gap-2">
            <Field label="Access Token">
              <input
                type="password"
                className="pc-input !h-7 !text-[11px] font-mono"
                value={a.access_token}
                onChange={(event) => props.onChange({ ...a, access_token: event.target.value })}
              />
            </Field>
            <Field label="Refresh Token">
              <input
                type="password"
                className="pc-input !h-7 !text-[11px] font-mono"
                value={a.refresh_token}
                onChange={(event) => props.onChange({ ...a, refresh_token: event.target.value })}
              />
            </Field>
          </div>
          <div className="flex items-center gap-2 flex-wrap">
            <button
              className="pc-btn-primary !h-7 px-3"
              disabled={oauthBusy}
              onClick={() => void runOAuth2(false)}
            >
              {oauthBusy ? <Loader2 size={12} className="animate-spin" /> : null}
              获取 Token
            </button>
            {a.refresh_token && (
              <button
                className="pc-btn-secondary !h-7 px-2.5"
                disabled={oauthBusy}
                onClick={() => void runOAuth2(true)}
              >
                <RefreshCw size={12} /> 刷新
              </button>
            )}
            {oauthBusy && oauthFlowId && (
              <button
                className="pc-btn-secondary !h-7 px-2.5"
                onClick={() => void wsOAuth2Cancel(oauthFlowId)}
              >
                <X size={12} /> 取消
              </button>
            )}
            {a.expires_at ? (
              <span className="text-[10px] text-ink-faint">
                到期：{new Date(a.expires_at * 1000).toLocaleString()}
              </span>
            ) : null}
          </div>
          <label className="flex items-center gap-2 text-[11px] text-ink-secondary">
            <input
              type="checkbox"
              checked={a.add_to_query}
              onChange={(event) => props.onChange({ ...a, add_to_query: event.target.checked })}
            />
            添加到 Query 参数
          </label>
          {oauthError ? <div className="text-[10px] text-rose-300 break-words">{oauthError}</div> : null}
        </>
      )}

      {a?.type === "aws_sig_v4" && (
        <>
          <Field label="Access Key">
            <input
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.access_key}
              onChange={(e) => props.onChange({ ...a, access_key: e.target.value })}
            />
          </Field>
          <Field label="Secret Key">
            <input
              type="password"
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.secret_key}
              onChange={(e) => props.onChange({ ...a, secret_key: e.target.value })}
            />
          </Field>
          <div className="grid grid-cols-2 gap-2">
            <Field label="Region">
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                value={a.region}
                onChange={(e) => props.onChange({ ...a, region: e.target.value })}
              />
            </Field>
            <Field label="Service">
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                value={a.service}
                onChange={(e) => props.onChange({ ...a, service: e.target.value })}
              />
            </Field>
          </div>
          <Field label="Session Token">
            <input
              type="password"
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.session_token}
              onChange={(e) => props.onChange({ ...a, session_token: e.target.value })}
            />
          </Field>
          <label className="flex items-center gap-2 text-[11px] text-ink-secondary">
            <input
              type="checkbox"
              checked={a.add_to_query}
              onChange={(e) => props.onChange({ ...a, add_to_query: e.target.checked })}
            />
            使用预签名 Query
          </label>
          {a.add_to_query && (
            <Field label="有效期（秒）">
              <input
                type="number"
                min={1}
                max={604800}
                className="pc-input !h-7 !text-[11px] font-mono"
                value={a.expires_sec}
                onChange={(e) =>
                  props.onChange({ ...a, expires_sec: Number(e.target.value) || 1 })
                }
              />
            </Field>
          )}
        </>
      )}

      {a?.type === "hawk" && (
        <>
          <Field label="Auth ID">
            <input
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.id}
              onChange={(e) => props.onChange({ ...a, id: e.target.value })}
            />
          </Field>
          <Field label="Auth Key">
            <input
              type="password"
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.key}
              onChange={(e) => props.onChange({ ...a, key: e.target.value })}
            />
          </Field>
          <Field label="算法">
            <select
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.algorithm}
              onChange={(e) =>
                props.onChange({
                  ...a,
                  algorithm: e.target.value as typeof a.algorithm,
                })
              }
            >
              <option value="sha256">SHA-256</option>
              <option value="sha1">SHA-1</option>
            </select>
          </Field>
          <Field label="Ext">
            <input
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.ext}
              onChange={(e) => props.onChange({ ...a, ext: e.target.value })}
            />
          </Field>
          <div className="grid grid-cols-2 gap-2">
            <Field label="App">
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                value={a.app}
                onChange={(e) => props.onChange({ ...a, app: e.target.value })}
              />
            </Field>
            <Field label="Dlg">
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                value={a.dlg}
                onChange={(e) => props.onChange({ ...a, dlg: e.target.value })}
              />
            </Field>
          </div>
          <label className="flex items-center gap-2 text-[11px] text-ink-secondary">
            <input
              type="checkbox"
              checked={a.include_payload_hash}
              onChange={(e) =>
                props.onChange({ ...a, include_payload_hash: e.target.checked })
              }
            />
            签名请求正文
          </label>
        </>
      )}

      {a?.type === "api_key" && (
        <>
          <Field label="Key">
            <input
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.key}
              onChange={(e) => props.onChange({ ...a, key: e.target.value })}
            />
          </Field>
          <Field label="Value">
            <input
              className="pc-input !h-7 !text-[11px] font-mono"
              value={a.value}
              onChange={(e) => props.onChange({ ...a, value: e.target.value })}
            />
          </Field>
          <label className="flex items-center gap-2 text-[11px] text-ink-secondary">
            <input
              type="checkbox"
              checked={a.in_query}
              onChange={(e) => props.onChange({ ...a, in_query: e.target.checked })}
            />
            放在 Query 而不是 Header
          </label>
        </>
      )}

    </div>
  );
}

function OAuth2ParamsEditor(props: {
  label: string;
  rows: FormField[];
  onChange: (rows: FormField[]) => void;
}) {
  return (
    <div className="space-y-1">
      <div className="text-[10px] text-ink-muted">{props.label}</div>
      {props.rows.map((row, index) => (
        <div key={index} className="grid grid-cols-[18px_1fr_1fr_24px] gap-1 items-center">
          <input
            type="checkbox"
            checked={row.enabled}
            onChange={(event) =>
              props.onChange(
                props.rows.map((item, itemIndex) =>
                  itemIndex === index ? { ...item, enabled: event.target.checked } : item,
                ),
              )
            }
          />
          <input
            className="pc-input !h-7 !text-[11px] font-mono"
            placeholder="Key"
            value={row.name}
            onChange={(event) =>
              props.onChange(
                props.rows.map((item, itemIndex) =>
                  itemIndex === index ? { ...item, name: event.target.value } : item,
                ),
              )
            }
          />
          <input
            className="pc-input !h-7 !text-[11px] font-mono"
            placeholder="Value"
            value={row.value}
            onChange={(event) =>
              props.onChange(
                props.rows.map((item, itemIndex) =>
                  itemIndex === index ? { ...item, value: event.target.value } : item,
                ),
              )
            }
          />
          <button
            className="pc-btn-icon !w-6 !h-6"
            title="删除参数"
            onClick={() => props.onChange(props.rows.filter((_, itemIndex) => itemIndex !== index))}
          >
            <Trash2 size={11} />
          </button>
        </div>
      ))}
      <button
        className="pc-btn-secondary !h-7 px-2"
        onClick={() => props.onChange([...props.rows, { name: "", value: "", enabled: true }])}
      >
        <Plus size={11} /> 添加参数
      </button>
    </div>
  );
}

function authLabel(auth: AuthSpec | null | undefined) {
  if (!auth || auth.type === "none") return "No Auth";
  if (auth.type === "basic") return "Basic Auth";
  if (auth.type === "bearer") return "Bearer Token";
  if (auth.type === "digest") return "Digest Auth";
  if (auth.type === "ntlm") return "NTLM";
  if (auth.type === "oauth1") return "OAuth 1.0";
  if (auth.type === "oauth2") return "OAuth 2.0";
  if (auth.type === "aws_sig_v4") return "AWS Signature";
  if (auth.type === "hawk") return "Hawk";
  return `API Key (${auth.in_query ? "Query" : "Header"})`;
}

function BodyEditor(props: {
  body: RequestBody;
  requestFields: FieldDoc[];
  requestExample: string | null;
  onChange: (b: RequestBody) => void;
  onExtractFields: (fields: FieldDoc[]) => void;
  onNotify?: (message: string) => void;
}) {
  const b = props.body;
  const setRaw = (contentType: string) => {
    const prevText = b.mode === "raw" ? b.text : "";
    const text =
      isJsonContentType(contentType) ? formatJsonBodyText(prevText, contentType) ?? prevText : prevText;
    props.onChange({
      mode: "raw",
      content_type: contentType,
      text,
    });
  };

  const formatRawJsonIfNeeded = () => {
    if (b.mode !== "raw") return;
    if (!isJsonContentType(b.content_type) && !formatJsonBodyText(b.text)) return;
    const formatted = tryFormatJson(b.text);
    if (formatted && formatted !== b.text) {
      props.onChange({ ...b, text: formatted });
    }
  };

  const rawContentType = b.mode === "raw" ? b.content_type : "";
  const rawText = b.mode === "raw" ? b.text : "";

  useEffect(() => {
    if (b.mode !== "raw") return;
    if (!isJsonContentType(rawContentType) && !tryFormatJson(rawText)) return;
    const formatted = tryFormatJson(rawText);
    if (formatted && formatted !== rawText) {
      props.onChange({ mode: "raw", content_type: rawContentType, text: formatted });
    }
    // Format when switching to JSON / opening a different content type.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [b.mode, rawContentType]);
  const bodyChoices = [
    { key: "none", label: "none", active: b.mode === "none", run: () => props.onChange({ mode: "none" as const }) },
    { key: "multipart", label: "form-data", active: b.mode === "multipart", run: () => props.onChange({ mode: "multipart" as const, fields: [] }) },
    { key: "url", label: "x-www-form-urlencoded", active: b.mode === "url_encoded", run: () => props.onChange({ mode: "url_encoded" as const, fields: [] }) },
    { key: "json", label: "JSON", active: b.mode === "raw" && b.content_type === "application/json", run: () => setRaw("application/json") },
    { key: "xml", label: "XML", active: b.mode === "raw" && b.content_type === "application/xml", run: () => setRaw("application/xml") },
    { key: "text", label: "Text", active: b.mode === "raw" && b.content_type === "text/plain", run: () => setRaw("text/plain") },
    { key: "binary", label: "Binary", active: b.mode === "binary", run: () => props.onChange({ mode: "binary" as const, path: "", content_type: null }) },
    { key: "graphql", label: "GraphQL", active: b.mode === "graph_ql", run: () => props.onChange({ mode: "graph_ql" as const, query: "", variables: "{}" }) },
    { key: "msgpack", label: "msgpack", active: b.mode === "raw" && b.content_type === "application/msgpack", run: () => setRaw("application/msgpack") },
  ];
  return (
    <div className="flex flex-col h-full min-h-0 bg-white">
      <div className="flex h-10 shrink-0 items-center gap-3 overflow-x-auto border-b border-line-soft px-4">
        {bodyChoices.map((choice) => (
          <button
            key={choice.key}
            className={`shrink-0 rounded-full px-3 py-1 text-[12px] font-medium transition-colors ${
              choice.active
                ? "bg-[#2f96ff] text-white shadow-[0_8px_18px_rgba(47,150,255,0.2)]"
                : "text-[#4f5b6f] hover:bg-[#eef5ff] hover:text-[#2f96ff]"
            }`}
            onClick={() => {
              if (!choice.active) choice.run();
            }}
          >
            {choice.label}
          </button>
        ))}
      </div>

      {b.mode === "raw" && (
        <div className="flex h-9 shrink-0 items-center gap-2 border-b border-line-soft px-4">
          <button className="flex h-7 items-center rounded-[8px] bg-[#f5f7fb] px-2.5 text-[12px] font-medium text-[#4f5b6f] hover:text-[#2f96ff]" onClick={() => props.onChange({ ...b, text: generateRequestExample(props.requestExample, props.requestFields) })}>自动生成</button>
          <button className="flex h-7 items-center rounded-[8px] bg-[#f5f7fb] px-2.5 text-[12px] font-medium text-[#4f5b6f] hover:text-[#2f96ff]" onClick={() => props.onChange({ ...b, text: insertDynamicValue(b.text) })}>动态值</button>
          <button
            className="ml-auto flex h-7 items-center rounded-[8px] px-2.5 text-[12px] font-medium text-[#4f5b6f] hover:bg-[#f5f7fb] hover:text-[#2f96ff]"
            onClick={() => {
              const fields = extractJsonFields(b.text);
              if (!fields.length) {
                props.onNotify?.("没有可提取的 JSON 字段，请检查正文格式");
                return;
              }
              props.onExtractFields(fields);
              props.onNotify?.(`已提取 ${fields.length} 个请求字段`);
            }}
          >
            提取
          </button>
          <button
            className="flex h-7 items-center rounded-[8px] px-2.5 text-[12px] font-medium text-[#4f5b6f] hover:bg-[#f5f7fb] hover:text-[#2f96ff]"
            onClick={() => {
              try {
                props.onChange({
                  ...b,
                  text: JSON.stringify(JSON.parse(b.text || "{}"), null, 2),
                });
              } catch {
                props.onNotify?.("JSON 格式错误，无法格式化");
              }
            }}
          >
            格式化
          </button>
        </div>
      )}

      <div className="flex-1 min-h-0 overflow-auto">
        {b.mode === "none" && (
          <div className="pc-empty !min-h-[120px] text-[11px]">该请求不带正文</div>
        )}

        {b.mode === "raw" && (
          <div className="flex h-full min-h-[240px] bg-white">
            <CodeTextEditor
              ariaLabel="请求正文编辑器"
              language={isJsonContentType(b.content_type) || !!tryFormatJson(b.text) ? "json" : "text"}
              placeholder='{"page": 1, "size": 20}'
              value={b.text}
              onChange={(text) => props.onChange({ ...b, text })}
              onBlur={formatRawJsonIfNeeded}
            />
            {b.content_type.toLowerCase().includes("json") && props.requestFields.length > 0 && (
              <aside className="w-[220px] shrink-0 border-l border-line-soft overflow-auto bg-black/[0.06]">
                {props.requestFields.map((field) => (
                  <div
                    key={field.path}
                    className={`px-2 py-1.5 border-b border-line-soft/50 text-[10px] ${
                      field.sync_state === "removed" ? "opacity-50" : ""
                    }`}
                    title={fieldTooltip(field)}
                  >
                    <div className="flex items-center gap-1 min-w-0">
                      <span className="font-mono text-accent/90 truncate">{field.path}</span>
                      {field.required && <span className="text-amber-300 shrink-0">*</span>}
                      {field.sync_state === "added" && (
                        <span className="text-emerald-300 shrink-0">新增</span>
                      )}
                    </div>
                    <div className="text-ink-faint font-mono truncate mt-0.5">
                      {field.java_type}
                    </div>
                  </div>
                ))}
              </aside>
            )}
          </div>
        )}

        {b.mode === "url_encoded" && (
          <FormTable
            rows={b.fields}
            onChange={(fields) => props.onChange({ ...b, fields })}
          />
        )}

        {b.mode === "multipart" && (
          <MultipartTable
            rows={b.fields}
            onChange={(fields) => props.onChange({ ...b, fields })}
          />
        )}

        {b.mode === "binary" && (
          <div className="p-2.5 space-y-2 max-w-xl">
            <Field label="文件绝对路径">
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                placeholder="/Users/you/payload.bin"
                value={b.path}
                onChange={(e) => props.onChange({ ...b, path: e.target.value })}
              />
            </Field>
            <Field label="Content-Type（留空用 octet-stream）">
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                value={b.content_type ?? ""}
                onChange={(e) =>
                  props.onChange({ ...b, content_type: e.target.value || null })
                }
              />
            </Field>
          </div>
        )}

        {b.mode === "graph_ql" && (
          <div className="flex flex-col h-full min-h-0">
            <div className="flex-1 min-h-0 flex flex-col">
              <div className="text-[10px] text-ink-muted px-2.5 pt-2">Query</div>
              <textarea
                className="flex-1 min-h-[120px] w-full bg-transparent border-0 outline-none px-2.5 py-1.5 text-[11px] font-mono resize-none"
                spellCheck={false}
                placeholder="query { user(id: 1) { name } }"
                value={b.query}
                onChange={(e) => props.onChange({ ...b, query: e.target.value })}
              />
            </div>
            <div className="border-t border-line-soft flex flex-col min-h-0">
              <div className="text-[10px] text-ink-muted px-2.5 pt-2">Variables</div>
              <textarea
                className="min-h-[80px] w-full bg-transparent border-0 outline-none px-2.5 py-1.5 text-[11px] font-mono resize-none"
                spellCheck={false}
                value={b.variables}
                onChange={(e) => props.onChange({ ...b, variables: e.target.value })}
                onBlur={() => {
                  const formatted = tryFormatJson(b.variables);
                  if (formatted && formatted !== b.variables) {
                    props.onChange({ ...b, variables: formatted });
                  }
                }}
              />
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

function fieldTooltip(field: FieldDoc): string {
  const details = [field.doc, ...field.constraints];
  if (field.enum_values.length > 0) {
    details.push(
      `枚举：${field.enum_values.map((item) => `${item.code}=${item.name}`).join("，")}`,
    );
  }
  return details.filter(Boolean).join("\n") || `${field.path}: ${field.java_type}`;
}

function generateRequestExample(source: string | null, fields: FieldDoc[]): string {
  if (source?.trim()) {
    try {
      return JSON.stringify(JSON.parse(source), null, 2);
    } catch {
      return source;
    }
  }
  const root: Record<string, unknown> = {};
  for (const field of fields.filter((item) => item.sync_state !== "removed")) {
    setExamplePath(root, field.path, sampleForType(field));
  }
  return JSON.stringify(root, null, 2);
}

function setExamplePath(root: Record<string, unknown>, path: string, value: unknown) {
  const parts = path.split(".").filter(Boolean);
  let current = root;
  parts.forEach((rawPart, index) => {
    const array = rawPart.endsWith("[]");
    const part = array ? rawPart.slice(0, -2) : rawPart;
    if (index === parts.length - 1) {
      current[part] = array ? [value] : value;
      return;
    }
    const child: Record<string, unknown> = {};
    current[part] = array ? [child] : child;
    current = child;
  });
}

function sampleForType(field: FieldDoc): unknown {
  if (field.enum_values.length) return field.enum_values[0].code;
  const kind = field.java_type.toLowerCase();
  if (kind.includes("bool")) return false;
  if (/(int|long|short|double|float|decimal|number)/.test(kind)) return 0;
  if (kind.includes("date") || kind.includes("time")) return "2026-01-01T00:00:00Z";
  return "";
}

function extractJsonFields(text: string): FieldDoc[] {
  let value: unknown;
  try {
    value = JSON.parse(text || "{}");
  } catch {
    return [];
  }
  const fields: FieldDoc[] = [];
  const visit = (current: unknown, prefix: string) => {
    if (Array.isArray(current)) {
      if (current.length) visit(current[0], `${prefix}[]`);
      return;
    }
    if (typeof current !== "object" || current == null) return;
    for (const [name, child] of Object.entries(current)) {
      const path = prefix ? `${prefix}.${name}` : name;
      const sample = Array.isArray(child) ? child[0] : child;
      fields.push({
        path: Array.isArray(child) ? `${path}[]` : path,
        name,
        java_type: inferJsonType(sample),
        required: false,
        constraints: [],
        doc: "",
        enum_values: [],
        deprecated: false,
        sync_state: "added",
      });
      visit(child, path);
    }
  };
  visit(value, "");
  return fields;
}

function inferJsonType(value: unknown): string {
  if (value === null) return "Object";
  if (Array.isArray(value)) return "List";
  if (typeof value === "boolean") return "Boolean";
  if (typeof value === "number") return Number.isInteger(value) ? "Long" : "Double";
  if (typeof value === "object") return "Object";
  return "String";
}

function insertDynamicValue(text: string): string {
  try {
    const parsed = JSON.parse(text || "{}");
    if (typeof parsed === "object" && parsed !== null && !Array.isArray(parsed)) {
      return JSON.stringify({ ...parsed, dynamicValue: "{{$randomUUID}}" }, null, 2);
    }
  } catch {
    // 非 JSON 正文按纯文本插入。
  }
  return `${text}${text ? "\n" : ""}{{$randomUUID}}`;
}

function FormTable(props: {
  rows: FormField[];
  onChange: (rows: FormField[]) => void;
}) {
  const update = (i: number, patch: Partial<FormField>) => {
    const next = props.rows.slice();
    next[i] = { ...next[i], ...patch };
    props.onChange(next);
  };
  return (
    <div className="p-2 space-y-1">
      {props.rows.map((r, i) => (
        <div key={i} className="grid grid-cols-[auto_1fr_1.4fr_auto] gap-1.5 items-center">
          <input
            type="checkbox"
            checked={r.enabled}
            onChange={(e) => update(i, { enabled: e.target.checked })}
          />
          <input
            className="pc-input !h-7 !text-[11px] font-mono"
            placeholder="字段名"
            value={r.name}
            onChange={(e) => update(i, { name: e.target.value })}
          />
          <input
            className="pc-input !h-7 !text-[11px] font-mono"
            placeholder="值"
            value={r.value}
            onChange={(e) => update(i, { value: e.target.value })}
          />
          <button
            className="p-1 text-ink-faint hover:text-rose-300"
            onClick={() => props.onChange(props.rows.filter((_, x) => x !== i))}
          >
            <Trash2 size={12} />
          </button>
        </div>
      ))}
      <button
        className="pc-btn-secondary !h-7 !text-[11px]"
        onClick={() =>
          props.onChange([...props.rows, { name: "", value: "", enabled: true }])
        }
      >
        <Plus size={12} /> 添加字段
      </button>
    </div>
  );
}

function MultipartTable(props: {
  rows: MultipartField[];
  onChange: (rows: MultipartField[]) => void;
}) {
  const update = (i: number, patch: Partial<MultipartField>) => {
    const next = props.rows.slice();
    next[i] = { ...next[i], ...patch };
    props.onChange(next);
  };
  return (
    <div className="p-2 space-y-1">
      <div className="text-[10px] text-ink-faint px-1 pb-1">
        填了「文件路径」的字段按文件上传，否则按文本字段。
      </div>
      {props.rows.map((r, i) => {
        const isFile = !!r.path;
        return (
          <div
            key={i}
            className="grid grid-cols-[auto_1fr_auto_1.4fr_auto] gap-1.5 items-center"
          >
            <input
              type="checkbox"
              checked={r.enabled}
              onChange={(e) => update(i, { enabled: e.target.checked })}
            />
            <input
              className="pc-input !h-7 !text-[11px] font-mono"
              placeholder="字段名"
              value={r.name}
              onChange={(e) => update(i, { name: e.target.value })}
            />
            <select
              className="pc-input !w-[64px] !h-7 !text-[10px]"
              value={isFile ? "file" : "text"}
              onChange={(e) =>
                update(i, e.target.value === "file" ? { path: "" } : { path: null })
              }
            >
              <option value="text">文本</option>
              <option value="file">文件</option>
            </select>
            {isFile ? (
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                placeholder="/path/to/file"
                value={r.path ?? ""}
                onChange={(e) => update(i, { path: e.target.value })}
              />
            ) : (
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                placeholder="值"
                value={r.value}
                onChange={(e) => update(i, { value: e.target.value })}
              />
            )}
            <button
              className="p-1 text-ink-faint hover:text-rose-300"
              onClick={() => props.onChange(props.rows.filter((_, x) => x !== i))}
            >
              <Trash2 size={12} />
            </button>
          </div>
        );
      })}
      <button
        className="pc-btn-secondary !h-7 !text-[11px]"
        onClick={() =>
          props.onChange([
            ...props.rows,
            { name: "", value: "", path: null, content_type: null, enabled: true },
          ])
        }
      >
        <Plus size={12} /> 添加字段
      </button>
    </div>
  );
}

function OperationEditor(props: {
  kind: "pre" | "post";
  value: string;
  onChange: (v: string) => void;
  onOpenScriptLibrary?: (target: "pre" | "post") => void;
}) {
  const title = props.kind === "pre" ? "添加前置操作" : "添加后置操作";
  const insert = (snippet: string) => {
    const prefix = props.value.trim() ? `${props.value}\n\n` : "";
    props.onChange(`${prefix}${snippet}`);
  };
  const actions = [
    {
      label: "设置变量",
      icon: <Database size={20} className="text-[#0f766e]" />,
      snippet: "pm.variables.set(\"name\", \"value\");",
    },
    {
      label: "脚本",
      icon: <FileCode2 size={20} className="text-[#2f96ff]" />,
      snippet: props.kind === "pre" ? "console.log(\"request\", pm.request.url);" : "console.log(\"response\", pm.response.code);",
    },
    {
      label: "断言模板",
      icon: <LibraryBig size={20} className="text-[#ff6b1a]" />,
      snippet: "pm.test(\"状态码为 200\", () => {\n  pm.response.to.have.status(200);\n});",
    },
    {
      label: "发送子请求",
      icon: <Clock3 size={20} className="text-[#2f96ff]" />,
      snippet: "pm.sendRequest({ url: \"https://example.com\", method: \"GET\" }, (error, response) => {\n  if (error) throw error;\n  console.log(response.code);\n});",
    },
    {
      label: "从项目脚本库导入",
      icon: <Download size={20} className="text-[#667085]" />,
      snippet: "pm.variables.set(\"importedValue\", pm.variables.get(\"sourceValue\"));",
    },
  ];

  return (
    <div className="min-h-full bg-[#fafbff] px-4 py-4">
      <button
        className="flex h-10 w-full items-center justify-center rounded-[10px] border border-dashed border-[#cfd6e3] bg-white text-[13px] font-semibold text-[#0f766e] hover:border-[#0f766e] hover:bg-[#f8fbff]"
        onClick={() => insert(props.kind === "pre" ? "// 前置操作" : "// 后置操作")}
      >
        <Plus size={13} className="mr-1" /> {title}
      </button>

      <div className="mt-2 overflow-hidden rounded-[10px] border border-line-soft bg-white shadow-[0_12px_28px_rgba(37,50,75,0.05)]">
        <div className="px-4 py-2 text-[12px] text-[#667085]">新增</div>
        <div className="grid gap-0.5 px-2 pb-2">
          {actions.slice(0, 4).map((action) => (
            <button
              key={action.label}
              className="flex h-8 items-center gap-2 rounded-[8px] px-2 text-left text-[12px] font-medium text-[#344054] hover:bg-[#f0fdfa]"
              onClick={() => insert(action.snippet)}
            >
              {action.icon}
              {action.label}
            </button>
          ))}
        </div>
        <div className="border-t border-line-soft px-4 py-2 text-[12px] text-[#667085]">导入</div>
        <div className="px-2 pb-2">
          <button
            className="flex h-8 w-full items-center gap-2 rounded-[8px] px-2 text-left text-[12px] font-medium text-[#344054] hover:bg-[#f0fdfa]"
            onClick={() => {
              if (props.onOpenScriptLibrary) props.onOpenScriptLibrary(props.kind);
              else insert(actions[4].snippet);
            }}
          >
            {actions[4].icon}
            {actions[4].label}
          </button>
        </div>
      </div>

      <div className="mt-3 overflow-hidden rounded-[10px] border border-line-soft bg-white">
        <div className="border-b border-line-soft px-4 py-2 text-[12px] font-semibold text-[#667085]">
          脚本内容
        </div>
        <textarea
          className="h-[150px] w-full resize-none border-0 bg-white px-4 py-3 font-mono text-[12px] leading-relaxed text-[#344054] outline-none placeholder:text-[#c5cad5]"
          spellCheck={false}
          placeholder={props.kind === "pre" ? "在发送请求前执行，例如签名、变量准备。" : "在响应返回后执行，例如断言、提取变量。"}
          value={props.value}
          onChange={(e) => props.onChange(e.target.value)}
        />
      </div>
    </div>
  );
}

function SettingsEditor(props: {
  api: ApiItem;
  onChange: (patch: Partial<ApiItem>) => void;
}) {
  const o = props.api.options ?? defaultRequestOptions;
  const set = (patch: Partial<typeof o>) =>
    props.onChange({ options: { ...o, ...patch } });

  return (
    <div className="p-2.5 space-y-3 max-w-xl">
      <Field label="超时（毫秒）">
        <input
          type="number"
          className="pc-input !h-7 !text-[11px] font-mono"
          value={o.timeout_ms}
          onChange={(e) => set({ timeout_ms: Number(e.target.value) || 30000 })}
        />
      </Field>

      <label className="flex items-center gap-2 text-[11px] text-ink-secondary">
        <input
          type="checkbox"
          checked={o.follow_redirects}
          onChange={(e) => set({ follow_redirects: e.target.checked })}
        />
        自动跟随重定向
      </label>

      {o.follow_redirects && (
        <Field label="最大重定向次数">
          <input
            type="number"
            className="pc-input !h-7 !text-[11px] font-mono"
            value={o.max_redirects}
            onChange={(e) => set({ max_redirects: Number(e.target.value) || 10 })}
          />
        </Field>
      )}

      <label className="flex items-center gap-2 text-[11px] text-ink-secondary">
        <input
          type="checkbox"
          checked={o.verify_ssl}
          onChange={(e) => set({ verify_ssl: e.target.checked })}
        />
        校验 SSL 证书
      </label>
      {!o.verify_ssl && (
        <div className="text-[10px] text-amber-300/90 leading-relaxed">
          已关闭证书校验，仅在联调自签名服务时使用，别用于生产环境。
        </div>
      )}

      <Field label="请求走代理（留空则直连）">
        <input
          className="pc-input !h-7 !text-[11px] font-mono"
          placeholder="http://127.0.0.1:9080"
          value={o.proxy ?? ""}
          onChange={(e) => set({ proxy: e.target.value || null })}
        />
      </Field>
      <div className="text-[10px] text-ink-faint leading-relaxed">
        填自己的抓包端口，就能在「抓包」页看到这条请求的完整时序。
      </div>

      <Field label="额外信任 CA 证书（PEM / DER，留空不覆盖）">
        <input
          className="pc-input !h-7 !text-[11px] font-mono"
          placeholder="/path/to/ca.pem"
          value={o.ca_cert_path ?? ""}
          onChange={(e) => set({ ca_cert_path: e.target.value || null })}
        />
      </Field>

      <Field label="客户端身份（证书链 + 私钥 PEM，留空不使用 mTLS）">
        <input
          className="pc-input !h-7 !text-[11px] font-mono"
          placeholder="/path/to/client-identity.pem"
          value={o.client_identity_path ?? ""}
          onChange={(e) => set({ client_identity_path: e.target.value || null })}
        />
      </Field>

      <Field label="接口说明">
        <textarea
          className="pc-input !h-auto min-h-[70px] !text-[11px] py-1.5 resize-y"
          value={props.api.description}
          onChange={(e) => props.onChange({ description: e.target.value })}
        />
      </Field>
    </div>
  );
}

function ExampleEditor(props: {
  examples: ApiExample[];
  fallbackBody: string;
  onChange: (examples: ApiExample[]) => void;
}) {
  const update = (index: number, patch: Partial<ApiExample>) =>
    props.onChange(props.examples.map((example, itemIndex) => itemIndex === index ? { ...example, ...patch } : example));
  return (
    <div className="p-2.5 space-y-2">
      {props.examples.map((example, index) => (
        <div key={example.id} className="border border-line-soft bg-black/[0.04] p-2">
          <div className="grid grid-cols-[22px_1fr_90px_26px] items-center gap-2">
            <input type="checkbox" checked={example.enabled} onChange={(event) => update(index, { enabled: event.target.checked })} />
            <input className="pc-input !h-7 !text-[11px]" value={example.name} onChange={(event) => update(index, { name: event.target.value })} placeholder="Example 名称" />
            <input className="pc-input !h-7 !text-[11px]" type="number" min={100} max={599} value={example.status} onChange={(event) => update(index, { status: Number(event.target.value) || 200 })} />
            <button className="pc-btn-icon !h-6 !w-6" title="删除 Example" onClick={() => props.onChange(props.examples.filter((_, itemIndex) => itemIndex !== index))}><Trash2 size={11} /></button>
          </div>
          <div className="mt-2 space-y-1">
            <div className="text-[10px] text-ink-faint">响应 Headers</div>
            {example.headers.map((header, headerIndex) => (
              <div key={headerIndex} className="grid grid-cols-[1fr_1.4fr_26px] gap-2">
                <input className="pc-input !h-7 !text-[10px] font-mono" value={header.name} onChange={(event) => update(index, { headers: example.headers.map((item, itemIndex) => itemIndex === headerIndex ? { ...item, name: event.target.value } : item) })} placeholder="Header" />
                <input className="pc-input !h-7 !text-[10px] font-mono" value={header.value} onChange={(event) => update(index, { headers: example.headers.map((item, itemIndex) => itemIndex === headerIndex ? { ...item, value: event.target.value } : item) })} placeholder="Value" />
                <button className="pc-btn-icon !h-6 !w-6" title="删除 Header" onClick={() => update(index, { headers: example.headers.filter((_, itemIndex) => itemIndex !== headerIndex) })}><Trash2 size={11} /></button>
              </div>
            ))}
            <button className="pc-btn-secondary !h-6 !text-[10px]" onClick={() => update(index, { headers: [...example.headers, { name: "", value: "" }] })}><Plus size={10} /> 添加 Header</button>
          </div>
          <textarea className="mt-2 h-28 w-full resize-y border border-line-soft bg-surface-0 p-2 font-mono text-[10px] outline-none focus:border-accent" value={example.body} onChange={(event) => update(index, { body: event.target.value })} placeholder="响应正文" />
        </div>
      ))}
      <button
        className="pc-btn-secondary !h-7"
        onClick={() => props.onChange([...props.examples, { id: crypto.randomUUID(), name: `Example ${props.examples.length + 1}`, status: 200, headers: [{ name: "Content-Type", value: "application/json" }], body: props.fallbackBody, enabled: true }])}
      >
        <Plus size={11} /> 添加 Example
      </button>
    </div>
  );
}

function Field(props: { label: string; children: React.ReactNode }) {
  return (
    <label className="block">
      <span className="text-[10px] text-ink-muted">{props.label}</span>
      <div className="mt-1">{props.children}</div>
    </label>
  );
}
