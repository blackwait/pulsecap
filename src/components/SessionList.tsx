import { useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import { Columns3, CheckSquare, Square } from "lucide-react";
import type { SessionSummary } from "../types";
import { ContextMenu, type CtxItem } from "./ContextMenu";
import {
  ALL_COLUMNS,
  gridTemplate,
  loadColumnWidths,
  loadVisibleColumns,
  resolveWidth,
  saveColumnWidths,
  saveVisibleColumns,
  type ColumnKey,
} from "../lib/columns";

const ROW_HEIGHT = 28;
const OVERSCAN = 14;
const CHECK_COL = 28;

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

export function SessionList(props: {
  sessions: SessionSummary[];
  selectedId?: string | null;
  checkedIds: Set<string>;
  onSelect: (id: string) => void;
  onCheckedChange: (ids: Set<string>) => void;
  autoScroll?: boolean;
  highlightedIds?: Set<string>;
  onContextAction?: (action: string, session: SessionSummary, ids: string[]) => void;
}) {
  const parentRef = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportH, setViewportH] = useState(600);
  const stickToBottom = useRef(true);
  const lastClicked = useRef<string | null>(null);
  const [cols, setCols] = useState<ColumnKey[]>(() => loadVisibleColumns());
  const [widths, setWidths] = useState<Partial<Record<ColumnKey, number>>>(() => loadColumnWidths());
  const [colMenu, setColMenu] = useState(false);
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
    () => `${CHECK_COL}px ${gridTemplate(visibleCols, widths)}`,
    [visibleCols, widths],
  );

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

  useEffect(() => {
    if (!colMenu) return;
    const onDoc = () => setColMenu(false);
    window.addEventListener("click", onDoc);
    return () => window.removeEventListener("click", onDoc);
  }, [colMenu]);

  useEffect(() => {
    const onMove = (e: globalThis.MouseEvent) => {
      const d = dragRef.current;
      if (!d) return;
      const def = ALL_COLUMNS.find((c) => c.key === d.key);
      const nextW = Math.max(def?.minWidth ?? 40, d.startW + (e.clientX - d.startX));
      setWidths((prev) => {
        const merged = { ...prev, [d.key]: nextW };
        return merged;
      });
    };
    const onUp = () => {
      if (!dragRef.current) return;
      dragRef.current = null;
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      setWidths((prev) => {
        saveColumnWidths(prev);
        return prev;
      });
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, []);

  const total = props.sessions.length;
  const HEADER_H = 28;
  const listScrollTop = Math.max(0, scrollTop - HEADER_H);
  const start = Math.max(0, Math.floor(listScrollTop / ROW_HEIGHT) - OVERSCAN);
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
    if (allChecked) props.onCheckedChange(new Set());
    else props.onCheckedChange(new Set(allVisibleIds));
  };

  const toggleCol = (key: ColumnKey) => {
    const def = ALL_COLUMNS.find((c) => c.key === key);
    if (def?.mandatory) return;
    setCols((prev) => {
      const next = prev.includes(key) ? prev.filter((k) => k !== key) : [...prev, key];
      const ordered = ALL_COLUMNS.map((c) => c.key).filter((k) => next.includes(k));
      saveVisibleColumns(ordered);
      return ordered;
    });
  };

  const beginResize = (e: MouseEvent, key: ColumnKey) => {
    e.preventDefault();
    e.stopPropagation();
    dragRef.current = {
      key,
      startX: e.clientX,
      startW: resolveWidth(key, widths),
    };
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";
  };

  const onRowClick = (e: MouseEvent, id: string, indexInList: number) => {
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

  const renderCell = (key: ColumnKey, s: SessionSummary) => {
    switch (key) {
      case "index":
        return (
          <div className="px-1.5 flex items-center justify-end text-2xs text-ink-dim font-mono tabular-nums">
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
            className={`px-1.5 flex items-center justify-end text-micro font-mono tabular-nums font-semibold ${statusClass(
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
          <div className="px-1.5 flex items-center justify-end text-micro font-mono tabular-nums text-ink-secondary">
            {formatMs(s.timings.total_ms)}
          </div>
        );
      case "size":
        return (
          <div className="px-1.5 flex items-center justify-end text-micro font-mono tabular-nums text-ink-secondary">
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
          <div className="px-1.5 flex items-center justify-end text-2xs text-ink-faint font-mono tabular-nums">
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
    // 右键时确保当前行被选中；若已多选且包含该行，则作用于多选
    if (!props.checkedIds.has(s.id)) {
      props.onSelect(s.id);
    } else {
      props.onSelect(s.id);
    }
    setColMenu(false);
    setCtxMenu({ x: e.clientX, y: e.clientY, session: s });
  };

  const targetIds = (): string[] => {
    if (!ctxMenu) return [];
    const s = ctxMenu.session;
    if (props.checkedIds.has(s.id) && props.checkedIds.size > 1) {
      return [...props.checkedIds];
    }
    return [s.id];
  };

  const act = (action: string) => {
    if (!ctxMenu) return;
    const s = ctxMenu.session;
    const ids = targetIds();
    props.onContextAction?.(action, s, ids);
  };

  const ctxItems = (): CtxItem[] => {
    if (!ctxMenu) return [];
    const s = ctxMenu.session;
    const multi = props.checkedIds.has(s.id) && props.checkedIds.size > 1;
    const n = multi ? props.checkedIds.size : 1;
    return [
      {
        type: "item",
        key: "to_workspace",
        label: n > 1 ? `生成请求集合（${n}）` : "转为工作台请求",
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
        disabled: n > 1,
        onClick: () => act("match_api"),
      },
      { type: "sep", key: "sep_workspace" },
      {
        type: "item",
        key: "copy_curl",
        label: "复制 cURL",
        shortcut: "⇧⌘C",
        onClick: () => act("copy_curl"),
      },
      { type: "sep", key: "sep_curl" },
      {
        type: "item",
        key: "copy",
        label: "复制",
        children: [
          { type: "item", key: "copy_url", label: "URL", shortcut: "⌘C", onClick: () => act("copy_url") },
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
        key: "select",
        label: "选择",
        children: [
          { type: "item", key: "select_all", label: "全选", shortcut: "⌘A", onClick: () => act("select_all") },
          { type: "item", key: "select_invert", label: "反选", shortcut: "⇧⌘I", onClick: () => act("select_invert") },
          { type: "sep", key: "sel_sep" },
          { type: "item", key: "select_same_host", label: "相同域名", onClick: () => act("select_same_host") },
          { type: "item", key: "select_same_path", label: "相同路径", onClick: () => act("select_same_path") },
          { type: "item", key: "select_same_url", label: "相同URL", onClick: () => act("select_same_url") },
          { type: "sep", key: "sel_sep2" },
          { type: "item", key: "select_reuse", label: "相同域名与协议", onClick: () => act("select_reuse") },
          { type: "item", key: "select_partial", label: "包含正文", onClick: () => act("select_partial") },
        ],
      },
      {
        type: "item",
        key: "view",
        label: "查看",
        children: [
          { type: "item", key: "view_new_window", label: "新窗口打开", shortcut: "⌘N", onClick: () => act("view_new_window") },
          { type: "item", key: "view_open_url", label: "浏览器打开", onClick: () => act("view_open_url") },
          { type: "sep", key: "view_sep1" },
          { type: "item", key: "copy_url", label: "URL", shortcut: "⌘U", onClick: () => act("copy_url") },
          { type: "item", key: "view_gen_code", label: "生成代码", shortcut: "⌥S", onClick: () => act("view_gen_code") },
          { type: "item", key: "view_qr", label: "复制分享链接", shortcut: "⌥U", onClick: () => act("view_qr") },
          { type: "item", key: "view_app_dir", label: "应用目录", onClick: () => act("view_app_dir") },
          { type: "sep", key: "view_sep2" },
          { type: "item", key: "view_focus_host", label: "仅看该域名", onClick: () => act("view_focus_host") },
          { type: "item", key: "view_filter_host", label: "过滤该域名", onClick: () => act("view_filter_host") },
        ],
      },
      {
        type: "item",
        key: "diff",
        label: "对比",
        children: [
          { type: "item", key: "diff_req", label: "请求", onClick: () => act("diff_req") },
          { type: "item", key: "diff_res", label: "响应", onClick: () => act("diff_res") },
        ],
      },
      { type: "sep", key: "sep_export" },
      {
        type: "item",
        key: "export",
        label: n > 1 ? `导出（${n}）` : "导出",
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
      { type: "item", key: "edit", label: "编辑", shortcut: "⇧⌘⏎", onClick: () => act("edit") },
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
        key: "bookmark",
        label: "书签",
        children: [
          { type: "item", key: "pin_host", label: "置顶域名", onClick: () => act("pin_host") },
          { type: "item", key: "bookmark_add", label: "添加到书签", onClick: () => act("bookmark_add") },
        ],
      },
      { type: "sep", key: "sep_addto" },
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
        label: n > 1 ? `删除（${n}）` : "删除",
        shortcut: "⌫",
        danger: true,
        onClick: () => act("delete"),
      },
    ];
  };

  return (
    <div className="flex-1 w-full min-h-0 flex flex-col bg-surface-0">
      <div className="h-7 shrink-0 border-b border-line-soft bg-surface-1 px-2 flex items-center gap-2">
        <button
          onClick={toggleAll}
          className="pc-btn-ghost h-6 px-1 text-ink-muted"
          title={allChecked ? "取消全选" : "全选当前过滤结果"}
        >
          {allChecked ? (
            <CheckSquare size={13} />
          ) : someChecked ? (
            <CheckSquare size={13} className="opacity-60" />
          ) : (
            <Square size={13} />
          )}
        </button>
        <span className="text-2xs text-ink-faint tabular-nums">
          {props.checkedIds.size > 0 ? `已选 ${props.checkedIds.size}` : `${total} 条`}
        </span>
        <div className="ml-auto relative">
          <button
            onClick={(e) => {
              e.stopPropagation();
              setColMenu((v) => !v);
            }}
            className="pc-btn-ghost h-6 px-2"
            title="列显示"
          >
            <Columns3 size={12} /> 列
          </button>
          {colMenu ? (
            <div
              className="absolute right-0 top-7 z-30 w-44 rounded-md border border-line bg-surface-2 shadow-float p-1.5"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="px-2 py-1 text-2xs text-ink-faint">显示列</div>
              {ALL_COLUMNS.map((c) => {
                const on = cols.includes(c.key);
                return (
                  <label
                    key={c.key}
                    className={`flex items-center gap-2 px-2 py-1 rounded text-micro cursor-pointer hover:bg-surface-3 ${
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

      <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
        <div className="flex-1 min-h-0 overflow-auto" ref={parentRef}
          onScroll={(e) => {
            const el = e.currentTarget;
            setScrollTop(el.scrollTop);
            stickToBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 48;
          }}
        >
          {/* sticky header inside scroll so column resize aligns with body */}
          <div
            className="h-7 sticky top-0 z-10 grid gap-0 border-b border-line-soft bg-surface-1 text-2xs font-medium text-ink-faint"
            style={{ gridTemplateColumns: template, minWidth: "max-content", width: "100%" }}
          >
            <div className="px-1 flex items-center justify-center">
              <button onClick={toggleAll} className="text-ink-faint hover:text-ink-primary" title="全选">
                {allChecked ? <CheckSquare size={12} /> : <Square size={12} />}
              </button>
            </div>
            {visibleCols.map((key) => {
              const def = ALL_COLUMNS.find((c) => c.key === key)!;
              return (
                <div
                  key={key}
                  className={`relative px-1.5 flex items-center select-none ${
                    def.align === "right"
                      ? "justify-end"
                      : def.align === "center"
                        ? "justify-center"
                        : ""
                  }`}
                >
                  <span className="truncate">{def.label}</span>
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
                <span className="text-ink-faint">⌘/Ctrl 多选 · Shift 范围选</span>
              </div>
            </div>
          ) : (
            <div style={{ height: total * ROW_HEIGHT, position: "relative", minWidth: "max-content", width: "100%" }}>
              <div style={{ height: topPad }} />
              {slice.map((s, i) => {
                const listIndex = start + i;
                const active = props.selectedId === s.id;
                const checked = props.checkedIds.has(s.id);
                const hi = props.highlightedIds?.has(s.id);
                return (
                  <div
                    key={s.id}
                    role="button"
                    tabIndex={0}
                    onClick={(e) => onRowClick(e, s.id, listIndex)}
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
                        <CheckSquare size={12} className="text-accent" />
                      ) : (
                        <Square size={12} className="text-ink-dim" />
                      )}
                    </div>
                    {visibleCols.map((key) => (
                      <div key={key} className="min-w-0 flex">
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
