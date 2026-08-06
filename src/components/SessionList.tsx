import { useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { ArrowDown, ArrowUp, Search, X } from "lucide-react";
import type { SessionSummary } from "../types";
import { ContextMenu, type CtxItem } from "./ContextMenu";
import {
  ALL_COLUMNS,
  gridTemplate,
  loadColumnWidths,
  loadVisibleColumns,
  resolveWidth,
  saveColumnWidths,
  type ColumnKey,
} from "../lib/columns";

const ROW_HEIGHT = 28;
const OVERSCAN = 14;
type SortDirection = "asc" | "desc";

function statusClass(status?: number | null) {
  if (!status) return "text-ink-faint";
  return `status-${Math.floor(status / 100)}`;
}

function formatMs(ms?: number | null) {
  if (ms == null) return "—";
  if (ms < 1000) return `${(ms / 1000).toFixed(4)}`.replace(/0+$/, "").replace(/\.$/, "") || "0";
  return `${(ms / 1000).toFixed(2)}s`;
}

function formatSize(n: number) {
  if (!n) return "—";
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(2)} KB`;
  return `${(n / 1024 / 1024).toFixed(2)} MB`;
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

function sortValue(session: SessionSummary, key: ColumnKey): string | number | null | undefined {
  switch (key) {
    case "index":
      return session.index;
    case "method":
      return session.method.toUpperCase();
    case "status":
      return session.status;
    case "host":
      return session.host;
    case "path":
      return session.path || "/";
    case "process":
      return session.process_name;
    case "remote":
      return session.remote_ip;
    case "time":
      return session.timings.total_ms;
    case "size":
      return session.res_size || session.req_size;
    case "source":
      return sourceLabel(session.source);
    case "at":
      return session.started_at;
  }
}

function compareSortValues(
  left: string | number | null | undefined,
  right: string | number | null | undefined,
  direction: SortDirection,
) {
  const leftEmpty = left == null || left === "";
  const rightEmpty = right == null || right === "";
  if (leftEmpty || rightEmpty) {
    if (leftEmpty && rightEmpty) return 0;
    return leftEmpty ? 1 : -1;
  }
  const compared =
    typeof left === "number" && typeof right === "number"
      ? left - right
      : String(left).localeCompare(String(right), undefined, {
          numeric: true,
          sensitivity: "base",
        });
  return compared * (direction === "asc" ? 1 : -1);
}

export function SessionList(props: {
  sessions: SessionSummary[];
  selectedId?: string | null;
  onSelect: (id: string) => void;
  filter: string;
  onFilter: (value: string) => void;
  autoScroll?: boolean;
  highlightedIds?: Set<string>;
  onContextAction?: (action: string, session: SessionSummary, ids: string[]) => void;
}) {
  const isMac = /mac/i.test(navigator.platform);
  const parentRef = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const scrollFrameRef = useRef<number | null>(null);
  const pendingScrollTopRef = useRef(0);
  const [viewportH, setViewportH] = useState(600);
  const stickToBottom = useRef(true);
  const [sort, setSort] = useState<{ key: ColumnKey; direction: SortDirection }>({
    key: "index",
    direction: "asc",
  });
  const [cols] = useState<ColumnKey[]>(() => loadVisibleColumns());
  const [widths, setWidths] = useState<Partial<Record<ColumnKey, number>>>(() => loadColumnWidths());
  const widthsRef = useRef(widths);
  const resizeFrameRef = useRef<number | null>(null);
  const [ctxMenu, setCtxMenu] = useState<{
    x: number;
    y: number;
    session: SessionSummary;
  } | null>(null);
  const dragRef = useRef<{
    key: ColumnKey;
    startX: number;
    startW: number;
  } | null>(null);

  const visibleCols = cols;
  const template = useMemo(
    () => gridTemplate(visibleCols, widths),
    [visibleCols, widths],
  );
  const sortedSessions = useMemo(() => {
    if (sort.key === "index") {
      return sort.direction === "asc" ? props.sessions : [...props.sessions].reverse();
    }
    return [...props.sessions].sort((left, right) => {
      const compared = compareSortValues(
        sortValue(left, sort.key),
        sortValue(right, sort.key),
        sort.direction,
      );
      if (compared !== 0) return compared;
      return left.index - right.index;
    });
  }, [props.sessions, sort]);

  useEffect(() => {
    const el = parentRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setViewportH(el.clientHeight));
    ro.observe(el);
    setViewportH(el.clientHeight);
    return () => ro.disconnect();
  }, []);

  useEffect(() => () => {
    if (scrollFrameRef.current !== null) {
      window.cancelAnimationFrame(scrollFrameRef.current);
    }
    if (resizeFrameRef.current !== null) {
      window.cancelAnimationFrame(resizeFrameRef.current);
    }
  }, []);

  useEffect(() => {
    if (!props.autoScroll) return;
    if (sort.key !== "index") return;
    const el = parentRef.current;
    if (!el) return;
    if (stickToBottom.current) {
      el.scrollTop = sort.direction === "desc" ? 0 : el.scrollHeight;
    }
  }, [props.sessions.length, props.autoScroll, sort]);

  useEffect(() => {
    const onMove = (e: globalThis.MouseEvent) => {
      const d = dragRef.current;
      if (!d) return;
      const def = ALL_COLUMNS.find((c) => c.key === d.key);
      const nextW = Math.max(def?.minWidth ?? 40, d.startW + (e.clientX - d.startX));
      widthsRef.current = { ...widthsRef.current, [d.key]: nextW };
      if (resizeFrameRef.current !== null) return;
      resizeFrameRef.current = window.requestAnimationFrame(() => {
        resizeFrameRef.current = null;
        setWidths(widthsRef.current);
      });
    };
    const onUp = () => {
      if (!dragRef.current) return;
      dragRef.current = null;
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      if (resizeFrameRef.current !== null) {
        window.cancelAnimationFrame(resizeFrameRef.current);
        resizeFrameRef.current = null;
      }
      setWidths(widthsRef.current);
      saveColumnWidths(widthsRef.current);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, []);

  const total = sortedSessions.length;
  const HEADER_H = 28;
  const listScrollTop = Math.max(0, scrollTop - HEADER_H);
  const start = Math.max(0, Math.floor(listScrollTop / ROW_HEIGHT) - OVERSCAN);
  const visibleCount = Math.ceil(viewportH / ROW_HEIGHT) + OVERSCAN * 2;
  const end = Math.min(total, start + visibleCount);
  const slice = useMemo(() => sortedSessions.slice(start, end), [sortedSessions, start, end]);
  const topPad = start * ROW_HEIGHT;
  const bottomPad = Math.max(0, (total - end) * ROW_HEIGHT);

  const beginResize = (e: MouseEvent, key: ColumnKey) => {
    e.preventDefault();
    e.stopPropagation();
    dragRef.current = {
      key,
      startX: e.clientX,
      startW: resolveWidth(key, widthsRef.current),
    };
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";
  };

  const onRowClick = (id: string) => {
    props.onSelect(id);
  };

  const toggleSort = (key: ColumnKey) => {
    stickToBottom.current = true;
    setSort((current) => ({
      key,
      direction:
        current.key === key && current.direction === "asc" ? "desc" : "asc",
    }));
  };

  const renderCell = (key: ColumnKey, s: SessionSummary) => {
    switch (key) {
      case "index":
        return (
          <div className="px-1.5 flex items-center text-2xs text-ink-dim font-mono tabular-nums">
            {s.index}
          </div>
        );
      case "method":
        return (
          <div
            className={`px-1.5 flex items-center text-micro font-bold font-mono method-${s.method.toUpperCase()}`}
          >
            {s.method}
          </div>
        );
      case "status":
        return (
          <div
            className={`px-1.5 flex items-center text-micro font-mono tabular-nums font-semibold ${statusClass(
              s.status,
            )}`}
          >
            {s.status ?? "—"}
          </div>
        );
      case "host":
        return (
          <div className="px-1.5 flex items-center min-w-0">
            <span className="truncate font-mono text-[11.5px] text-ink-primary" title={s.host}>
              {s.host}
            </span>
          </div>
        );
      case "path":
        return (
          <div className="px-1.5 flex items-center min-w-0">
            <span className="truncate font-mono text-[11.5px] text-ink-secondary" title={s.url}>
              {s.path || "/"}
            </span>
          </div>
        );
      case "process":
        return (
          <div className="px-1.5 flex items-center min-w-0">
            <span className="truncate text-[11.5px] text-ink-secondary" title={s.process_name || ""}>
              {s.process_name || "—"}
            </span>
          </div>
        );
      case "remote":
        return (
          <div className="px-1.5 flex items-center min-w-0">
            <span className="truncate font-mono text-[11.5px] text-ink-secondary">
              {s.remote_ip || "—"}
            </span>
          </div>
        );
      case "time":
        return (
          <div className="px-1.5 flex items-center text-micro font-mono tabular-nums text-ink-secondary">
            {formatMs(s.timings.total_ms)}
          </div>
        );
      case "size":
        return (
          <div className="px-1.5 flex items-center text-micro font-mono tabular-nums text-ink-secondary">
            {formatSize(s.res_size || s.req_size)}
          </div>
        );
      case "source":
        return (
          <div className="px-1.5 flex items-center">
            <span className={`source-pill ${sourceClass(s.source)}`}>{sourceLabel(s.source)}</span>
          </div>
        );
      case "at":
        return (
          <div className="px-1.5 flex items-center text-2xs text-ink-faint font-mono tabular-nums">
            {timeLabel(s.started_at)}
          </div>
        );
      default:
        return null;
    }
  };

  const openContext = (e: MouseEvent, s: SessionSummary) => {
    e.preventDefault();
    e.stopPropagation();
    props.onSelect(s.id);
    setCtxMenu({ x: e.clientX, y: e.clientY, session: s });
  };

  const act = (action: string) => {
    if (!ctxMenu) return;
    const s = ctxMenu.session;
    props.onContextAction?.(action, s, [s.id]);
  };

  const ctxItems = (): CtxItem[] => {
    if (!ctxMenu) return [];
    return [
      {
        type: "item",
        key: "to_workspace",
        label: "转为工作台请求",
        onClick: () => act("to_workspace"),
      },
      {
        type: "item",
        key: "add_to_collection",
        label: "加入现有集合",
        onClick: () => act("add_to_collection"),
      },
      {
        type: "item",
        key: "match_api",
        label: "匹配到 Java 接口",
        onClick: () => act("match_api"),
      },
      { type: "sep", key: "sep_workspace" },
      {
        type: "item",
        key: "copy_curl",
        label: "复制 cURL",
        shortcut: isMac ? "⇧⌘C" : "Ctrl+Shift+C",
        onClick: () => act("copy_curl"),
      },
      { type: "sep", key: "sep_curl" },
      {
        type: "item",
        key: "copy",
        label: "复制",
        children: [
          { type: "item", key: "copy_url", label: "URL", shortcut: isMac ? "⌘C" : "Ctrl+C", onClick: () => act("copy_url") },
          { type: "item", key: "copy_host", label: "域名", onClick: () => act("copy_host") },
          { type: "item", key: "copy_path", label: "路径", onClick: () => act("copy_path") },
          { type: "sep", key: "copy_sep1" },
          { type: "item", key: "copy_remote", label: "来源 IP", onClick: () => act("copy_remote") },
          { type: "item", key: "copy_client_ip", label: "客户端IP", onClick: () => act("copy_client_ip") },
          { type: "item", key: "copy_server_addr", label: "服务器地址", onClick: () => act("copy_server_addr") },
          { type: "item", key: "copy_client_addr", label: "客户端地址", onClick: () => act("copy_client_addr") },
          { type: "sep", key: "copy_sep2" },
          { type: "item", key: "copy_line", label: "行", onClick: () => act("copy_line") },
          { type: "item", key: "copy_method", label: "方法", onClick: () => act("copy_method") },
          { type: "item", key: "copy_status", label: "状态码", onClick: () => act("copy_status") },
          { type: "item", key: "copy_note", label: "备注", onClick: () => act("copy_note") },
        ],
      },
      {
        type: "item",
        key: "view",
        label: "查看",
        children: [
          { type: "item", key: "view_new_window", label: "新窗口打开", shortcut: isMac ? "⌘N" : "Ctrl+N", onClick: () => act("view_new_window") },
          { type: "item", key: "view_open_url", label: "浏览器打开", onClick: () => act("view_open_url") },
          { type: "sep", key: "view_sep1" },
          { type: "item", key: "copy_url", label: "URL", shortcut: isMac ? "⌘U" : "Ctrl+U", onClick: () => act("copy_url") },
          { type: "item", key: "view_gen_code", label: "生成代码", shortcut: isMac ? "⌥S" : "Alt+S", onClick: () => act("view_gen_code") },
          { type: "item", key: "view_qr", label: "复制分享链接", shortcut: isMac ? "⌥U" : "Alt+U", onClick: () => act("view_qr") },
          { type: "item", key: "view_app_dir", label: "应用目录", onClick: () => act("view_app_dir") },
          { type: "sep", key: "view_sep2" },
          { type: "item", key: "view_focus_host", label: "仅看该域名", onClick: () => act("view_focus_host") },
          { type: "item", key: "view_filter_host", label: "过滤该域名", onClick: () => act("view_filter_host") },
        ],
      },
      { type: "sep", key: "sep_export" },
      {
        type: "item",
        key: "export",
        label: "导出",
        children: [
          { type: "item", key: "export_req", label: "请求", onClick: () => act("export_req") },
          { type: "item", key: "copy_req_headers", label: "请求头", onClick: () => act("copy_req_headers") },
          { type: "item", key: "copy_req_body", label: "请求体", onClick: () => act("copy_req_body") },
          { type: "sep", key: "exp_sep1" },
          { type: "item", key: "export_res", label: "响应", onClick: () => act("export_res") },
          { type: "item", key: "copy_res_headers", label: "响应头", onClick: () => act("copy_res_headers") },
          { type: "item", key: "copy_res_body", label: "响应体", onClick: () => act("copy_res_body") },
          { type: "sep", key: "exp_sep2" },
          { type: "item", key: "copy_req_res", label: "请求 + 响应", onClick: () => act("copy_req_res") },
          { type: "sep", key: "exp_sep3" },
          { type: "item", key: "export_curl", label: "cURL 文本", onClick: () => act("export_curl") },
          { type: "item", key: "export_csv", label: "CSV", onClick: () => act("export_csv") },
          { type: "item", key: "export_har", label: "HAR", onClick: () => act("export_har") },
        ],
      },
      { type: "item", key: "share", label: "复制分享内容", onClick: () => act("share") },
      { type: "sep", key: "sep_edit" },
      { type: "item", key: "edit", label: "编辑", shortcut: isMac ? "⇧⌘⏎" : "Ctrl+Shift+Enter", onClick: () => act("edit") },
      {
        type: "item",
        key: "resend",
        label: "重发",
        children: [
          { type: "item", key: "resend_as_is", label: "原样重发", onClick: () => act("resend_as_is") },
          { type: "item", key: "resend_edit", label: "编辑后重发", onClick: () => act("resend_edit") },
        ],
      },
      { type: "item", key: "note", label: "添加备注", onClick: () => act("note") },
      { type: "sep", key: "sep_ssl" },
      {
        type: "item",
        key: "ssl_proxy",
        label: "SSL代理",
        children: [
          { type: "item", key: "ssl_enable_host", label: "启用该域名", onClick: () => act("ssl_enable_host") },
          { type: "item", key: "ssl_disable_host", label: "禁用该域名", onClick: () => act("ssl_disable_host") },
        ],
      },
      { type: "sep", key: "sep_tools" },
      { type: "item", key: "mirror", label: "镜像", onClick: () => act("mirror") },
      {
        type: "item",
        key: "gateway",
        label: "网关",
        children: [
          { type: "item", key: "gateway_host", label: "Hosts 改写", onClick: () => act("gateway_host") },
          { type: "item", key: "gateway_map", label: "映射到本地", onClick: () => act("gateway_map") },
        ],
      },
      { type: "item", key: "script", label: "生成工作台脚本", onClick: () => act("script") },
      {
        type: "item",
        key: "rewrite",
        label: "重写",
        children: [
          { type: "item", key: "rewrite_add", label: "新增重写规则", onClick: () => act("rewrite_add") },
        ],
      },
      { type: "item", key: "breakpoint", label: "暂停后续采集", onClick: () => act("breakpoint") },
      { type: "sep", key: "sep_mark" },
      { type: "item", key: "highlight", label: "高亮", onClick: () => act("highlight") },
      {
        type: "item",
        key: "addto",
        label: "添加到",
        children: [
          { type: "item", key: "addto_collection", label: "加入集合", onClick: () => act("addto_collection") },
        ],
      },
      {
        type: "item",
        key: "delete",
        label: "删除",
        shortcut: "⌫",
        danger: true,
        onClick: () => act("delete"),
      },
    ];
  };

  return (
    <div className="flex-1 w-full min-h-0 flex flex-col bg-surface-0">
      <div className="pc-session-filter-row shrink-0 border-b border-line-soft bg-surface-1 px-2 flex items-center">
        <div className="relative w-full">
          <Search
            size={13}
            className="absolute left-2.5 top-1/2 -translate-y-1/2 text-ink-faint pointer-events-none"
          />
          <input
            value={props.filter}
            onChange={(event) => props.onFilter(event.target.value)}
            placeholder="过滤接口，如 /resume/v1"
            className="pc-input h-7 !pl-8 !pr-8 text-micro font-mono"
            aria-label="模糊过滤会话接口"
          />
          {props.filter ? (
          <button
            type="button"
            className="absolute right-1 top-1/2 -translate-y-1/2 pc-btn-icon !h-5 !w-5"
            title="清空过滤条件"
            aria-label="清空过滤条件"
            onClick={() => props.onFilter("")}
          >
            <X size={12} />
          </button>
          ) : null}
        </div>
      </div>

      <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
        <div className="flex-1 min-h-0 overflow-auto" ref={parentRef}
          onScroll={(e) => {
            const el = e.currentTarget;
            pendingScrollTopRef.current = el.scrollTop;
            if (scrollFrameRef.current === null) {
              scrollFrameRef.current = window.requestAnimationFrame(() => {
                scrollFrameRef.current = null;
                setScrollTop(pendingScrollTopRef.current);
              });
            }
            stickToBottom.current = sort.key === "index" && (
              sort.direction === "desc"
                ? el.scrollTop < 48
                : el.scrollHeight - el.scrollTop - el.clientHeight < 48
            );
          }}
        >
          {/* sticky header inside scroll so column resize aligns with body */}
          <div
            className="h-7 sticky top-0 z-10 grid gap-0 border-b border-line-soft bg-surface-1 text-2xs font-medium text-ink-faint"
            style={{ gridTemplateColumns: template, minWidth: "max-content", width: "100%" }}
          >
            {visibleCols.map((key) => {
              const def = ALL_COLUMNS.find((c) => c.key === key)!;
              return (
                <div
                  key={key}
                  className="pc-session-header-cell relative px-1.5 flex items-center select-none"
                >
                  <button
                    type="button"
                    className={`pc-session-sort-button ${sort.key === key ? "is-active" : ""}`}
                    onClick={() => toggleSort(key)}
                    title={
                      sort.key === key && sort.direction === "asc"
                        ? `${def.label}切换为倒序`
                        : `${def.label}按升序排列`
                    }
                    aria-label={`${def.label}${
                      sort.key === key
                        ? sort.direction === "asc" ? "升序" : "倒序"
                        : "未排序"
                    }，点击排序`}
                  >
                    <span className="truncate">{def.label}</span>
                    <span className={`pc-session-sort-icon ${sort.key === key ? "" : "is-hidden"}`}>
                      {sort.direction === "asc" ? <ArrowUp size={11} /> : <ArrowDown size={11} />}
                    </span>
                  </button>
                  <div
                    className="pc-col-resizer"
                    onMouseDown={(e) => beginResize(e, key)}
                    title="拖动调整列宽"
                  />
                </div>
              );
            })}
          </div>

          {total === 0 ? (
            <div className="pc-empty">
              <div className="w-11 h-11 rounded-xl border border-dashed border-line flex items-center justify-center text-ink-dim mb-1">
                <span className="text-sm font-semibold tracking-tight">PC</span>
              </div>
              <div className="text-sm text-ink-muted">暂无请求</div>
              <div className="text-2xs text-ink-dim max-w-[280px] text-center leading-relaxed">
                点击「开始抓包」，并开启系统代理或连接手机后，流量会出现在这里
                <br />
                <span className="text-ink-faint">点击请求可查看完整详情</span>
              </div>
            </div>
          ) : (
            <div style={{ height: total * ROW_HEIGHT, position: "relative", minWidth: "max-content", width: "100%" }}>
              <div style={{ height: topPad }} />
              {slice.map((s) => {
                const active = props.selectedId === s.id;
                const hi = props.highlightedIds?.has(s.id);
                return (
                  <div
                    key={s.id}
                    role="button"
                    tabIndex={0}
                    onClick={() => onRowClick(s.id)}
                    onContextMenu={(e) => openContext(e, s)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        props.onSelect(s.id);
                      }
                    }}
                    className={`w-full text-left grid h-[28px] table-row cursor-pointer ${
                      active ? "table-row-active" : ""
                    } ${hi ? "table-row-highlight" : ""}`}
                    style={{ gridTemplateColumns: template }}
                  >
                    {visibleCols.map((key) => (
                      <div key={key} className="pc-session-cell pc-session-data-cell min-w-0 flex">
                        {renderCell(key, s)}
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

      {ctxMenu ? (
        <ContextMenu
          x={ctxMenu.x}
          y={ctxMenu.y}
          items={ctxItems()}
          onClose={() => setCtxMenu(null)}
        />
      ) : null}
    </div>
  );
}
