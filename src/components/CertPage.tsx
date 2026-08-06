import type { ReactNode } from "react";
import {
  CheckCircle2,
  Copy,
  Download,
  FolderOpen,
  KeyRound,
  Loader2,
  ShieldCheck,
  ShieldOff,
  Trash2,
} from "lucide-react";
import type { CertInstallStatus } from "../types";

export function CertPage(props: {
  fingerprint: string;
  certPath: string;
  certUrl: string;
  ready: boolean;
  installStatus: CertInstallStatus | null;
  busy?: boolean;
  onRefreshStatus: () => void;
  onInstall: () => void;
  onUninstall: () => void;
  onOpenKeychain: () => void;
  onExportFormat: (format: "pem" | "der" | "cer" | "crt") => void;
  onRevealDir: () => void;
  onCopyUrl: () => void;
  onCopyFingerprint: () => void;
}) {
  const st = props.installStatus;
  const installed = !!st?.installed;
  const trusted = !!st?.trusted;
  const isWindows = st?.platform === "windows";

  return (
    <div className="flex-1 min-h-0 overflow-auto p-5 space-y-4">
      <Header
        icon={<ShieldCheck size={18} className="text-accent" />}
        title="根证书"
        desc="HTTPS 解密依赖本地根 CA。请仅在自有设备上安装并信任。"
      />

      <div className="grid grid-cols-2 gap-3">
        <div className="pc-card p-4 space-y-3">
          <div className="flex items-center justify-between">
            <span className="text-2xs uppercase tracking-wide text-ink-faint">CA 状态</span>
            <span
              className={`pc-chip ${
                props.ready
                  ? "text-emerald-300 border-emerald-500/30 bg-emerald-500/10"
                  : "text-amber-200 border-amber-500/30 bg-amber-500/10"
              }`}
            >
              {props.ready ? "就绪" : "未生成"}
            </span>
          </div>

          <div>
            <div className="text-2xs text-ink-faint mb-1">本机安装</div>
            <div className="flex items-center gap-2 text-sm">
              {trusted ? (
                <span className="inline-flex items-center gap-1.5 text-emerald-300">
                  <CheckCircle2 size={15} /> 已安装并信任
                </span>
              ) : installed ? (
                <span className="inline-flex items-center gap-1.5 text-amber-300">
                  <KeyRound size={15} /> 已导入，未完全信任
                </span>
              ) : (
                <span className="inline-flex items-center gap-1.5 text-ink-muted">
                  <ShieldOff size={15} /> 未安装
                </span>
              )}
            </div>
            <p className="mt-1.5 text-xs text-ink-muted leading-relaxed">
              {st?.message || "点击下方刷新安装状态"}
            </p>
            {st?.keychain ? (
              <div className="mt-1 text-2xs font-mono text-ink-dim break-all">{st.keychain}</div>
            ) : null}
          </div>

          <div>
            <div className="text-2xs text-ink-faint mb-1">SHA-256</div>
            <div className="font-mono text-[11px] break-all text-ink-secondary leading-relaxed">
              {props.fingerprint || "—"}
            </div>
            <button disabled={!props.fingerprint} onClick={props.onCopyFingerprint} className="mt-1.5 pc-btn-ghost h-7 px-2 text-2xs">
              <Copy size={12} /> 复制指纹
            </button>
          </div>

          <div>
            <div className="text-2xs text-ink-faint mb-1">本地路径</div>
            <div className="font-mono text-[11px] break-all text-ink-muted">{props.certPath || "—"}</div>
          </div>
        </div>

        <div className="pc-card p-4 space-y-3">
          <div className="text-sm font-medium">本机自动安装</div>
          <p className="text-xs text-ink-muted leading-relaxed">
            {isWindows
              ? "Windows 将证书安装到当前用户的受信任根证书库。"
              : "macOS 导入登录钥匙串并尝试设为信任根（可能弹出系统密码框）。"}
          </p>
          <button
            disabled={!!props.busy || st?.can_auto_install === false}
            onClick={props.onInstall}
            className="pc-btn-primary w-full h-9"
          >
            {props.busy ? <Loader2 size={14} className="animate-spin" /> : <ShieldCheck size={14} />}
            一键安装并信任
          </button>
          <div className="grid grid-cols-2 gap-2">
            <button disabled={!!props.busy} onClick={props.onOpenKeychain} className="pc-btn-secondary">
              <KeyRound size={13} /> {isWindows ? "打开证书" : "打开钥匙串"}
            </button>
            <button disabled={!!props.busy} onClick={props.onRefreshStatus} className="pc-btn-secondary">
              刷新状态
            </button>
          </div>
          <button
            disabled={!!props.busy || !installed}
            onClick={props.onUninstall}
            className="pc-btn-danger w-full"
          >
            <Trash2 size={13} /> 卸载本机证书
          </button>

          <div className="border-t border-line-soft pt-3 space-y-2">
            <div className="text-sm font-medium">导出证书</div>
            <div className="grid grid-cols-4 gap-2">
              {(["pem", "cer", "der", "crt"] as const).map((fmt) => (
                <button
                  key={fmt}
                  disabled={!!props.busy || !props.ready}
                  onClick={() => props.onExportFormat(fmt)}
                  className="pc-btn-secondary uppercase text-2xs h-8"
                >
                  <Download size={11} /> {fmt}
                </button>
              ))}
            </div>
            <button disabled={!!props.busy || !props.certPath} onClick={props.onRevealDir} className="pc-btn-ghost w-full">
              <FolderOpen size={13} /> 打开证书目录
            </button>
            <button disabled={!props.certUrl} onClick={props.onCopyUrl} className="pc-btn-ghost w-full">
              <Copy size={13} /> 复制手机下载地址
            </button>
            <div className="text-2xs text-ink-faint break-all font-mono">
              {props.certUrl || "启动代理后生成"}
            </div>
          </div>
        </div>
      </div>

      <div className="pc-card p-4 text-sm space-y-2">
        <div className="font-medium text-ink-primary">{isWindows ? "Windows 信任说明" : "macOS 信任说明"}</div>
        <ol className="list-decimal pl-5 space-y-1 text-xs text-ink-muted leading-relaxed">
          <li>{isWindows ? "推荐：点「一键安装并信任」，安装到当前用户根证书库" : "推荐：点「一键安装并信任」，按系统提示输入密码"}</li>
          <li>{isWindows ? "若状态未更新，请点「刷新状态」重新检查当前 CA 指纹" : "若仍提示未信任：钥匙串访问 → 登录 → PulseCap Root CA"}</li>
          <li>{isWindows ? "已打开的浏览器可能需要完全退出并重新启动" : "双击 → 信任 → 使用此证书时：始终信任"}</li>
          <li>导出 PEM/CER 可用于手机或其他电脑导入</li>
        </ol>
        <div className="font-medium text-ink-primary pt-1">Android / iOS</div>
        <p className="text-xs text-ink-muted leading-relaxed">
          手机请用「设备」页或 <code className="text-sky-300">/cert</code>（默认 .crt）下载安装。
          Android 7+ 用户 CA 默认不对多数 App 生效；iOS 还需启用完全信任。
        </p>
      </div>
    </div>
  );
}

function Header(props: { icon: ReactNode; title: string; desc: string }) {
  return (
    <div>
      <h2 className="pc-section-title flex items-center gap-2">
        {props.icon} {props.title}
      </h2>
      <p className="pc-muted mt-1">{props.desc}</p>
    </div>
  );
}
