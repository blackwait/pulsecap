import { useState } from "react";
import { Check, Copy, KeyRound, Loader2 } from "lucide-react";
import * as api from "../lib/tauri";
import type { GeneratedToken, TokenSource } from "../types";

const SOURCES: Array<{ key: TokenSource; label: string }> = [
  { key: "app", label: "App Token" },
  { key: "pc", label: "PC Token" },
];

export function TokenPage(props: {
  onCopy: (text: string, message: string) => Promise<void>;
}) {
  const [uid, setUid] = useState("");
  const [tokens, setTokens] = useState<GeneratedToken[]>([]);
  const [loading, setLoading] = useState(false);
  const [queriedUid, setQueriedUid] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [copiedSource, setCopiedSource] = useState<TokenSource | null>(null);

  const generate = async () => {
    const value = uid.trim();
    if (!/^\d+$/.test(value)) {
      setError(value ? "UID 必须是数字" : "请输入 UID");
      return;
    }
    setLoading(true);
    setQueriedUid(value);
    setError("");
    setTokens([]);
    setCopiedSource(null);
    try {
      const result = await api.generateUserTokens(value);
      setTokens(result.tokens);
      const appToken = result.tokens.find((token) => token.source === "app");
      if (appToken) {
        try {
          await props.onCopy(appToken.token, "App Token 已复制");
          markCopied("app");
        } catch (copyError) {
          setError(`Token 已生成，但自动复制失败：${String(copyError)}`);
        }
      }
    } catch (queryError) {
      setError(String(queryError));
    } finally {
      setLoading(false);
    }
  };

  const copy = async (token: GeneratedToken) => {
    try {
      await props.onCopy(token.token, `${token.source === "app" ? "App" : "PC"} Token 已复制`);
      markCopied(token.source);
    } catch (copyError) {
      setError(`复制失败：${String(copyError)}`);
    }
  };

  const markCopied = (source: TokenSource) => {
    setCopiedSource(source);
    window.setTimeout(() => setCopiedSource((current) => current === source ? null : current), 1500);
  };

  return (
    <div className="flex-1 min-h-0 overflow-auto p-5">
      <div className="mx-auto w-full max-w-[980px]">
        <header className="flex items-center gap-2">
          <KeyRound size={18} className="text-accent" />
          <h2 className="pc-section-title">Token</h2>
          <span className="pc-chip">FAT</span>
        </header>

        <div className="mt-4 flex items-center gap-2 border-y border-line-soft py-4">
          <label className="w-20 shrink-0 text-[12px] font-medium text-ink-secondary" htmlFor="token-uid">
            用户 UID
          </label>
          <input
            id="token-uid"
            autoFocus
            className="pc-input !h-9 min-w-0 flex-1 font-mono"
            inputMode="numeric"
            placeholder="输入 UID"
            value={uid}
            disabled={loading}
            onChange={(event) => setUid(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !loading) void generate();
            }}
          />
          <button className="pc-btn-primary !h-9 min-w-[108px]" disabled={loading} onClick={() => void generate()}>
            {loading ? <Loader2 size={14} className="animate-spin" /> : <KeyRound size={14} />}
            {loading ? "生成中" : "生成 Token"}
          </button>
        </div>

        {error ? (
          <div className="mt-3 border border-rose-200 bg-rose-50 px-3 py-2 text-[11px] text-rose-700">
            {error}
          </div>
        ) : null}

        {queriedUid && !loading && !error && tokens.length === 0 ? (
          <div className="mt-4 rounded-[7px] border border-line-soft bg-surface-2 px-4 py-8 text-center text-[12px] text-ink-faint">
            UID {queriedUid} 没有可用 Token
          </div>
        ) : null}

        {tokens.length > 0 ? (
          <div className="mt-4 overflow-hidden rounded-[7px] border border-line-soft bg-white">
            <div className="border-b border-line-soft px-3 py-2 text-[11px] text-ink-faint">查询 UID：{queriedUid}</div>
            {SOURCES.map(({ key, label }) => {
              const token = tokens.find((item) => item.source === key);
              return (
                <section key={key} className="border-b border-line-soft last:border-b-0">
                  <div className="flex min-h-11 items-center gap-2 bg-surface-2 px-3">
                    <span className="text-[12px] font-semibold text-ink-primary">{label}</span>
                    {token ? (
                      <>
                        <span className="pc-chip">{token.tenant_key}</span>
                        {token.package_name ? <span className="truncate text-[10px] text-ink-faint">{token.package_name}</span> : null}
                        <button className="pc-btn-secondary !ml-auto !h-7" onClick={() => void copy(token)}>
                          {copiedSource === key ? <Check size={12} /> : <Copy size={12} />}
                          {copiedSource === key ? "已复制" : "复制"}
                        </button>
                      </>
                    ) : (
                      <span className="ml-auto text-[10px] text-amber-700">未找到</span>
                    )}
                  </div>
                  {token ? (
                    <div className="grid gap-3 px-3 py-3">
                      <div>
                        <div className="mb-1 text-[10px] font-medium text-ink-faint">JWT</div>
                        <div className="max-h-32 overflow-auto break-all rounded-[5px] border border-line-soft bg-surface-2 px-3 py-2 font-mono text-[11px] leading-5 text-ink-secondary select-all">
                          {token.token}
                        </div>
                      </div>
                      <div className="grid grid-cols-[minmax(180px,1fr)_180px_130px] gap-4 text-[10px]">
                        <Meta label="Short Token" value={token.short_token} mono />
                        <Meta label="过期时间" value={formatExpireAt(token.expire_at)} />
                        <Meta label="终端" value={token.reg_rt || "-"} />
                      </div>
                    </div>
                  ) : (
                    <div className="px-3 py-5 text-center text-[11px] text-ink-faint">该 UID 没有 {label}</div>
                  )}
                </section>
              );
            })}
          </div>
        ) : null}
      </div>
    </div>
  );
}

function Meta(props: { label: string; value: string; mono?: boolean }) {
  return (
    <div className="min-w-0">
      <div className="text-ink-faint">{props.label}</div>
      <div className={`mt-1 truncate text-ink-secondary ${props.mono ? "font-mono" : ""}`} title={props.value}>
        {props.value}
      </div>
    </div>
  );
}

function formatExpireAt(value: number): string {
  if (!value) return "未知";
  return new Intl.DateTimeFormat("zh-CN", {
    timeZone: "Asia/Shanghai",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  }).format(new Date(value * 1000));
}

