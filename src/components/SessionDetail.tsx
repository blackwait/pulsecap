import { useMemo, useState } from "react";
import { Copy, FileDown } from "lucide-react";
import type { HeaderPair, SessionDetail } from "../types";

type TabKey = "overview" | "req_headers" | "res_headers" | "req_body" | "res_body" | "timing";

const tabs: { key: TabKey; label: string }[] = [
  { key: "overview", label: "Overview" },
  { key: "req_headers", label: "Req Headers" },
  { key: "res_headers", label: "Res Headers" },
  { key: "req_body", label: "Req Body" },
  { key: "res_body", label: "Res Body" },
  { key: "timing", label: "Timing" },
];

function statusClass(status?: number | null) {
  if (!status) return "text-ink-faint";
  return `status-${Math.floor(status / 100)}`;
}

function formatBytes(n?: number | null) {
  if (n == null || n <= 0) return "—";
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / 1024 / 1024).toFixed(2)} MB`;
}

export function SessionDetailView(props: {
  detail: SessionDetail | null;
  onCopyCurl: () => void;
  onExportOne: () => void;
}) {
  const [tab, setTab] = useState<TabKey>("overview");
  const d = props.detail;

  const prettyReq = useMemo(() => tryPretty(d?.req_body_text), [d?.req_body_text]);
  const prettyRes = useMemo(() => tryPretty(d?.res_body_text), [d?.res_body_text]);

  if (!d) {
    return (
      <div className="flex-1 min-h-0 pc-empty bg-surface-1/40">
        <div className="text-sm text-ink-muted">Inspector</div>
        <div className="text-sm text-ink-faint">选择一条请求查看详情</div>
        <div className="text-2xs text-ink-dim">支持 Overview / Headers / Body / Timing</div>
      </div>
    );
  }

  return (
    <div className="flex-1 min-h-0 flex flex-col bg-surface-1/50">
      {/* 标题条 */}
      <div className="shrink-0 px-3 pt-2.5 pb-2 border-b border-line-soft space-y-2">
        <div className="flex items-start gap-2 min-w-0">
          <span
            className={`mt-0.5 shrink-0 text-micro font-bold font-mono method-${d.method.toUpperCase()}`}
          >
            {d.method}
          </span>
          <div className="min-w-0 flex-1">
            <div className="text-micro font-mono text-ink-primary break-all leading-snug" title={d.url}>
              {d.url}
            </div>
            <div className="mt-1 flex flex-wrap items-center gap-1.5 text-2xs text-ink-faint">
              <span className={`font-mono font-semibold ${statusClass(d.status)}`}>
                {d.status ?? (d.error ? "ERROR" : "—")}
              </span>
              <Dot />
              <span className="font-mono tabular-nums">{d.timings.total_ms ?? "—"} ms</span>
              <Dot />
              <span>{d.protocol || "HTTP"}</span>
              <Dot />
              <span className="font-mono">{formatBytes(d.res_size)}</span>
              {d.error ? (
                <>
                  <Dot />
                  <span className="text-rose-300 truncate max-w-[180px]" title={d.error}>
                    {d.error}
                  </span>
                </>
              ) : null}
            </div>
          </div>
          <div className="shrink-0 flex items-center gap-1">
            <button onClick={props.onCopyCurl} className="pc-btn-ghost h-7 px-2" title="复制 cURL">
              <Copy size={12} /> cURL
            </button>
            <button onClick={props.onExportOne} className="pc-btn-ghost h-7 px-2" title="导出本条 HAR">
              <FileDown size={12} /> HAR
            </button>
          </div>
        </div>

        <div className="flex items-center gap-0.5 overflow-x-auto">
          {tabs.map((t) => (
            <button
              key={t.key}
              onClick={() => setTab(t.key)}
              className={`pc-tab whitespace-nowrap ${tab === t.key ? "pc-tab-active" : ""}`}
            >
              {t.label}
            </button>
          ))}
        </div>
      </div>

      <div className="flex-1 min-h-0 overflow-auto p-3 text-micro">
        {tab === "overview" && (
          <div className="space-y-1.5">
            <KV k="URL" v={d.url} mono />
            <KV k="Host" v={d.host} mono />
            <KV k="Path" v={d.path} mono />
            <KV k="Status" v={String(d.status ?? d.error ?? "—")} />
            <KV k="Protocol" v={d.protocol} />
            <KV k="Source" v={d.source} />
            <KV k="Remote" v={d.remote_ip || "—"} mono />
            <KV k="Process" v={d.process_name || "—"} />
            <KV k="Req Size" v={formatBytes(d.req_size)} />
            <KV k="Res Size" v={formatBytes(d.res_size)} />
            <KV
              k="Started"
              v={new Date(d.started_at).toLocaleString("zh-CN", { hour12: false })}
            />
          </div>
        )}

        {tab === "req_headers" && <HeaderTable headers={d.req_headers} />}
        {tab === "res_headers" && <HeaderTable headers={d.res_headers} />}

        {tab === "req_body" && (
          <BodyBlock
            text={prettyReq || d.req_body_text}
            truncated={d.req_body_truncated}
            empty="无请求体"
          />
        )}
        {tab === "res_body" && (
          <BodyBlock
            text={prettyRes || d.res_body_text}
            truncated={d.res_body_truncated}
            empty="无响应体"
          />
        )}

        {tab === "timing" && (
          <div className="space-y-2">
            <TimingBar timings={d.timings} />
            <div className="space-y-1">
              <KV k="DNS" v={ms(d.timings.dns_ms)} mono />
              <KV k="Connect" v={ms(d.timings.connect_ms)} mono />
              <KV k="TLS" v={ms(d.timings.tls_ms)} mono />
              <KV k="TTFB" v={ms(d.timings.ttfb_ms)} mono />
              <KV k="Download" v={ms(d.timings.download_ms)} mono />
              <KV k="Total" v={ms(d.timings.total_ms)} mono />
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

function ms(v?: number | null) {
  if (v == null) return "—";
  return `${Math.round(v)} ms`;
}

function Dot() {
  return <span className="text-ink-dim">·</span>;
}

function KV(props: { k: string; v: string; mono?: boolean }) {
  return (
    <div className="grid grid-cols-[88px_1fr] gap-2 py-1 border-b border-line-soft/60">
      <div className="text-ink-faint text-2xs uppercase tracking-wide pt-0.5">{props.k}</div>
      <div className={`text-ink-primary break-all leading-relaxed ${props.mono ? "font-mono text-[12px]" : ""}`}>
        {props.v}
      </div>
    </div>
  );
}

function HeaderTable(props: { headers: HeaderPair[] }) {
  if (!props.headers?.length) {
    return <div className="text-ink-faint py-8 text-center">无 Header</div>;
  }
  return (
    <div className="rounded-lg border border-line-soft overflow-hidden">
      <div className="grid grid-cols-[minmax(120px,0.35fr)_1fr] bg-surface-2/80 text-2xs text-ink-faint uppercase tracking-wide">
        <div className="px-2.5 py-1.5 border-b border-line-soft">Name</div>
        <div className="px-2.5 py-1.5 border-b border-line-soft">Value</div>
      </div>
      {props.headers.map((h, i) => (
        <div
          key={`${h.name}-${i}`}
          className="grid grid-cols-[minmax(120px,0.35fr)_1fr] border-b border-line-soft/70 last:border-0 hover:bg-accent/[0.04]"
        >
          <div className="px-2.5 py-1.5 font-mono text-[11.5px] text-sky-300/90 break-all">
            {h.name}
          </div>
          <div className="px-2.5 py-1.5 font-mono text-[11.5px] text-ink-secondary break-all">
            {h.value}
          </div>
        </div>
      ))}
    </div>
  );
}

function BodyBlock(props: {
  text?: string | null;
  truncated?: boolean;
  empty: string;
}) {
  if (!props.text) {
    return <div className="text-ink-faint py-8 text-center">{props.empty}</div>;
  }
  return (
    <div className="space-y-2">
      {props.truncated ? (
        <div className="pc-chip text-amber-200 border-amber-500/30 bg-amber-500/10">
          内容已截断（超过 body 阈值）
        </div>
      ) : null}
      <pre className="rounded-lg border border-line-soft bg-surface-0/80 p-3 overflow-auto text-[11.5px] leading-relaxed font-mono text-ink-secondary whitespace-pre-wrap break-all max-h-full">
        {props.text}
      </pre>
    </div>
  );
}

function TimingBar(props: {
  timings: SessionDetail["timings"];
}) {
  const parts = [
    { key: "dns", v: props.timings.dns_ms, color: "#38bdf8" },
    { key: "connect", v: props.timings.connect_ms, color: "#818cf8" },
    { key: "tls", v: props.timings.tls_ms, color: "#c084fc" },
    { key: "ttfb", v: props.timings.ttfb_ms, color: "#34d399" },
    { key: "download", v: props.timings.download_ms, color: "#fbbf24" },
  ].filter((p) => p.v != null && (p.v as number) > 0) as { key: string; v: number; color: string }[];

  const total =
    props.timings.total_ms && props.timings.total_ms > 0
      ? props.timings.total_ms
      : parts.reduce((a, b) => a + b.v, 0);

  if (!parts.length || !total) {
    return (
      <div className="h-8 rounded-md border border-dashed border-line flex items-center justify-center text-2xs text-ink-dim">
        暂无时序数据
      </div>
    );
  }

  return (
    <div className="space-y-1.5">
      <div className="h-3 rounded-full overflow-hidden flex bg-surface-3 border border-line-soft">
        {parts.map((p) => (
          <div
            key={p.key}
            title={`${p.key}: ${Math.round(p.v)}ms`}
            style={{
              width: `${Math.max(2, (p.v / total) * 100)}%`,
              background: p.color,
            }}
            className="h-full first:rounded-l-full last:rounded-r-full"
          />
        ))}
      </div>
      <div className="flex flex-wrap gap-2 text-2xs text-ink-faint">
        {parts.map((p) => (
          <span key={p.key} className="inline-flex items-center gap-1">
            <span className="w-2 h-2 rounded-sm" style={{ background: p.color }} />
            {p.key}
          </span>
        ))}
      </div>
    </div>
  );
}

function tryPretty(text?: string | null) {
  if (!text) return null;
  const t = text.trim();
  if (!t) return null;
  if (!(t.startsWith("{") || t.startsWith("["))) return null;
  try {
    return JSON.stringify(JSON.parse(t), null, 2);
  } catch {
    return null;
  }
}
