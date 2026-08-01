import { useEffect, useMemo, useState } from "react";
import { TerminalSquare, X } from "lucide-react";
import type { Collection, WorkspaceProject } from "../../workspaceTypes";

export function CurlImportDialog(props: {
  projects: WorkspaceProject[];
  collections: Collection[];
  busy?: boolean;
  onClose: () => void;
  onImport: (content: string, collectionId: string | null) => void;
}) {
  const [content, setContent] = useState("");
  const [collectionId, setCollectionId] = useState(props.collections[0]?.id ?? "");
  const trimmed = content.trim();
  const validPrefix = /^(?:curl|curl\.exe)\s/i.test(trimmed);

  const grouped = useMemo(
    () =>
      props.projects.map((project) => ({
        project,
        collections: props.collections.filter((item) => item.project_id === project.id),
      })),
    [props.collections, props.projects],
  );
  const ungrouped = props.collections.filter(
    (item) => !item.project_id || !props.projects.some((project) => project.id === item.project_id),
  );

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") props.onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [props.onClose]);

  return (
    <div
      className="fixed inset-0 z-[140] flex items-center justify-center bg-black/60 p-4"
      role="dialog"
      aria-modal="true"
      aria-label="导入 cURL"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !props.busy) props.onClose();
      }}
    >
      <form
        className="flex h-[min(560px,86vh)] w-[min(720px,94vw)] flex-col overflow-hidden rounded-[6px] border border-line bg-surface-1 shadow-2xl"
        onSubmit={(event) => {
          event.preventDefault();
          if (validPrefix && !props.busy) props.onImport(trimmed, collectionId || null);
        }}
      >
        <div className="flex h-10 shrink-0 items-center gap-2 border-b border-line-soft px-3">
          <TerminalSquare size={14} className="text-accent" />
          <span className="text-[12px] font-semibold">导入 cURL 请求</span>
          <button type="button" className="pc-btn-icon !ml-auto !h-7 !w-7" onClick={props.onClose}>
            <X size={13} />
          </button>
        </div>

        <div className="flex min-h-0 flex-1 flex-col gap-3 p-4">
          <label className="block shrink-0">
            <span className="mb-1.5 block text-[11px] text-ink-muted">导入到</span>
            <select
              className="pc-input !h-8 !text-[11px]"
              value={collectionId}
              onChange={(event) => setCollectionId(event.target.value)}
            >
              <option value="">自动新建“cURL 导入”集合</option>
              {grouped.map(({ project, collections }) =>
                collections.length ? (
                  <optgroup key={project.id} label={project.name}>
                    {collections.map((collection) => (
                      <option key={collection.id} value={collection.id}>{collection.name}</option>
                    ))}
                  </optgroup>
                ) : null,
              )}
              {ungrouped.length ? (
                <optgroup label="未分组">
                  {ungrouped.map((collection) => (
                    <option key={collection.id} value={collection.id}>{collection.name}</option>
                  ))}
                </optgroup>
              ) : null}
            </select>
          </label>

          <label className="flex min-h-0 flex-1 flex-col">
            <span className="mb-1.5 block text-[11px] text-ink-muted">cURL 命令</span>
            <textarea
              className="pc-input min-h-[240px] flex-1 resize-none !px-3 !py-2 font-mono !text-[11px] !leading-relaxed"
              value={content}
              autoFocus
              spellCheck={false}
              placeholder={'curl --request POST \\\n  --url https://api.example.com/users \\\n  --header "Content-Type: application/json" \\\n  --data \'{"name":"PulseCap"}\''}
              onChange={(event) => setContent(event.target.value)}
            />
          </label>
          {trimmed && !validPrefix ? (
            <p className="shrink-0 text-[10px] text-rose-300">请输入以 curl 或 curl.exe 开头的命令。</p>
          ) : (
            <p className="shrink-0 text-[10px] text-ink-faint">
              支持请求方法、URL、Header、认证、Cookie、查询参数和常见 Body 参数。
            </p>
          )}
        </div>

        <div className="flex shrink-0 justify-end gap-1.5 border-t border-line-soft px-3 py-2.5">
          <button type="button" className="pc-btn-secondary !h-7 px-3" disabled={props.busy} onClick={props.onClose}>
            取消
          </button>
          <button type="submit" className="pc-btn-primary !h-7 px-3" disabled={!validPrefix || props.busy}>
            {props.busy ? "导入中…" : "导入请求"}
          </button>
        </div>
      </form>
    </div>
  );
}
