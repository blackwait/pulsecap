import { useEffect, useMemo, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  Filter,
  Globe2,
  Pin,
  PinOff,
  Search,
  X,
} from "lucide-react";
import type { SessionSummary } from "../types";
import { loadHostPins, saveHostPins, PINS_EVENT } from "../lib/hostPins";

export function HostTree(props: {
  sessions: SessionSummary[];
  activeHost: string | null;
  onSelectHost: (host: string | null) => void;
  /** 工作台关键字，同时可驱动列表过滤 */
  hostQuery?: string;
  onHostQuery?: (q: string) => void;
}) {
  const [collapsed, setCollapsed] = useState(false);
  const [showFilter, setShowFilter] = useState(false);
  const [query, setQuery] = useState(props.hostQuery ?? "");
  const [pins, setPins] = useState<string[]>(() => loadHostPins());

  useEffect(() => {
    if (props.hostQuery != null && props.hostQuery !== query) {
      setQuery(props.hostQuery);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [props.hostQuery]);

  useEffect(() => {
    const onPins = (e: Event) => {
      const detail = (e as CustomEvent<string[]>).detail;
      if (Array.isArray(detail)) setPins(detail);
      else setPins(loadHostPins());
    };
    window.addEventListener(PINS_EVENT, onPins as EventListener);
    return () => window.removeEventListener(PINS_EVENT, onPins as EventListener);
  }, []);

  const hosts = useMemo(() => {
    const map = new Map<string, number>();
    for (const s of props.sessions) {
      const h = s.host || "(unknown)";
      map.set(h, (map.get(h) || 0) + 1);
    }
    return [...map.entries()].map(([host, count]) => ({ host, count }));
  }, [props.sessions]);

  const pinSet = useMemo(() => new Set(pins), [pins]);

  const filteredHosts = useMemo(() => {
    const q = query.trim().toLowerCase();
    let list = hosts;
    if (q) list = list.filter((h) => h.host.toLowerCase().includes(q));
    const pinned = list
      .filter((h) => pinSet.has(h.host))
      .sort((a, b) => a.host.localeCompare(b.host));
    const rest = list
      .filter((h) => !pinSet.has(h.host))
      .sort((a, b) => a.host.localeCompare(b.host));
    return { pinned, rest };
  }, [hosts, query, pinSet]);

  const total = props.sessions.length;
  const visibleCount = filteredHosts.pinned.length + filteredHosts.rest.length;

  const setQueryBoth = (v: string) => {
    setQuery(v);
    props.onHostQuery?.(v);
  };

  const togglePin = (host: string) => {
    setPins((prev) => {
      const next = prev.includes(host) ? prev.filter((h) => h !== host) : [...prev, host];
      saveHostPins(next);
      return next;
    });
  };

  const renderHost = (h: { host: string; count: number }, pinned: boolean) => {
    const active = props.activeHost === h.host;
    return (
      <div
        key={h.host}
        className={`pc-host-tree-row ${active ? "pc-host-tree-item-active" : ""}`}
      >
        <button
          title={h.host}
          className="pc-host-tree-item flex-1 min-w-0"
          onClick={() => props.onSelectHost(h.host)}
          onDoubleClick={() => togglePin(h.host)}
        >
          <span
            className={`w-3 h-3 rounded-full border shrink-0 flex items-center justify-center ${
              pinned ? "border-accent/70" : "border-line-strong/80"
            }`}
          >
            <span
              className={`w-1.5 h-1.5 rounded-full ${pinned ? "bg-accent" : "bg-ink-faint"}`}
            />
          </span>
          <span className="truncate flex-1 font-mono text-[11.5px] text-left">{h.host}</span>
          <span className="text-2xs text-ink-dim tabular-nums">{h.count}</span>
        </button>
        <button
          className="pc-host-pin-btn"
          title={pinned ? "取消置顶" : "置顶"}
          onClick={(e) => {
            e.stopPropagation();
            togglePin(h.host);
          }}
        >
          {pinned ? <Pin size={11} className="text-accent" /> : <PinOff size={11} />}
        </button>
      </div>
    );
  };

  return (
    <aside className="pc-host-tree">
      <div className="h-8 shrink-0 px-1.5 flex items-center gap-1 border-b border-line-soft text-micro text-ink-muted">
        <button
          className="pc-btn-ghost h-6 w-6 px-0"
          onClick={() => setCollapsed((v) => !v)}
          title={collapsed ? "展开" : "折叠"}
        >
          {collapsed ? <ChevronRight size={13} /> : <ChevronDown size={13} />}
        </button>
        <span className="font-medium text-ink-secondary px-0.5">工作台</span>
        <span className="text-2xs text-ink-dim tabular-nums">{visibleCount}</span>
        <div className="ml-auto flex items-center gap-1">
          <button
            className={`pc-btn-ghost h-6 w-6 px-0 ${showFilter || query ? "!text-sky-200" : ""}`}
            title="筛选主机"
            onClick={() => setShowFilter((v) => !v)}
          >
            <Filter size={12} />
          </button>
          <button
            className="pc-btn-ghost h-6 w-6 px-0"
            title={pins.length ? `已置顶 ${pins.length} 个，点击清理无效置顶` : "置顶主机显示在最前"}
            onClick={() => {
              // 清理不存在的 pin
              const live = new Set(hosts.map((h) => h.host));
              setPins((prev) => {
                const next = prev.filter((h) => live.has(h));
                saveHostPins(next);
                return next;
              });
            }}
          >
            <Pin size={12} className={pins.length ? "text-accent" : ""} />
          </button>
        </div>
      </div>

      {showFilter || query ? (
        <div className="shrink-0 px-2 py-1.5 border-b border-line-soft">
          <div className="relative">
            <Search
              size={12}
              className="absolute left-2 top-1/2 -translate-y-1/2 text-ink-faint pointer-events-none"
            />
            <input
              value={query}
              onChange={(e) => setQueryBoth(e.target.value)}
              placeholder="过滤主机 / 域名"
              className="pc-input h-7 pl-7 pr-7 text-micro"
              autoFocus={showFilter}
            />
            {query ? (
              <button
                className="absolute right-1 top-1/2 -translate-y-1/2 pc-btn-ghost h-5 w-5 px-0"
                onClick={() => setQueryBoth("")}
                title="清除"
              >
                <X size={11} />
              </button>
            ) : null}
          </div>
        </div>
      ) : null}

      <div className="flex-1 min-h-0 overflow-auto py-1">
        <button
          className={`pc-host-tree-item ${props.activeHost == null ? "pc-host-tree-item-active" : ""}`}
          onClick={() => props.onSelectHost(null)}
        >
          <Globe2 size={13} className="text-ink-faint shrink-0" />
          <span className="truncate flex-1">全部会话</span>
          <span className="text-2xs text-ink-dim tabular-nums">{total}</span>
        </button>

        {!collapsed && filteredHosts.pinned.length > 0 ? (
          <>
            <div className="px-2.5 pt-2 pb-1 text-2xs text-ink-dim flex items-center gap-1">
              <Pin size={10} className="text-accent" /> 置顶
            </div>
            {filteredHosts.pinned.map((h) => renderHost(h, true))}
            <div className="px-2.5 pt-2 pb-1 text-2xs text-ink-dim">域名</div>
          </>
        ) : null}

        {!collapsed &&
          filteredHosts.rest.map((h) => renderHost(h, false))}

        {!collapsed && visibleCount === 0 ? (
          <div className="px-3 py-6 text-2xs text-ink-dim text-center leading-relaxed">
            {query ? "无匹配主机" : "暂无主机"}
            <br />
            {query ? "试试其它关键字" : "开始抓包后按域名归类"}
          </div>
        ) : null}
      </div>
    </aside>
  );
}
