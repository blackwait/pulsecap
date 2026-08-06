import { AlertCircle, CheckCircle2, Loader2 } from "lucide-react";
import type { RpcResponseResult } from "../../workspaceTypes";

export function RpcResponsePanel(props: { response: RpcResponseResult | null; error: string | null; loading: boolean }) {
  if (props.loading) return <div className="pc-empty flex-1 flex-col gap-2"><Loader2 size={22} className="animate-spin text-accent" /><span>RPC 调用中…</span></div>;
  if (!props.response && props.error) return <div className="flex h-full flex-col bg-white"><div className="flex items-center gap-2 border-b border-line-soft px-4 py-3 text-[12px] font-semibold text-rose-600"><AlertCircle size={14} />RPC 调用失败</div><pre className="flex-1 overflow-auto whitespace-pre-wrap break-words p-5 font-mono text-[12px] text-rose-600">{props.error}</pre></div>;
  if (!props.response) return <div className="pc-empty flex-1 flex-col gap-2"><span>调用 Dubbo 接口后在这里查看响应</span><span className="text-[11px] text-ink-faint">结果会保留协议、Attachments、耗时和异常阶段</span></div>;
  const response = props.response;
  const responseError = response.error || props.error;
  return <div className="flex h-full min-h-0 flex-col bg-white">
    <div className="flex h-10 shrink-0 items-center gap-4 border-b border-line-soft px-4 text-[11px]">
      <span className={`flex items-center gap-1 font-semibold ${response.success ? "text-emerald-600" : "text-rose-600"}`}>{response.success ? <CheckCircle2 size={14} /> : <AlertCircle size={14} />}{response.success ? "成功" : "失败"}</span>
      <span className="rounded-[4px] bg-slate-100 px-2 py-0.5 font-mono text-slate-600">{response.protocol}</span>
      <span className="font-mono text-ink-faint">{response.elapsed_ms} ms</span>
      <span className="ml-auto font-mono text-ink-faint">{response.service}/{response.method}</span>
    </div>
    <div className="grid min-h-0 flex-1 grid-cols-2 divide-x divide-line-soft">
      <div className="min-h-0 overflow-auto p-4"><div className="mb-2 text-[10px] font-semibold uppercase tracking-wider text-ink-faint">Return Value</div><pre className={`whitespace-pre-wrap break-words font-mono text-[11px] leading-relaxed ${response.success ? "text-ink-secondary" : "text-rose-600"}`}>{response.result_json || response.result_b64 || responseError || "(empty)"}</pre></div>
      <div className="min-h-0 overflow-auto p-4"><div className="mb-2 text-[10px] font-semibold uppercase tracking-wider text-ink-faint">Attachments</div><pre className="whitespace-pre-wrap break-words font-mono text-[11px] leading-relaxed text-ink-secondary">{JSON.stringify(response.attachments, null, 2)}</pre>{response.error_stage ? <div className="mt-4 text-[10px] text-rose-600">阶段：{response.error_stage}</div> : null}</div>
    </div>
  </div>;
}
