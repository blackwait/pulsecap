import { useEffect, useMemo, useState } from "react";
import { Check, FileCode2, LibraryBig, Search, X } from "lucide-react";
import type { ScriptLibraryItem } from "../../workspaceTypes";

const SCRIPT_KIND_LABEL = {
  pre: "前置脚本",
  common: "通用脚本",
} as const;

export function PreRequestScriptPickerDialog(props: {
  scripts: ScriptLibraryItem[];
  existingScriptIds: string[];
  onAdd: (scriptIds: string[]) => void;
  onManageScriptLibrary: () => void;
  onClose: () => void;
}) {
  const [query, setQuery] = useState("");
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const existingIds = useMemo(
    () => new Set(props.existingScriptIds),
    [props.existingScriptIds],
  );
  const availableScripts = useMemo(
    () => props.scripts
      .filter((script) => script.kind === "pre" || script.kind === "common")
      .sort((left, right) => left.sort - right.sort || left.created_at - right.created_at),
    [props.scripts],
  );
  const visibleScripts = useMemo(() => {
    const needle = query.trim().toLocaleLowerCase();
    if (!needle) return availableScripts;
    return availableScripts.filter((script) =>
      `${script.name} ${script.description} ${SCRIPT_KIND_LABEL[script.kind as "pre" | "common"]}`
        .toLocaleLowerCase()
        .includes(needle),
    );
  }, [availableScripts, query]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") props.onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [props.onClose]);

  const toggle = (script: ScriptLibraryItem) => {
    if (!script.enabled || existingIds.has(script.id)) return;
    setSelectedIds((current) => current.includes(script.id)
      ? current.filter((id) => id !== script.id)
      : [...current, script.id]);
  };

  const addSelected = () => {
    if (selectedIds.length === 0) return;
    props.onAdd(selectedIds);
    props.onClose();
  };

  return (
    <div
      className="fixed inset-0 z-[10050] flex items-center justify-center bg-[#211f1a]/45 p-4 backdrop-blur-[2px]"
      role="dialog"
      aria-modal="true"
      aria-label="选择前置脚本"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) props.onClose();
      }}
    >
      <section className="flex h-[min(600px,86vh)] w-[min(620px,94vw)] flex-col overflow-hidden rounded-[8px] border border-[#d8d2c7] bg-[#fbfaf6] shadow-[0_24px_80px_rgba(40,35,27,0.24)]">
        <header className="flex h-11 shrink-0 items-center gap-2 border-b border-[#ded8ce] bg-[#f4f1e9] px-4">
          <FileCode2 size={15} className="text-[#0f766e]" />
          <h2 className="text-[12px] font-semibold text-[#191814]">选择前置脚本</h2>
          <span className="text-[10px] text-[#817b70]">按勾选顺序添加</span>
          <button className="ml-auto pc-btn-icon !h-7 !w-7" onClick={props.onClose} title="关闭">
            <X size={14} />
          </button>
        </header>

        <div className="flex shrink-0 items-center gap-2 border-b border-[#e5dfd5] bg-white px-3 py-2">
          <div className="relative min-w-0 flex-1">
            <Search size={13} className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-[#8b857a]" />
            <input
              autoFocus
              className="pc-input !h-8 !pl-8 !text-[11px]"
              value={query}
              placeholder="搜索脚本名称或说明"
              onChange={(event) => setQuery(event.target.value)}
            />
          </div>
          <button
            className="pc-btn-secondary !h-8 !text-[11px]"
            onClick={() => {
              props.onClose();
              props.onManageScriptLibrary();
            }}
          >
            <LibraryBig size={13} /> 管理脚本库
          </button>
        </div>

        <div className="min-h-0 flex-1 overflow-auto bg-[#fafbff] p-3">
          <div className="space-y-1.5">
            {visibleScripts.map((script) => {
              const alreadyAdded = existingIds.has(script.id);
              const selected = selectedIds.includes(script.id);
              const selectable = script.enabled && !alreadyAdded;
              return (
                <button
                  key={script.id}
                  className={`grid min-h-12 w-full grid-cols-[24px_minmax(0,1fr)_auto] items-center gap-2 rounded-[7px] border px-3 py-2 text-left ${
                    selected
                      ? "border-[#80b8ad] bg-[#ecfdf8]"
                      : selectable
                        ? "border-[#dce1e9] bg-white hover:border-[#9fc9c0] hover:bg-[#f0fdfa]"
                        : "cursor-not-allowed border-[#e5e7eb] bg-[#f5f6f8] opacity-65"
                  }`}
                  disabled={!selectable}
                  onClick={() => toggle(script)}
                >
                  <span className={`flex h-4 w-4 items-center justify-center rounded-[4px] border ${
                    selected ? "border-[#0f766e] bg-[#0f766e] text-white" : "border-[#b8c0cc] bg-white"
                  }`}>
                    {selected ? <Check size={11} /> : null}
                  </span>
                  <span className="min-w-0">
                    <span className="block truncate text-[11px] font-semibold text-[#344054]">{script.name}</span>
                    <span className="mt-0.5 block truncate text-[10px] text-[#667085]">
                      {script.description || SCRIPT_KIND_LABEL[script.kind as "pre" | "common"]}
                    </span>
                  </span>
                  <span className={`shrink-0 text-[10px] ${alreadyAdded || !script.enabled ? "text-amber-700" : "text-[#667085]"}`}>
                    {alreadyAdded ? "已添加" : script.enabled ? SCRIPT_KIND_LABEL[script.kind as "pre" | "common"] : "已停用"}
                  </span>
                </button>
              );
            })}
          </div>

          {visibleScripts.length === 0 ? (
            <div className="flex h-full min-h-40 flex-col items-center justify-center text-center text-[11px] text-[#817b70]">
              <FileCode2 size={22} className="mb-2 text-[#aaa398]" />
              {query.trim() ? "没有匹配的脚本" : "当前项目没有前置或通用脚本"}
            </div>
          ) : null}
        </div>

        <footer className="flex min-h-12 shrink-0 items-center border-t border-[#ded8ce] bg-[#f4f1e9] px-4 py-2">
          <span className="text-[10px] text-[#746f65]">已选择 {selectedIds.length} 个脚本</span>
          <button className="ml-auto pc-btn-secondary !h-8" onClick={props.onClose}>取消</button>
          <button className="ml-2 pc-btn-primary !h-8" disabled={selectedIds.length === 0} onClick={addSelected}>
            添加所选{selectedIds.length > 0 ? `（${selectedIds.length}）` : ""}
          </button>
        </footer>
      </section>
    </div>
  );
}

