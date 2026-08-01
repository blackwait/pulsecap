import { useState } from "react";
import { X } from "lucide-react";
import type { AuthSpec, Collection } from "../../workspaceTypes";
import { AuthEditor } from "./RequestEditor";

export function CollectionAuthDialog(props: {
  collection: Collection;
  onClose: () => void;
  onSave: (collection: Collection) => void;
}) {
  const [auth, setAuth] = useState<AuthSpec>(
    props.collection.auth ?? { type: "none" },
  );

  return (
    <div
      className="fixed inset-0 z-[10020] flex items-center justify-center bg-black/55 p-4"
      role="dialog"
      aria-modal="true"
      aria-label="集合认证"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) props.onClose();
      }}
    >
      <div className="w-full max-w-[520px] max-h-[80vh] overflow-auto border border-line bg-[#333] shadow-2xl rounded-[6px]">
        <div className="flex items-center h-9 px-3 border-b border-line-soft">
          <span className="text-[12px] font-medium truncate">
            {props.collection.name} · 集合认证
          </span>
          <button
            className="pc-btn-icon !w-7 !h-7 ml-auto"
            title="关闭"
            onClick={props.onClose}
          >
            <X size={13} />
          </button>
        </div>
        <AuthEditor auth={auth} onChange={(next) => setAuth(next ?? { type: "none" })} />
        <div className="flex justify-end gap-1.5 px-3 py-2 border-t border-line-soft">
          <button className="pc-btn-secondary !h-7 px-3" onClick={props.onClose}>
            取消
          </button>
          <button
            className="pc-btn-primary !h-7 px-3"
            onClick={() => props.onSave({ ...props.collection, auth })}
          >
            保存
          </button>
        </div>
      </div>
    </div>
  );
}
