import {
  Eraser,
  FileDown,
  Pause,
  Play,
  Power,
  Search,
  ScanLine,
  Shield,
  Stethoscope,
  Undo2,
  Wifi,
  Copy,
  X,
} from "lucide-react";
import type { ProxyStatus } from "../types";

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

export function Toolbar(props: {
  status: ProxyStatus;
  filter: string;
  onFilter: (v: string) => void;
  onStart: () => void;
  onStop: () => void;
  onToggleSystemProxy: () => void;
  onToggleEnhancedCapture: () => void;
  onRestoreEnhancedCapture: () => void;
  onClear: () => void;
  onToggleCapture: () => void;
  onExportHar: () => void;
  onDiagnose: () => void;
  onRestoreNetwork: () => void;
  checkedCount?: number;
  onExportChecked?: () => void;
  onCopyCheckedCurl?: () => void;
  onClearChecked?: () => void;
  protoFilter?: string;
  onProtoFilter?: (v: string) => void;
  listCount?: number;
}) {
  const { status } = props;
  const checked = props.checkedCount ?? 0;
  const proto = props.protoFilter ?? "全部";
  const lan = status.lan_ips?.[0];

  return (
    <div className="shrink-0 border-b border-line-soft bg-surface-1">
      {/* 主工具条 — 状态/搜索在左，操作按钮在右；上下留白避免贴窗/贴分割线 */}
      <div className="min-h-11 pt-2.5 pb-2 px-2.5 flex items-center gap-1.5 overflow-hidden">
        <div className="flex items-center gap-2 shrink-0 text-micro pl-0.5">
          {status.running ? (
            <span className="inline-flex items-center gap-1.5 text-ink-secondary">
              <span className="w-1.5 h-1.5 rounded-full bg-run animate-pulse-dot" />
              <span className="tabular-nums whitespace-nowrap">
                Proxying on {lan || status.listen_addr}:{status.port}
              </span>
            </span>
          ) : (
            <span className="inline-flex items-center gap-1.5 text-ink-faint">
              <span className="w-1.5 h-1.5 rounded-full bg-ink-dim" />
              Idle
            </span>
          )}
          <span className="text-ink-dim tabular-nums whitespace-nowrap">
            调试（{props.listCount ?? status.session_count}）
          </span>
        </div>

        <div className="relative flex-1 max-w-md min-w-[140px] mx-1">
          <Search
            size={12}
            className="absolute left-2 top-1/2 -translate-y-1/2 text-ink-faint pointer-events-none"
          />
          <input
            value={props.filter}
            onChange={(e) => props.onFilter(e.target.value)}
            placeholder="过滤 method / status / host / path / url"
            className="pc-input pl-7 pr-2 h-7 text-micro"
            aria-label="过滤会话"
          />
        </div>

        {/* 操作按钮靠右 */}
        <div className="ml-auto flex items-center gap-2 shrink-0 pr-0.5">
          {!status.running ? (
            <button onClick={props.onStart} className="pc-btn-run min-w-[84px]">
              <Play size={12} fill="currentColor" /> 开始抓包
            </button>
          ) : (
            <button onClick={props.onStop} className="pc-btn-danger min-w-[64px]">
              <Power size={12} /> 停止
            </button>
          )}

          <button
            onClick={props.onToggleCapture}
            disabled={!status.running}
            className="pc-btn-secondary"
            title="暂停仅停止写入列表，代理仍转发"
          >
            {status.capturing ? <Pause size={12} /> : <Play size={12} />}
            {status.capturing ? "暂停" : "继续"}
          </button>

          <div className="w-px h-4 bg-line mx-1" />

          <button
            onClick={props.onToggleSystemProxy}
            className={
              status.system_proxy
                ? "pc-btn-secondary is-active-blue"
                : status.system_proxy_pending
                  ? "pc-btn-secondary is-pending"
                : "pc-btn-secondary"
            }
            title={
              status.running
                ? "将本机 HTTP/HTTPS 系统代理指向 PulseCap"
                : status.system_proxy_pending
                  ? "等待点击开始抓包，当前尚未修改系统代理"
                  : "可先选择系统代理，再点击开始抓包让流量生效"
            }
          >
            <Shield size={12} />
            {status.system_proxy
              ? "系统代理 ON"
              : status.system_proxy_pending
                ? "系统代理待启动"
                : "系统代理"}
          </button>

          <button
            onClick={props.onToggleEnhancedCapture}
            disabled={!status.enhanced_capture_supported}
            className={
              status.enhanced_capture
                ? "pc-btn-secondary is-active-green"
                : status.enhanced_capture_pending
                  ? "pc-btn-secondary is-pending"
                  : "pc-btn-secondary"
            }
            title={
              status.enhanced_capture_message
                || (status.enhanced_capture_supported
                  ? "增强抓包可接入不遵循系统代理的应用流量"
                  : "当前平台不支持增强抓包")
            }
          >
            <ScanLine size={12} />
            {status.enhanced_capture
              ? "增强 ON"
              : status.enhanced_capture_pending
                ? "增强待启动"
                : "增强抓包"}
          </button>

          <button
            onClick={props.onRestoreEnhancedCapture}
            disabled={!status.enhanced_capture_supported}
            className="pc-btn-ghost !w-7 !px-0"
            title="安全恢复增强抓包相关网络配置"
            aria-label="安全恢复增强抓包"
          >
            <Undo2 size={12} />
          </button>

          <button onClick={props.onClear} className="pc-btn-ghost" title="清空会话">
            <Eraser size={12} /> 清空
          </button>

          <button onClick={props.onExportHar} className="pc-btn-ghost" title="导出全部 HAR">
            <FileDown size={12} /> HAR
          </button>

          <button onClick={props.onDiagnose} className="pc-btn-ghost" title="抓包诊断">
            <Stethoscope size={12} /> 诊断
          </button>

          <button
            onClick={props.onRestoreNetwork}
            className="pc-btn-warn"
            title="紧急恢复：关闭 PulseCap 残留的系统 HTTP/HTTPS 代理"
          >
            <Wifi size={12} /> 恢复网络
          </button>
        </div>
      </div>

      {/* 协议/类型过滤条 — PulseCap 协议过滤条 */}
      <div className="min-h-7 py-1 px-2.5 flex items-center gap-1 overflow-x-auto border-t border-line-soft/80 bg-surface-0/60">
        {PROTO_FILTERS.map((p) => (
          <button
            key={p}
            className={`pc-proto-chip ${proto === p ? "pc-proto-chip-active" : ""}`}
            onClick={() => props.onProtoFilter?.(p)}
          >
            {p}
          </button>
        ))}
      </div>

      {checked > 0 ? (
        <div className="min-h-8 py-1 px-2.5 flex items-center gap-2.5 border-t border-line-soft bg-accent/[0.08]">
          <span className="text-micro text-[#24506f] font-semibold tabular-nums">
            已选 {checked} 条
          </span>
          <button onClick={props.onExportChecked} className="pc-btn-secondary h-6 text-2xs">
            <FileDown size={11} /> 导出 HAR
          </button>
          <button onClick={props.onCopyCheckedCurl} className="pc-btn-secondary h-6 text-2xs">
            <Copy size={11} /> 复制 cURL
          </button>
          <button onClick={props.onClearChecked} className="pc-btn-ghost h-6 text-2xs ml-auto">
            <X size={11} /> 取消选择
          </button>
        </div>
      ) : null}
    </div>
  );
}
