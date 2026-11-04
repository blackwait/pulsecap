import { useEffect, useMemo, useRef, useState, type KeyboardEvent, memo } from "react";
import { Copy, FileDown, Check } from "lucide-react";
import type { HeaderPair, SessionDetail, WsFrame } from "../types";
import { writeClipboard } from "../lib/clipboard";
import { b64ToBytes, sniffImageMimeFromB64, sniffImageMimeFromBytes } from "../lib/byteSniff";
import { getWsFrames } from "../lib/tauri";
import { CodeTextEditor } from "./workspace/CodeTextEditor";

type ReqPaneTab = "headers" | "body" | "cookies" | "raw";
type ResPaneTab = "headers" | "body" | "timing" | "raw" | "frames";
type BodyView = "json" | "list" | "chat" | "raw" | "hex" | "preview";
type ImageDimensions = { width: number; height: number };

const DETAIL_SPLIT_KEY = "pulsecap.detail.vsplit.topRatio.v1";
const REQUEST_TAB_KEY = "pulsecap.detail.requestTab.v1";
const RESPONSE_TAB_KEY = "pulsecap.detail.responseTab.v1";
const DETAIL_SPLIT_DEFAULT = 0.46;
const DETAIL_SPLIT_MIN = 0.22;
const DETAIL_SPLIT_MAX = 0.78;

function statusClass(status?: number | null) {
  if (!status) return "text-ink-faint";
  return `status-${Math.floor(status / 100)}`;
}

function formatBytes(n: number) {
  if (!n) return "—";
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(2)} KB`;
  return `${(n / 1024 / 1024).toFixed(2)} MB`;
}

function clampRatio(value: number) {
  return Math.min(DETAIL_SPLIT_MAX, Math.max(DETAIL_SPLIT_MIN, value));
}

function loadPaneTab<T extends string>(key: string, allowed: readonly T[], fallback: T): T {
  try {
    const saved = localStorage.getItem(key) as T | null;
    return saved && allowed.includes(saved) ? saved : fallback;
  } catch {
    return fallback;
  }
}

function savePaneTab(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* localStorage unavailable */
  }
}

export const SessionDetailView = memo(function SessionDetailView(props: {
  detail: SessionDetail | null;
  loading?: boolean;
  error?: string | null;
  onCopyCurl: () => void;
  onExportOne: () => void;
}) {
  const d = props.detail;
  const [reqTab, setReqTab] = useState<ReqPaneTab>(() =>
    loadPaneTab(REQUEST_TAB_KEY, ["headers", "body", "cookies", "raw"] as const, "headers"),
  );
  const [resTab, setResTab] = useState<ResPaneTab>(() =>
    loadPaneTab(RESPONSE_TAB_KEY, ["headers", "body", "timing", "raw", "frames"] as const, "body"),
  );
  const splitRef = useRef<HTMLDivElement>(null);
  const dragging = useRef(false);
  const [topRatio, setTopRatio] = useState(() => {
    const saved = Number(localStorage.getItem(DETAIL_SPLIT_KEY) || 0);
    return saved > 0 ? clampRatio(saved) : DETAIL_SPLIT_DEFAULT;
  });

  const cookieHeaders = useMemo(() => {
    if (!d) return [] as HeaderPair[];
    return (d.req_headers || []).filter((h) => h.name.toLowerCase() === "cookie");
  }, [d]);

  useEffect(() => {
    const onMove = (event: MouseEvent) => {
      if (!dragging.current || !splitRef.current) return;
      const rect = splitRef.current.getBoundingClientRect();
      if (rect.height <= 0) return;
      const next = clampRatio((event.clientY - rect.top) / rect.height);
      setTopRatio(next);
    };
    const onUp = () => {
      if (!dragging.current) return;
      dragging.current = false;
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      setTopRatio((value) => {
        localStorage.setItem(DETAIL_SPLIT_KEY, String(value));
        return value;
      });
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, []);

  if (!d) {
    return (
      <div className="flex-1 min-h-0 pc-empty bg-surface-0" aria-live="polite">
        <div className="text-sm text-ink-muted">
          {props.error ? "读取失败" : props.loading ? "正在读取" : "检查器"}
        </div>
        <div className={`max-w-full break-words px-4 text-center text-sm ${props.error ? "text-rose-500" : "text-ink-faint"}`}>
          {props.error ?? (props.loading ? "正在读取会话详情…" : "选择一条请求查看详情")}
        </div>
        {!props.error && !props.loading ? (
          <div className="text-2xs text-ink-dim">上方请求 · 下方响应 · 中间拖动调整</div>
        ) : null}
      </div>
    );
  }

  // 非 WebSocket 会话不展示帧 tab；持久化选中态停留在 frames 时回退到响应体
  const resTabSafe: ResPaneTab = resTab === "frames" && !d.is_websocket ? "body" : resTab;

  const requestRaw =
    `${d.method} ${d.path || "/"} ${d.protocol || "HTTP/1.1"}\n` +
    (d.req_headers || []).map((h) => `${h.name}: ${h.value}`).join("\n") +
    (d.req_body_text ? `\n\n${d.req_body_text}` : "");

  const responseRaw =
    `${d.protocol || "HTTP/1.1"} ${d.status ?? ""}\n` +
    (d.res_headers || []).map((h) => `${h.name}: ${h.value}`).join("\n") +
    (() => {
      const ct = pickContentType(d.res_headers);
      if (looksBinary(ct, d.res_body_text)) {
        return `\n\n[二进制响应体 · ${ct || "unknown"} · ${formatBytes(d.res_size)}，请切换到响应体预览]`;
      }
      if (!d.res_body_text) return "";
      const body = tryPretty(d.res_body_text) || d.res_body_text;
      return `\n\n${body.length > RAW_MAX_CHARS ? body.slice(0, RAW_MAX_CHARS) + "\n… 已截断" : body}`;
    })();

  return (
    <div className="flex-1 min-h-0 flex flex-col bg-surface-0">
      <div className="pc-detail-overview">
        <div className="pc-detail-primary">
          <span
            className={`pc-detail-method method-${d.method.toUpperCase()}`}
          >
            {d.method}
          </span>
          <div className="pc-detail-url" title={d.url}>
            {d.url}
          </div>
          <div className="shrink-0 flex items-center gap-1.5">
            <button onClick={props.onCopyCurl} className="pc-btn-ghost h-6 px-1.5" title="复制 cURL">
              <Copy size={12} />
            </button>
            <button onClick={props.onExportOne} className="pc-btn-ghost h-6 px-1.5" title="导出本条 HAR">
              <FileDown size={12} />
            </button>
          </div>
        </div>
        <div className="pc-detail-summary">
          <div className="pc-detail-metric">
            <span className="pc-detail-metric-label">状态</span>
            <span className={`pc-detail-metric-value ${statusClass(d.status)}`}>
              {d.status ?? "—"}
            </span>
          </div>
          <div className="pc-detail-metric">
            <span className="pc-detail-metric-label">耗时</span>
            <span className="pc-detail-metric-value">{d.timings.total_ms ?? "—"} ms</span>
          </div>
          <div className="pc-detail-metric">
            <span className="pc-detail-metric-label">响应大小</span>
            <span className="pc-detail-metric-value">{formatBytes(d.res_size)}</span>
          </div>
          <div className="pc-detail-metric">
            <span className="pc-detail-metric-label">请求大小</span>
            <span className="pc-detail-metric-value">{formatBytes(d.req_size)}</span>
          </div>
          <div className="pc-detail-metric">
            <span className="pc-detail-metric-label">服务器 IP</span>
            <span className="pc-detail-metric-value truncate" title={d.remote_ip || ""}>
              {d.remote_ip || "—"}
            </span>
          </div>
          {d.error ? (
            <div className="pc-detail-metric pc-detail-metric-error" title={d.error}>
              <span className="pc-detail-metric-label">错误</span>
              <span className="pc-detail-metric-value truncate">{d.error}</span>
            </div>
          ) : null}
        </div>
      </div>

      <div ref={splitRef} className="pc-detail-vsplit flex-1 min-h-0">
        {/* 上方：请求 */}
        <section className="pc-detail-pane" style={{ flexGrow: topRatio, flexShrink: 1, flexBasis: 0 }}>
          <div className="pc-detail-pane-head">
            <div className="pc-insp-tabs !mx-0 !border-0 !h-auto min-w-0 flex-1 overflow-x-auto">
              {(
                [
                  ["headers", `请求头（${d.req_headers?.length ?? 0}）`],
                  ["body", "请求体"],
                  [
                    "cookies",
                    `Cookies（${cookieHeaders.length}）`,
                  ],
                  ["raw", "原始"],
                ] as const
              ).map(([key, label]) => (
                <button
                  key={key}
                  onClick={() => {
                    setReqTab(key);
                    savePaneTab(REQUEST_TAB_KEY, key);
                  }}
                  className={`pc-tab ${reqTab === key ? "pc-tab-active" : ""}`}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
          <div className={`pc-detail-pane-body ${reqTab === "body" || reqTab === "raw" ? "is-fill" : ""}`}>
            {reqTab === "headers" ? <HeaderTable headers={d.req_headers || []} /> : null}
            {reqTab === "cookies" ? (
              cookieHeaders.length ? (
                <HeaderTable headers={cookieHeaders} />
              ) : (
                <div className="text-ink-faint py-8 text-center">无 Cookie</div>
              )
            ) : null}
            {reqTab === "body" ? (
              <BodyBlock
                key={`req-body-${d.id}`}
                text={d.req_body_text}
                truncated={d.req_body_truncated}
                empty=""
                b64={d.req_body_b64}
                contentType={pickContentType(d.req_headers)}
                size={d.req_size}
              />
            ) : null}
            {reqTab === "raw" ? <CodePane text={requestRaw} /> : null}
          </div>
        </section>

        <div
          role="separator"
          aria-orientation="horizontal"
          aria-label="拖拽调整上下分栏"
          title="拖拽调整上下区域大小"
          className="pc-detail-vsplit-handle"
          onMouseDown={(event) => {
            event.preventDefault();
            dragging.current = true;
            document.body.style.cursor = "row-resize";
            document.body.style.userSelect = "none";
          }}
        />

        {/* 下方：响应 */}
        <section className="pc-detail-pane" style={{ flexGrow: 1 - topRatio, flexShrink: 1, flexBasis: 0 }}>
          <div className="pc-detail-pane-head">
            <div className="pc-insp-tabs !mx-0 !border-0 !h-auto min-w-0 flex-1 overflow-x-auto">
              {(
                [
                  ["headers", `响应头（${d.res_headers?.length ?? 0}）`],
                  ["body", "响应体"],
                  ["timing", "时序"],
                  ["raw", "原始"],
                  ...(d.is_websocket ? [["frames", "WS 帧"] as const] : []),
                ] as const
              ).map(([key, label]) => (
                <button
                  key={key}
                  onClick={() => {
                    setResTab(key);
                    savePaneTab(RESPONSE_TAB_KEY, key);
                  }}
                  className={`pc-tab ${resTabSafe === key ? "pc-tab-active" : ""}`}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
          <div
            className={`pc-detail-pane-body ${
              resTabSafe === "body" || resTabSafe === "raw" || resTabSafe === "frames" ? "is-fill" : ""
            }`}
          >
            {resTabSafe === "headers" ? <HeaderTable headers={d.res_headers || []} /> : null}
            {resTabSafe === "frames" && d.is_websocket ? (
              <WsFrameList sessionId={d.id} />
            ) : null}
            {resTabSafe === "body" ? (
              <BodyBlock
                key={`res-body-${d.id}`}
                text={d.res_body_text}
                truncated={d.res_body_truncated}
                empty="无响应体"
                b64={d.res_body_b64}
                contentType={pickContentType(d.res_headers)}
                size={d.res_size}
                urlHint={d.url || d.path}
              />
            ) : null}
            {resTabSafe === "timing" ? (
              <div className="space-y-2 p-0.5">
                <TimingBar timings={d.timings} />
                <div className="space-y-1">
                  <KV k="DNS" v={ms(d.timings.dns_ms)} mono />
                  <KV k="Connect" v={ms(d.timings.connect_ms)} mono />
                  <KV k="TLS" v={ms(d.timings.tls_ms)} mono />
                  <KV k="TTFB" v={ms(d.timings.ttfb_ms)} mono />
                  <KV k="Download" v={ms(d.timings.download_ms)} mono />
                  <KV k="Total" v={ms(d.timings.total_ms)} mono />
                </div>
                <div className="pc-kv-groups pt-1">
                  <section className="pc-kv-group">
                    <div className="pc-kv-group-title">摘要</div>
                    <KV k="协议" v={d.protocol || "—"} mono />
                    <KV k="主机" v={d.host} mono />
                    <KV k="路径" v={d.path || "/"} mono />
                    <KV k="进程" v={d.process_name || "—"} />
                    <KV k="来源" v={d.source} />
                    {d.error ? <KV k="错误" v={d.error} /> : null}
                  </section>
                </div>
              </div>
            ) : null}
            {resTabSafe === "raw" ? <CodePane text={responseRaw} /> : null}
          </div>
        </section>
      </div>
    </div>
  );
});

function ms(v?: number | null) {
  if (v == null) return "—";
  return `${Math.round(v)} ms`;
}

function KV(props: { k: string; v: string; mono?: boolean }) {
  return (
    <div className="grid grid-cols-[88px_1fr] gap-2 py-1 border-b border-line-soft/70">
      <div className="text-ink-faint text-2xs pt-0.5">{props.k}</div>
      <div
        className={`text-ink-primary break-all leading-relaxed ${
          props.mono ? "font-mono text-[12px]" : ""
        }`}
      >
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
    <div className="rounded border border-line-soft overflow-hidden">
      <div className="grid grid-cols-[minmax(120px,0.35fr)_1fr] bg-surface-1 text-2xs text-ink-faint">
        <div className="px-2 py-1.5 border-b border-line-soft">Name</div>
        <div className="px-2 py-1.5 border-b border-line-soft">Value</div>
      </div>
      {props.headers.map((h, i) => (
        <div
          key={`${h.name}-${i}`}
          className="grid grid-cols-[minmax(120px,0.35fr)_1fr] border-b border-line-soft/70 last:border-0 hover:bg-white/[0.03]"
        >
          <div className="px-2 py-1.5 font-mono text-[11.5px] text-[#16120d] break-all">{h.name}</div>
          <div className="px-2 py-1.5 font-mono text-[11.5px] text-ink-secondary break-all">
            {h.value}
          </div>
        </div>
      ))}
    </div>
  );
}

const PRETTY_MAX_CHARS = 300_000;

function tryPretty(text?: string | null) {
  if (!text) return null;
  if (text.length > PRETTY_MAX_CHARS) return null;
  const t = text.replace(/^\uFEFF/, "").trim();
  if (!t) return null;
  // 快速否决：避免对大段 HTML/二进制文本走 JSON.parse
  const head = t[0];
  if (head !== "{" && head !== "[" && head !== '"' && head !== "t" && head !== "f" && head !== "n" && head !== "-" && (head < "0" || head > "9")) {
    return null;
  }
  try {
    return JSON.stringify(JSON.parse(t), null, 2);
  } catch {
    return null;
  }
}

function isJsonLike(text?: string | null) {
  if (!text) return false;
  if (text.length > PRETTY_MAX_CHARS) return false;
  const t = text.replace(/^\uFEFF/, "").trim();
  if (!t) return false;
  const head = t[0];
  if (head !== "{" && head !== "[") return false;
  return !!tryPretty(text);
}

// 大体积正文渲染上限，避免把整段二进制/超大文本塞进单个 <pre> 造成卡顿
const RAW_MAX_CHARS = 120_000;
const HEX_MAX_BYTES = 64 * 1024;

/** 从 headers 取出规范化的 content-type（去掉参数、转小写） */
function pickContentType(headers?: HeaderPair[] | null): string {
  const h = (headers || []).find((x) => x.name.toLowerCase() === "content-type");
  return (h?.value || "").split(";")[0].trim().toLowerCase();
}

/** 判定正文是否为二进制：优先看 content-type，其次用不可见字节比例兜底 */
function looksBinary(ct: string, text?: string | null): boolean {
  if (ct) {
    if (/^(image|audio|video|font)\//.test(ct)) return true;
    if (
      /^application\/(octet-stream|pdf|zip|gzip|x-gzip|x-tar|x-7z|x-rar|x-protobuf|protobuf|wasm|x-msgpack|java-archive|vnd\.)/.test(
        ct,
      )
    )
      return true;
    if (/^text\//.test(ct)) return false;
    if (/(json|xml|javascript|ecmascript|x-www-form-urlencoded|graphql|csv|yaml)/.test(ct))
      return false;
  }
  if (text) {
    const n = Math.min(text.length, 4096);
    let bad = 0;
    for (let i = 0; i < n; i++) {
      const c = text.charCodeAt(i);
      // U+FFFD 替换符 或 控制字符（保留 \t \n \r）
      if (c === 0xfffd || c === 0 || c < 9 || (c > 13 && c < 32)) bad++;
    }
    if (n > 0 && bad / n > 0.06) return true;
  }
  return false;
}

function toHexDump(bytes?: number[] | null, text?: string | null) {
  let arr: number[] = [];
  if (bytes && bytes.length) arr = bytes;
  else if (text) {
    const enc = new TextEncoder().encode(text);
    arr = Array.from(enc);
  }
  if (!arr.length) return "";
  const total = arr.length;
  const view = total > HEX_MAX_BYTES ? arr.slice(0, HEX_MAX_BYTES) : arr;
  const lines: string[] = [];
  for (let i = 0; i < view.length; i += 16) {
    const slice = view.slice(i, i + 16);
    const hex = slice
      .map((b) => b.toString(16).padStart(2, "0"))
      .join(" ")
      .padEnd(16 * 3 - 1, " ");
    const ascii = slice.map((b) => (b >= 32 && b < 127 ? String.fromCharCode(b) : ".")).join("");
    lines.push(`${i.toString(16).padStart(8, "0")}  ${hex}  |${ascii}|`);
  }
  if (total > HEX_MAX_BYTES) {
    lines.push(`… 已截断，仅显示前 ${HEX_MAX_BYTES / 1024} KB（共 ${total} 字节）`);
  }
  return lines.join("\n");
}

async function copyToClipboard(text: string) {
  await writeClipboard(text);
}

function CopyBtn(props: { text: string }) {
  const [ok, setOk] = useState(false);
  return (
    <button
      className="pc-btn-ghost h-6 px-1.5"
      title="复制"
      disabled={!props.text}
      onClick={async () => {
        try {
          await copyToClipboard(props.text);
          setOk(true);
          setTimeout(() => setOk(false), 1200);
        } catch {
          /* ignore */
        }
      }}
    >
      {ok ? <Check size={12} className="text-run" /> : <Copy size={12} />}
      <span className="text-2xs">{ok ? "已复制" : "复制"}</span>
    </button>
  );
}

function CodePane(props: { title?: string; text: string; json?: boolean }) {
  const pretty = props.json ? tryPretty(props.text) || props.text : props.text;
  const useJson = props.json && isJsonLike(pretty);
  return (
    <div className="space-y-1 min-h-0">
      {props.title ? (
        <div className="flex items-center gap-2">
          <div className="text-2xs text-ink-faint">{props.title}</div>
          <div className="ml-auto">
            <CopyBtn text={pretty} />
          </div>
        </div>
      ) : null}
      <EditableCode text={pretty} json={useJson} />
    </div>
  );
}

/**
 * 可点选/复制的代码区。
 * JSON 统一由 CodeMirror 管理选区，避免全选后方向键把选区扩展到页面其他区域。
 * 非 JSON 文本使用 textarea，选区同样被控件自身限制。
 */
function EditableCode(props: { text: string; json?: boolean }) {
  const areaRef = useRef<HTMLTextAreaElement>(null);
  const [focused, setFocused] = useState(false);

  const onKeyDownArea = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    const meta = e.metaKey || e.ctrlKey;
    if (meta && (e.key === "a" || e.key === "A")) {
      e.preventDefault();
      areaRef.current?.select();
    }
  };

  return (
    <div className={`pc-code-box flex-1 min-h-0 ${focused ? "pc-code-box-focus" : ""}`}>
      {props.json ? (
        <CodeTextEditor
          value={props.text}
          onChange={() => {
            /* readOnly */
          }}
          language="json"
          ariaLabel="JSON 响应体"
          readOnly
        />
      ) : (
        <textarea
          ref={areaRef}
          className="pc-code-pre pc-code-textarea"
          spellCheck={false}
          readOnly
          value={props.text}
          onFocus={() => setFocused(true)}
          onBlur={() => setFocused(false)}
          onKeyDown={onKeyDownArea}
          onChange={() => {
            /* readOnly：避免受控告警 */
          }}
        />
      )}
    </div>
  );
}



function readImageDimensions(bytes: Uint8Array): ImageDimensions | null {
  const mime = sniffImageMimeFromBytes(bytes);
  if (mime === "image/png" && bytes.length >= 24) {
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    return { width: view.getUint32(16), height: view.getUint32(20) };
  }
  if (mime === "image/gif" && bytes.length >= 10) {
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    return { width: view.getUint16(6, true), height: view.getUint16(8, true) };
  }
  return null;
}

function normalizeImageMime(ct: string, sniffed: string | null): string {
  if (sniffed) return sniffed;
  const t = (ct || "").split(";")[0].trim().toLowerCase();
  if (t === "image/jpg") return "image/jpeg";
  if (t.startsWith("image/") && t !== "image/*") return t;
  return "application/octet-stream";
}

interface SseEvent {
  index: number;
  event: string;
  id: string;
  retry: string;
  data: string;
  comments: string[];
}

interface ChatMessage {
  role: "user" | "assistant" | "system" | "event";
  content: string;
  extracted: boolean;
}

function parseSseEvents(text?: string | null): SseEvent[] {
  if (!text) return [];
  const normalized = text.replace(/^\uFEFF/, "").replace(/\r\n?/g, "\n");
  const frames = normalized.split(/\n{2,}/);
  const events: SseEvent[] = [];

  for (const frame of frames) {
    if (!frame.trim()) continue;
    const data: string[] = [];
    const comments: string[] = [];
    let event = "message";
    let id = "";
    let retry = "";
    let recognized = false;

    for (const line of frame.split("\n")) {
      if (line.startsWith(":")) {
        comments.push(line.slice(1).trimStart());
        recognized = true;
        continue;
      }
      const colon = line.indexOf(":");
      const field = colon >= 0 ? line.slice(0, colon) : line;
      let value = colon >= 0 ? line.slice(colon + 1) : "";
      if (value.startsWith(" ")) value = value.slice(1);
      if (field === "data") {
        data.push(value);
        recognized = true;
      } else if (field === "event") {
        event = value || "message";
        recognized = true;
      } else if (field === "id") {
        id = value;
        recognized = true;
      } else if (field === "retry") {
        retry = value;
        recognized = true;
      }
    }

    if (!recognized) {
      data.push(frame);
    }
    events.push({
      index: events.length + 1,
      event,
      id,
      retry,
      data: data.join("\n"),
      comments,
    });
  }
  return events;
}

function firstString(...values: unknown[]): string {
  for (const value of values) {
    if (typeof value === "string" && value) return value;
  }
  return "";
}

function toChatMessage(event: SseEvent): ChatMessage {
  const fallback = tryPretty(event.data) || event.data || event.comments.join("\n") || event.event;
  try {
    const payload = JSON.parse(event.data) as Record<string, any>;
    const choice = Array.isArray(payload.choices) ? payload.choices[0] : undefined;
    const message = payload.message && typeof payload.message === "object" ? payload.message : undefined;
    const delta = payload.delta && typeof payload.delta === "object"
      ? payload.delta
      : choice?.delta && typeof choice.delta === "object"
        ? choice.delta
        : undefined;
    const rawRole = firstString(payload.role, message?.role, delta?.role, choice?.message?.role).toLowerCase();
    const role: ChatMessage["role"] =
      rawRole === "user" || rawRole === "assistant" || rawRole === "system"
        ? rawRole
        : "event";
    const content = firstString(
      payload.content,
      payload.text,
      payload.answer,
      message?.content,
      message?.text,
      delta?.content,
      delta?.text,
      choice?.text,
      choice?.message?.content,
    );
    return { role, content: content || fallback, extracted: !!content };
  } catch {
    return { role: "event", content: fallback, extracted: false };
  }
}

function SseList(props: { events: SseEvent[] }) {
  return (
    <div className="pc-sse-list">
      {props.events.map((event) => {
        const content = tryPretty(event.data) || event.data || event.comments.join("\n");
        return (
          <div key={event.index} className="pc-sse-list-row">
            <div className="pc-sse-list-index">{event.index}</div>
            <div className="pc-sse-list-content">
              <div className="pc-sse-event-meta">
                <span>{event.event}</span>
                {event.id ? <span>id: {event.id}</span> : null}
                {event.retry ? <span>retry: {event.retry}</span> : null}
              </div>
              <pre>{content || "(空事件)"}</pre>
            </div>
          </div>
        );
      })}
    </div>
  );
}

function SseChat(props: { events: SseEvent[] }) {
  return (
    <div className="pc-sse-chat">
      {props.events.map((event) => {
        const message = toChatMessage(event);
        const isUser = message.role === "user";
        const avatar = isUser ? "我" : message.role === "assistant" ? "AI" : message.role === "system" ? "系" : "事";
        return (
          <div key={event.index} className={`pc-sse-chat-row ${isUser ? "is-user" : ""}`}>
            <div className="pc-sse-chat-avatar">{avatar}</div>
            <div className="pc-sse-chat-main">
              <div className="pc-sse-event-meta">
                <span>{message.role === "event" ? event.event : message.role}</span>
                <span>#{event.index}</span>
              </div>
              <div className="pc-sse-chat-bubble">{message.content || "(空事件)"}</div>
            </div>
          </div>
        );
      })}
    </div>
  );
}

function ssePreview(events: SseEvent[]): string {
  const messages = events.map(toChatMessage);
  const extracted = messages.filter((message) => message.extracted).map((message) => message.content);
  if (extracted.length) return extracted.join("");
  return events
    .map((event) => tryPretty(event.data) || event.data || event.comments.join("\n"))
    .filter(Boolean)
    .join("\n\n");
}

function BodyBlock(props: {
  text?: string | null;
  truncated?: boolean;
  empty: string;
  b64?: string | null;
  contentType?: string;
  size?: number;
  /** 用于路径后缀兜底识别图片 */
  urlHint?: string;
}) {
  const ctRaw = props.contentType || "";
  const headerLooksImage =
    /^image\//.test((ctRaw || "").split(";")[0].trim().toLowerCase()) ||
    (ctRaw || "").split(";")[0].trim().toLowerCase() === "image/jpg";
  const pathLooksImage = /\.(png|jpe?g|gif|webp|bmp|svg|ico|img|avif|jfif)(\?|#|$)/i.test(props.urlHint || "");
  const sniffed = useMemo(() => sniffImageMimeFromB64(props.b64), [props.b64]);
  const ct = ctRaw || sniffed || "";
  const isSse = ct === "text/event-stream";
  const sseEvents = useMemo(() => parseSseEvents(props.text), [props.text]);
  const canJson = !sniffed && !headerLooksImage && isJsonLike(props.text);
  const hasBin = !!props.b64;
  // 文本里也可能塞了 dataURL / 极少数代理把图片当 latin1 塞进 text
  const textLooksImage = useMemo(() => {
    const t = (props.text || "").trim();
    if (!t) return null as string | null;
    if (/^data:image\//i.test(t)) return t;
    // lossy 二进制误进 text 时，尝试从 charCode 识别
    if (t.length >= 3) {
      const b0 = t.charCodeAt(0) & 0xff;
      const b1 = t.charCodeAt(1) & 0xff;
      const b2 = t.charCodeAt(2) & 0xff;
      if (b0 === 0xff && b1 === 0xd8 && b2 === 0xff) return "binary-in-text";
      if (b0 === 0x89 && b1 === 0x50 && b2 === 0x4e) return "binary-in-text";
    }
    return null;
  }, [props.text]);

  const binary = useMemo(
    () => !canJson && (looksBinary(ct, props.text) || hasBin || !!textLooksImage),
    [canJson, ct, props.text, hasBin, textLooksImage],
  );
  // Content-Type 为 image/*，或 base64 文件头能识别为图片，或 text 里是 dataURL
  // Header 已声明图片时，即使文件头无法识别也交给浏览器解码并展示明确错误。
  const isImage =
    headerLooksImage ||
    pathLooksImage ||
    !!sniffed ||
    (!!textLooksImage &&
      (textLooksImage.startsWith("data:image") || textLooksImage === "binary-in-text"));
  const defaultView: BodyView = isSse
    ? "list"
    : canJson
      ? "json"
      : isImage
        ? "preview"
        : binary
          ? "hex"
          : "raw";
  const [view, setView] = useState<BodyView>(defaultView);
  useEffect(() => {
    setView(defaultView);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [props.text, props.b64, ct, defaultView]);

  const [imgUrl, setImgUrl] = useState("");
  const [imgError, setImgError] = useState<string | null>(null);
  const [imgMeta, setImgMeta] = useState("");
  const [imgDimensions, setImgDimensions] = useState<ImageDimensions | null>(null);
  const [imgLightbox, setImgLightbox] = useState(false);
  const isTinyImage =
    !!imgDimensions && imgDimensions.width <= 2 && imgDimensions.height <= 2;

  useEffect(() => {
    if (!imgLightbox) return;
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape") setImgLightbox(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [imgLightbox]);

  // 后端已经完成 Content-Encoding 解码，这里只用完整抓包字节创建 Blob。
  useEffect(() => {
    let cancelled = false;
    let blobUrl: string | null = null;
    setImgLightbox(false);
    setImgUrl("");
    setImgError(null);
    setImgMeta("");
    setImgDimensions(null);

    function build() {
      if (!isImage) return;

      const rawText = (props.text || "").trim();
      if (rawText.startsWith("data:image/")) {
        if (!cancelled) {
          setImgUrl(rawText);
          setImgMeta("source=data-url");
        }
        return;
      }

      const rawB64 = props.b64?.replace(/\s+/g, "") || "";
      if (!rawB64 && textLooksImage !== "binary-in-text") {
        if (!cancelled) {
          setImgError("未捕获到可预览的图片字节（请重新抓取该请求）");
          setImgMeta(`b64Len=0 textLen=${(props.text || "").length}`);
        }
        return;
      }

      let bytes = rawB64 ? b64ToBytes(rawB64) : null;
      if (!bytes && textLooksImage === "binary-in-text" && props.text) {
        const src = props.text;
        bytes = new Uint8Array(src.length);
        for (let i = 0; i < src.length; i++) bytes[i] = src.charCodeAt(i) & 0xff;
      }

      if (!bytes) {
        if (!cancelled) setImgError("图片 base64 解码失败");
        return;
      }

      const mime = normalizeImageMime(ctRaw, sniffImageMimeFromBytes(bytes));
      setImgDimensions(readImageDimensions(bytes));
      const copy = new Uint8Array(bytes.byteLength);
      copy.set(bytes);
      blobUrl = URL.createObjectURL(new Blob([copy], { type: mime }));
      if (cancelled) return;
      setImgUrl(blobUrl);
      setImgMeta(`source=full-body mime=${mime} bytes=${bytes.length}`);
    }

    build();
    return () => {
      cancelled = true;
      if (blobUrl) URL.revokeObjectURL(blobUrl);
    };
  }, [isImage, props.b64, props.text, ctRaw, headerLooksImage, pathLooksImage, textLooksImage, sniffed]);


  // Hex 需要字节：仅在切到 hex 时才解码 base64，且只解前若干 KB
  const hexBytes = useMemo<number[] | null>(() => {
    if (view !== "hex" || !props.b64) return null;
    try {
      const need = Math.ceil(HEX_MAX_BYTES / 3) * 4;
      let slice = props.b64.length > need ? props.b64.slice(0, need) : props.b64;
      slice = slice.slice(0, slice.length - (slice.length % 4));
      const bin = atob(slice);
      const arr = new Array<number>(bin.length);
      for (let i = 0; i < bin.length; i++) arr[i] = bin.charCodeAt(i);
      return arr;
    } catch {
      return null;
    }
  }, [view, props.b64]);

  // 文本类视图按需计算并限长，避免超大正文一次性进 DOM
  const current = useMemo(() => {
    if (view === "json") return tryPretty(props.text) || props.text || "";
    if (view === "preview" && isSse) return ssePreview(sseEvents);
    if (view === "list" || view === "chat") return props.text || "";
    if (view === "hex") return toHexDump(hexBytes, props.text);
    if (view === "raw") {
      const raw = props.text || "";
      if (!raw && hasBin) return "[二进制内容，请切换 预览 / Hex 查看]";
      return raw.length > RAW_MAX_CHARS ? raw.slice(0, RAW_MAX_CHARS) : raw;
    }
    return "";
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view, props.text, hexBytes, hasBin, isSse, sseEvents]);

  if (!props.text && !hasBin) {
    if (!props.empty) return <div className="flex-1 min-h-0" />;
    return (
      <div className="text-ink-faint py-8 text-center px-4 space-y-2">
        <div>{headerLooksImage ? "Content-Type 是图片，但响应体为空" : props.empty}</div>
        <div className="text-2xs text-ink-dim font-mono">ct={ct || "—"} · size={props.size ?? 0}</div>
      </div>
    );
  }

  const views: BodyView[] = isSse
    ? ["list", "chat", "preview", "raw", "hex"]
    : isImage
      ? ["preview", "hex", "raw"]
      : canJson
        ? ["json", "raw", "hex"]
        : binary
          ? ["hex", "raw"]
          : ["raw", "hex"];

  const rawTooLong = view === "raw" && (props.text?.length || 0) > RAW_MAX_CHARS;
  const hexTruncated =
    view === "hex" && !!props.b64 && (props.b64.length * 3) / 4 > HEX_MAX_BYTES;
  const label: Record<BodyView, string> = {
    json: "JSON",
    list: "List",
    chat: "Chat",
    raw: "Raw",
    hex: "Hex",
    preview: isSse ? "Preview" : "预览",
  };

  return (
    <div className="space-y-2 min-h-0 flex-1 h-full flex flex-col overflow-hidden">
      {props.truncated ? (
        <div className="pc-chip text-amber-200 border-amber-500/30 bg-amber-500/10 shrink-0">
          内容已截断（超过 body 限额）
        </div>
      ) : null}

      <div className="pc-body-view-toolbar shrink-0">
        <div className="pc-body-view-tabs">
          {views.map((v) => (
            <button
              key={v}
              className={`pc-proto-chip ${view === v ? "pc-proto-chip-active" : ""}`}
              onClick={() => setView(v)}
            >
              {label[v]}
            </button>
          ))}
        </div>
        <span className="pc-body-view-meta text-2xs text-ink-dim tabular-nums">
          {ct || "—"}
          {props.size ? ` · ${formatBytes(props.size)}` : ""}
        </span>
        {view !== "preview" || isSse ? (
          <div className="pc-body-view-copy">
            <CopyBtn text={current} />
          </div>
        ) : null}
      </div>

      {binary && view === "raw" ? (
        <div className="pc-chip text-amber-200 border-amber-500/30 bg-amber-500/10 shrink-0">
          二进制内容，Raw 仅供参考；建议用{isImage ? "预览" : "Hex"}
          {rawTooLong ? `（已截断至前 ${RAW_MAX_CHARS / 1000}K 字符）` : ""}
        </div>
      ) : rawTooLong ? (
        <div className="pc-chip text-amber-200 border-amber-500/30 bg-amber-500/10 shrink-0">
          正文较大，仅显示前 {RAW_MAX_CHARS / 1000}K 字符
        </div>
      ) : hexTruncated ? (
        <div className="pc-chip text-amber-200 border-amber-500/30 bg-amber-500/10 shrink-0">
          Hex 仅显示前 {HEX_MAX_BYTES / 1024} KB
        </div>
      ) : null}

      <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
        {isSse && view === "list" ? (
          <SseList events={sseEvents} />
        ) : isSse && view === "chat" ? (
          <SseChat events={sseEvents} />
        ) : isSse && view === "preview" ? (
          <EditableCode text={current} />
        ) : view === "preview" ? (
          <div className="pc-img-preview-panel">
            {isImage && imgUrl && isTinyImage ? (
              <div className="pc-img-thumb pc-img-tiny" role="status">
                <span className="pc-img-tiny-pixel" aria-hidden="true" />
                <span className="pc-img-tiny-size">
                  {imgDimensions.width} × {imgDimensions.height} px
                </span>
                <span className="pc-img-tiny-desc">单像素图片，常见于访问统计或埋点请求</span>
              </div>
            ) : isImage && imgUrl ? (
              <button
                type="button"
                className="pc-img-thumb"
                title="点击放大查看"
                onClick={() => setImgLightbox(true)}
              >
                <img
                  key={imgUrl.slice(0, 64)}
                  src={imgUrl}
                  alt="response preview"
                  draggable={false}
                  className="pc-img-thumb-el"
                  onLoad={(event) => {
                    const dimensions = {
                      width: event.currentTarget.naturalWidth,
                      height: event.currentTarget.naturalHeight,
                    };
                    setImgDimensions(dimensions);
                    if (dimensions.width <= 2 && dimensions.height <= 2) {
                      setImgLightbox(false);
                    }
                  }}
                  onError={() => {
                    setImgError("图片数据无法解码（可能仍是压缩流或已截断），请重新抓包");
                    setImgUrl("");
                    setImgDimensions(null);
                  }}
                />
                <span className="pc-img-thumb-hint">点击放大</span>
              </button>
            ) : (
              <div className="text-ink-faint py-10 text-center px-4 space-y-2">
                <div>
                  {imgError ||
                    (hasBin
                      ? "已捕获二进制内容，但无法识别为可预览图片"
                      : headerLooksImage || pathLooksImage
                        ? "Content-Type/路径像图片，但未捕获到响应体字节（请重新抓取）"
                        : "无法预览")}
                </div>
              </div>
            )}
            <div className="pc-img-preview-meta font-mono">
              ct={ct || "—"} · b64={hasBin ? `${Math.round(((props.b64 || "").length * 3) / 4)}B` : "无"} ·
              sniff={sniffed || "—"} · size={props.size ?? 0}
              {imgDimensions ? ` · dimensions=${imgDimensions.width}x${imgDimensions.height}` : ""}
              {imgMeta ? ` · ${imgMeta}` : ""}
              {imgUrl ? " · url=ok" : " · url=empty"}
            </div>
            <div className="flex items-center gap-2 flex-wrap">
              {isImage && imgUrl && !isTinyImage ? (
                <button
                  type="button"
                  className="pc-btn-ghost h-7 px-2 text-2xs"
                  onClick={() => setImgLightbox(true)}
                >
                  放大查看
                </button>
              ) : null}
              {hasBin ? (
                <button
                  type="button"
                  className="pc-btn-ghost h-7 px-2 text-2xs"
                  onClick={() => {
                    try {
                      const bytes = b64ToBytes(props.b64 || "");
                      if (!bytes) return;
                      const mime = sniffed || normalizeImageMime(ctRaw, sniffed);
                      const copy = new Uint8Array(bytes.byteLength);
                      copy.set(bytes);
                      const a = document.createElement("a");
                      const objectUrl = URL.createObjectURL(new Blob([copy], { type: mime || "application/octet-stream" }));
                      a.href = objectUrl;
                      a.download = `pulsecap-body.${(mime || "bin").split("/")[1] || "bin"}`;
                      a.click();
                      // 浏览器空闲后再吊销，避免慢速磁盘/大文件场景下载尚未开始即被吊销
                      if (typeof requestIdleCallback === "function") {
                        requestIdleCallback(() => URL.revokeObjectURL(objectUrl), { timeout: 5000 });
                      } else {
                        setTimeout(() => URL.revokeObjectURL(objectUrl), 5000);
                      }
                    } catch {
                      /* ignore */
                    }
                  }}
                >
                  下载响应体
                </button>
              ) : null}
            </div>

            {imgLightbox && imgUrl && !isTinyImage ? (
              <div
                className="pc-img-lightbox"
                role="dialog"
                aria-modal="true"
                aria-label="图片放大预览"
                onMouseDown={(e) => {
                  if (e.target === e.currentTarget) setImgLightbox(false);
                }}
              >
                <div className="pc-img-lightbox-panel">
                  <div className="pc-img-lightbox-bar">
                    <span className="pc-img-lightbox-title">图片预览</span>
                    <button
                      type="button"
                      className="pc-img-lightbox-close"
                      onClick={() => setImgLightbox(false)}
                    >
                      关闭
                    </button>
                  </div>
                  <div className="pc-img-lightbox-body">
                    <img src={imgUrl} alt="enlarged preview" draggable={false} />
                  </div>
                </div>
              </div>
            ) : null}
          </div>
        ) : (
          <EditableCode
            text={current}
            json={view === "json" && canJson}
          />
        )}
      </div>
    </div>
  );
}

function wsOpcodeName(opcode: number): string {
  switch (opcode) {
    case 0x0:
      return "续帧";
    case 0x1:
      return "文本";
    case 0x2:
      return "二进制";
    case 0x8:
      return "关闭";
    case 0x9:
      return "Ping";
    case 0xa:
      return "Pong";
    default:
      return `0x${opcode.toString(16)}`;
  }
}

function formatFrameTime(timestampMs: number): string {
  const date = new Date(timestampMs);
  const pad = (value: number, len = 2) => String(value).padStart(len, "0");
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}.${pad(date.getMilliseconds(), 3)}`;
}

/**
 * WebSocket 只读帧列表：方向 / 长度 / opcode / 文本预览。
 * 连接进行中每 2s 增量刷新；帧记录随会话清理释放，不落盘。
 */
function WsFrameList(props: { sessionId: string }) {
  const [frames, setFrames] = useState<WsFrame[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const countRef = useRef(0);
  const requestId = useRef(0);

  useEffect(() => {
    let alive = true;
    setFrames([]);
    setError(null);
    setLoading(true);
    countRef.current = 0;
    const load = async () => {
      const currentRequest = ++requestId.current;
      try {
        const value = await getWsFrames(props.sessionId);
        if (!alive || currentRequest !== requestId.current) return;
        setFrames(value);
        setError(null);
      } catch (loadError) {
        if (alive && currentRequest === requestId.current) {
          setError(`读取 WebSocket 帧失败：${String(loadError)}`);
        }
      } finally {
        if (alive && currentRequest === requestId.current) setLoading(false);
      }
    };
    void load();
    const timer = setInterval(() => void load(), 2000);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [props.sessionId]);

  // 新帧到达时滚动到底部，跟随最新流量
  useEffect(() => {
    if (frames.length > countRef.current && listRef.current) {
      listRef.current.scrollTop = listRef.current.scrollHeight;
    }
    countRef.current = frames.length;
  }, [frames]);

  return (
    <div className="space-y-2 min-h-0 flex-1 h-full flex flex-col overflow-hidden">
      <div className="pc-chip shrink-0 text-ink-muted">
        只读解析：暂不支持发送 / 修改帧；二进制帧仅显示长度。帧记录仅存内存，随会话清理释放。
      </div>
      {error && frames.length > 0 ? (
        <div className="shrink-0 text-2xs text-rose-500">{error}</div>
      ) : null}
      {frames.length === 0 ? (
        <div className={`py-8 text-center ${error && !loading ? "text-rose-500" : "text-ink-faint"}`} aria-live="polite">
          {loading ? "正在读取帧记录…" : error ?? "暂无帧记录（连接进行中实时更新）"}
        </div>
      ) : (
        <div ref={listRef} className="flex-1 min-h-0 overflow-auto rounded border border-line-soft">
          {frames.map((frame, index) => (
            <div
              key={`${frame.timestamp_ms}-${index}`}
              className="flex items-start gap-2 px-2 py-1 border-b border-line-soft/70 last:border-0 hover:bg-white/[0.03]"
            >
              <span className="text-2xs text-ink-faint font-mono tabular-nums shrink-0 pt-0.5">
                {formatFrameTime(frame.timestamp_ms)}
              </span>
              <span
                className={`shrink-0 font-mono text-[11.5px] font-semibold ${
                  frame.direction === "send" ? "text-[#6db3f2]" : "text-[#3dd68c]"
                }`}
                title={frame.direction === "send" ? "客户端 → 服务器" : "服务器 → 客户端"}
              >
                {frame.direction === "send" ? "↑" : "↓"}
              </span>
              <span className="shrink-0 text-2xs text-ink-muted w-11">{wsOpcodeName(frame.opcode)}</span>
              <span className="shrink-0 text-2xs text-ink-faint font-mono tabular-nums w-16 text-right">
                {formatBytes(frame.payload_len)}
              </span>
              <span className="min-w-0 break-all font-mono text-[11.5px] text-ink-secondary">
                {frame.preview ?? ""}
              </span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

function TimingBar(props: { timings: SessionDetail["timings"] }) {
  const parts = [
    { key: "dns", v: props.timings.dns_ms, color: "#6db3f2" },
    { key: "connect", v: props.timings.connect_ms, color: "#9b8cf2" },
    { key: "tls", v: props.timings.tls_ms, color: "#c49be0" },
    { key: "ttfb", v: props.timings.ttfb_ms, color: "#3dd68c" },
    { key: "download", v: props.timings.download_ms, color: "#e0b35a" },
  ].filter((p) => p.v != null && (p.v as number) > 0) as {
    key: string;
    v: number;
    color: string;
  }[];

  const total =
    props.timings.total_ms && props.timings.total_ms > 0
      ? props.timings.total_ms
      : parts.reduce((a, b) => a + b.v, 0);

  if (!parts.length || !total) {
    return (
      <div className="h-8 rounded border border-dashed border-line flex items-center justify-center text-2xs text-ink-dim">
        暂无时序数据
      </div>
    );
  }

  return (
    <div className="space-y-1.5">
      <div className="h-2.5 rounded-full overflow-hidden flex bg-surface-3 border border-line-soft">
        {parts.map((p) => (
          <div
            key={p.key}
            title={`${p.key}: ${Math.round(p.v)}ms`}
            style={{
              width: `${Math.max(2, (p.v / total) * 100)}%`,
              background: p.color,
            }}
            className="h-full"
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
