import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { Copy, FileDown, Check } from "lucide-react";
import type { HeaderPair, SessionDetail } from "../types";
import { writeClipboard } from "../lib/clipboard";

type TabKey =
  | "overview"
  | "raw"
  | "req_headers"
  | "req_body"
  | "cookies"
  | "res_headers"
  | "res_body"
  | "timing";

type BodyView = "json" | "raw" | "hex" | "preview";

const TABS: { key: TabKey; label: (d: SessionDetail) => string }[] = [
  { key: "overview", label: () => "总览" },
  { key: "raw", label: () => "原始" },
  {
    key: "req_headers",
    label: (d) => `请求头（${d.req_headers?.length ?? 0}）`,
  },
  { key: "req_body", label: () => "请求体" },
  {
    key: "cookies",
    label: (d) => {
      const n = d.req_headers?.filter((h) => h.name.toLowerCase() === "cookie").length ?? 0;
      return `Cookies（${n}）`;
    },
  },
  {
    key: "res_headers",
    label: (d) => `响应头（${d.res_headers?.length ?? 0}）`,
  },
  { key: "res_body", label: () => "响应体" },
  { key: "timing", label: () => "时序" },
];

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

export function SessionDetailView(props: {
  detail: SessionDetail | null;
  onCopyCurl: () => void;
  onExportOne: () => void;
}) {
  const [tab, setTab] = useState<TabKey>("overview");
  const d = props.detail;

  const cookieHeaders = useMemo(() => {
    if (!d) return [] as HeaderPair[];
    return (d.req_headers || []).filter((h) => h.name.toLowerCase() === "cookie");
  }, [d]);

  if (!d) {
    return (
      <div className="flex-1 min-h-0 pc-empty bg-surface-0">
        <div className="text-sm text-ink-muted">检查器</div>
        <div className="text-sm text-ink-faint">选择一条请求查看详情</div>
        <div className="text-2xs text-ink-dim">总览 / 原始 / 请求头 / 响应体 / 时序</div>
      </div>
    );
  }

  return (
    <div className="flex-1 min-h-0 flex flex-col bg-surface-0">
      <div className="shrink-0 px-2.5 pt-2 pb-1.5 border-b border-line-soft space-y-1.5">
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
                {d.status ?? "—"}
              </span>
              <Dot />
              <span className="font-mono tabular-nums">{d.timings.total_ms ?? "—"} ms</span>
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
          <div className="shrink-0 flex items-center gap-1.5">
            <button onClick={props.onCopyCurl} className="pc-btn-ghost h-6 px-1.5" title="复制 cURL">
              <Copy size={12} />
            </button>
            <button onClick={props.onExportOne} className="pc-btn-ghost h-6 px-1.5" title="导出本条 HAR">
              <FileDown size={12} />
            </button>
          </div>
        </div>

        <div className="pc-insp-tabs -mx-2.5">
          {TABS.map((t) => (
            <button
              key={t.key}
              onClick={() => setTab(t.key)}
              className={`pc-tab ${tab === t.key ? "pc-tab-active" : ""}`}
            >
              {t.label(d)}
            </button>
          ))}
        </div>
      </div>

      <div
        className={`flex-1 min-h-0 p-2.5 text-micro flex flex-col ${
          tab === "req_body" || tab === "res_body" || tab === "raw"
            ? "overflow-hidden"
            : "overflow-auto"
        }`}
      >
        {tab === "overview" && (
          <div className="pc-kv-groups">
            <section className="pc-kv-group">
              <div className="pc-kv-group-title">请求</div>
              <KV k="URL" v={d.url} mono />
              <KV k="方法" v={d.method} mono />
              <KV k="协议" v={d.protocol || "—"} mono />
              <KV k="主机" v={d.host} mono />
              <KV k="路径" v={d.path || "/"} mono />
              <KV k="进程" v={d.process_name || "—"} />
              <KV k="来源" v={d.source} />
              <KV k="请求大小" v={formatBytes(d.req_size)} mono />
            </section>
            <section className="pc-kv-group">
              <div className="pc-kv-group-title">响应</div>
              <KV k="状态" v={String(d.status ?? "—")} mono />
              <KV k="远程 IP" v={d.remote_ip || "—"} mono />
              <KV k="响应大小" v={formatBytes(d.res_size)} mono />
              <KV k="总耗时" v={ms(d.timings.total_ms)} mono />
              {d.error ? <KV k="错误" v={d.error} /> : null}
            </section>
          </div>
        )}

        {tab === "raw" && (
          <div className="space-y-3 flex-1 min-h-0 flex flex-col">
            <CodePane
              title="Request"
              text={
                `${d.method} ${d.path || "/"} ${d.protocol || "HTTP/1.1"}\n` +
                (d.req_headers || []).map((h) => `${h.name}: ${h.value}`).join("\n") +
                (d.req_body_text ? `\n\n${d.req_body_text}` : "")
              }
            />
            <CodePane
              title="Response"
              text={
                `${d.protocol || "HTTP/1.1"} ${d.status ?? ""}\n` +
                (d.res_headers || []).map((h) => `${h.name}: ${h.value}`).join("\n") +
                (() => {
                  const ct = pickContentType(d.res_headers);
                  if (looksBinary(ct, d.res_body_text)) {
                    return `\n\n[二进制响应体 · ${ct || "unknown"} · ${formatBytes(
                      d.res_size,
                    )}，请在“响应体”标签预览]`;
                  }
                  if (!d.res_body_text) return "";
                  const body = tryPretty(d.res_body_text) || d.res_body_text;
                  return `\n\n${
                    body.length > RAW_MAX_CHARS ? body.slice(0, RAW_MAX_CHARS) + "\n… 已截断" : body
                  }`;
                })()
              }
            />
          </div>
        )}

        {tab === "req_headers" && <HeaderTable headers={d.req_headers || []} />}
        {tab === "res_headers" && <HeaderTable headers={d.res_headers || []} />}
        {tab === "cookies" &&
          (cookieHeaders.length ? (
            <HeaderTable headers={cookieHeaders} />
          ) : (
            <div className="text-ink-faint py-8 text-center">无 Cookie</div>
          ))}
        {tab === "req_body" && (
          <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
            <BodyBlock
              text={d.req_body_text}
              truncated={d.req_body_truncated}
              empty="无请求体"
              b64={d.req_body_b64}
              contentType={pickContentType(d.req_headers)}
              size={d.req_size}
            />
          </div>
        )}
        {tab === "res_body" && (
          <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
            <BodyBlock
              text={d.res_body_text}
              truncated={d.res_body_truncated}
              empty="无响应体"
              b64={d.res_body_b64}
              contentType={pickContentType(d.res_headers)}
              size={d.res_size}
            />
          </div>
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
          <div className="px-2 py-1.5 font-mono text-[11.5px] text-[#8ec8e8] break-all">{h.name}</div>
          <div className="px-2 py-1.5 font-mono text-[11.5px] text-ink-secondary break-all">
            {h.value}
          </div>
        </div>
      ))}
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

function isJsonLike(text?: string | null) {
  if (!text) return false;
  const t = text.trim();
  return (t.startsWith("{") || t.startsWith("[")) && !!tryPretty(t);
}

// 大体积正文渲染上限，避免把整段二进制/超大文本塞进单个 <pre> 造成卡顿
const RAW_MAX_CHARS = 200_000;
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

/** 轻量 JSON 语法高亮（安全转义） */
function highlightJson(src: string): string {
  const esc = (s: string) =>
    s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  // tokenize roughly: strings, numbers, literals, punctuation
  const re =
    /("(?:\\.|[^"\\])*")(\s*:)?|\b(true|false|null)\b|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|[{}\[\],]/g;
  let out = "";
  let last = 0;
  let m: RegExpExecArray | null;
  while ((m = re.exec(src))) {
    out += esc(src.slice(last, m.index));
    const [full, str, colon, lit] = m;
    if (str != null) {
      if (colon) {
        out += `<span class="jk">${esc(str)}</span>${esc(colon)}`;
      } else {
        out += `<span class="js">${esc(str)}</span>`;
      }
    } else if (lit != null) {
      out += `<span class="jl">${esc(full)}</span>`;
    } else if (/^-?\d/.test(full)) {
      out += `<span class="jn">${esc(full)}</span>`;
    } else {
      out += `<span class="jp">${esc(full)}</span>`;
    }
    last = m.index + full.length;
  }
  out += esc(src.slice(last));
  return out;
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
      onClick={async () => {
        if (!props.text) return;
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
  const useHl = props.json && isJsonLike(pretty);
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
      <EditableCode text={pretty} highlight={useHl} />
    </div>
  );
}

/** 可点选/复制的代码区：像输入框，支持 JSON 高亮、全选与复制 */
function EditableCode(props: { text: string; highlight?: boolean }) {
  const preRef = useRef<HTMLPreElement>(null);
  const [focused, setFocused] = useState(false);

  const onKeyDown = (e: KeyboardEvent<HTMLPreElement>) => {
    const meta = e.metaKey || e.ctrlKey;
    if (meta && (e.key === "a" || e.key === "A")) {
      e.preventDefault();
      const sel = window.getSelection();
      const range = document.createRange();
      if (preRef.current) {
        range.selectNodeContents(preRef.current);
        sel?.removeAllRanges();
        sel?.addRange(range);
      }
      return;
    }
    if (meta && (e.key === "c" || e.key === "C")) {
      // 浏览器默认复制选区即可
      return;
    }
  };

  return (
    <div className={`pc-code-box flex-1 min-h-0 ${focused ? "pc-code-box-focus" : ""}`}>
      {props.highlight ? (
        <pre
          ref={preRef}
          className="pc-code-pre pc-json"
          tabIndex={0}
          onFocus={() => setFocused(true)}
          onBlur={() => setFocused(false)}
          onKeyDown={onKeyDown}
          dangerouslySetInnerHTML={{ __html: highlightJson(props.text) }}
        />
      ) : (
        <pre
          ref={preRef}
          className="pc-code-pre"
          tabIndex={0}
          onFocus={() => setFocused(true)}
          onBlur={() => setFocused(false)}
          onKeyDown={onKeyDown}
        >
          {props.text}
        </pre>
      )}
    </div>
  );
}

function BodyBlock(props: {
  text?: string | null;
  truncated?: boolean;
  empty: string;
  b64?: string | null;
  contentType?: string;
  size?: number;
}) {
  const ct = props.contentType || "";
  const canJson = isJsonLike(props.text);
  const hasBin = !!props.b64;
  const binary = useMemo(() => looksBinary(ct, props.text) || hasBin, [ct, props.text, hasBin]);
  const isImage = /^image\//.test(ct) && hasBin;

  const defaultView: BodyView = canJson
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
  }, [props.text, ct]);

  // 图片预览：base64 已由后端提供，直接拼 data URL，无需前端再编码
  const imgUrl = useMemo(() => {
    if (view !== "preview" || !isImage || !props.b64) return "";
    return `data:${ct};base64,${props.b64}`;
  }, [view, isImage, props.b64, ct]);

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
    if (view === "hex") return toHexDump(hexBytes, props.text);
    if (view === "raw") {
      const raw = props.text || "";
      if (!raw && hasBin) return "[二进制内容，请切换 预览 / Hex 查看]";
      return raw.length > RAW_MAX_CHARS ? raw.slice(0, RAW_MAX_CHARS) : raw;
    }
    return "";
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view, props.text, hexBytes, hasBin]);

  if (!props.text && !hasBin) {
    return <div className="text-ink-faint py-8 text-center">{props.empty}</div>;
  }

  const views: BodyView[] = isImage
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
    raw: "Raw",
    hex: "Hex",
    preview: "预览",
  };

  return (
    <div className="space-y-2 min-h-0 flex-1 h-full flex flex-col overflow-hidden">
      {props.truncated ? (
        <div className="pc-chip text-amber-200 border-amber-500/30 bg-amber-500/10 shrink-0">
          内容已截断（超过 body 限额）
        </div>
      ) : null}

      <div className="flex items-center gap-1.5 shrink-0">
        {views.map((v) => (
          <button
            key={v}
            className={`pc-proto-chip ${view === v ? "pc-proto-chip-active" : ""}`}
            onClick={() => setView(v)}
          >
            {label[v]}
          </button>
        ))}
        <span className="text-2xs text-ink-dim tabular-nums ml-1">
          {ct || "—"}
          {props.size ? ` · ${formatBytes(props.size)}` : ""}
        </span>
        {view !== "preview" ? (
          <div className="ml-auto">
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

      <div className="flex-1 min-h-0 flex flex-col overflow-auto">
        {view === "preview" ? (
          isImage && imgUrl ? (
            <div className="flex-1 min-h-0 flex items-center justify-center p-3 pc-img-preview">
              <img
                src={imgUrl}
                alt="response preview"
                className="max-w-full max-h-full object-contain rounded shadow-float"
              />
            </div>
          ) : (
            <div className="text-ink-faint py-8 text-center">无法预览</div>
          )
        ) : (
          <EditableCode text={current} highlight={view === "json" && canJson} />
        )}
      </div>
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
