import { useEffect, useRef, useState } from "react";
import { Pencil, X } from "lucide-react";

const KIND_LABELS = {
  project: "项目",
  collection: "集合",
  folder: "文件夹",
  api: "接口",
} as const;

export type RenameKind = keyof typeof KIND_LABELS;

export function WorkspaceRenameDialog(props: {
  kind: RenameKind;
  initialName: string;
  busy: boolean;
  onClose: () => void;
  onSubmit: (name: string) => void;
}) {
  const [name, setName] = useState(props.initialName);
  const inputRef = useRef<HTMLInputElement>(null);
  const normalizedName = name.trim();

  useEffect(() => {
    inputRef.current?.focus();
    inputRef.current?.select();
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !props.busy) props.onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [props.busy, props.onClose]);

  return (
    <div
      className="fixed inset-0 z-[10050] flex items-center justify-center bg-[#211f1a]/45 p-4 backdrop-blur-[2px]"
      role="dialog"
      aria-modal="true"
      aria-labelledby="workspace-rename-title"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !props.busy) props.onClose();
      }}
    >
      <form
        className="w-full max-w-[420px] overflow-hidden rounded-[10px] border border-[#dedbd2] bg-[#fffdf8] shadow-[0_24px_70px_rgba(35,31,25,0.22)]"
        onSubmit={(event) => {
          event.preventDefault();
          if (normalizedName && normalizedName !== props.initialName && !props.busy) {
            props.onSubmit(normalizedName);
          }
        }}
      >
        <div className="flex h-12 items-center gap-2.5 border-b border-[#e7e3da] px-4">
          <span className="flex h-7 w-7 items-center justify-center rounded-md bg-[#e8f3ef] text-[#176b5b]">
            <Pencil size={15} />
          </span>
          <h2 id="workspace-rename-title" className="flex-1 text-[14px] font-semibold text-[#171614]">
            重命名{KIND_LABELS[props.kind]}
          </h2>
          <button
            type="button"
            className="pc-btn-icon !h-7 !w-7"
            title="关闭"
            disabled={props.busy}
            onClick={props.onClose}
          >
            <X size={16} />
          </button>
        </div>

        <div className="px-4 py-4">
          <label className="mb-1.5 block text-[12px] font-medium text-[#3f3b35]" htmlFor="workspace-rename-input">
            {KIND_LABELS[props.kind]}名称
          </label>
          <input
            ref={inputRef}
            id="workspace-rename-input"
            className="pc-input !h-9 !text-[13px]"
            value={name}
            maxLength={120}
            disabled={props.busy}
            onChange={(event) => setName(event.target.value)}
          />
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-[#e7e3da] bg-[#faf8f2] px-4 py-3">
          <button type="button" className="pc-btn-secondary !h-8" disabled={props.busy} onClick={props.onClose}>
            取消
          </button>
          <button
            type="submit"
            className="pc-btn-primary !h-8 min-w-[76px]"
            disabled={!normalizedName || normalizedName === props.initialName || props.busy}
          >
            {props.busy ? "保存中..." : "保存"}
          </button>
        </div>
      </form>
    </div>
  );
}
