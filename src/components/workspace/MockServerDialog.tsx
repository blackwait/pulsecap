import { useEffect, useRef, useState } from "react";
import { Play, RefreshCw, ServerCog, Square, Trash2, X } from "lucide-react";
import * as api from "../../lib/tauri";
import type { MockRequestLog, MockServerStatus, WorkspaceTree } from "../../workspaceTypes";

const stopped: MockServerStatus = { running: false, address: "", collection_id: null, log_count: 0 };

export function MockServerDialog(props: {
  tree: WorkspaceTree;
  onClose: () => void;
  onOpenApi: (id: string) => Promise<void>;
  onToast: (message: string) => void;
}) {
  const [port, setPort] = useState(9090);
  const [collectionId, setCollectionId] = useState("");
  const [status, setStatus] = useState<MockServerStatus>(stopped);
  const [statusReady, setStatusReady] = useState(false);
  const [statusError, setStatusError] = useState<string | null>(null);
  const [logs, setLogs] = useState<MockRequestLog[]>([]);
  const [loading, setLoading] = useState(false);
  const operationRef = useRef(false);
  // 轮询与手动刷新并发时以最新一次为准，过期响应直接丢弃（防后发先至）
  const reloadVersion = useRef(0);

  const reload = async (force = false) => {
    if (operationRef.current && !force) return;
    const version = ++reloadVersion.current;
    try {
      const [nextStatus, nextLogs] = await Promise.all([api.wsGetMockStatus(), api.wsListMockLogs()]);
      if (version !== reloadVersion.current) return;
      setStatus(nextStatus);
      setStatusReady(true);
      setStatusError(null);
      setLogs(nextLogs);
      if (nextStatus.collection_id) setCollectionId(nextStatus.collection_id);
    } catch (error) {
      if (version === reloadVersion.current) {
        setStatusError(`Mock 状态刷新失败：${String(error)}`);
      }
    }
  };

  useEffect(() => {
    void reload();
    const timer = window.setInterval(() => void reload(), 2000);
    return () => window.clearInterval(timer);
  }, []);

  const start = async () => {
    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      props.onToast("Mock Server 端口必须在 1 到 65535 之间");
      return;
    }
    setLoading(true);
    operationRef.current = true;
    try {
      const nextStatus = await api.wsStartMockServer({ port, collection_id: collectionId || null });
      setStatus(nextStatus);
      props.onToast(`Mock Server 已启动：${nextStatus.address}`);
    } catch (error) {
      props.onToast(String(error));
    } finally {
      operationRef.current = false;
      setLoading(false);
    }
  };

  const stop = async () => {
    setLoading(true);
    operationRef.current = true;
    try {
      await api.wsStopMockServer();
      await reload(true);
      props.onToast("Mock Server 已停止");
    } catch (error) {
      props.onToast(`停止 Mock Server 失败：${String(error)}`);
    } finally {
      operationRef.current = false;
      setLoading(false);
    }
  };

  const clearLogs = async () => {
    setLoading(true);
    operationRef.current = true;
    try {
      await api.wsClearMockLogs();
      setLogs([]);
      props.onToast("Mock 请求日志已清空");
    } catch (error) {
      props.onToast(`清空 Mock 日志失败：${String(error)}`);
    } finally {
      operationRef.current = false;
      setLoading(false);
    }
  };

  const openLogApi = async (apiId?: string | null) => {
    if (!apiId) return;
    try {
      await props.onOpenApi(apiId);
    } catch (error) {
      props.onToast(`打开接口失败：${String(error)}`);
    }
  };

  return (
    <div className="fixed inset-0 z-[120] flex items-center justify-center bg-black/55" onMouseDown={() => {
      if (!loading) props.onClose();
    }}>
      <div className="flex h-[min(650px,84vh)] w-[min(820px,92vw)] flex-col border border-line-strong bg-surface-1 shadow-2xl" onMouseDown={(event) => event.stopPropagation()}>
        <div className="flex h-10 items-center border-b border-line-soft px-3">
          <ServerCog size={15} className="mr-2 text-accent" />
          <span className="text-[12px] font-semibold">Mock Server</span>
          <span className={`ml-3 h-1.5 w-1.5 rounded-full ${status.running ? "bg-emerald-400" : "bg-ink-dim"}`} />
          <span className="ml-1.5 text-[10px] text-ink-faint">{!statusReady ? "读取状态中…" : status.running ? status.address : "已停止"}</span>
          <button className="ml-auto p-1 text-ink-faint hover:text-ink-primary disabled:opacity-50" disabled={loading} onClick={props.onClose} title="关闭"><X size={15} /></button>
        </div>
        {statusError ? <div className="shrink-0 border-b border-rose-200 bg-rose-50 px-3 py-1.5 text-[11px] text-rose-700">{statusError}</div> : null}
        <div className="grid shrink-0 grid-cols-[1fr_110px_auto] items-end gap-2 border-b border-line-soft p-3">
          <label>
            <span className="mb-1 block text-[10px] text-ink-faint">集合范围</span>
            <select disabled={status.running || !statusReady} className="pc-input !h-7 !text-[11px]" value={collectionId} onChange={(event) => setCollectionId(event.target.value)}>
              <option value="">全部集合</option>
              {props.tree.collections.map((collection) => <option key={collection.id} value={collection.id}>{collection.name}</option>)}
            </select>
          </label>
          <label>
            <span className="mb-1 block text-[10px] text-ink-faint">本地端口</span>
            <input disabled={status.running || !statusReady} type="number" min={1} max={65535} className="pc-input !h-7 !text-[11px]" value={port} onChange={(event) => setPort(Number(event.target.value))} />
          </label>
          {status.running ? (
            <button className="pc-btn-danger !h-7" disabled={loading} onClick={() => void stop()}><Square size={11} /> 停止</button>
          ) : (
            <button className="pc-btn-primary !h-7" disabled={loading || !statusReady} onClick={() => void start()}>{loading ? <RefreshCw size={11} className="animate-spin" /> : <Play size={11} />} 启动</button>
          )}
        </div>
        <div className="flex h-8 shrink-0 items-center border-b border-line-soft px-3 text-[10px] text-ink-faint">
          请求日志 · {logs.length}
          <button
            className="ml-auto flex items-center gap-1 text-ink-faint hover:text-rose-300"
            disabled={loading || logs.length === 0}
            onClick={() => void clearLogs()}
          >
            <Trash2 size={11} /> 清空
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-auto">
          {logs.map((log) => (
            <button
              key={log.id}
              className="grid w-full grid-cols-[80px_55px_1fr_55px_130px_65px] items-center gap-2 border-b border-line-soft px-3 py-1.5 text-left text-[10px] hover:bg-white/[0.03]"
              disabled={!log.api_id}
              title={log.api_id ? "打开匹配的接口" : "该请求未匹配接口"}
              onClick={() => void openLogApi(log.api_id)}
            >
              <span className="text-ink-faint">{new Date(log.timestamp_ms).toLocaleTimeString()}</span>
              <span className="font-semibold text-accent">{log.method}</span>
              <span className="truncate font-mono text-ink-secondary">{log.path}</span>
              <span className={log.status >= 400 ? "text-rose-300" : "text-emerald-300"}>{log.status}</span>
              <span className="truncate text-ink-faint">{log.example_name || log.api_name || "未匹配"}</span>
              <span className="text-right text-ink-faint">{log.elapsed_ms} ms</span>
            </button>
          ))}
          {logs.length === 0 ? <div className="pc-empty h-full text-[11px]">{!statusReady ? "正在读取 Mock 状态…" : "暂无 Mock 请求"}</div> : null}
        </div>
      </div>
    </div>
  );
}
