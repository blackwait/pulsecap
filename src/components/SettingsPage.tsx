import { useEffect, useState } from "react";
import { ClipboardCopy } from "lucide-react";
import type { AppSettings } from "../types";
import type { PcasServerConfig } from "../workspaceTypes";
import { wsGetPcasConfig } from "../lib/tauri";

export function SettingsPage(props: {
  settings: AppSettings;
  onChange: (s: AppSettings) => void;
  onSave: () => void;
  onToast: (message: string) => void;
}) {
  const s = props.settings;
  const [pcas, setPcas] = useState<PcasServerConfig | null>(null);

  useEffect(() => {
    void wsGetPcasConfig().then(setPcas).catch(() => setPcas(null));
  }, []);
  return (
    <div className="flex-1 min-h-0 overflow-auto p-5 max-w-2xl space-y-4">
      <div>
        <h2 className="pc-section-title">设置</h2>
        <p className="pc-muted mt-1">修改端口/监听地址后，需停止并重新开始抓包才会生效。</p>
      </div>

      <div className="pc-card p-4 space-y-3">
        <Field label="监听地址">
          <input
            className="pc-input"
            value={s.listen_addr}
            onChange={(e) => props.onChange({ ...s, listen_addr: e.target.value })}
          />
        </Field>
        <Field label="端口">
          <input
            type="number"
            className="pc-input"
            value={s.port}
            onChange={(e) => props.onChange({ ...s, port: Number(e.target.value) || 9080 })}
          />
        </Field>
        <Field label="最大会话数">
          <input
            type="number"
            className="pc-input"
            value={s.max_sessions}
            onChange={(e) => props.onChange({ ...s, max_sessions: Number(e.target.value) || 5000 })}
          />
        </Field>
        <Field label="Body 截断阈值（字节）">
          <input
            type="number"
            className="pc-input"
            value={s.body_limit_bytes}
            onChange={(e) =>
              props.onChange({ ...s, body_limit_bytes: Number(e.target.value) || 2 * 1024 * 1024 })
            }
          />
        </Field>
        <label className="flex items-center gap-2 text-sm text-ink-secondary cursor-pointer select-none">
          <input
            type="checkbox"
            className="rounded border-line accent-accent"
            checked={s.auto_scroll}
            onChange={(e) => props.onChange({ ...s, auto_scroll: e.target.checked })}
          />
          列表自动滚动到最新
        </label>
      </div>

      {pcas && (
        <div className="pc-card p-4 space-y-3">
          <div className="text-[12px] font-medium text-ink-primary">IDEA 插件配对</div>
          <Field label="导入地址">
            <input className="pc-input font-mono" value={pcas.address} readOnly />
          </Field>
          <Field label="配对 token">
            <div className="flex items-center gap-2">
              <input
                className="pc-input font-mono flex-1 min-w-0"
                type="password"
                value={pcas.token}
                readOnly
              />
              <button
                className="pc-icon-btn shrink-0"
                title="复制配对 token"
                aria-label="复制配对 token"
                onClick={() => {
                  void navigator.clipboard.writeText(pcas.token).then(() => {
                    props.onToast("配对 token 已复制");
                  });
                }}
              >
                <ClipboardCopy size={14} />
              </button>
            </div>
          </Field>
        </div>
      )}

      <button onClick={props.onSave} className="pc-btn-primary h-9 px-4">
        保存设置
      </button>
    </div>
  );
}

function Field(props: { label: string; children: React.ReactNode }) {
  return (
    <label className="block space-y-1.5">
      <div className="text-2xs uppercase tracking-wide text-ink-faint">{props.label}</div>
      {props.children}
    </label>
  );
}
