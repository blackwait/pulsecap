import { useEffect } from "react";
import { CheckCircle2, X } from "lucide-react";

export function WorkspaceAlertDialog(props: {
  title?: string;
  message: string;
  confirmLabel?: string;
  onClose: () => void;
}) {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" || event.key === "Enter") {
        event.preventDefault();
        props.onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [props]);

  return (
    <div
      className="fixed inset-0 z-[10050] flex items-center justify-center bg-[#211f1a]/45 p-4 backdrop-blur-[2px]"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="workspace-alert-title"
      aria-describedby="workspace-alert-message"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) props.onClose();
      }}
    >
      <div className="w-full max-w-[380px] overflow-hidden rounded-[10px] border border-[#dedbd2] bg-[#fffdf8] shadow-[0_24px_70px_rgba(35,31,25,0.22)]">
        <div className="flex h-12 items-center gap-2.5 border-b border-[#e7e3da] px-4">
          <span className="flex h-7 w-7 items-center justify-center rounded-md bg-[#e8f3ef] text-[#176b5b]">
            <CheckCircle2 size={16} />
          </span>
          <h2 id="workspace-alert-title" className="flex-1 text-[14px] font-semibold text-[#171614]">
            {props.title ?? "提示"}
          </h2>
          <button
            type="button"
            className="pc-btn-icon !h-7 !w-7"
            title="关闭"
            onClick={props.onClose}
          >
            <X size={16} />
          </button>
        </div>

        <div className="px-4 py-5">
          <p id="workspace-alert-message" className="text-[13px] leading-relaxed text-[#3f3b35]">
            {props.message}
          </p>
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-[#e7e3da] bg-[#faf8f2] px-4 py-3">
          <button type="button" className="pc-btn-primary !h-8 min-w-[76px]" onClick={props.onClose} autoFocus>
            {props.confirmLabel ?? "知道了"}
          </button>
        </div>
      </div>
    </div>
  );
}
