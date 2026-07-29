import { useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { Columns3, CheckSquare, Square } from "lucide-react";
import type { SessionSummary } from "../types";
import {
  ALL_COLUMNS,
  gridTemplate,
  loadVisibleColumns,
  saveVisibleColumns,
  type ColumnKey,
} from "../lib/columns";

const ROW_HEIGHT = 30;
const OVERSCAN = 14;

function statusClass(status?: number | null) {
  if (!status) return "text-ink-faint";
  return `status-${Math.floor(status / 100)}`;
}

function formatMs(ms?: number | null) {
  if (ms == null) return "—";
  if (ms < 1000) return `${Math.round(ms)}`;
  return `${(ms / 1000).toFixed(2)}s`;
}

function formatSize(n: number) {
  if (!n) return "—";
  if (n < 1024) return `${n}`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)}k`;
  return `${(n / 1024 / 1024).toFixed(2)}M`;
}

function sourceLabel(s: SessionSummary["source"]) {
  if (s === "android") return "Mobile";
  if (s === "local") return "Local";
  return "—";
}

function sourceClass(s: SessionSummary["source"]) {
  if (s === "android") return "source-android";
  if (s === "local") return "source-local";
  return "source-unknown";
}

function timeLabel(ts: number) {
  try {
    return new Date(ts).toLocaleTimeString("zh-CN", {
      hour12: false,
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    });
  } catch {
    return "—";
  }
}

export function SessionList(props: {
  sessions: SessionSummary[];
  selectedId?: string | null;
  checkedIds: Set<string>;
  onSelect: (id: string) => void;
  onCheckedChange: (ids: Set<string>) => void;
  autoScroll?: boolean;
}) {
  const parentRef = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportH, setViewportH] = useState(600);
  const stickToBottom = useRef(true);
  const lastClicked = useRef<string | null>(null);
  const [cols, setCols] = useState<ColumnKey[]>(() => loadVisibleColumns());
  const [colMenu, setColMenu] = useState(false);

  const visibleCols = useMemo(() => {
    // 复选框列固定前置
    return cols;
  }, [cols]);

  const template = useMemo(() => {
    return `36px ${gridTemplate(visibleCols)}`;
  }, [visibleCols]);

  useEffect(() => {
    const el = parentRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setViewportH(el.clientHeight));
    ro.observe(el);
    setViewportH(el.clientHeight);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    if (!props.autoScroll) return;
    const el = parentRef.current;
    if (!el) return;
    if (stickToBottom.current) el.scrollTop = el.scrollHeight;
  }, [props.sessions.length, props.autoScroll]);

  // 点击外部关闭列菜单
  useEffect(() => {
    if (!colMenu) return;
    const onDoc = () => setColMenu(false);
    window.addEventListener("click", onDoc);
    return () => window.removeEventListener("click", onDoc);
  }, [colMenu]);

  const total = props.sessions.length;
  const start = Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN);
  const visibleCount = Math.ceil(viewportH / ROW_HEIGHT) + OVERSCAN * 2;
  const end = Math.min(total, start + visibleCount);
  const slice = useMemo(() => props.sessions.slice(start, end), [props.sessions, start, end]);
  const topPad = start * ROW_HEIGHT;
  const bottomPad = Math.max(0, (total - end) * ROW_HEIGHT);

  const allVisibleIds = props.sessions.map((s) => s.id);
  const allChecked =
    allVisibleIds.length > 0 && allVisibleIds.every((id) => props.checkedIds.has(id));
  const someChecked = allVisibleIds.some((id) => props.checkedIds.has(id));

  const toggleAll = () => {
    if (allChecked) {
      props.onCheckedChange(new Set());
    } else {
      props.onCheckedChange(new Set(allVisibleIds));
    }
  };

  const toggleCol = (key: ColumnKey) => {
    const def = ALL_COLUMNS.find((c) => c.key === key);
    if (def?.mandatory) return;
    setCols((prev) => {
      const next = prev.includes(key) ? prev.filter((k) => k !== key) : [...prev, key];
      // 保持 ALL_COLUMNS 顺序
      const ordered = ALL_COLUMNS.map((c) => c.key).filter((k) => next.includes(k));
      saveVisibleColumns(ordered);
      return ordered;
    });
  };

  const onRowClick = (e: MouseEvent, id: string, indexInList: number) => {
    // meta/ctrl = 切换勾选；shift = 范围勾选；普通 = 选中详情
    if (e.metaKey || e.ctrlKey) {
      const next = new Set(props.checkedIds);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      props.onCheckedChange(next);
      props.onSelect(id);
      lastClicked.current = id;
      return;
    }
    if (e.shiftKey && lastClicked.current) {
      const ids = props.sessions.map((s) => s.id);
      const a = ids.indexOf(lastClicked.current);
      const b = indexInList;
      if (a >= 0 && b >= 0) {
        const [lo, hi] = a < b ? [a, b] : [b, a];
        const next = new Set(props.checkedIds);
        for (let i = lo; i <= hi; i++) next.add(ids[i]);
        props.onCheckedChange(next);
      }
      props.onSelect(id);
      return;
    }
    props.onSelect(id);
    lastClicked.current = id;
  };

  const renderCell = (s: SessionSummary, key: ColumnKey) => {
    switch (key) {
      case "index":
        return (
          <div className="px-2 flex items-center text-2xs text-ink-dim tabular-nums font-mono">
            {s.index}
          </div>
        );
      case "method":
        return (
          <div
            className={`px-1 flex items-center text-micro font-semibold font-mono method-${s.method.toUpperCase()}`}
          >
            {s.method}
          </div>
        );
      case "status":
        return (
          <div
            className={`px-1 flex items-center justify-end text-micro font-mono tabular-nums font-medium ${statusClass(
              s.status,
            )}`}
          >
            {s.error ? "ERR" : s.status ?? "—"}
          </div>
        );
      case "host":
        return (
          <div className="px-2 flex items-center min-w-0">
            <span className="truncate text-micro text-ink-primary font-medium" title={s.host}>
              {s.host || "—"}
            </span>
          </div>
        );
      case "path":
        return (
          <div className="px-2 flex items-center min-w-0">
            <span className="truncate text-micro text-ink-secondary font-mono" title={s.path || "/"}>
              {s.path || "/"}
            </span>
          </div>
        );
      case "time":
        return (
          <div className="px-1 flex items-center justify-end text-2xs text-ink-muted font-mono tabular-nums">
            {formatMs(s.timings.total_ms)}
          </div>
        );
      case "size":
        return (
          <div className="px-1 flex items-center justify-end text-2xs text-ink-muted font-mono tabular-nums">
            {formatSize(s.res_size || s.req_size)}
          </div>
        );
      case "source":
        return (
          <div className="px-1 flex items-center">
            <span className={sourceClass(s.source)}>{sourceLabel(s.source)}</span>
          </div>
        );
      case "at":
        return (
          <div className="px-2 flex items-center justify-end text-2xs text-ink-faint font-mono tabular-nums">
            {timeLabel(s.started_at)}
          </div>
        );
      default:
        return null;
    }
  };

  return (
    <div className="flex-1 w-full min-h-0 flex flex-col bg-surface-0">
      {/* 列表二级条：对齐 Reqable 的列表操作区 */}
      <div className="h-8 shrink-0 border-b border-line-soft bg-surface-1/80 px-2 flex items-center gap-2">
        <button
          onClick={toggleAll}
          className="pc-btn-ghost h-7 px-1.5 text-ink-muted"
          title={allChecked ? "取消全选" : "全选当前过滤结果"}
        >
          {allChecked ? <CheckSquare size={14} /> : someChecked ? <CheckSquare size={14} className="opacity-60" /> : <Square size={14} />}
        </button>
        <span className="text-2xs text-ink-faint tabular-nums">
          {props.checkedIds.size > 0
            ? `已选 ${props.checkedIds.size}`
            : `${total} 条`}
        </span>
        <div className="ml-auto relative">
          <button
            onClick={(e) => {
              e.stopPropagation();
              setColMenu((v) => !v);
            }}
            className="pc-btn-ghost h-7 px-2"
            title="列显示"
          >
            <Columns3 size={13} /> 列
          </button>
          {colMenu ? (
            <div
              className="absolute right-0 top-8 z-30 w-44 rounded-lg border border-line bg-surface-2 shadow-float p-1.5"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="px-2 py-1 text-2xs text-ink-faint uppercase tracking-wide">
                显示列
              </div>
              {ALL_COLUMNS.map((c) => {
                const on = cols.includes(c.key);
                return (
                  <label
                    key={c.key}
                    className={`flex items-center gap-2 px-2 py-1.5 rounded-md text-micro cursor-pointer hover:bg-surface-3 ${
                      c.mandatory ? "opacity-60" : ""
                    }`}
                  >
                    <input
                      type="checkbox"
                      checked={on}
                      disabled={c.mandatory}
                      onChange={() => toggleCol(c.key)}
                      className="accent-accent"
                    />
                    {c.label}
                  </label>
                );
              })}
            </div>
          ) : null}
        </div>
      </div>

      {/* 表头 */}
      <div
        className="h-8 shrink-0 grid gap-0 border-b border-line-soft bg-surface-1/95 text-2xs font-medium text-ink-faint uppercase tracking-wide"
        style={{ gridTemplateColumns: template }}
      >
        <div className="px-1 flex items-center justify-center">
          <button onClick={toggleAll} className="text-ink-faint hover:text-ink-primary" title="全选">
            {allChecked ? <CheckSquare size={13} /> : <Square size={13} />}
          </button>
        </div>
        {visibleCols.map((key) => {
          const def = ALL_COLUMNS.find((c) => c.key === key)!;
          return (
            <div
              key={key}
              className={`px-2 flex items-center ${
                def.align === "right" ? "justify-end" : def.align === "center" ? "justify-center" : ""
              }`}
            >
              {def.label}
            </div>
          );
        })}
      </div>

      <div
        ref={parentRef}
        className="flex-1 min-h-0 overflow-auto"
        onScroll={(e) => {
          const el = e.currentTarget;
          setScrollTop(el.scrollTop);
          stickToBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 48;
        }}
      >
        {total === 0 ? (
          <div className="pc-empty">
            <div className="w-12 h-12 rounded-2xl border border-dashed border-line flex items-center justify-center text-ink-dim mb-1">
              <span className="text-lg font-semibold tracking-tight">PC</span>
            </div>
            <div className="text-sm text-ink-muted">暂无请求</div>
            <div className="text-2xs text-ink-dim max-w-[280px] text-center leading-relaxed">
              点击「开始抓包」，并开启系统代理或连接手机后，流量会出现在这里
              <br />
              <span className="text-ink-faint">⌘/Ctrl 多选 · Shift 范围选</span>
            </div>
          </div>
        ) : (
          <div style={{ height: total * ROW_HEIGHT, position: "relative" }}>
            <div style={{ height: topPad }} />
            {slice.map((s, i) => {
              const listIndex = start + i;
              const active = props.selectedId === s.id;
              const checked = props.checkedIds.has(s.id);
              return (
                <div
                  key={s.id}
                  role="button"
                  tabIndex={0}
                  onClick={(e) => onRowClick(e, s.id, listIndex)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      props.onSelect(s.id);
                    }
                  }}
                  className={`w-full text-left grid h-[30px] table-row cursor-pointer ${
                    active ? "table-row-active" : ""
                  } ${checked ? "bg-accent/[0.05]" : ""}`}
                  style={{ gridTemplateColumns: template, height: ROW_HEIGHT }}
                >
                  <div
                    className="px-1 flex items-center justify-center"
                    onClick={(e) => {
                      e.stopPropagation();
                      const next = new Set(props.checkedIds);
                      if (next.has(s.id)) next.delete(s.id);
                      else next.add(s.id);
                      props.onCheckedChange(next);
                      lastClicked.current = s.id;
                    }}
                  >
                    {checked ? (
                      <CheckSquare size={13} className="text-accent" />
                    ) : (
                      <Square size={13} className="text-ink-dim" />
                    )}
                  </div>
                  {visibleCols.map((key) => (
                    <div key={key} className="min-w-0 flex">
                      {renderCell(s, key)}
                    </div>
                  ))}
                </div>
              );
            })}
            <div style={{ height: bottomPad }} />
          </div>
        )}
      </div>
    </div>
  );
}
