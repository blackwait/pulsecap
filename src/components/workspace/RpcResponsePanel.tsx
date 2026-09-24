import { useState, type ReactNode } from "react";
import { AlertCircle, Braces, CheckCircle2, Loader2, Paperclip } from "lucide-react";
import type { ApiSchema, FieldDoc, RpcResponseResult } from "../../workspaceTypes";
import { SearchableTextarea } from "../search/SearchableTextarea";
import { CodeTextEditor } from "./CodeTextEditor";

type RpcResponseTab = "body" | "schema" | "attachments";

export function RpcResponsePanel(props: {
  response: RpcResponseResult | null;
  error: string | null;
  loading: boolean;
  schema?: ApiSchema | null;
}) {
  const [tab, setTab] = useState<RpcResponseTab>("body");
  if (props.loading) return <div className="pc-empty flex-1 flex-col gap-2"><Loader2 size={22} className="animate-spin text-accent" /><span>RPC 调用中…</span></div>;
  if (!props.response && props.error) return <div className="flex h-full flex-col bg-white"><div className="flex items-center gap-2 border-b border-line-soft px-4 py-3 text-[12px] font-semibold text-rose-600"><AlertCircle size={14} />RPC 调用失败</div><pre className="flex-1 overflow-auto whitespace-pre-wrap break-words p-5 font-mono text-[12px] text-rose-600">{props.error}</pre></div>;
  if (!props.response) return <div className="pc-empty flex-1 flex-col gap-2"><span>调用 Dubbo 接口后在这里查看响应</span><span className="text-[11px] text-ink-faint">结果会保留协议、Attachments、耗时和异常阶段</span></div>;
  const response = props.response;
  const responseError = response.error || props.error;
  const responseFields = (props.schema?.response_fields ?? []).filter((field) => field.sync_state !== "removed");
  const returnValue = response.result_json
    ? parseJson(response.result_json)
    : { text: response.result_b64 || responseError || "(empty)", isJson: false };
  return <div className="flex h-full min-h-0 flex-col bg-white">
    <div className="flex h-10 shrink-0 items-center gap-4 border-b border-line-soft px-4 text-[11px]">
      <span className={`flex items-center gap-1 font-semibold ${response.success ? "text-emerald-600" : "text-rose-600"}`}>{response.success ? <CheckCircle2 size={14} /> : <AlertCircle size={14} />}{response.success ? "成功" : "失败"}</span>
      <span className="rounded-[4px] bg-slate-100 px-2 py-0.5 font-mono text-slate-600">{response.protocol}</span>
      <span className="font-mono text-ink-faint">{response.elapsed_ms} ms</span>
      <span className="ml-auto min-w-0 truncate font-mono text-ink-faint" title={`${response.service}/${response.method}`}>{response.service}/{response.method}</span>
    </div>
    <div className="flex h-9 shrink-0 items-end gap-1 border-b border-line-soft px-3">
      <ResponseTab active={tab === "body"} onClick={() => setTab("body")} icon={<Braces size={12} />} label="返回数据" />
      <ResponseTab active={tab === "schema"} onClick={() => setTab("schema")} icon={<Braces size={12} />} label={`响应结构 ${responseFields.length}`} />
      <ResponseTab active={tab === "attachments"} onClick={() => setTab("attachments")} icon={<Paperclip size={12} />} label={`Attachments ${Object.keys(response.attachments).length}`} />
    </div>
    <div className={`min-h-0 flex-1 ${tab === "body" ? "overflow-hidden" : "overflow-auto"}`}>
      {tab === "body" ? (
        returnValue.isJson ? (
          <CodeTextEditor
            ariaLabel="RPC 返回 JSON"
            language="json"
            value={returnValue.text}
            onChange={noop}
            readOnly
            lineNumbers={false}
          />
        ) : (
          <SearchableTextarea
            className={`pc-code-pre pc-code-textarea whitespace-pre-wrap break-words p-4 font-mono text-[12px] leading-relaxed ${response.success ? "text-ink-secondary" : "text-rose-600"}`}
            ariaLabel="RPC 返回数据"
            value={returnValue.text}
          />
        )
      ) : null}
      {tab === "schema" ? <ResponseSchema fields={responseFields} /> : null}
      {tab === "attachments" ? (
        <div className="p-4">
          <pre className="whitespace-pre-wrap break-words font-mono text-[12px] leading-relaxed text-ink-secondary">{JSON.stringify(response.attachments, null, 2)}</pre>
          {response.error_stage ? <div className="mt-4 text-[10px] text-rose-600">阶段：{response.error_stage}</div> : null}
        </div>
      ) : null}
    </div>
  </div>;
}

function ResponseTab(props: { active: boolean; onClick: () => void; icon: ReactNode; label: string }) {
  return (
    <button
      type="button"
      className={`flex h-8 items-center gap-1.5 border-b-2 px-2 text-[11px] ${props.active ? "border-accent font-semibold text-accent" : "border-transparent text-ink-faint hover:text-ink-secondary"}`}
      onClick={props.onClick}
    >
      {props.icon}
      {props.label}
    </button>
  );
}

function ResponseSchema(props: { fields: FieldDoc[] }) {
  if (props.fields.length === 0) {
    return <div className="pc-empty !min-h-[120px] text-[11px]">暂无响应字段，请从 IDEA 重新导出该 RPC 接口。</div>;
  }
  return (
    <div className="min-w-[720px]">
      <div className="grid grid-cols-[minmax(220px,1.2fr)_minmax(180px,1fr)_minmax(240px,1.5fr)] gap-3 border-b border-line-soft bg-[#f8f9fc] px-4 py-2 text-[10px] font-semibold text-ink-faint">
        <span>字段路径</span><span>Java 类型</span><span>说明 / 约束</span>
      </div>
      {props.fields.map((field) => {
        const details = [field.doc, ...field.constraints].filter(Boolean).join("；");
        return (
          <div key={`${field.path}-${field.java_type}`} className="grid grid-cols-[minmax(220px,1.2fr)_minmax(180px,1fr)_minmax(240px,1.5fr)] gap-3 border-b border-line-soft/60 px-4 py-2 text-[11px] hover:bg-[#f0fdfa]">
            <span className="break-all font-mono text-[#0f766e]">{field.path}</span>
            <span className="break-all font-mono text-ink-faint">{field.java_type || "-"}</span>
            <span className="text-ink-secondary">{details || "-"}</span>
          </div>
        );
      })}
    </div>
  );
}

function parseJson(value: string): { text: string; isJson: boolean } {
  try {
    return { text: JSON.stringify(JSON.parse(value), null, 2), isJson: true };
  } catch {
    return { text: value, isJson: false };
  }
}

function noop(): void {}
