import { useEffect, useMemo, useRef, useState } from "react";
import {
  CheckCircle2,
  Copy,
  Download,
  FileUp,
  Play,
  RotateCcw,
  Square,
  X,
  XCircle,
} from "lucide-react";
import * as api from "../../lib/tauri";
import { writeClipboard } from "../../lib/clipboard";
import type {
  RunnerConfig,
  RunnerDataFormat,
  RunnerProgress,
  RunnerReport,
  WorkspaceTree,
} from "../../workspaceTypes";

export function RunnerDialog(props: {
  tree: WorkspaceTree;
  collectionId: string;
  folderId: string | null;
  onClose: () => void;
  onToast: (message: string) => void;
}) {
  const [iterations, setIterations] = useState(1);
  const [delayMs, setDelayMs] = useState(0);
  const [stopOnFailure, setStopOnFailure] = useState(false);
  const [dataFormat, setDataFormat] = useState<RunnerDataFormat>("none");
  const [dataText, setDataText] = useState("");
  const [dataName, setDataName] = useState("");
  const [running, setRunning] = useState(false);
  const [activeRunId, setActiveRunId] = useState<string | null>(null);
  const [progress, setProgress] = useState<RunnerProgress | null>(null);
  const [report, setReport] = useState<RunnerReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);

  const target = useMemo(
    () => runnerTarget(props.tree, props.collectionId, props.folderId),
    [props.tree, props.collectionId, props.folderId],
  );

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void api.onRunnerProgress((next) => {
      if (!disposed && next.run_id === activeRunId) setProgress(next);
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [activeRunId]);

  const makeConfig = (runId: string): RunnerConfig => ({
    run_id: runId,
    collection_id: props.collectionId,
    folder_id: props.folderId,
    iterations: Math.max(1, Math.min(1000, Math.trunc(iterations) || 1)),
    delay_ms: Math.max(0, Math.min(60000, Math.trunc(delayMs) || 0)),
    stop_on_failure: stopOnFailure,
    data_format: dataFormat,
    data_text: dataText,
  });

  const run = async () => {
    if (target.apiCount === 0) {
      props.onToast("当前范围没有可运行的接口");
      return;
    }
    const runId = uid();
    const config = makeConfig(runId);
    setActiveRunId(runId);
    setRunning(true);
    setReport(null);
    setError(null);
    setProgress({
      run_id: runId,
      completed: 0,
      total: target.apiCount * config.iterations,
      iteration: 1,
      current_name: "",
    });
    try {
      setReport(await api.wsRunCollection(config));
    } catch (runError) {
      setError(String(runError));
    } finally {
      setRunning(false);
      setActiveRunId(null);
    }
  };

  const cancel = async () => {
    if (!activeRunId) return;
    try {
      const accepted = await api.wsCancelRunner(activeRunId);
      if (!accepted) props.onToast("当前运行已结束，无需停止");
    } catch (cancelError) {
      setError(`停止 Runner 失败：${String(cancelError)}`);
    }
  };

  const exportReport = async (format: "json" | "html") => {
    if (!report) return;
    try {
      const path = await api.wsExportRunnerReport(report, format);
      props.onToast(`报告已导出：${path}`);
    } catch (exportError) {
      setError(String(exportError));
    }
  };

  const copyCli = async () => {
    const command = await api.wsRunnerCliCommand(makeConfig(uid()));
    await writeClipboard(command);
    props.onToast("Runner CLI 命令已复制");
  };

  const percent = progress?.total
    ? Math.min(100, (progress.completed / progress.total) * 100)
    : 0;

  return (
    <div
      className="fixed inset-0 z-[10020] flex items-center justify-center bg-black/60 p-4"
      role="dialog"
      aria-modal="true"
      aria-label="Collection Runner"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !running) props.onClose();
      }}
    >
      <div className="w-full max-w-[980px] h-[min(760px,88vh)] flex flex-col overflow-hidden border border-line bg-[#303030] shadow-2xl rounded-[6px]">
        <div className="flex items-center h-10 px-3 border-b border-line-soft shrink-0">
          <Play size={14} className="text-accent shrink-0" />
          <span className="ml-2 text-[12px] font-medium truncate">{target.name}</span>
          <span className="ml-2 text-[10px] text-ink-faint tabular-nums shrink-0">
            {target.apiCount} 个请求
          </span>
          <button
            className="pc-btn-icon !w-7 !h-7 ml-auto"
            title="关闭"
            disabled={running}
            onClick={props.onClose}
          >
            <X size={13} />
          </button>
        </div>

        <div className="grid grid-cols-[minmax(0,330px)_minmax(0,1fr)] flex-1 min-h-0">
          <div className="border-r border-line-soft overflow-auto">
            <div className="px-3 py-3 space-y-3">
              <NumberField
                label="迭代次数"
                value={iterations}
                min={1}
                max={1000}
                disabled={running}
                onChange={setIterations}
              />
              <NumberField
                label="请求间隔（ms）"
                value={delayMs}
                min={0}
                max={60000}
                disabled={running}
                onChange={setDelayMs}
              />
              <label className="flex items-center gap-2 text-[11px] text-ink-secondary">
                <input
                  type="checkbox"
                  checked={stopOnFailure}
                  disabled={running}
                  onChange={(event) => setStopOnFailure(event.target.checked)}
                />
                首次失败后停止
              </label>
            </div>

            <div className="border-t border-line-soft px-3 py-3">
              <div className="flex items-center gap-2">
                <span className="text-[10px] text-ink-muted">数据文件</span>
                {dataName && <span className="text-[10px] text-ink-faint truncate">{dataName}</span>}
                <button
                  className="pc-btn-icon !w-7 !h-7 ml-auto"
                  title="选择 CSV 或 JSON"
                  disabled={running}
                  onClick={() => fileRef.current?.click()}
                >
                  <FileUp size={13} />
                </button>
                {dataName && (
                  <button
                    className="pc-btn-icon !w-7 !h-7"
                    title="清除数据文件"
                    disabled={running}
                    onClick={() => {
                      setDataName("");
                      setDataText("");
                      setDataFormat("none");
                      if (fileRef.current) fileRef.current.value = "";
                    }}
                  >
                    <X size={12} />
                  </button>
                )}
              </div>
              <input
                ref={fileRef}
                type="file"
                className="hidden"
                accept=".csv,.json,text/csv,application/json"
                onChange={(event) => {
                  const file = event.target.files?.[0];
                  if (!file) return;
                  if (file.size > 5 * 1024 * 1024) {
                    setError("数据文件不能超过 5 MiB");
                    event.target.value = "";
                    return;
                  }
                  const format = file.name.toLowerCase().endsWith(".csv") ? "csv" : "json";
                  void file.text().then((text) => {
                    if (format === "json") validateRunnerJson(text);
                    setDataName(file.name);
                    setDataFormat(format);
                    setDataText(text);
                    setError(null);
                  }).catch((fileError) => setError(String(fileError)));
                }}
              />
            </div>

            <div className="border-t border-line-soft px-3 py-3 space-y-2">
              {running ? (
                <button className="pc-btn-danger !h-8 w-full" onClick={() => void cancel()}>
                  <Square size={12} /> 停止
                </button>
              ) : (
                <button className="pc-btn-primary !h-8 w-full" disabled={target.apiCount === 0} onClick={() => void run()}>
                  {report ? <RotateCcw size={13} /> : <Play size={13} />}
                  {report ? "重新运行" : "运行"}
                </button>
              )}
              <button
                className="pc-btn-secondary !h-8 w-full"
                disabled={running}
                onClick={() => void copyCli().catch((copyError) => setError(String(copyError)))}
              >
                <Copy size={12} /> 复制 CLI 命令
              </button>
            </div>
          </div>

          <div className="flex flex-col min-h-0 min-w-0">
            {running && progress && (
              <div className="px-3 py-2 border-b border-line-soft shrink-0">
                <div className="flex items-center gap-2 text-[10px] text-ink-secondary">
                  <span className="truncate">{progress.current_name || "准备执行"}</span>
                  <span className="ml-auto tabular-nums shrink-0">
                    {progress.completed}/{progress.total}
                  </span>
                </div>
                <div className="h-1 mt-2 bg-black/30 overflow-hidden rounded-sm">
                  <div
                    className="h-full bg-accent transition-[width] duration-150"
                    style={{ width: `${percent}%` }}
                  />
                </div>
              </div>
            )}

            {error && (
              <pre className="px-3 py-2 border-b border-line-soft text-[10px] font-mono whitespace-pre-wrap break-words text-rose-200 bg-rose-500/[0.06]">
                {error}
              </pre>
            )}

            {report ? (
              <RunnerResults report={report} onExport={exportReport} />
            ) : (
              <div className="pc-empty flex-1 text-[11px]">
                {running ? "正在执行请求" : "尚未运行"}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

function RunnerResults(props: {
  report: RunnerReport;
  onExport: (format: "json" | "html") => Promise<void>;
}) {
  const report = props.report;
  return (
    <div className="flex flex-col flex-1 min-h-0">
      <div className="flex items-center gap-3 px-3 py-2 border-b border-line-soft shrink-0 text-[10px] tabular-nums">
        <span>完成 {report.completed_requests}/{report.total_requests}</span>
        <span className="text-emerald-300">通过 {report.passed_requests}</span>
        <span className={report.failed_requests ? "text-rose-300" : "text-ink-faint"}>
          失败 {report.failed_requests}
        </span>
        <span className="text-ink-faint">
          断言 {report.passed_assertions}/{report.assertions}
        </span>
        <button
          className="pc-btn-icon !w-7 !h-7 ml-auto"
          title="导出 JSON"
          onClick={() => void props.onExport("json")}
        >
          <Download size={12} />
        </button>
        <button
          className="pc-btn-secondary !h-7 px-2 !text-[10px]"
          onClick={() => void props.onExport("html")}
        >
          HTML
        </button>
      </div>
      {(report.cancelled || report.stopped_early) && (
        <div className="px-3 py-1.5 border-b border-line-soft text-[10px] text-amber-300/90">
          {report.cancelled ? "运行已取消" : "遇到失败后已停止"}
        </div>
      )}
      <div className="flex-1 overflow-auto">
        <table className="w-full text-left text-[10px] border-collapse">
          <thead className="sticky top-0 bg-[#333] text-ink-muted">
            <tr className="border-b border-line-soft">
              <th className="px-2 py-1.5 font-medium w-12">迭代</th>
              <th className="px-2 py-1.5 font-medium">请求</th>
              <th className="px-2 py-1.5 font-medium w-14">状态</th>
              <th className="px-2 py-1.5 font-medium w-16">耗时</th>
              <th className="px-2 py-1.5 font-medium w-16">断言</th>
            </tr>
          </thead>
          <tbody>
            {report.items.map((item, index) => (
              <tr key={`${item.iteration}-${item.api_id}-${index}`} className="border-b border-line-soft/60 align-top">
                <td className="px-2 py-1.5 tabular-nums text-ink-faint">{item.iteration}</td>
                <td className="px-2 py-1.5 min-w-0">
                  <div className="flex items-center gap-1.5 min-w-0">
                    {item.passed ? (
                      <CheckCircle2 size={12} className="text-emerald-300 shrink-0" />
                    ) : (
                      <XCircle size={12} className="text-rose-300 shrink-0" />
                    )}
                    <span className="font-semibold text-[9px] text-accent shrink-0">{item.method}</span>
                    <span className="truncate text-ink-secondary" title={item.url}>{item.name}</span>
                  </div>
                  {item.error && (
                    <pre className="mt-1 pl-[18px] whitespace-pre-wrap break-words font-mono text-[9px] text-rose-200/80">
                      {item.error}
                    </pre>
                  )}
                </td>
                <td className="px-2 py-1.5 tabular-nums">{item.status ?? "-"}</td>
                <td className="px-2 py-1.5 tabular-nums text-ink-faint">
                  {item.duration_ms == null ? "-" : `${item.duration_ms.toFixed(0)} ms`}
                </td>
                <td className={`px-2 py-1.5 tabular-nums ${item.failed_assertions ? "text-rose-300" : "text-ink-faint"}`}>
                  {item.passed_assertions}/{item.assertions}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

function NumberField(props: {
  label: string;
  value: number;
  min: number;
  max: number;
  disabled: boolean;
  onChange: (value: number) => void;
}) {
  return (
    <label className="block">
      <span className="text-[10px] text-ink-muted">{props.label}</span>
      <input
        type="number"
        className="pc-input !h-7 !text-[11px] mt-1 tabular-nums"
        min={props.min}
        max={props.max}
        value={props.value}
        disabled={props.disabled}
        onChange={(event) => props.onChange(Number(event.target.value))}
      />
    </label>
  );
}

function runnerTarget(tree: WorkspaceTree, collectionId: string, folderId: string | null) {
  const collection = tree.collections.find((item) => item.id === collectionId);
  if (!folderId) {
    return {
      name: collection?.name ?? "Collection Runner",
      apiCount: tree.apis.filter((item) => item.collection_id === collectionId).length,
    };
  }
  const folder = tree.folders.find((item) => item.id === folderId);
  const folderIds = new Set([folderId]);
  let changed = true;
  while (changed) {
    changed = false;
    for (const item of tree.folders) {
      if (item.parent_id && folderIds.has(item.parent_id) && !folderIds.has(item.id)) {
        folderIds.add(item.id);
        changed = true;
      }
    }
  }
  return {
    name: `${collection?.name ?? "集合"} / ${folder?.name ?? "文件夹"}`,
    apiCount: tree.apis.filter((item) => item.folder_id && folderIds.has(item.folder_id)).length,
  };
}

function uid() {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) return crypto.randomUUID();
  return `runner-${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

function validateRunnerJson(text: string) {
  const value = JSON.parse(text) as unknown;
  const rows = Array.isArray(value) ? value : [value];
  if (rows.some((item) => !item || Array.isArray(item) || typeof item !== "object")) {
    throw new Error("JSON 数据必须是对象或对象数组");
  }
}
