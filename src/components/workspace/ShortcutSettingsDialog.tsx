import { useState } from "react";
import { Keyboard, RotateCcw, X } from "lucide-react";
import {
  defaultWorkspaceShortcuts,
  saveWorkspaceShortcuts,
  shortcutFromEvent,
  shortcutLabel,
  type WorkspaceShortcutId,
  type WorkspaceShortcuts,
} from "./workspaceShortcuts";

const labels: Record<WorkspaceShortcutId, string> = {
  palette: "打开命令面板",
  send: "发送当前请求",
  save: "保存当前请求",
  close_tab: "关闭当前标签",
  next_tab: "下一个标签",
  previous_tab: "上一个标签",
  cancel: "取消当前请求",
  new_collection: "新建集合",
  search_replace: "跨集合搜索替换",
  protocols: "打开高级协议",
  mock_server: "打开 Mock Server",
  show_collections: "显示集合",
  show_environments: "显示环境",
  show_history: "显示请求历史",
  show_cookies: "显示 Cookie Jar",
  shortcut_settings: "打开快捷键设置",
};

export function ShortcutSettingsDialog(props: {
  value: WorkspaceShortcuts;
  onChange: (value: WorkspaceShortcuts) => void;
  onClose: () => void;
}) {
  const [draft, setDraft] = useState(props.value);

  const save = () => {
    const assigned = Object.values(draft).filter(Boolean);
    if (new Set(assigned).size !== assigned.length) {
      window.alert("快捷键不能重复");
      return;
    }
    saveWorkspaceShortcuts(draft);
    props.onChange(draft);
    props.onClose();
  };

  return (
    <div className="fixed inset-0 z-[140] flex items-center justify-center bg-black/55" onMouseDown={props.onClose}>
      <div className="flex max-h-[min(720px,90vh)] w-[min(520px,90vw)] flex-col border border-line-strong bg-surface-1 shadow-2xl" onMouseDown={(event) => event.stopPropagation()}>
        <div className="flex h-10 items-center border-b border-line-soft px-3">
          <Keyboard size={14} className="mr-2 text-accent" />
          <span className="text-[12px] font-semibold">快捷键设置</span>
          <button className="ml-auto p-1 text-ink-faint hover:text-ink-primary" onClick={props.onClose} title="关闭"><X size={15} /></button>
        </div>
        <div className="min-h-0 overflow-y-auto p-3">
          {(Object.keys(labels) as WorkspaceShortcutId[]).map((id) => (
            <div key={id} className="grid grid-cols-[1fr_190px] items-center border-b border-line-soft py-2">
              <span className="text-[11px] text-ink-secondary">{labels[id]}</span>
              <input
                readOnly
                className="pc-input !h-7 text-center !text-[10px]"
                value={shortcutLabel(draft[id])}
                placeholder="点击后按下快捷键"
                onKeyDown={(event) => {
                  event.preventDefault();
                  event.stopPropagation();
                  if (event.key === "Backspace" || event.key === "Delete") {
                    setDraft((current) => ({ ...current, [id]: "" }));
                    return;
                  }
                  const shortcut = shortcutFromEvent(event);
                  if (shortcut.includes("+")) setDraft((current) => ({ ...current, [id]: shortcut }));
                }}
              />
            </div>
          ))}
          <div className="mt-3 flex items-center gap-2">
            <button className="pc-btn-secondary !h-7" onClick={() => setDraft({ ...defaultWorkspaceShortcuts })}><RotateCcw size={12} /> 恢复默认</button>
            <button className="pc-btn-primary !h-7 ml-auto" onClick={save}>保存</button>
          </div>
        </div>
      </div>
    </div>
  );
}
