import { useEffect, useMemo, useState } from "react";
import { Check, Copy, KeyRound, Loader2, PlugZap, RotateCcw } from "lucide-react";
import * as api from "../lib/tauri";
import type { GeneratedToken, TokenRedisConfigInput, TokenRedisSettings, TokenSource } from "../types";

const DEFAULT_CONFIG: TokenRedisConfigInput = {
  host: "127.0.0.1",
  port: 16379,
  username: "",
  password: "redis",
  db: 13,
};

const SOURCES: Array<{ key: TokenSource; label: string }> = [
  { key: "app", label: "App Token" },
  { key: "pc", label: "PC Token" },
];

export function TokenPage(props: {
  onCopy: (text: string, message: string) => Promise<void>;
}) {
  const [uid, setUid] = useState("");
  const [host, setHost] = useState(DEFAULT_CONFIG.host);
  const [port, setPort] = useState(String(DEFAULT_CONFIG.port));
  const [username, setUsername] = useState(DEFAULT_CONFIG.username);
  const [password, setPassword] = useState(DEFAULT_CONFIG.password);
  const [db, setDb] = useState(String(DEFAULT_CONFIG.db));
  const [saved, setSaved] = useState<TokenRedisConfigInput>(DEFAULT_CONFIG);
  const [isDefaultRedis, setIsDefaultRedis] = useState(true);
  const [connecting, setConnecting] = useState(false);
  const [tokens, setTokens] = useState<GeneratedToken[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [hint, setHint] = useState("");
  const [copiedSource, setCopiedSource] = useState<TokenSource | null>(null);

  useEffect(() => {
    void api
      .getTokenRedisSettings()
      .then((settings) => applyRedisSettings(settings))
      .catch((loadError) => setError(`加载 Redis 配置失败：${String(loadError)}`));
  }, []);

  const draft = useMemo<TokenRedisConfigInput>(
    () => ({
      host: host.trim(),
      port: Number.parseInt(port, 10),
      username: username.trim(),
      password,
      db: Number.parseInt(db, 10),
    }),
    [host, port, username, password, db],
  );

  const redisDirty =
    draft.host !== saved.host ||
    draft.port !== saved.port ||
    draft.username !== saved.username ||
    draft.password !== saved.password ||
    draft.db !== saved.db;

  const applyRedisSettings = (settings: TokenRedisSettings) => {
    const next: TokenRedisConfigInput = {
      host: settings.host,
      port: settings.port,
      username: settings.username ?? "",
      password: settings.password ?? "",
      db: settings.db,
    };
    setHost(next.host);
    setPort(String(next.port));
    setUsername(next.username);
    setPassword(next.password);
    setDb(String(next.db));
    setSaved(next);
    setIsDefaultRedis(settings.is_default);
  };

  const resetRedis = () => {
    setHost(DEFAULT_CONFIG.host);
    setPort(String(DEFAULT_CONFIG.port));
    setUsername(DEFAULT_CONFIG.username);
    setPassword(DEFAULT_CONFIG.password);
    setDb(String(DEFAULT_CONFIG.db));
  };

  const connectRedis = async () => {
    if (!draft.host) {
      setError("请填写 Redis 地址");
      return;
    }
    if (!Number.isInteger(draft.port) || draft.port <= 0 || draft.port > 65535) {
      setError("端口需为 1~65535 的整数");
      return;
    }
    if (!Number.isInteger(draft.db) || draft.db < 0 || draft.db > 255) {
      setError("库号需为 0~255 的整数");
      return;
    }
    setConnecting(true);
    setError("");
    setHint("");
    try {
      const settings = await api.connectTokenRedis(draft);
      applyRedisSettings(settings);
      setHint(`已连接并保存：${settings.host}:${settings.port} / db ${settings.db}`);
    } catch (connectError) {
      setError(String(connectError));
    } finally {
      setConnecting(false);
    }
  };

  const generate = async () => {
    const value = uid.trim();
    if (!/^\d+$/.test(value)) {
      setError(value ? "UID 必须是数字" : "请输入 UID");
      return;
    }
    if (redisDirty) {
      setError("Redis 配置已修改但未连接保存，请先点击「连接」");
      return;
    }
    setLoading(true);
    setError("");
    setHint("");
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

        <div className="mt-4 space-y-3 border-y border-line-soft py-4">
          <div className="grid grid-cols-[72px_minmax(0,1.3fr)_88px_minmax(0,0.8fr)_minmax(0,0.8fr)_72px] items-end gap-2">
            <span className="pb-2 text-[12px] font-medium text-ink-secondary">Redis</span>
            <label className="min-w-0">
              <div className="mb-1 text-[10px] text-ink-faint">地址</div>
              <input
                className="pc-input !h-9 w-full font-mono text-[12px]"
                placeholder="127.0.0.1"
                spellCheck={false}
                value={host}
                onChange={(event) => setHost(event.target.value)}
                onBlur={() => {
                  // 粘贴 host:port 时自动拆到端口框
                  const matched = host.trim().match(/^(.*?):(\d{1,5})$/);
                  if (!matched) return;
                  const nextHost = matched[1].trim();
                  const nextPort = Number.parseInt(matched[2], 10);
                  if (!nextHost || !Number.isInteger(nextPort) || nextPort <= 0 || nextPort > 65535) return;
                  setHost(nextHost);
                  setPort(String(nextPort));
                }}
              />
            </label>
            <label className="min-w-0">
              <div className="mb-1 text-[10px] text-ink-faint">端口</div>
              <input
                className="pc-input !h-9 w-full font-mono text-[12px]"
                inputMode="numeric"
                placeholder="6379"
                value={port}
                onChange={(event) => setPort(event.target.value)}
              />
            </label>
            <label className="min-w-0">
              <div className="mb-1 text-[10px] text-ink-faint">账号</div>
              <input
                className="pc-input !h-9 w-full font-mono text-[12px]"
                placeholder="可选"
                spellCheck={false}
                value={username}
                onChange={(event) => setUsername(event.target.value)}
              />
            </label>
            <label className="min-w-0">
              <div className="mb-1 text-[10px] text-ink-faint">密码</div>
              <input
                className="pc-input !h-9 w-full font-mono text-[12px]"
                type="password"
                placeholder="密码"
                spellCheck={false}
                value={password}
                onChange={(event) => setPassword(event.target.value)}
              />
            </label>
            <label className="min-w-0">
              <div className="mb-1 text-[10px] text-ink-faint">库</div>
              <input
                className="pc-input !h-9 w-full font-mono text-[12px]"
                inputMode="numeric"
                placeholder="13"
                value={db}
                onChange={(event) => setDb(event.target.value)}
              />
            </label>
          </div>

          <div className="flex flex-wrap items-center gap-2 pl-[80px]">
            <button
              className="pc-btn-secondary !h-8"
              disabled={connecting}
              title="恢复默认配置"
              onClick={resetRedis}
            >
              <RotateCcw size={13} />
              默认
            </button>
            <button
              className="pc-btn-primary !h-8 min-w-[96px]"
              disabled={connecting}
              onClick={() => void connectRedis()}
            >
              {connecting ? <Loader2 size={13} className="animate-spin" /> : <PlugZap size={13} />}
              {connecting ? "连接中" : "连接"}
            </button>
            <span className="text-[10px] text-ink-faint">
              {isDefaultRedis
                ? "当前为默认配置"
                : `已记忆：${saved.host}:${saved.port} / db ${saved.db}`}
              {redisDirty ? " · 未连接保存" : ""}
            </span>
          </div>

          <div className="flex items-center gap-2">
            <label className="w-[72px] shrink-0 text-[12px] font-medium text-ink-secondary" htmlFor="token-uid">
              用户 UID
            </label>
            <input
              id="token-uid"
              autoFocus
              className="pc-input !h-9 min-w-0 flex-1 font-mono"
              inputMode="numeric"
              placeholder="输入 UID"
              value={uid}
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
        </div>

        {error ? (
          <div className="mt-3 border border-rose-200 bg-rose-50 px-3 py-2 text-[11px] text-rose-700">
            {error}
          </div>
        ) : null}
        {hint ? (
          <div className="mt-3 border border-emerald-200 bg-emerald-50 px-3 py-2 text-[11px] text-emerald-700">
            {hint}
          </div>
        ) : null}

        {tokens.length > 0 ? (
          <div className="mt-4 overflow-hidden rounded-[7px] border border-line-soft bg-white">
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
