import { useEffect, useMemo, useRef, useState } from "react";
import {
  AppWindow,
  Check,
  ChevronDown,
  ChevronRight,
  Cloud,
  Eraser,
  Folder,
  Globe2,
  Lock,
  Pause,
  Pencil,
  Pin,
  Play,
  Plus,
  Power,
  Radio,
  Search,
  Shield,
} from "lucide-react";
import type { ProxyStatus, SessionSummary } from "../types";
import { loadHostPins, toggleHostPin, PINS_EVENT } from "../lib/hostPins";

const RAIL_WIDTH = 48;
const PANEL_MIN = 150;
const PANEL_MAX = 400;
const PANEL_KEY = "pulsecap.panel.width.v1";

/* ============================================================
 * DebugView — Reqable 调试台风格外壳
 * 左：工作台树（域名/应用程序）| 顶栏：代理条 + 系统代理/SSL/抓包/清空
 * 子栏：调试(N) 标签 + 协议过滤 chip
 * ==========================================================*/

const PROTO_FILTERS = [
  "全部",
  "HTTP",
  "WebSocket",
  "SSE",
  "HTTP1",
  "HTTP2",
  "JSON",
  "文本",
  "HTML",
  "图片",
  "媒体",
  "二进制",
] as const;

export function DebugSidePanel(props: {
  sessions: SessionSummary[];
  activeHost: string | null;
  onSelectHost: (host: string | null) => void;
  filter: string;
  onFilter: (v: string) => void;
}) {
  const [open, setOpen] = useState<Record<string, boolean>>({
    fav: false,
    bookmark: true,
    device: false,
    app: true,
    domain: true,
    struct: false,
  });
  const [query, setQuery] = useState("");
  const [pins, setPins] = useState<string[]>(() => loadHostPins());
  const [width, setWidth] = useState<number>(() => {
    const s = Number(localStorage.getItem(PANEL_KEY) || 0);
    return s >= PANEL_MIN && s <= PANEL_MAX ? s : 200;
  });
  const dragging = useRef(false);

  // 置顶事件同步
  useEffect(() => {
    const onPins = (e: Event) => {
      const detail = (e as CustomEvent<string[]>).detail;
      setPins(Array.isArray(detail) ? detail : loadHostPins());
    };
    window.addEventListener(PINS_EVENT, onPins as EventListener);
    return () => window.removeEventListener(PINS_EVENT, onPins as EventListener);
  }, []);

  // 侧栏拖拽调宽
  useEffect(() => {
    const onMove = (e: globalThis.MouseEvent) => {
      if (!dragging.current) return;
      const w = Math.max(PANEL_MIN, Math.min(PANEL_MAX, e.clientX - RAIL_WIDTH));
      setWidth(w);
    };
    const onUp = () => {
      if (!dragging.current) return;
      dragging.current = false;
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      setWidth((w) => {
        localStorage.setItem(PANEL_KEY, String(Math.round(w)));
        return w;
      });
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, []);

  const hosts = useMemo(() => {
    const map = new Map<string, number>();
    for (const s of props.sessions) {
      const h = s.host || "(unknown)";
      map.set(h, (map.get(h) || 0) + 1);
    }
    return [...map.entries()].map(([host, count]) => ({ host, count }));
  }, [props.sessions]);

  const apps = useMemo(() => {
    const map = new Map<string, number>();
    for (const s of props.sessions) {
      const p = s.process_name;
      if (!p) continue;
      map.set(p, (map.get(p) || 0) + 1);
    }
    return [...map.entries()]
      .map(([name, count]) => ({ name, count }))
      .sort((a, b) => a.name.localeCompare(b.name));
  }, [props.sessions]);

  const pinSet = useMemo(() => new Set(pins), [pins]);

  // 置顶域名排前，其余按字母序
  const shownHosts = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = q ? hosts.filter((h) => h.host.toLowerCase().includes(q)) : hosts;
    const pinned = list
      .filter((h) => pinSet.has(h.host))
      .sort((a, b) => a.host.localeCompare(b.host));
    const rest = list
      .filter((h) => !pinSet.has(h.host))
      .sort((a, b) => a.host.localeCompare(b.host));
    return [...pinned, ...rest];
  }, [hosts, query, pinSet]);

  const toggle = (k: string) => setOpen((o) => ({ ...o, [k]: !o[k] }));

  const Section = (p: { k: string; label: string; children?: React.ReactNode }) => (
    <div>
      <button className="pc-tree-section" onClick={() => toggle(p.k)}>
        {open[p.k] ? (
          <ChevronDown size={13} className="pc-tree-caret" />
        ) : (
          <ChevronRight size={13} className="pc-tree-caret" />
        )}
        <span className="flex-1 text-left truncate">{p.label}</span>
      </button>
      {open[p.k] ? p.children : null}
    </div>
  );

  return (
    <aside className="pc-debug-panel" style={{ width, flexBasis: width }}>
      <div className="pc-debug-panel-head">工作台</div>

      <div className="pc-debug-tree">
        <Section k="fav" label="收藏" />
        <Section k="bookmark" label="书签">
          <div className="pc-tree-child">
            <Folder size={13} className="shrink-0 text-ink-faint" />
            <span className="flex-1 truncate">我的书签</span>
          </div>
        </Section>
        <Section k="device" label="设备" />
        <Section k="app" label="应用程序">
          {apps.length === 0 ? (
            <div className="pc-tree-empty">暂无</div>
          ) : (
            apps.map((a) => (
              <button
                key={a.name}
                className="pc-tree-child pc-tree-clickable"
                title={a.name}
                onClick={() => props.onFilter(a.name)}
              >
                <AppWindow size={13} className="shrink-0 text-ink-faint" />
                <span className="flex-1 truncate text-left">{a.name}</span>
                <span className="pc-tree-count">{a.count}</span>
              </button>
            ))
          )}
        </Section>
        <Section k="domain" label="域名">
          <button
            className={`pc-tree-child pc-tree-clickable ${
              props.activeHost == null ? "pc-tree-child-active" : ""
            }`}
            onClick={() => props.onSelectHost(null)}
          >
            <Globe2 size={13} className="shrink-0 text-ink-faint" />
            <span className="flex-1 truncate text-left">全部会话</span>
            <span className="pc-tree-count">{props.sessions.length}</span>
          </button>
          {shownHosts.map((h) => {
            const active = props.activeHost === h.host;
            const pinned = pinSet.has(h.host);
            return (
              <div
                key={h.host}
                role="button"
                tabIndex={0}
                className={`pc-tree-child pc-tree-domain ${active ? "pc-tree-child-active" : ""}`}
                title={h.host}
                onClick={() => props.onSelectHost(h.host)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    props.onSelectHost(h.host);
                  }
                }}
              >
                <Cloud size={13} className="shrink-0 text-ink-faint" />
                <span className="flex-1 truncate text-left font-mono text-[11.5px]">
                  {h.host}
                </span>
                <button
                  className={`pc-pin-toggle ${pinned ? "is-pinned" : ""}`}
                  title={pinned ? "取消置顶" : "置顶到顶部"}
                  onClick={(e) => {
                    e.stopPropagation();
                    setPins(toggleHostPin(h.host));
                  }}
                >
                  <Pin size={12} />
                </button>
                {active ? (
                  <Check size={13} className="pc-domain-check" />
                ) : (
                  <span className="pc-tree-count">{h.count}</span>
                )}
              </div>
            );
          })}
          {shownHosts.length === 0 ? <div className="pc-tree-empty">无匹配域名</div> : null}
        </Section>
        <Section k="struct" label="结构" />
      </div>

      <div className="pc-debug-panel-search">
        <div className="relative">
          <Search
            size={12}
            className="absolute left-2 top-1/2 -translate-y-1/2 text-ink-faint pointer-events-none"
          />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="搜索域名"
            className="pc-input h-7 pl-7 pr-2 text-micro"
            aria-label="搜索域名"
          />
        </div>
      </div>

      <div
        className="pc-panel-resizer"
        role="separator"
        aria-orientation="vertical"
        title="拖拽调整侧栏宽度"
        onMouseDown={(e) => {
          e.preventDefault();
          dragging.current = true;
          document.body.style.cursor = "col-resize";
          document.body.style.userSelect = "none";
        }}
      />
    </aside>
  );
}

export function DebugToolbar(props: {
  status: ProxyStatus;
  ssl: boolean;
  onToggleSsl: () => void;
  onToggleSystemProxy: () => void;
  onStart: () => void;
  onStop: () => void;
  onToggleCapture: () => void;
  onClear: () => void;
  onEdit: () => void;
}) {
  const { status } = props;
  const addr = status.lan_ips?.[0] || status.listen_addr;
  return (
    <div className="pc-debug-toolbar">
      <div className="pc-proxy-pill">
        <span className={`pc-proxy-dot ${status.running ? "is-on" : "is-off"}`} />
        <span className="pc-proxy-text tabular-nums">
          {status.running ? `Proxying on ${addr}:${status.port}` : "未开启代理"}
        </span>
        <button className="pc-pill-icon" title="编辑代理配置" onClick={props.onEdit}>
          <Pencil size={12} />
        </button>
      </div>

      <div className="flex items-center gap-2 shrink-0">
        <button
          onClick={props.onToggleSystemProxy}
          disabled={!status.running}
          className={
            status.system_proxy
              ? "pc-btn-secondary !bg-accent/15 !text-sky-100 !border-accent/40"
              : "pc-btn-secondary"
          }
          title="将本机 HTTP/HTTPS 系统代理指向 PulseCap"
        >
          <Shield size={12} />
          {status.system_proxy ? "系统代理 ON" : "系统代理"}
        </button>

        <button
          onClick={props.onToggleSsl}
          className={
            props.ssl
              ? "pc-btn-secondary !bg-run/15 !text-emerald-100 !border-run/40"
              : "pc-btn-secondary"
          }
          title="SSL 解密（HTTPS MITM）开关"
        >
          <Lock size={12} />
          {props.ssl ? "SSL ON" : "SSL"}
        </button>

        {!status.running ? (
          <button onClick={props.onStart} className="pc-btn-run min-w-[84px]">
            <Play size={12} fill="currentColor" /> 开始抓包
          </button>
        ) : (
          <>
            <button onClick={props.onToggleCapture} className="pc-btn-secondary" title="暂停/继续写入列表">
              {status.capturing ? <Pause size={12} /> : <Play size={12} />}
              {status.capturing ? "暂停" : "继续"}
            </button>
            <button onClick={props.onStop} className="pc-btn-danger" title="停止代理">
              <Power size={12} /> 停止
            </button>
          </>
        )}

        <button onClick={props.onClear} className="pc-btn-ghost" title="清空会话">
          <Eraser size={12} /> 清空
        </button>
      </div>
    </div>
  );
}

export function DebugSubBar(props: {
  count: number;
  proto: string;
  onProto: (v: string) => void;
  onAdd: () => void;
}) {
  return (
    <div className="pc-subbar">
      <button className="pc-debug-tab pc-debug-tab-active">
        <Radio size={13} />
        调试({props.count})
      </button>
      <button className="pc-tab-add" title="新建调试" onClick={props.onAdd}>
        <Plus size={14} />
      </button>
      <div className="w-px h-4 bg-line mx-1.5 self-center" />
      <div className="flex items-center gap-1 overflow-x-auto pc-proto-scroll">
        {PROTO_FILTERS.map((p) => (
          <button
            key={p}
            className={`pc-proto-chip ${props.proto === p ? "pc-proto-chip-active" : ""}`}
            onClick={() => props.onProto(p)}
          >
            {p}
          </button>
        ))}
      </div>
    </div>
  );
}
