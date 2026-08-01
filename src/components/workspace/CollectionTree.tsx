import { useMemo, useRef, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  FilePlus2,
  Filter,
  FolderKanban,
  FolderPlus,
  MoreHorizontal,
  Package,
  PackagePlus,
  Plus,
  Search,
  TerminalSquare,
  Upload,
} from "lucide-react";
import type {
  ApiSummary,
  Collection,
  FolderItem,
  SyncState,
  WorkspaceTree,
} from "../../workspaceTypes";
import { METHOD_COLORS } from "../../workspaceTypes";

/** 同步状态的视觉标记：让源码已变动/已删除的接口一眼可见 */
const SYNC_BADGE: Record<SyncState, { dot: string; title: string } | null> = {
  manual: null,
  synced: null,
  updated: { dot: "#f5a623", title: "源码已更新，结构已刷新" },
  orphaned: { dot: "#ef4444", title: "源码中已不存在该接口" },
};

type DragNode = { kind: "folder" | "api"; id: string };
type DropZone = "before" | "inside" | "after";

interface TreeDnd {
  drag: DragNode | null;
  hint: string | null;
  start: (node: DragNode, ev: React.DragEvent) => void;
  end: () => void;
  overCollection: (collection: Collection, ev: React.DragEvent) => void;
  dropCollection: (collection: Collection, ev: React.DragEvent) => void;
  overFolder: (folder: FolderItem, ev: React.DragEvent) => void;
  dropFolder: (folder: FolderItem, ev: React.DragEvent) => void;
  overApi: (api: ApiSummary, ev: React.DragEvent) => void;
  dropApi: (api: ApiSummary, ev: React.DragEvent) => void;
}

function zoneAt(ev: React.DragEvent, allowInside: boolean): DropZone {
  const rect = ev.currentTarget.getBoundingClientRect();
  const ratio = (ev.clientY - rect.top) / Math.max(rect.height, 1);
  if (ratio < (allowInside ? 0.25 : 0.5)) return "before";
  if (ratio > (allowInside ? 0.75 : 0.5)) return "after";
  return "inside";
}

function dropClass(hint: string | null, key: string) {
  if (hint === `${key}:inside`) return "bg-[#ccfbf1] ring-1 ring-inset ring-accent";
  if (hint === `${key}:before`) return "border-t border-accent";
  if (hint === `${key}:after`) return "border-b border-accent";
  return "";
}

export function CollectionTree(props: {
  tree: WorkspaceTree;
  activeApiId: string | null;
  onOpenApi: (id: string) => void;
  onCreateProject: () => void;
  onCreateCollection: (projectId?: string | null) => void;
  onImport: (file: File) => void;
  onImportCurl: () => void;
  onQuickRequest: () => void;
  onCreateFolder: (collectionId: string, parentId: string | null) => void;
  onCreateApi: (collectionId: string, folderId: string | null) => void;
  onMoveApi: (
    id: string,
    collectionId: string,
    folderId: string | null,
    targetIndex: number,
  ) => Promise<void>;
  onMoveFolder: (
    id: string,
    collectionId: string,
    parentId: string | null,
    targetIndex: number,
  ) => Promise<void>;
  onContext: (
    kind: "collection" | "folder" | "api",
    id: string,
    ev: React.MouseEvent,
  ) => void;
}) {
  const [query, setQuery] = useState("");
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const [drag, setDrag] = useState<DragNode | null>(null);
  const [hint, setHint] = useState<string | null>(null);
  const importInput = useRef<HTMLInputElement>(null);

  const toggle = (id: string) =>
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });

  const q = query.trim().toLowerCase();

  /** 命中搜索的接口 id；搜索时自动展开全部层级 */
  const matched = useMemo(() => {
    if (!q) return null;
    return new Set(
      props.tree.apis
        .filter(
          (a) =>
            a.name.toLowerCase().includes(q) ||
            a.url.toLowerCase().includes(q) ||
            a.method.toLowerCase().includes(q),
        )
        .map((a) => a.id),
    );
  }, [props.tree.apis, q]);

  const finishDrag = () => {
    setDrag(null);
    setHint(null);
  };

  const moveTo = (
    collectionId: string,
    folderId: string | null,
    targetIndex: number,
  ) => {
    if (!drag) return;
    const operation =
      drag.kind === "api"
        ? props.onMoveApi(drag.id, collectionId, folderId, targetIndex)
        : props.onMoveFolder(drag.id, collectionId, folderId, targetIndex);
    finishDrag();
    void operation;
  };

  const dnd: TreeDnd = {
    drag,
    hint,
    start: (node, ev) => {
      setDrag(node);
      ev.dataTransfer.effectAllowed = "move";
      ev.dataTransfer.setData("text/plain", `${node.kind}:${node.id}`);
    },
    end: finishDrag,
    overCollection: (collection, ev) => {
      if (!drag) return;
      ev.preventDefault();
      ev.dataTransfer.dropEffect = "move";
      setHint(`collection:${collection.id}:inside`);
    },
    dropCollection: (collection, ev) => {
      ev.preventDefault();
      const count =
        drag?.kind === "folder"
          ? props.tree.folders.filter(
              (folder) =>
                folder.id !== drag.id &&
                folder.collection_id === collection.id &&
                !folder.parent_id,
            ).length
          : props.tree.apis.filter(
              (api) =>
                api.id !== drag?.id && api.collection_id === collection.id && !api.folder_id,
            ).length;
      moveTo(collection.id, null, count);
    },
    overFolder: (folder, ev) => {
      if (!drag || (drag.kind === "folder" && drag.id === folder.id)) return;
      ev.preventDefault();
      ev.stopPropagation();
      const zone = drag.kind === "api" ? "inside" : zoneAt(ev, true);
      setHint(`folder:${folder.id}:${zone}`);
    },
    dropFolder: (folder, ev) => {
      if (!drag || (drag.kind === "folder" && drag.id === folder.id)) return;
      ev.preventDefault();
      ev.stopPropagation();
      const zone = drag.kind === "api" ? "inside" : zoneAt(ev, true);
      if (zone === "inside") {
        const count =
          drag.kind === "folder"
            ? props.tree.folders.filter(
                (child) => child.id !== drag.id && child.parent_id === folder.id,
              ).length
            : props.tree.apis.filter(
                (api) => api.id !== drag.id && api.folder_id === folder.id,
              ).length;
        moveTo(folder.collection_id, folder.id, count);
        return;
      }
      const siblings = props.tree.folders
        .filter(
          (sibling) =>
            sibling.id !== drag.id &&
            sibling.collection_id === folder.collection_id &&
            sibling.parent_id === folder.parent_id,
        )
        .sort((a, b) => a.sort - b.sort || a.name.localeCompare(b.name));
      const index = Math.max(0, siblings.findIndex((sibling) => sibling.id === folder.id));
      moveTo(folder.collection_id, folder.parent_id ?? null, index + (zone === "after" ? 1 : 0));
    },
    overApi: (api, ev) => {
      if (!drag || drag.kind !== "api" || drag.id === api.id) return;
      ev.preventDefault();
      ev.stopPropagation();
      setHint(`api:${api.id}:${zoneAt(ev, false)}`);
    },
    dropApi: (api, ev) => {
      if (!drag || drag.kind !== "api" || drag.id === api.id) return;
      ev.preventDefault();
      ev.stopPropagation();
      const zone = zoneAt(ev, false);
      const siblings = props.tree.apis
        .filter(
          (sibling) =>
            sibling.id !== drag.id &&
            sibling.collection_id === api.collection_id &&
            sibling.folder_id === api.folder_id,
        )
        .sort((a, b) => a.sort - b.sort || a.name.localeCompare(b.name));
      const index = Math.max(0, siblings.findIndex((sibling) => sibling.id === api.id));
      moveTo(api.collection_id, api.folder_id ?? null, index + (zone === "after" ? 1 : 0));
    },
  };

  return (
    <div className="flex flex-col h-full min-h-0 bg-white">
      <div className="px-3 py-3 border-b border-line-soft shrink-0">
        <div className="flex items-center gap-2">
          <div className="relative flex-1 min-w-0">
          <Search
            size={20}
            className="absolute left-4 top-1/2 -translate-y-1/2 text-ink-faint pointer-events-none"
          />
          <input
            className="pc-input !h-12 !rounded-[12px] !border-[#e9edf5] !bg-white !pl-12 !text-[15px]"
            placeholder="搜索"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
          </div>
          <button
            className="flex h-12 w-12 shrink-0 items-center justify-center rounded-[12px] border border-[#e9edf5] bg-white text-[#4f5b6f] hover:border-[#d8dded] hover:bg-[#f0fdfa] hover:text-[#0f766e]"
            title="筛选"
          >
            <Filter size={22} strokeWidth={1.8} />
          </button>
          <button
            className="flex h-12 w-12 shrink-0 items-center justify-center rounded-[12px] bg-[#0f766e] text-white shadow-[0_8px_20px_rgba(15,118,110,0.2)] hover:bg-[#0d9488]"
            onClick={() => props.onCreateCollection(null)}
            title="新建集合"
          >
            <Plus size={24} strokeWidth={2.2} />
          </button>
        </div>
        <div className="mt-2 hidden grid-cols-2 gap-1.5">
          <button
            className="pc-btn-secondary !h-7 !text-[11px]"
            onClick={props.onCreateProject}
          >
            <FolderKanban size={12} /> 新建项目
          </button>
          <button
            className="pc-btn-secondary !h-7 !text-[11px]"
            onClick={() => props.onCreateCollection(null)}
          >
            <Package size={12} /> 新建集合
          </button>
          <button
            className="pc-btn-secondary !h-7 !text-[11px]"
            onClick={() => importInput.current?.click()}
          >
            <Upload size={12} /> 导入
          </button>
          <button
            className="pc-btn-secondary !h-7 !text-[11px]"
            onClick={props.onImportCurl}
          >
            <TerminalSquare size={12} /> 导入 cURL
          </button>
          <input
            ref={importInput}
            className="hidden"
            type="file"
            accept=".json,.yaml,.yml,.har,.txt,.curl,application/json,text/yaml,text/plain"
            onChange={(event) => {
              const file = event.target.files?.[0];
              event.target.value = "";
              if (file) props.onImport(file);
            }}
          />
        </div>
      </div>

      <div className="flex-1 min-h-0 overflow-auto py-1">
        {props.tree.projects.length === 0 && props.tree.collections.length === 0 && (
          <div className="px-3 py-6 text-[11px] text-ink-faint leading-relaxed">
            还没有项目和集合。
            <br />
            新建项目后即可创建集合和 API。
          </div>
        )}

        {props.tree.projects.map((project) => {
          const projectCollections = props.tree.collections.filter(
            (collection) => collection.project_id === project.id,
          );
          const open = !!q || !collapsed.has(`project:${project.id}`);
          return (
            <div key={project.id}>
              <div
                className="group flex h-8 cursor-pointer select-none items-center gap-1.5 px-4 hover:bg-[#f0fdfa]"
                onClick={() => toggle(`project:${project.id}`)}
              >
                <span className="shrink-0 text-ink-faint">
                  {open ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
                </span>
                <FolderKanban size={16} className="shrink-0 text-[#a3acbd]" />
                <span className="flex-1 truncate text-[14px] font-semibold text-[#4f5b6f]" title={project.name}>
                  {project.name}
                </span>
                <span className="shrink-0 text-[13px] tabular-nums text-ink-faint">
                  {projectCollections.length}
                </span>
                <button
                  className="pc-btn-icon !h-5 !w-5 opacity-0 group-hover:opacity-100"
                  title="在项目中新建集合"
                  onClick={(event) => {
                    event.stopPropagation();
                    props.onCreateCollection(project.id);
                  }}
                >
                  <PackagePlus size={11} />
                </button>
              </div>
              {open ? (
                <div className="ml-5 border-l border-line-soft">
                  {projectCollections.map((collection) => (
                    <CollectionNode
                      key={collection.id}
                      collection={collection}
                      tree={props.tree}
                      collapsed={collapsed}
                      forceExpand={!!q}
                      matched={matched}
                      activeApiId={props.activeApiId}
                      onToggle={toggle}
                      onOpenApi={props.onOpenApi}
                      onCreateFolder={props.onCreateFolder}
                      onCreateApi={props.onCreateApi}
                      onContext={props.onContext}
                      dnd={dnd}
                    />
                  ))}
                  {projectCollections.length === 0 ? (
                    <button
                      className="h-8 w-full px-5 text-left text-[13px] text-ink-faint hover:text-accent"
                      onClick={() => props.onCreateCollection(project.id)}
                    >
                      + 新建第一个集合
                    </button>
                  ) : null}
                </div>
              ) : null}
            </div>
          );
        })}

        {props.tree.collections.some(
          (collection) =>
            !collection.project_id ||
            !props.tree.projects.some((project) => project.id === collection.project_id),
        ) ? (
          <div className="px-4 pb-1 pt-3 text-[12px] font-semibold tracking-wide text-ink-faint">
            未分组集合
          </div>
        ) : null}
        {props.tree.collections
          .filter(
            (collection) =>
              !collection.project_id ||
              !props.tree.projects.some((project) => project.id === collection.project_id),
          )
          .map((collection) => (
            <CollectionNode
              key={collection.id}
              collection={collection}
              tree={props.tree}
              collapsed={collapsed}
              forceExpand={!!q}
              matched={matched}
              activeApiId={props.activeApiId}
              onToggle={toggle}
              onOpenApi={props.onOpenApi}
              onCreateFolder={props.onCreateFolder}
              onCreateApi={props.onCreateApi}
              onContext={props.onContext}
              dnd={dnd}
            />
          ))}

        {!q && (
          <div className="mt-4 border-t border-line-soft pt-3">
            <button className="flex h-9 w-full items-center gap-3 px-4 text-left text-[15px] font-medium text-[#667085] hover:bg-[#f0fdfa] hover:text-[#0f766e]">
              <Package size={18} className="text-[#a3acbd]" />
              <span className="flex-1">数据模型</span>
              <ChevronRight size={15} />
            </button>
            <button className="flex h-9 w-full items-center gap-3 px-4 text-left text-[15px] font-medium text-[#667085] hover:bg-[#f0fdfa] hover:text-[#0f766e]">
              <PackagePlus size={18} className="text-[#a3acbd]" />
              <span className="flex-1">组件库</span>
              <ChevronRight size={15} />
            </button>
            <button
              className="flex h-9 w-full items-center gap-3 px-4 text-left text-[15px] font-medium text-[#667085] hover:bg-[#f0fdfa] hover:text-[#0f766e]"
              onClick={props.onQuickRequest}
            >
              <TerminalSquare size={18} className="text-[#a3acbd]" />
              <span className="flex-1">快捷请求</span>
              <ChevronRight size={15} />
            </button>
          </div>
        )}
      </div>
    </div>
  );
}

function CollectionNode(props: {
  collection: Collection;
  tree: WorkspaceTree;
  collapsed: Set<string>;
  forceExpand: boolean;
  matched: Set<string> | null;
  activeApiId: string | null;
  onToggle: (id: string) => void;
  onOpenApi: (id: string) => void;
  onCreateFolder: (collectionId: string, parentId: string | null) => void;
  onCreateApi: (collectionId: string, folderId: string | null) => void;
  onContext: (
    kind: "collection" | "folder" | "api",
    id: string,
    ev: React.MouseEvent,
  ) => void;
  dnd: TreeDnd;
}) {
  const c = props.collection;
  const open = props.forceExpand || !props.collapsed.has(c.id);

  const rootFolders = props.tree.folders
    .filter((f) => f.collection_id === c.id && !f.parent_id)
    .sort((a, b) => a.sort - b.sort || a.name.localeCompare(b.name));
  const rootApis = props.tree.apis
    .filter((a) => a.collection_id === c.id && !a.folder_id)
    .sort((a, b) => a.sort - b.sort || a.name.localeCompare(b.name));

  const total = props.tree.apis.filter((a) => a.collection_id === c.id).length;

  return (
    <div>
      <div
        className={`group flex h-8 cursor-pointer select-none items-center gap-1.5 px-4 hover:bg-[#f0fdfa] ${dropClass(props.dnd.hint, `collection:${c.id}`)}`}
        onClick={() => props.onToggle(c.id)}
        onContextMenu={(e) => props.onContext("collection", c.id, e)}
        onDragOver={(e) => props.dnd.overCollection(c, e)}
        onDrop={(e) => props.dnd.dropCollection(c, e)}
      >
        <span className="text-ink-faint shrink-0">
          {open ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
        </span>
        <Package size={16} className="text-[#0f766e] shrink-0" />
        <span className="text-[14px] font-medium truncate flex-1 text-[#4f5b6f]" title={c.name}>
          {c.name}
        </span>
        <span className="text-[13px] text-ink-faint tabular-nums shrink-0">{total}</span>
        <NodeActions
          onFolder={(e) => {
            e.stopPropagation();
            props.onCreateFolder(c.id, null);
          }}
          onApi={(e) => {
            e.stopPropagation();
            props.onCreateApi(c.id, null);
          }}
          onMore={(e) => {
            e.stopPropagation();
            props.onContext("collection", c.id, e);
          }}
        />
      </div>

      {open && (
        <div>
          {rootFolders.map((f) => (
            <FolderNode
              key={f.id}
              folder={f}
              depth={1}
              tree={props.tree}
              collapsed={props.collapsed}
              forceExpand={props.forceExpand}
              matched={props.matched}
              activeApiId={props.activeApiId}
              onToggle={props.onToggle}
              onOpenApi={props.onOpenApi}
              onCreateFolder={props.onCreateFolder}
              onCreateApi={props.onCreateApi}
              onContext={props.onContext}
              dnd={props.dnd}
            />
          ))}
          {rootApis
            .filter((a) => !props.matched || props.matched.has(a.id))
            .map((a) => (
              <ApiNode
                key={a.id}
                api={a}
                depth={1}
                active={props.activeApiId === a.id}
                onOpen={props.onOpenApi}
                onContext={props.onContext}
                dnd={props.dnd}
              />
            ))}
        </div>
      )}
    </div>
  );
}

function FolderNode(props: {
  folder: FolderItem;
  depth: number;
  tree: WorkspaceTree;
  collapsed: Set<string>;
  forceExpand: boolean;
  matched: Set<string> | null;
  activeApiId: string | null;
  onToggle: (id: string) => void;
  onOpenApi: (id: string) => void;
  onCreateFolder: (collectionId: string, parentId: string | null) => void;
  onCreateApi: (collectionId: string, folderId: string | null) => void;
  onContext: (
    kind: "collection" | "folder" | "api",
    id: string,
    ev: React.MouseEvent,
  ) => void;
  dnd: TreeDnd;
}) {
  const f = props.folder;
  const open = props.forceExpand || !props.collapsed.has(f.id);

  const children = props.tree.folders
    .filter((x) => x.parent_id === f.id)
    .sort((a, b) => a.sort - b.sort || a.name.localeCompare(b.name));
  const apis = props.tree.apis
    .filter((a) => a.folder_id === f.id)
    .sort((a, b) => a.sort - b.sort || a.name.localeCompare(b.name));

  const visibleApis = apis.filter((a) => !props.matched || props.matched.has(a.id));
  // 搜索时把空文件夹藏起来，减少噪音
  if (props.matched && visibleApis.length === 0 && children.length === 0) return null;

  return (
    <div>
      <div
        className={`group flex h-8 cursor-pointer select-none items-center gap-1.5 hover:bg-[#f0fdfa] ${dropClass(props.dnd.hint, `folder:${f.id}`)}`}
        style={{ paddingLeft: 16 + props.depth * 16, paddingRight: 16 }}
        onClick={() => props.onToggle(f.id)}
        onContextMenu={(e) => props.onContext("folder", f.id, e)}
        draggable
        onDragStart={(e) => props.dnd.start({ kind: "folder", id: f.id }, e)}
        onDragEnd={props.dnd.end}
        onDragOver={(e) => props.dnd.overFolder(f, e)}
        onDrop={(e) => props.dnd.dropFolder(f, e)}
        title={f.source_path || f.name}
      >
        <span className="text-ink-faint shrink-0">
          {open ? <ChevronDown size={11} /> : <ChevronRight size={11} />}
        </span>
        <span className="text-[14px] truncate flex-1 text-[#4f5b6f]">{f.name}</span>
        <span className="text-[13px] text-ink-dim tabular-nums shrink-0">
          {apis.length || ""}
        </span>
        <NodeActions
          onFolder={(e) => {
            e.stopPropagation();
            props.onCreateFolder(f.collection_id, f.id);
          }}
          onApi={(e) => {
            e.stopPropagation();
            props.onCreateApi(f.collection_id, f.id);
          }}
          onMore={(e) => {
            e.stopPropagation();
            props.onContext("folder", f.id, e);
          }}
        />
      </div>

      {open && (
        <div>
          {children.map((cf) => (
            <FolderNode
              key={cf.id}
              folder={cf}
              depth={props.depth + 1}
              tree={props.tree}
              collapsed={props.collapsed}
              forceExpand={props.forceExpand}
              matched={props.matched}
              activeApiId={props.activeApiId}
              onToggle={props.onToggle}
              onOpenApi={props.onOpenApi}
              onCreateFolder={props.onCreateFolder}
              onCreateApi={props.onCreateApi}
              onContext={props.onContext}
              dnd={props.dnd}
            />
          ))}
          {visibleApis.map((a) => (
            <ApiNode
              key={a.id}
              api={a}
              depth={props.depth + 1}
              active={props.activeApiId === a.id}
              onOpen={props.onOpenApi}
              onContext={props.onContext}
              dnd={props.dnd}
            />
          ))}
        </div>
      )}
    </div>
  );
}

function ApiNode(props: {
  api: ApiSummary;
  depth: number;
  active: boolean;
  onOpen: (id: string) => void;
  onContext: (kind: "api", id: string, ev: React.MouseEvent) => void;
  dnd: TreeDnd;
}) {
  const a = props.api;
  const badge = SYNC_BADGE[a.sync_state];
  return (
    <div
      className={`flex items-center gap-1.5 h-6 cursor-pointer select-none ${dropClass(
        props.dnd.hint,
        `api:${a.id}`,
      )} ${
        props.active ? "bg-[#ccfbf1] text-[#0f766e]" : "hover:bg-[#f0fdfa]"
      }`}
      style={{ paddingLeft: 16 + props.depth * 16 + 18, paddingRight: 16 }}
      onClick={() => props.onOpen(a.id)}
      onContextMenu={(e) => props.onContext("api", a.id, e)}
      draggable
      onDragStart={(e) => props.dnd.start({ kind: "api", id: a.id }, e)}
      onDragEnd={props.dnd.end}
      onDragOver={(e) => props.dnd.overApi(a, e)}
      onDrop={(e) => props.dnd.dropApi(a, e)}
      title={a.url}
    >
      <span
        className="text-[13px] font-bold shrink-0 w-[42px] text-right tabular-nums"
        style={{ color: METHOD_COLORS[a.method] || "#a0a0a0" }}
      >
        {a.method}
      </span>
      <span className="text-[14px] truncate flex-1">{a.name}</span>
      {badge && (
        <span
          className="w-1.5 h-1.5 rounded-full shrink-0"
          style={{ background: badge.dot }}
          title={badge.title}
        />
      )}
      {a.has_java_ref && !badge && (
        <span
          className="text-[8px] text-ink-dim shrink-0 font-mono"
          title="由 IDEA 插件同步"
        >
          J
        </span>
      )}
    </div>
  );
}

function NodeActions(props: {
  onFolder: (e: React.MouseEvent) => void;
  onApi: (e: React.MouseEvent) => void;
  onMore: (e: React.MouseEvent) => void;
}) {
  return (
    <span className="hidden group-hover:flex items-center gap-0.5 shrink-0">
      <button
        className="p-0.5 text-ink-faint hover:text-ink-primary"
        title="新建文件夹"
        onClick={props.onFolder}
      >
        <FolderPlus size={11} />
      </button>
      <button
        className="p-0.5 text-ink-faint hover:text-ink-primary"
        title="新建接口"
        onClick={props.onApi}
      >
        <FilePlus2 size={11} />
      </button>
      <button
        className="p-0.5 text-ink-faint hover:text-ink-primary"
        title="更多"
        onClick={props.onMore}
      >
        <MoreHorizontal size={11} />
      </button>
    </span>
  );
}
