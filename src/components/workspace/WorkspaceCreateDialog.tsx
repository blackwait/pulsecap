import { useEffect, useMemo, useState } from "react";
import { Braces, FolderPlus, PackagePlus, Plus, X } from "lucide-react";
import type { WorkspaceProject } from "../../workspaceTypes";

export type CreateTarget =
  | { kind: "project" }
  | { kind: "collection"; projectId?: string | null }
  | { kind: "folder"; collectionId: string; parentId: string | null }
  | { kind: "api"; collectionId: string; folderId: string | null };

const TARGET_META = {
  project: { title: "新建项目", label: "项目名称", placeholder: "例如：订单服务", icon: Plus },
  collection: { title: "新建集合", label: "集合名称", placeholder: "例如：订单 API", icon: PackagePlus },
  folder: { title: "新建文件夹", label: "文件夹名称", placeholder: "例如：订单查询", icon: FolderPlus },
  api: { title: "新建 API", label: "API 名称", placeholder: "例如：查询订单详情", icon: Braces },
} as const;

export function WorkspaceCreateDialog(props: {
  target: CreateTarget;
  projects: WorkspaceProject[];
  busy?: boolean;
  onClose: () => void;
  onSubmit: (name: string, projectId: string | null) => void;
}) {
  const meta = TARGET_META[props.target.kind];
  const Icon = meta.icon;
  const initialProjectId =
    props.target.kind === "collection"
      ? (props.target.projectId ?? props.projects[0]?.id ?? "")
      : "";
  const [name, setName] = useState("");
  const [projectId, setProjectId] = useState(initialProjectId);
  const trimmed = name.trim();
  const canSubmit = trimmed.length > 0 && !props.busy;

  useEffect(() => {
    setName("");
    setProjectId(initialProjectId);
  }, [initialProjectId, props.target.kind]);

  const projectRequired = props.target.kind === "collection" && props.projects.length > 0;
  const projectHint = useMemo(() => {
    if (props.target.kind !== "collection") return null;
    return props.projects.length === 0
      ? "当前没有项目，该集合将暂存到“未分组”。也可以先新建项目。"
      : "集合创建后会显示在所选项目下。";
  }, [props.projects.length, props.target.kind]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") props.onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [props.onClose]);

  const submit = (event: React.FormEvent) => {
    event.preventDefault();
    if (!canSubmit || (projectRequired && !projectId)) return;
    props.onSubmit(trimmed, projectId || null);
  };

  return (
    <div
      className="fixed inset-0 z-[140] flex items-center justify-center bg-black/60 p-4"
      role="dialog"
      aria-modal="true"
      aria-label={meta.title}
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !props.busy) props.onClose();
      }}
    >
      <form
        className="w-full max-w-[430px] overflow-hidden rounded-[6px] border border-line bg-surface-1 shadow-2xl"
        onSubmit={submit}
      >
        <div className="flex h-10 items-center gap-2 border-b border-line-soft px-3">
          <Icon size={14} className="text-accent" />
          <span className="text-[12px] font-semibold">{meta.title}</span>
          <button
            type="button"
            className="pc-btn-icon !ml-auto !h-7 !w-7"
            title="关闭"
            disabled={props.busy}
            onClick={props.onClose}
          >
            <X size={13} />
          </button>
        </div>

        <div className="space-y-3 p-4">
          {props.target.kind === "collection" && props.projects.length > 0 ? (
            <label className="block">
              <span className="mb-1.5 block text-[11px] text-ink-muted">所属项目</span>
              <select
                className="pc-input !h-8 !text-[11px]"
                value={projectId}
                onChange={(event) => setProjectId(event.target.value)}
                autoFocus
              >
                {props.projects.map((project) => (
                  <option key={project.id} value={project.id}>
                    {project.name}
                  </option>
                ))}
              </select>
            </label>
          ) : null}

          <label className="block">
            <span className="mb-1.5 block text-[11px] text-ink-muted">{meta.label}</span>
            <input
              className="pc-input !h-8 !text-[11px]"
              value={name}
              maxLength={120}
              placeholder={meta.placeholder}
              autoFocus={props.target.kind !== "collection" || props.projects.length === 0}
              onChange={(event) => setName(event.target.value)}
            />
          </label>

          {projectHint ? <p className="text-[10px] leading-relaxed text-ink-faint">{projectHint}</p> : null}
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
            className="pc-btn-primary !h-7 px-3"
            disabled={!canSubmit || (projectRequired && !projectId)}
          >
            {props.busy ? "创建中…" : "创建"}
          </button>
        </div>
      </form>
    </div>
  );
}
