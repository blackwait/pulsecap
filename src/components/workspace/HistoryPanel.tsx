import { RefreshCw, RotateCw, Search, Trash2 } from "lucide-react";
import type { HistoryEntry } from "../../workspaceTypes";
import { METHOD_COLORS } from "../../workspaceTypes";

export function HistoryPanel(props: {
  items: HistoryEntry[];
  query: string;
  loading: boolean;
  onQueryChange: (query: string) => void;
  onRefresh: () => void;
  onOpen: (entry: HistoryEntry) => void;
  onResend: (entry: HistoryEntry) => void;
  onClear: () => void;
}) {
  return (
    <div className="flex flex-col h-full min-h-0">
      <div className="px-2 py-2 border-b border-line-soft shrink-0">
        <div className="flex items-center gap-1.5">
          <div className="relative flex-1 min-w-0">
            <Search
              size={12}
              className="absolute left-2 top-1/2 -translate-y-1/2 text-ink-faint pointer-events-none"
            />
            <input
              className="pc-input !h-7 !pl-7 !text-[11px]"
              placeholder="搜索名称、URL、方法、状态"
              value={props.query}
              onChange={(event) => props.onQueryChange(event.target.value)}
            />
          </div>
          <button
            className="pc-btn-icon !w-7 !h-7"
            title="刷新历史"
            onClick={props.onRefresh}
          >
            <RefreshCw size={12} className={props.loading ? "animate-spin" : ""} />
          </button>
          <button
            className="pc-btn-icon !w-7 !h-7 hover:!text-rose-300"
            title="清空历史"
            disabled={props.items.length === 0}
            onClick={props.onClear}
          >
            <Trash2 size={12} />
          </button>
        </div>
      </div>

      <div className="flex-1 min-h-0 overflow-auto py-1">
        {!props.loading && props.items.length === 0 ? (
          <div className="pc-empty !min-h-[120px] text-[11px]">
            {props.query ? "没有匹配的历史记录" : "暂无请求历史"}
          </div>
        ) : null}
        {props.items.map((entry) => (
          <div
            key={entry.id}
            className="group grid grid-cols-[38px_minmax(0,1fr)_28px] gap-1 items-center min-h-[46px] px-2 py-1 border-b border-line-soft/60 hover:bg-white/[0.04] cursor-pointer"
            onClick={() => props.onOpen(entry)}
            title={entry.url}
          >
            <span
              className="text-[9px] font-bold tabular-nums"
              style={{ color: METHOD_COLORS[entry.method] || "#a0a0a0" }}
            >
              {entry.method}
            </span>
            <div className="min-w-0">
              <div className="flex items-center gap-1.5 min-w-0">
                <span className="text-[11px] truncate flex-1">{entry.name}</span>
                <Status status={entry.status} error={!!entry.error} />
              </div>
              <div className="flex items-center gap-1.5 mt-0.5 text-[9px] text-ink-faint min-w-0">
                <span className="shrink-0 tabular-nums">{formatTime(entry.started_at)}</span>
                <span className="truncate font-mono">{entry.url}</span>
                {entry.total_ms != null ? (
                  <span className="ml-auto shrink-0 tabular-nums">{entry.total_ms.toFixed(0)}ms</span>
                ) : null}
              </div>
            </div>
            <button
              className="pc-btn-icon !w-6 !h-6 opacity-0 group-hover:opacity-100"
              title="重新发送"
              onClick={(event) => {
                event.stopPropagation();
                props.onResend(entry);
              }}
            >
              <RotateCw size={11} />
            </button>
          </div>
        ))}
      </div>
    </div>
  );
}

function Status(props: { status?: number | null; error: boolean }) {
  if (props.error) return <span className="text-[9px] text-rose-300 shrink-0">ERR</span>;
  if (props.status == null) return null;
  const color =
    props.status >= 500
      ? "text-rose-300"
      : props.status >= 400
        ? "text-amber-300"
        : props.status >= 300
          ? "text-accent"
          : "text-run";
  return <span className={`text-[9px] font-semibold tabular-nums shrink-0 ${color}`}>{props.status}</span>;
}

function formatTime(timestamp: number) {
  return new Date(timestamp).toLocaleString("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  });
}
