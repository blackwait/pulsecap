import {
  Eraser,
  FileDown,
  Pause,
  Play,
  Power,
  Search,
  Shield,
  Stethoscope,
  Wifi,
  Copy,
  X,
} from "lucide-react";
import type { ProxyStatus } from "../types";

export function Toolbar(props: {
  status: ProxyStatus;
  filter: string;
  onFilter: (v: string) => void;
  onStart: () => void;
  onStop: () => void;
  onToggleSystemProxy: () => void;
  onClear: () => void;
  onToggleCapture: () => void;
  onExportHar: () => void;
  onDiagnose: () => void;
  onRestoreNetwork: () => void;
  /** 多选批量 */
  checkedCount?: number;
  onExportChecked?: () => void;
  onCopyCheckedCurl?: () => void;
  onClearChecked?: () => void;
}) {
  const { status } = props;
  const checked = props.checkedCount ?? 0;

  return (
    <div className="shrink-0 border-b border-line-soft bg-surface-1/90 backdrop-blur-md">
      <div className="h-11 px-2.5 flex items-center gap-1.5 overflow-hidden">
        {!status.running ? (
          <button onClick={props.onStart} className="pc-btn-run min-w-[92px]">
            <Play size={13} fill="currentColor" /> 开始抓包
          </button>
        ) : (
          <button onClick={props.onStop} className="pc-btn-danger min-w-[72px]">
            <Power size={13} /> 停止
          </button>
        )}

        <button
          onClick={props.onToggleCapture}
          disabled={!status.running}
          className="pc-btn-secondary"
          title="暂停仅停止写入列表，代理仍转发"
        >
          {status.capturing ? <Pause size={13} /> : <Play size={13} />}
          {status.capturing ? "暂停" : "继续"}
        </button>

        <div className="w-px h-5 bg-line mx-0.5" />

        <button
          onClick={props.onToggleSystemProxy}
          disabled={!status.running}
          className={
            status.system_proxy
              ? "pc-btn-secondary !bg-accent/15 !text-sky-200 !border-accent/40 hover:!bg-accent/25"
              : "pc-btn-secondary"
          }
          title="将本机 HTTP/HTTPS 系统代理指向 PulseCap"
        >
          <Shield size={13} />
          {status.system_proxy ? "系统代理 ON" : "系统代理"}
        </button>

        <button onClick={props.onClear} className="pc-btn-ghost" title="清空会话">
          <Eraser size={13} /> 清空
        </button>

        <button onClick={props.onExportHar} className="pc-btn-ghost" title="导出全部 HAR">
          <FileDown size={13} /> HAR
        </button>

        <button onClick={props.onDiagnose} className="pc-btn-ghost" title="抓包诊断">
          <Stethoscope size={13} /> 诊断
        </button>

        <button
          onClick={props.onRestoreNetwork}
          className="pc-btn-warn"
          title="紧急恢复：关闭 PulseCap 残留的系统 HTTP/HTTPS 代理"
        >
          <Wifi size={13} /> 恢复网络
        </button>

        <div className="relative flex-1 max-w-md ml-1.5 min-w-0">
          <Search
            size={13}
            className="absolute left-2.5 top-1/2 -translate-y-1/2 text-ink-faint pointer-events-none"
          />
          <input
            value={props.filter}
            onChange={(e) => props.onFilter(e.target.value)}
            placeholder="过滤 method / status / host / path / url"
            className="pc-input pl-8 pr-3 h-8 text-micro"
            aria-label="过滤会话"
          />
        </div>

        <div className="ml-auto flex items-center gap-2 pl-2 shrink-0">
          <StatusPill
            on={status.running}
            label={status.running ? `:${status.port}` : "Idle"}
            onClass="text-emerald-300 bg-run/10 border-emerald-500/25"
            offClass="text-ink-muted bg-surface-3 border-line"
          />
          {status.system_proxy ? (
            <StatusPill
              on
              label="Proxy"
              onClass="text-sky-300 bg-sky-500/10 border-sky-500/25"
              offClass=""
            />
          ) : null}
          <span className="text-2xs text-ink-faint tabular-nums">{status.session_count} req</span>
          {status.host_rule_count || status.rewrite_rule_count ? (
            <span className="text-2xs text-ink-dim tabular-nums">
              R{status.rewrite_rule_count || 0}/H{status.host_rule_count || 0}
            </span>
          ) : null}
        </div>
      </div>

      {/* 批量操作条：有选中时展开，对齐 Reqable 多选动作 */}
      {checked > 0 ? (
        <div className="h-9 px-2.5 flex items-center gap-2 border-t border-line-soft bg-accent/[0.07]">
          <span className="text-micro text-sky-200 font-medium tabular-nums">
            已选 {checked} 条
          </span>
          <button onClick={props.onExportChecked} className="pc-btn-secondary h-7">
            <FileDown size={12} /> 导出 HAR
          </button>
          <button onClick={props.onCopyCheckedCurl} className="pc-btn-secondary h-7">
            <Copy size={12} /> 复制 cURL
          </button>
          <button onClick={props.onClearChecked} className="pc-btn-ghost h-7 ml-auto">
            <X size={12} /> 取消选择
          </button>
        </div>
      ) : null}
    </div>
  );
}

function StatusPill(props: {
  on: boolean;
  label: string;
  onClass: string;
  offClass: string;
}) {
  return (
    <span
      className={`inline-flex items-center gap-1.5 px-2 h-6 rounded-full border text-2xs font-medium ${
        props.on ? props.onClass : props.offClass
      }`}
    >
      <span
        className={`w-1.5 h-1.5 rounded-full ${
          props.on ? "bg-current animate-pulse-dot" : "bg-ink-dim"
        }`}
      />
      {props.label}
    </span>
  );
}
