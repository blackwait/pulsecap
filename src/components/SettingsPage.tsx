import type { AppSettings } from "../types";

export function SettingsPage(props: {
  settings: AppSettings;
  onChange: (s: AppSettings) => void;
  onSave: () => void;
}) {
  const s = props.settings;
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
