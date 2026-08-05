import { useEffect, useMemo, useState, type ReactNode } from "react";
import { AlertCircle, CheckCircle2, Loader2, Search, Terminal, XCircle } from "lucide-react";
import type { ApiSchema, FieldDoc, ResponseResult } from "../../workspaceTypes";
import { CodeTextEditor } from "./CodeTextEditor";
import { formatJsonBodyText, tryFormatJson } from "../../lib/jsonFormat";

type PanelTab = "body" | "cookies" | "headers" | "tests" | "sent" | "schema" | "diff";

export function ResponsePanel(props: {
  response: ResponseResult | null;
  error: string | null;
  loading: boolean;
  schema: ApiSchema | null;
  previousResponse?: ResponseResult | null;
}) {
  const [tab, setTab] = useState<PanelTab>("body");

  if (props.loading) {
    return (
      <div className="flex h-full min-h-0 flex-col bg-white">
        <ResponseTabs active={tab} onChange={setTab} hasSchema={!!props.schema} hasDiff={!!props.previousResponse} />
        <div className="pc-empty flex-1 flex-col gap-2">
          <Loader2 size={22} className="animate-spin text-accent" />
          <span className="text-[12px] text-[#667085]">请求中…</span>
        </div>
      </div>
    );
  }

  if (props.error) {
    return (
      <div className="flex h-full min-h-0 flex-col bg-white">
        <ResponseTabs active={tab} onChange={setTab} hasSchema={!!props.schema} hasDiff={!!props.previousResponse} />
        <div className="flex items-center gap-2 border-b border-line-soft px-4 py-2 text-[12px] font-semibold text-rose-500">
          <AlertCircle size={14} /> 请求失败
        </div>
        <div className="flex-1 overflow-auto p-5">
          <pre className="whitespace-pre-wrap break-words font-mono text-[12px] leading-relaxed text-rose-600">
            {props.error}
          </pre>
        </div>
      </div>
    );
  }

  if (!props.response) {
    return (
      <div className="flex h-full min-h-0 flex-col bg-white">
        <ResponseTabs active={tab} onChange={setTab} hasSchema={!!props.schema} hasDiff={!!props.previousResponse} />
        <div className="pc-empty flex-1 flex-col gap-2">
          <span className="text-[12px] text-[#667085]">发送请求后在这里查看响应</span>
          <span className="text-[11px] text-ink-faint">支持 Body、Cookie、Header、控制台和实际请求</span>
        </div>
      </div>
    );
  }

  const r = props.response;
  const statusColor =
    r.status >= 500
      ? "#ef4444"
      : r.status >= 400
        ? "#f97316"
        : r.status >= 300
          ? "#1677ff"
          : "#22c55e";

  return (
    <div className="flex h-full min-h-0 flex-col bg-white">
      <ResponseTabs
        active={tab}
        onChange={setTab}
        headerCount={r.headers.length}
        cookieCount={r.cookies.length}
        testsCount={r.tests.length + (r.script_error ? 1 : 0)}
        hasSchema={!!props.schema}
        hasDiff={!!props.previousResponse}
        right={
          <div className="ml-auto flex items-center gap-2 text-[12px] font-semibold text-[#667085]">
            <span className="rounded-[9px] bg-emerald-50 px-2 py-0.5 tabular-nums" style={{ color: statusColor }}>
              {r.status}
            </span>
            <span className="tabular-nums">{(r.timings.total_ms / 1000).toFixed(2)}s</span>
            <span className="tabular-nums">{formatSize(r.body_size)}</span>
          </div>
        }
      />

      <div
        className={
          tab === "body"
            ? "pc-response-body-viewport flex-1"
            : "min-h-0 flex-1 overflow-auto"
        }
      >
        {tab === "body" && <BodyView response={r} />}
        {tab === "headers" && <PairList pairs={r.headers} />}
        {tab === "cookies" && <CookieList response={r} />}
        {tab === "tests" && <TestResultsView response={r} />}
        {tab === "sent" && <SentView response={r} />}
        {tab === "schema" && props.schema && <SchemaView schema={props.schema} />}
        {tab === "diff" && props.previousResponse ? (
          <ResponseDiff previous={props.previousResponse} current={r} />
        ) : null}
      </div>
    </div>
  );
}

function ResponseTabs(props: {
  active: PanelTab;
  onChange: (tab: PanelTab) => void;
  headerCount?: number;
  cookieCount?: number;
  testsCount?: number;
  right?: ReactNode;
  hasSchema?: boolean;
  hasDiff?: boolean;
}) {
  return (
    <div className="flex h-10 shrink-0 items-center gap-4 border-b border-line-soft px-4">
      <Tab active={props.active === "body"} onClick={() => props.onChange("body")} label="Body" />
      <Tab active={props.active === "cookies"} onClick={() => props.onChange("cookies")} label="Cookie" count={props.cookieCount} />
      <Tab active={props.active === "headers"} onClick={() => props.onChange("headers")} label="Header" count={props.headerCount} />
      <Tab active={props.active === "tests"} onClick={() => props.onChange("tests")} label="控制台" count={props.testsCount} />
      <Tab active={props.active === "sent"} onClick={() => props.onChange("sent")} label="实际请求" />
      {props.hasSchema ? <Tab active={props.active === "schema"} onClick={() => props.onChange("schema")} label="Schema" /> : null}
      {props.hasDiff ? <Tab active={props.active === "diff"} onClick={() => props.onChange("diff")} label="Diff" /> : null}
      {props.right}
    </div>
  );
}

function ResponseDiff(props: { previous: ResponseResult; current: ResponseResult }) {
  const previous = normalizedBody(props.previous);
  const current = normalizedBody(props.current);
  const previousLines = previous.split("\n").slice(0, 5000);
  const currentLines = current.split("\n").slice(0, 5000);
  const rows = lineDiff(previousLines, currentLines);
  return (
    <div className="min-h-full font-mono text-[10px] leading-relaxed">
      <div className="grid grid-cols-2 border-b border-line-soft bg-black/[0.08] px-2.5 py-1.5 text-ink-faint">
        <span>上次：{props.previous.status} · {props.previous.timings.total_ms.toFixed(0)} ms</span>
        <span>本次：{props.current.status} · {props.current.timings.total_ms.toFixed(0)} ms</span>
      </div>
      {rows.map((row, index) => (
        <div
          key={index}
          className={`grid grid-cols-[20px_1fr] border-b border-line-soft/30 px-1.5 py-0.5 ${
            row.kind === "added"
              ? "bg-emerald-500/[0.09] text-emerald-200"
              : row.kind === "removed"
                ? "bg-rose-500/[0.09] text-rose-200"
                : "text-ink-faint"
          }`}
        >
          <span>{row.kind === "added" ? "+" : row.kind === "removed" ? "-" : " "}</span>
          <pre className="whitespace-pre-wrap break-all">{row.value}</pre>
        </div>
      ))}
    </div>
  );
}

type DiffRow = { kind: "same" | "removed" | "added"; value: string };

/** Myers 行差异算法；编辑距离异常大时保留已对齐前缀并降级为块替换。 */
function lineDiff(previous: string[], current: string[]): DiffRow[] {
  const max = previous.length + current.length;
  const frontier = new Map<number, number>([[1, 0]]);
  const trace: Array<Map<number, number>> = [];
  const maxEditDistance = Math.min(max, 1200);
  for (let distance = 0; distance <= maxEditDistance; distance += 1) {
    trace.push(new Map(frontier));
    for (let diagonal = -distance; diagonal <= distance; diagonal += 2) {
      const down = frontier.get(diagonal + 1) ?? -1;
      const right = frontier.get(diagonal - 1) ?? -1;
      let x = diagonal === -distance || (diagonal !== distance && right < down) ? down : right + 1;
      let y = x - diagonal;
      while (x < previous.length && y < current.length && previous[x] === current[y]) {
        x += 1;
        y += 1;
      }
      frontier.set(diagonal, x);
      if (x >= previous.length && y >= current.length) {
        return backtrackDiff(trace, previous, current);
      }
    }
  }

  let prefix = 0;
  while (prefix < previous.length && prefix < current.length && previous[prefix] === current[prefix]) prefix += 1;
  let previousEnd = previous.length;
  let currentEnd = current.length;
  while (previousEnd > prefix && currentEnd > prefix && previous[previousEnd - 1] === current[currentEnd - 1]) {
    previousEnd -= 1;
    currentEnd -= 1;
  }
  return [
    ...previous.slice(0, prefix).map((value): DiffRow => ({ kind: "same", value })),
    ...previous.slice(prefix, previousEnd).map((value): DiffRow => ({ kind: "removed", value })),
    ...current.slice(prefix, currentEnd).map((value): DiffRow => ({ kind: "added", value })),
    ...previous.slice(previousEnd).map((value): DiffRow => ({ kind: "same", value })),
  ];
}

function backtrackDiff(trace: Array<Map<number, number>>, previous: string[], current: string[]): DiffRow[] {
  const rows: DiffRow[] = [];
  let x = previous.length;
  let y = current.length;
  for (let distance = trace.length - 1; distance >= 0; distance -= 1) {
    const frontier = trace[distance];
    const diagonal = x - y;
    const down = frontier.get(diagonal + 1) ?? -1;
    const right = frontier.get(diagonal - 1) ?? -1;
    const previousDiagonal = diagonal === -distance || (diagonal !== distance && right < down)
      ? diagonal + 1
      : diagonal - 1;
    const previousX = frontier.get(previousDiagonal) ?? 0;
    const previousY = previousX - previousDiagonal;
    while (x > previousX && y > previousY) {
      rows.push({ kind: "same", value: previous[x - 1] });
      x -= 1;
      y -= 1;
    }
    if (distance === 0) break;
    if (x === previousX) {
      rows.push({ kind: "added", value: current[y - 1] });
      y -= 1;
    } else {
      rows.push({ kind: "removed", value: previous[x - 1] });
      x -= 1;
    }
  }
  return rows.reverse();
}

function normalizedBody(response: ResponseResult): string {
  if (response.body_text == null) return response.body_b64 ?? "";
  try {
    return JSON.stringify(JSON.parse(response.body_text), null, 2);
  } catch {
    return response.body_text;
  }
}

function TestResultsView(props: { response: ResponseResult }) {
  const { tests, script_error: scriptError, script_logs: logs } = props.response;
  const passed = tests.filter((test) => test.passed).length;
  const failed = tests.length - passed + (scriptError ? 1 : 0);

  if (tests.length === 0 && !scriptError && logs.length === 0) {
    return <div className="pc-empty !min-h-[120px] text-[11px]">没有测试结果</div>;
  }

  return (
    <div className="min-h-full">
      {(tests.length > 0 || scriptError) && (
        <>
          <div className="flex items-center gap-3 px-2.5 py-1.5 border-b border-line-soft text-[10px] tabular-nums">
            <span className="text-emerald-300">通过 {passed}</span>
            <span className={failed ? "text-rose-300" : "text-ink-faint"}>失败 {failed}</span>
          </div>
          {scriptError && (
            <div className="px-2.5 py-2 border-b border-line-soft bg-rose-500/[0.06]">
              <div className="flex items-center gap-1.5 text-[11px] text-rose-300">
                <XCircle size={13} /> Tests Script
              </div>
              <pre className="mt-1 pl-[19px] text-[10px] font-mono whitespace-pre-wrap break-words text-rose-200/80 leading-relaxed">
                {scriptError}
              </pre>
            </div>
          )}
          {tests.map((test, index) => (
            <div key={`${test.name}-${index}`} className="px-2.5 py-2 border-b border-line-soft/70">
              <div className="flex items-center gap-1.5 min-w-0">
                {test.passed ? (
                  <CheckCircle2 size={13} className="text-emerald-300 shrink-0" />
                ) : (
                  <XCircle size={13} className="text-rose-300 shrink-0" />
                )}
                <span className={`text-[11px] truncate ${test.passed ? "text-ink-secondary" : "text-rose-200"}`}>
                  {test.name}
                </span>
                <span className="ml-auto text-[9px] text-ink-faint tabular-nums shrink-0">
                  {test.duration_ms} ms
                </span>
              </div>
              {!test.passed && test.error && (
                <pre className="mt-1 pl-[19px] text-[10px] font-mono whitespace-pre-wrap break-words text-rose-200/75 leading-relaxed">
                  {test.error}
                </pre>
              )}
            </div>
          ))}
        </>
      )}
      {logs.length > 0 && (
        <div>
          <div className="flex items-center gap-1.5 px-2.5 py-1.5 border-b border-line-soft text-[10px] text-ink-muted">
            <Terminal size={11} /> Console
          </div>
          {logs.map((log, index) => (
            <div
              key={`${log.level}-${index}`}
              className="grid grid-cols-[44px_minmax(0,1fr)] gap-2 px-2.5 py-1 border-b border-line-soft/50 font-mono text-[10px]"
            >
              <span className={log.level === "error" ? "text-rose-300" : log.level === "warn" ? "text-amber-300" : "text-ink-faint"}>
                {log.level}
              </span>
              <span className="whitespace-pre-wrap break-words text-ink-secondary">{log.message}</span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

function sniffImageMimeFromB64(b64?: string | null): string | null {
  if (!b64) return null;
  try {
    const s = b64.replace(/\s+/g, "").slice(0, 64);
    const bin = atob(s.slice(0, s.length - (s.length % 4)));
    const b = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) b[i] = bin.charCodeAt(i);
    if (b.length >= 3 && b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff) return "image/jpeg";
    if (b.length >= 8 && b[0] === 0x89 && b[1] === 0x50 && b[2] === 0x4e && b[3] === 0x47) return "image/png";
    if (b.length >= 6) {
      const sig = String.fromCharCode(...b.slice(0, 6));
      if (sig === "GIF87a" || sig === "GIF89a") return "image/gif";
    }
    if (b.length >= 12) {
      const riff = String.fromCharCode(...b.slice(0, 4));
      const webp = String.fromCharCode(...b.slice(8, 12));
      if (riff === "RIFF" && webp === "WEBP") return "image/webp";
    }
    if (b.length >= 2 && b[0] === 0x42 && b[1] === 0x4d) return "image/bmp";
  } catch {
    /* ignore */
  }
  return null;
}

function BodyView(props: { response: ResponseResult }) {
  const r = props.response;
  const [mode, setMode] = useState<"json" | "raw" | "preview" | "visualize">("json");

  const contentType =
    r.headers.find((h) => h.name.toLowerCase() === "content-type")?.value ?? "";
  const ctMain = (contentType.split(";")[0].trim() || "").toLowerCase();
  const sniffed = useMemo(() => sniffImageMimeFromB64(r.body_b64), [r.body_b64]);
  const imageMime =
    ctMain === "image/jpg" ? "image/jpeg" : ctMain.startsWith("image/") ? ctMain : sniffed;
  const isImage = !!imageMime && !!r.body_b64;

  const text = r.body_text ?? "";
  const parsedJson = useMemo(
    () => formatJsonBodyText(text, contentType),
    [contentType, text],
  );
  const isJson = contentType.toLowerCase().includes("json") || parsedJson !== null;
  const prettyText = parsedJson ?? text;
  const [editorText, setEditorText] = useState(() => prettyText);

  useEffect(() => {
    setMode(isImage ? "preview" : "json");
    setEditorText(prettyText);
  }, [r.exec_id, prettyText, isImage]);

  const imgSrc = isImage && r.body_b64 && imageMime
    ? `data:${imageMime};base64,${r.body_b64}`
    : "";
  const [imgOpen, setImgOpen] = useState(false);
  const [imgDimensions, setImgDimensions] = useState<{ width: number; height: number } | null>(null);
  const isTinyImage =
    !!imgDimensions && imgDimensions.width <= 2 && imgDimensions.height <= 2;
  useEffect(() => {
    setImgOpen(false);
    setImgDimensions(null);
  }, [imgSrc]);
  useEffect(() => {
    if (!imgOpen) return;
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape") setImgOpen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [imgOpen]);

  if (imgSrc) {
    return (
      <div className="pc-img-preview-panel p-4">
        {isTinyImage ? (
          <div className="pc-img-thumb pc-img-tiny" role="status">
            <span className="pc-img-tiny-pixel" aria-hidden="true" />
            <span className="pc-img-tiny-size">
              {imgDimensions.width} x {imgDimensions.height} px
            </span>
            <span className="pc-img-tiny-desc">透明埋点图片，不提供放大预览</span>
          </div>
        ) : (
          <button type="button" className="pc-img-thumb" title="点击放大查看" onClick={() => setImgOpen(true)}>
            <img
              src={imgSrc}
              alt="响应图片"
              draggable={false}
              className="pc-img-thumb-el"
              onLoad={(event) => {
                const dimensions = {
                  width: event.currentTarget.naturalWidth,
                  height: event.currentTarget.naturalHeight,
                };
                setImgDimensions(dimensions);
                if (dimensions.width <= 2 && dimensions.height <= 2) setImgOpen(false);
              }}
            />
            <span className="pc-img-thumb-hint">点击放大</span>
          </button>
        )}
        <div className="flex items-center gap-2">
          {!isTinyImage ? (
            <button type="button" className="pc-btn-ghost h-7 px-2 text-2xs" onClick={() => setImgOpen(true)}>
              放大查看
            </button>
          ) : null}
          {imgDimensions ? (
            <span className="text-[10px] font-mono text-[#667085]">
              {imgDimensions.width} x {imgDimensions.height} px
            </span>
          ) : null}
        </div>
        {imgOpen && !isTinyImage ? (
          <div
            className="pc-img-lightbox"
            role="dialog"
            aria-modal="true"
            aria-label="图片放大预览"
            onMouseDown={(e) => {
              if (e.target === e.currentTarget) setImgOpen(false);
            }}
          >
            <div className="pc-img-lightbox-panel">
              <div className="pc-img-lightbox-bar">
                <span className="pc-img-lightbox-title">
                  图片预览{imgDimensions ? ` - ${imgDimensions.width} x ${imgDimensions.height} px` : ""}
                </span>
                <button type="button" className="pc-img-lightbox-close" onClick={() => setImgOpen(false)}>
                  关闭
                </button>
              </div>
              <div className="pc-img-lightbox-body">
                <img src={imgSrc} alt="enlarged preview" draggable={false} />
              </div>
            </div>
          </div>
        ) : null}
      </div>
    );
  }

  if (r.body_b64) {
    return (
      <div className="space-y-3 p-5">
        <div className="text-[12px] text-[#667085]">
          二进制响应 {formatSize(r.body_size)}（{contentType || "未知类型"}）
        </div>
        <pre className="whitespace-pre-wrap break-all font-mono text-[13px] leading-relaxed text-[#667085]">
          {hexPreview(r.body_b64)}
        </pre>
      </div>
    );
  }

  if (!text) {
    return <div className="pc-empty !min-h-[96px] text-[12px] text-[#667085]">响应体为空</div>;
  }

  return (
    <div className="flex h-full min-h-0 flex-col bg-white">
      <div className="flex h-9 shrink-0 items-center gap-1.5 border-b border-line-soft px-4">
        <button
          className={`rounded-[7px] px-2 py-1 text-[12px] font-semibold ${mode === "json" ? "bg-[#f3f5f9] text-[#344054] shadow-sm" : "text-[#667085] hover:bg-[#f3f5f9]"}`}
          onClick={() => {
            setMode("json");
            setEditorText(isJson ? (parsedJson ?? tryFormatJson(editorText) ?? editorText) : text);
          }}
        >
          JSON
        </button>
        <button
          className={`rounded-[7px] px-2 py-1 text-[12px] font-semibold ${mode === "raw" ? "bg-[#f3f5f9] text-[#344054] shadow-sm" : "text-[#667085] hover:bg-[#f3f5f9]"}`}
          onClick={() => {
            setMode("raw");
            setEditorText(text);
          }}
        >
          Raw
        </button>
        <button className={`rounded-[7px] px-2 py-1 text-[12px] font-semibold ${mode === "preview" ? "bg-[#f3f5f9] text-[#344054]" : "text-[#667085] hover:bg-[#f3f5f9]"}`} onClick={() => setMode("preview")}>Preview</button>
        <button className={`rounded-[7px] px-2 py-1 text-[12px] font-semibold ${mode === "visualize" ? "bg-[#f3f5f9] text-[#344054]" : "text-[#667085] hover:bg-[#f3f5f9]"}`} onClick={() => setMode("visualize")}>Visualize</button>
        <span className="ml-2 text-[12px] font-semibold text-[#667085]">{isJson ? "JSON" : contentType || "Text"}</span>
        <span className="text-[12px] font-semibold text-[#98a2b3]">UTF-8</span>
      </div>
      <div className="min-h-0 flex-1 overflow-hidden font-mono text-[12px] leading-relaxed">
        {mode === "preview" && contentType.includes("html") ? <iframe title="响应预览" className="h-full min-h-[240px] w-full border-0 bg-white" sandbox="" srcDoc={editorText} /> : null}
        {mode === "visualize" && isJson ? <JsonVisualize text={editorText} /> : null}
        {(mode !== "visualize" || !isJson) && (mode !== "preview" || !contentType.includes("html")) ? (
          <CodeTextEditor
            ariaLabel="响应正文编辑器"
            language={isJson ? "json" : "text"}
            value={editorText}
            onChange={setEditorText}
            readOnly
            onBlur={() => {
              if (!isJson) return;
              const formatted = tryFormatJson(editorText);
              if (formatted && formatted !== editorText) setEditorText(formatted);
            }}
          />
        ) : null}
      </div>
    </div>
  );
}


function JsonVisualize(props: { text: string }) {
  let value: unknown;
  try {
    value = JSON.parse(props.text);
  } catch {
    return <div className="pc-empty h-full">响应不是有效 JSON</div>;
  }
  return <div className="p-3 font-mono text-[11px]"><JsonNode name="$" value={value} depth={0} /></div>;
}

function JsonNode(props: { name: string; value: unknown; depth: number }) {
  const complex = typeof props.value === "object" && props.value !== null;
  return (
    <div style={{ paddingLeft: props.depth * 14 }} className="border-b border-line-soft/50 py-1">
      <span className="text-[#0f766e]">{props.name}</span>
      {!complex ? <span className="ml-2 text-[#344054]">{JSON.stringify(props.value)}</span> : <span className="ml-2 text-[#98a2b3]">{Array.isArray(props.value) ? `[${props.value.length}]` : `{${Object.keys(props.value as object).length}}`}</span>}
      {complex ? Object.entries(props.value as Record<string, unknown>).map(([name, value]) => <JsonNode key={name} name={name} value={value} depth={props.depth + 1} />) : null}
    </div>
  );
}

function PairList(props: { pairs: { name: string; value: string }[] }) {
  if (props.pairs.length === 0) {
    return <div className="pc-empty !min-h-[80px] text-[12px] text-[#667085]">无</div>;
  }
  return (
    <div className="px-4 py-3">
      <div className="overflow-hidden rounded-[12px] border border-line-soft bg-white">
        <div className="grid h-9 grid-cols-[0.9fr_1.5fr_90px_1fr] items-center bg-[#fafbff] text-[12px] font-semibold text-[#667085]">
          <span className="px-2.5">参数名</span>
          <span className="px-2.5">参数值</span>
          <span className="px-2.5">类型</span>
          <span className="px-2.5">说明</span>
        </div>
        {props.pairs.map((h, i) => (
          <div
            key={`${h.name}-${i}`}
            className="grid min-h-9 grid-cols-[0.9fr_1.5fr_90px_1fr] items-center border-t border-line-soft text-[12px] hover:bg-[#fafbff]"
          >
            <span className="break-all px-2.5 font-mono text-[#0f766e]">{h.name}</span>
            <span className="break-all px-2.5 font-mono text-[#344054]">{h.value}</span>
            <span className="px-2.5 font-mono text-[#18a058]">string</span>
            <span className="px-2.5 text-[#98a2b3]" />
          </div>
        ))}
      </div>
    </div>
  );
}

function CookieList(props: { response: ResponseResult }) {
  const cookies = props.response.cookies;
  if (cookies.length === 0) {
    return (
      <div className="pc-empty !min-h-[80px] text-[12px] text-[#667085]">
        本次响应没有 Set-Cookie
      </div>
    );
  }
  return (
    <div className="px-4 py-3">
      <div className="overflow-hidden rounded-[12px] border border-line-soft bg-white">
        <div className="grid h-9 grid-cols-[0.8fr_1.2fr_90px_1fr] items-center bg-[#fafbff] text-[12px] font-semibold text-[#667085]">
          <span className="px-2.5">参数名</span>
          <span className="px-2.5">参数值</span>
          <span className="px-2.5">类型</span>
          <span className="px-2.5">说明</span>
        </div>
        {cookies.map((c, i) => (
          <div key={i} className="grid min-h-9 grid-cols-[0.8fr_1.2fr_90px_1fr] items-center border-t border-line-soft text-[12px] hover:bg-[#fafbff]">
            <span className="break-all px-2.5 font-mono text-[#0f766e]">{c.name}</span>
            <span className="break-all px-2.5 font-mono text-[#344054]">{c.value}</span>
            <span className="px-2.5 font-mono text-[#18a058]">string</span>
            <span className="flex flex-wrap gap-1 px-2.5 text-[#667085]">
              {c.http_only && <Badge text="HttpOnly" />}
              {c.secure && <Badge text="Secure" />}
              {c.domain && <Badge text={`domain=${c.domain}`} />}
              {c.path && <Badge text={`path=${c.path}`} />}
            </span>
          </div>
        ))}
      </div>
    </div>
  );
}

/** Java 字段说明表：来自 Javadoc + 校验注解 + 枚举，Postman 没有这层信息 */
function SchemaView(props: { schema: ApiSchema }) {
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
    <div className="flex flex-col h-full min-h-0">
      <div className="flex items-center gap-1.5 px-2 py-1 border-b border-line-soft shrink-0">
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
            className="absolute left-1.5 top-1/2 -translate-y-1/2 text-ink-faint pointer-events-none"
          />
          <input
            className="pc-input !h-6 !pl-5.5 !text-[10px] w-full"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="搜索字段"
          />
        </div>
        <select
          className="pc-select !h-6 !text-[10px] !w-[72px]"
          value={filter}
          onChange={(event) => setFilter(event.target.value as typeof filter)}
        >
          <option value="all">全部</option>
          <option value="required">必填</option>
          <option value="changed">有变更</option>
        </select>
      </div>

      {visibleFields.length === 0 ? (
        <div className="pc-empty !min-h-[100px] text-[11px]">
          {fields.length === 0 ? "该侧没有字段信息。" : "没有匹配的字段。"}
        </div>
      ) : (
        <div className="flex-1 overflow-auto">
          {visibleFields.map((f) => (
            <FieldRow key={f.path} field={f} />
          ))}
        </div>
      )}
    </div>
  );
}

function FieldRow(props: { field: FieldDoc }) {
  const f = props.field;
  const depth = f.path.split(".").length - 1;
  return (
    <div
      className={`px-2.5 py-1.5 border-b border-line-soft/50 hover:bg-white/[0.03] ${
        f.sync_state === "added"
          ? "bg-emerald-500/[0.07]"
          : f.sync_state === "removed"
            ? "opacity-55 bg-white/[0.02]"
            : ""
      }`}
      style={{ paddingLeft: 10 + depth * 14 }}
    >
      <div className="flex items-center gap-2 flex-wrap">
        <span
          className={`text-[11px] font-mono ${
            f.deprecated ? "line-through text-ink-faint" : "text-accent/90"
          }`}
        >
          {f.name}
        </span>
        <span className="text-[10px] text-ink-faint font-mono">{f.java_type}</span>
        {f.required && <Badge text="必填" tone="warn" />}
        {f.sync_state === "added" && <Badge text="新增" />}
        {f.sync_state === "removed" && <Badge text="源码已删" tone="danger" />}
        {f.deprecated && <Badge text="已废弃" tone="danger" />}
        {f.constraints.map((c, i) => (
          <Badge key={i} text={c} />
        ))}
      </div>
      {f.doc && (
        <div className="text-[10px] text-ink-secondary mt-0.5 leading-relaxed">{f.doc}</div>
      )}
      {f.enum_values.length > 0 && (
        <div className="text-[10px] text-ink-faint mt-0.5 font-mono flex flex-wrap gap-1.5">
          {f.enum_values.map((e) => (
            <span key={e.code} title={e.doc}>
              {e.code}={e.name}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

function SentView(props: { response: ResponseResult }) {
  const r = props.response;
  return (
    <div className="p-2.5 space-y-2.5">
      <div>
        <div className="text-[10px] text-ink-muted mb-1">最终 URL</div>
        <div className="text-[11px] font-mono text-ink-secondary break-all">
          {r.sent_url}
        </div>
      </div>
      {r.redirects.length > 0 && (
        <div>
          <div className="text-[10px] text-ink-muted mb-1">
            重定向链（{r.redirects.length}）
          </div>
          {r.redirects.map((u, i) => (
            <div key={i} className="text-[10px] font-mono text-ink-faint break-all">
              {i + 1}. {u}
            </div>
          ))}
        </div>
      )}
      <div>
        <div className="text-[10px] text-ink-muted mb-1">发送的请求头</div>
        <PairList pairs={redactRequestHeaders(r.sent_headers)} />
      </div>
      {r.sent_body_preview && (
        <div>
          <div className="text-[10px] text-ink-muted mb-1">发送的正文</div>
          <pre className="text-[10px] font-mono text-ink-secondary whitespace-pre-wrap break-all leading-relaxed">
            {r.sent_body_preview}
          </pre>
        </div>
      )}
    </div>
  );
}

const SENSITIVE_REQUEST_HEADERS = new Set([
  "authorization",
  "proxy-authorization",
  "cookie",
  "x-api-key",
  "x-auth-token",
]);

function redactRequestHeaders(pairs: { name: string; value: string }[]) {
  return pairs.map((pair) =>
    SENSITIVE_REQUEST_HEADERS.has(pair.name.toLowerCase())
      ? { ...pair, value: "********" }
      : pair,
  );
}

function Badge(props: { text: string; tone?: "warn" | "danger" }) {
  const cls =
    props.tone === "warn"
      ? "text-amber-300/90 border-amber-500/30 bg-amber-500/10"
      : props.tone === "danger"
        ? "text-rose-300/90 border-rose-500/30 bg-rose-500/10"
        : "text-[#667085] border-line-soft bg-[#f8f9fc]";
  return (
    <span className={`text-[9px] px-1 py-px rounded border ${cls} whitespace-nowrap`}>
      {props.text}
    </span>
  );
}

function Tab(props: {
  active: boolean;
  label: string;
  count?: number;
  onClick: () => void;
}) {
  return (
    <button
      onClick={props.onClick}
      className={`relative h-full shrink-0 text-[12px] font-semibold transition-colors ${
        props.active
          ? "text-[#0f766e] after:absolute after:bottom-0 after:left-0 after:right-0 after:h-[2px] after:rounded-full after:bg-[#0f766e]"
          : "text-[#667085] hover:text-[#0f766e]"
      }`}
    >
      {props.label}
      {props.count ? (
        <span className="ml-1 rounded-full bg-emerald-50 px-1 text-[10px] text-emerald-600 tabular-nums">{props.count}</span>
      ) : null}
    </button>
  );
}

function formatSize(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / 1024 / 1024).toFixed(2)} MB`;
}

/** 二进制响应的前若干字节 hex 预览 */
function hexPreview(b64: string): string {
  try {
    const bin = atob(b64.slice(0, 4096));
    const bytes = Array.from(bin.slice(0, 512)).map((c) =>
      c.charCodeAt(0).toString(16).padStart(2, "0"),
    );
    const lines: string[] = [];
    for (let i = 0; i < bytes.length; i += 16) {
      lines.push(bytes.slice(i, i + 16).join(" "));
    }
    return lines.join("\n");
  } catch {
    return "无法解码预览";
  }
}
