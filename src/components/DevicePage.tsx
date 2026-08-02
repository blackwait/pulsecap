import { Cable, Copy, Smartphone } from "lucide-react";

export function DevicePage(props: {
  ips: string[];
  port: number;
  certUrl: string;
  setupUrl: string;
  iosUrl: string;
  androidUrl: string;
  running: boolean;
  onCopy: (text: string) => void;
  onDiagnose: () => void;
}) {
  const primary = props.ips[0] || "192.168.x.x";
  return (
    <div className="flex-1 min-h-0 overflow-auto p-5 space-y-4">
      <div className="flex items-start gap-3">
        <div>
          <h2 className="pc-section-title flex items-center gap-2">
            <Cable size={18} className="text-accent" /> 设备连接
          </h2>
          <p className="pc-muted mt-1">手机与电脑同一 Wi‑Fi，配置代理并安装 CA 后即可抓 HTTPS。</p>
        </div>
        <button onClick={props.onDiagnose} className="pc-btn-secondary ml-auto">
          诊断信息
        </button>
      </div>

      <div className="grid grid-cols-3 gap-3">
        <Info
          label="代理主机"
          value={primary}
          onCopy={props.ips.length > 0 ? () => props.onCopy(primary) : undefined}
        />
        <Info label="端口" value={String(props.port)} onCopy={() => props.onCopy(String(props.port))} />
        <Info label="状态" value={props.running ? `监听 0.0.0.0:${props.port}` : "未启动"} />
      </div>

      <div className="pc-card p-4 space-y-3">
        <div className="text-sm font-medium">快捷链接</div>
        <div className="flex flex-wrap gap-2">
          <CopyChip label="证书 .crt" value={props.certUrl} onCopy={props.onCopy} />
          <CopyChip label="总引导" value={props.setupUrl} onCopy={props.onCopy} />
          <CopyChip label="Android" value={props.androidUrl} onCopy={props.onCopy} />
          <CopyChip label="iOS" value={props.iosUrl} onCopy={props.onCopy} />
        </div>
        <div className="text-2xs text-ink-faint">本机 IP</div>
        <div className="flex flex-wrap gap-2">
          {props.ips.length === 0 && <span className="text-ink-dim text-sm">未检测到</span>}
          {props.ips.map((ip) => (
            <button
              key={ip}
              onClick={() => props.onCopy(ip)}
              className="inline-flex items-center gap-1.5 px-2.5 h-7 rounded-md bg-surface-3 border border-line-soft text-2xs font-mono hover:bg-surface-4 hover:border-line transition cursor-pointer"
            >
              {ip} <Copy size={11} className="text-ink-faint" />
            </button>
          ))}
        </div>
      </div>

      <div className="grid grid-cols-2 gap-3">
        <Guide
          title="Android"
          steps={[
            `开始抓包（监听 0.0.0.0:${props.port}）`,
            `Wi‑Fi 代理手动：${primary} / ${props.port}`,
            `浏览器打开引导页安装 CA（.crt）`,
            "Android 7+ 调试包需 networkSecurityConfig 信任用户 CA",
            "打开 App，回抓包页查看；来源显示 Mobile",
          ]}
        />
        <Guide
          title="iOS"
          steps={[
            `Safari 打开 ${props.iosUrl || "http://IP:端口/ios"}`,
            "安装描述文件/证书",
            "设置 → 通用 → 关于本机 → 证书信任设置 → 完全信任",
            `Wi‑Fi 代理手动：${primary} / ${props.port}`,
            "Safari 访问 https 站点验证",
          ]}
        />
      </div>
    </div>
  );
}

function Info(props: { label: string; value: string; onCopy?: () => void }) {
  return (
    <div className="pc-card p-3.5">
      <div className="text-2xs uppercase tracking-wide text-ink-faint">{props.label}</div>
      <div className="mt-1.5 flex items-center gap-2">
        <div className="font-mono text-sm text-ink-primary truncate" title={props.value}>
          {props.value}
        </div>
        {props.onCopy ? (
          <button onClick={props.onCopy} className="pc-btn-ghost h-7 w-7 p-0 ml-auto" title="复制">
            <Copy size={12} />
          </button>
        ) : null}
      </div>
    </div>
  );
}

function CopyChip(props: { label: string; value: string; onCopy: (v: string) => void }) {
  return (
    <button
      disabled={!props.value}
      onClick={() => props.onCopy(props.value)}
      className="pc-chip hover:border-accent/40 hover:text-ink-primary transition cursor-pointer"
      title={props.value || "启动代理后生成"}
    >
      {props.label} <Copy size={10} />
    </button>
  );
}

function Guide(props: { title: string; steps: string[] }) {
  return (
    <div className="pc-card p-4 text-sm space-y-2">
      <div className="font-medium flex items-center gap-2">
        <Smartphone size={15} className="text-accent" /> {props.title}
      </div>
      <ol className="list-decimal pl-5 space-y-1.5 text-xs text-ink-muted leading-relaxed">
        {props.steps.map((s) => (
          <li key={s}>{s}</li>
        ))}
      </ol>
    </div>
  );
}
