import { useEffect, useRef, useState } from "react";
import { FileCheck2, Loader2, X } from "lucide-react";

export function SaveApiCaseDialog(props: {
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
      className="fixed inset-0 z-[10050] flex items-center justify-center bg-black/55 p-4"
      role="dialog"
      aria-modal="true"
      aria-labelledby="save-api-case-title"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !props.busy) props.onClose();
      }}
    >
      <form
        className="w-full max-w-[400px] overflow-hidden rounded-[6px] border border-line bg-surface-1 shadow-2xl"
        onSubmit={(event) => {
          event.preventDefault();
          if (normalizedName && !props.busy) props.onSubmit(normalizedName);
        }}
      >
        <div className="flex h-10 items-center gap-2 border-b border-line-soft px-3">
          <FileCheck2 size={14} className="text-accent" />
          <h2 id="save-api-case-title" className="flex-1 text-[12px] font-semibold">
            保存为用例
          </h2>
          <button
            type="button"
            className="pc-btn-icon !h-7 !w-7"
            title="关闭"
            disabled={props.busy}
            onClick={props.onClose}
          >
            <X size={13} />
          </button>
        </div>

        <div className="p-4">
          <label className="block" htmlFor="save-api-case-name">
            <span className="mb-1.5 block text-[11px] text-ink-muted">用例名称</span>
            <input
              ref={inputRef}
              id="save-api-case-name"
              className="pc-input !h-8 !text-[11px]"
              value={name}
              maxLength={120}
              disabled={props.busy}
              onChange={(event) => setName(event.target.value)}
            />
          </label>
        </div>

        <div className="flex justify-end gap-1.5 border-t border-line-soft px-3 py-2.5">
          <button
            type="button"
            className="pc-btn-secondary !h-7 px-3"
            disabled={props.busy}
            onClick={props.onClose}
          >
            取消
          </button>
          <button
            type="submit"
            className="pc-btn-primary !h-7 min-w-[76px] px-3"
            disabled={!normalizedName || props.busy}
          >
            {props.busy ? <Loader2 size={13} className="animate-spin" /> : "保存"}
          </button>
        </div>
      </form>
    </div>
  );
}
