import { Fragment, memo, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  ChevronDown,
  ChevronRight,
  FileCheck2,
  FilePlus2,
  Filter,
  FolderKanban,
  FolderPlus,
  MoreHorizontal,
  ListCollapse,
  Package,
  PackagePlus,
  Pencil,
  Plus,
  Search,
  TerminalSquare,
  Trash2,
} from "lucide-react";
import type {
  ApiSummary,
  Collection,
  FolderItem,
  SyncState,
  WorkspaceTree,
} from "../../workspaceTypes";

/** 同步状态的视觉标记：让源码已变动/已删除的接口一眼可见 */
const SYNC_BADGE: Record<SyncState, { dot: string; title: string } | null> = {
  manual: null,
  synced: null,
  updated: { dot: "#f5a623", title: "源码已更新，结构已刷新" },
  orphaned: { dot: "#ef4444", title: "源码中已不存在该接口" },
};

type DragNode = { kind: "collection" | "folder" | "api"; id: string };
type DropZone = "before" | "inside" | "after";
type CollectionProtocol = "http" | "rpc";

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

interface TreeIndex {
  foldersByParent: Map<string, FolderItem[]>;
  apisByParent: Map<string, ApiSummary[]>;
  folderById: Map<string, FolderItem>;
}

function collectionNodeKey(collectionId: string) {
  return `collection:${collectionId}`;
}

function folderNodeKey(folderId: string) {
  return `folder:${folderId}`;
}

function buildTreeIndex(folders: FolderItem[], apis: ApiSummary[]): TreeIndex {
  const foldersByParent = new Map<string, FolderItem[]>();
  const apisByParent = new Map<string, ApiSummary[]>();
  const folderById = new Map<string, FolderItem>();
  for (const folder of folders) {
    folderById.set(folder.id, folder);
    const key = folder.parent_id
      ? folderNodeKey(folder.parent_id)
      : collectionNodeKey(folder.collection_id);
    const siblings = foldersByParent.get(key);
    if (siblings) siblings.push(folder);
    else foldersByParent.set(key, [folder]);
  }
  for (const api of apis) {
    const key = api.folder_id
      ? folderNodeKey(api.folder_id)
      : collectionNodeKey(api.collection_id);
    const siblings = apisByParent.get(key);
    if (siblings) siblings.push(api);
    else apisByParent.set(key, [api]);
  }
  const bySortAndName = (left: { sort: number; name: string }, right: { sort: number; name: string }) =>
    left.sort - right.sort || left.name.localeCompare(right.name);
  foldersByParent.forEach((items) => items.sort(bySortAndName));
  apisByParent.forEach((items) => items.sort(bySortAndName));
  return { foldersByParent, apisByParent, folderById };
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

function sortCollections(collections: Collection[]) {
  return [...collections].sort((a, b) => a.sort - b.sort || a.name.localeCompare(b.name));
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
  reveal?: { kind: string; id: string; version: number } | null;
  onCreateFolder: (collectionId: string, parentId: string | null) => void;
  onCreateApi: (collectionId: string, folderId: string | null) => void;
  onRenameApi: (id: string) => void;
  onDeleteApi: (id: string) => void;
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
  onMoveCollection: (id: string, targetIndex: number) => Promise<void>;
  onContext: (
    kind: "project" | "collection" | "folder" | "api",
    id: string,
    ev: React.MouseEvent,
  ) => void;
}) {
  const [query, setQuery] = useState("");
  const [showFilters, setShowFilters] = useState(false);
  const [methodFilter, setMethodFilter] = useState("ALL");
  const [syncFilter, setSyncFilter] = useState<"all" | SyncState>("all");
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const [drag, setDrag] = useState<DragNode | null>(null);
  const [hint, setHint] = useState<string | null>(null);
  /** 已见过的分组 id：新导入/首次加载的分组默认折叠，已展开过的保持用户状态 */
  const knownGroupIds = useRef<Set<string>>(new Set());

  useEffect(() => {
    const groupIds = [
      ...props.tree.projects.map((project) => `project:${project.id}`),
      ...props.tree.collections.map((collection) => collection.id),
      ...props.tree.folders.map((folder) => folder.id),
    ];
    const known = knownGroupIds.current;
    const fresh: string[] = [];
    for (const id of groupIds) {
      if (!known.has(id)) {
        known.add(id);
        fresh.push(id);
      }
    }
    // 清理已删除节点，避免集合反复增删后 known 无限膨胀
    const alive = new Set(groupIds);
    for (const id of [...known]) {
      if (!alive.has(id)) known.delete(id);
    }
    if (fresh.length === 0) return;
    setCollapsed((current) => {
      const next = new Set(current);
      for (const id of fresh) next.add(id);
      return next;
    });
  }, [props.tree.projects, props.tree.collections, props.tree.folders]);

  useEffect(() => {
    const reveal = props.reveal;
    if (!reveal) return;
    setCollapsed((current) => {
      const next = new Set(current);
      let collectionId: string | undefined;
      const expandFolder = (folderId: string | null | undefined) => {
        const visited = new Set<string>();
        let folder = props.tree.folders.find((item) => item.id === folderId);
        while (folder && !visited.has(folder.id)) {
          visited.add(folder.id);
          next.delete(folder.id);
          collectionId = folder.collection_id;
          folder = folder.parent_id ? props.tree.folders.find((item) => item.id === folder?.parent_id) : undefined;
        }
      };
      if (reveal.kind === "collection") {
        collectionId = reveal.id;
      } else if (reveal.kind === "folder") {
        expandFolder(reveal.id);
      } else if (reveal.kind === "api") {
        next.delete(`api:${reveal.id}`);
        const api = props.tree.apis.find((item) => item.id === reveal.id);
        collectionId = api?.collection_id;
        expandFolder(api?.folder_id);
      }
      if (collectionId) next.delete(collectionId);
      const projectId = props.tree.collections.find((item) => item.id === collectionId)?.project_id;
      if (projectId) next.delete(`project:${projectId}`);
      return next;
    });
  }, [props.reveal, props.tree.apis, props.tree.collections, props.tree.folders]);

  const toggle = (id: string) =>
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });

  const collapseAll = () => {
    setCollapsed(new Set([
      ...props.tree.projects.map((project) => `project:${project.id}`),
      ...props.tree.collections.map((collection) => collection.id),
      ...props.tree.folders.map((folder) => folder.id),
      ...props.tree.apis.map((api) => `api:${api.id}`),
    ]));
  };

  const q = query.trim().toLowerCase();

  /** 命中搜索/筛选的接口 id */
  const matched = useMemo(() => {
    if (!q && methodFilter === "ALL" && syncFilter === "all") return null;
    return new Set(
      props.tree.apis
        .filter(
          (a) => {
            const keywordMatched =
              !q ||
              a.name.toLowerCase().includes(q) ||
              a.url.toLowerCase().includes(q) ||
              a.method.toLowerCase().includes(q) ||
              (a.cases ?? []).some((item) => item.name.toLowerCase().includes(q));
            return keywordMatched &&
              (methodFilter === "ALL" || a.method === methodFilter) &&
              (syncFilter === "all" || a.sync_state === syncFilter);
          },
        )
        .map((a) => a.id),
    );
  }, [methodFilter, props.tree.apis, q, syncFilter]);

  const treeIndex = useMemo(
    () => buildTreeIndex(props.tree.folders, props.tree.apis),
    [props.tree.apis, props.tree.folders],
  );

  const matchedFolderIds = useMemo(() => {
    if (!matched) return null;
    const result = new Set<string>();
    for (const api of props.tree.apis) {
      if (!matched.has(api.id)) continue;
      let folderId = api.folder_id;
      while (folderId) {
        if (result.has(folderId)) break;
        result.add(folderId);
        folderId = treeIndex.folderById.get(folderId)?.parent_id ?? null;
      }
    }
    return result;
  }, [matched, props.tree.apis, treeIndex]);

  const rpcCollectionIds = useMemo(
    () => new Set(
      props.tree.apis
        .filter((api) => api.transport === "dubbo")
        .map((api) => api.collection_id),
    ),
    [props.tree.apis],
  );

  const collectionProtocol = (collectionId: string): CollectionProtocol =>
    rpcCollectionIds.has(collectionId) ? "rpc" : "http";

  /** 分区内移动最终仍需转换成后端同项目集合列表的实际插入位置。 */
  const collectionMoveTargetIndex = (
    sourceId: string,
    targetId: string,
    after: boolean,
  ): number | null => {
    const source = props.tree.collections.find((collection) => collection.id === sourceId);
    const target = props.tree.collections.find((collection) => collection.id === targetId);
    if (
      !source ||
      !target ||
      source.project_id !== target.project_id ||
      collectionProtocol(source.id) !== collectionProtocol(target.id)
    ) {
      return null;
    }
    const siblings = sortCollections(
      props.tree.collections.filter(
        (collection) => collection.id !== sourceId && collection.project_id === source.project_id,
      ),
    );
    const targetIndex = siblings.findIndex((collection) => collection.id === targetId);
    if (targetIndex < 0) return null;
    return targetIndex + (after ? 1 : 0);
  };

  /** 搜索/筛选变化时展开命中接口的祖先；之后允许用户自由折叠/展开其他分组 */
  useEffect(() => {
    if (!matched) return;
    setCollapsed((current) => {
      const next = new Set(current);
      let changed = false;
      const expand = (id: string) => {
        if (next.delete(id)) changed = true;
      };
      const collectionById = new Map(props.tree.collections.map((collection) => [collection.id, collection]));
      for (const api of props.tree.apis) {
        if (!matched.has(api.id)) continue;
        expand(api.collection_id);
        const visited = new Set<string>();
        let folderId: string | null | undefined = api.folder_id;
        while (folderId && !visited.has(folderId)) {
          visited.add(folderId);
          expand(folderId);
          folderId = treeIndex.folderById.get(folderId)?.parent_id;
        }
        const projectId = collectionById.get(api.collection_id)?.project_id;
        if (projectId) expand(`project:${projectId}`);
        if ((api.cases ?? []).length > 0) expand(`api:${api.id}`);
      }
      return changed ? next : current;
    });
  }, [matched, props.tree.apis, props.tree.collections, treeIndex]);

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
        : drag.kind === "folder"
          ? props.onMoveFolder(drag.id, collectionId, folderId, targetIndex)
          : props.onMoveCollection(drag.id, targetIndex);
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
      if (drag.kind === "collection") {
        if (drag.id === collection.id) return;
        const source = props.tree.collections.find((item) => item.id === drag.id);
        if (
          !source ||
          source.project_id !== collection.project_id ||
          collectionProtocol(source.id) !== collectionProtocol(collection.id)
        ) {
          ev.dataTransfer.dropEffect = "none";
          setHint(null);
          return;
        }
        ev.preventDefault();
        ev.dataTransfer.dropEffect = "move";
        setHint(`collection:${collection.id}:${zoneAt(ev, false)}`);
      } else {
        ev.preventDefault();
        ev.dataTransfer.dropEffect = "move";
        setHint(`collection:${collection.id}:inside`);
      }
    },
    dropCollection: (collection, ev) => {
      ev.preventDefault();
      if (drag?.kind === "collection") {
        if (drag.id === collection.id) return;
        const zone = zoneAt(ev, false);
        const targetIndex = collectionMoveTargetIndex(
          drag.id,
          collection.id,
          zone === "after",
        );
        if (targetIndex === null) {
          finishDrag();
          return;
        }
        moveTo("", null, targetIndex);
        return;
      }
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

  const renderCollectionSections = (collections: Collection[]) => {
    const sorted = sortCollections(collections);
    const sections: Array<{ protocol: CollectionProtocol; collections: Collection[] }> = [
      {
        protocol: "http",
        collections: sorted.filter((collection) => collectionProtocol(collection.id) === "http"),
      },
      {
        protocol: "rpc",
        collections: sorted.filter((collection) => collectionProtocol(collection.id) === "rpc"),
      },
    ].filter((section) => section.collections.length > 0) as Array<{
      protocol: CollectionProtocol;
      collections: Collection[];
    }>;

    return sections.map((section, sectionIndex) => (
      <Fragment key={section.protocol}>
        <CollectionSectionHeader
          protocol={section.protocol}
          count={section.collections.length}
          separated={sectionIndex > 0}
        />
        {section.collections.map((collection, index) => {
          const previous = section.collections[index - 1];
          const next = section.collections[index + 1];
          return (
            <CollectionNode
              key={collection.id}
              collection={collection}
              protocol={section.protocol}
              treeIndex={treeIndex}
              collapsed={collapsed}
              matched={matched}
              matchedFolderIds={matchedFolderIds}
              activeApiId={props.activeApiId}
              onToggle={toggle}
              onOpenApi={props.onOpenApi}
              onCreateFolder={props.onCreateFolder}
              onCreateApi={props.onCreateApi}
              onRenameApi={props.onRenameApi}
              onDeleteApi={props.onDeleteApi}
              onContext={props.onContext}
              dnd={dnd}
              onMoveApi={props.onMoveApi}
              onMoveFolder={props.onMoveFolder}
              onMoveCollection={props.onMoveCollection}
              moveUpTargetIndex={previous
                ? collectionMoveTargetIndex(collection.id, previous.id, false)
                : null}
              moveDownTargetIndex={next
                ? collectionMoveTargetIndex(collection.id, next.id, true)
                : null}
            />
          );
        })}
      </Fragment>
    ));
  };

  return (
    <div className="flex flex-col h-full min-h-0 bg-white">
      <div className="px-3 py-3 border-b border-line-soft shrink-0">
        <div className="flex items-center gap-2">
          <div className="relative min-w-0 flex-1">
            <Search
              size={15}
              className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-ink-faint"
            />
            <input
              className="pc-input !h-9 !rounded-none !border-[#e9edf5] !bg-white !py-0 !pl-10 !pr-2.5 !text-[12px]"
              placeholder="搜索"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </div>
          <button
            type="button"
            className="flex h-9 w-9 shrink-0 items-center justify-center rounded-none border border-[#e9edf5] bg-white text-[#4f5b6f] hover:border-[#d8dded] hover:bg-[#f0fdfa] hover:text-[#0f766e]"
            title="筛选"
            onClick={() => setShowFilters((value) => !value)}
          >
            <Filter size={16} strokeWidth={1.8} />
          </button>
          <button
            type="button"
            className="flex h-9 w-9 shrink-0 items-center justify-center rounded-none border border-[#e9edf5] bg-white text-[#4f5b6f] hover:border-[#d8dded] hover:bg-[#f0fdfa] hover:text-[#0f766e]"
            title="折叠全部接口树"
            onClick={collapseAll}
          >
            <ListCollapse size={16} strokeWidth={1.8} />
          </button>
        </div>
        {showFilters ? (
          <div className="mt-2 grid grid-cols-2 gap-1.5">
            <select
              className="pc-input !h-7 !rounded-none !text-[11px]"
              value={methodFilter}
              onChange={(event) => setMethodFilter(event.target.value)}
              aria-label="按请求方法筛选"
            >
              <option value="ALL">全部方法</option>
              {["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "DUBBO"].map((method) => (
                <option key={method} value={method}>{method}</option>
              ))}
            </select>
            <select
              className="pc-input !h-7 !rounded-none !text-[11px]"
              value={syncFilter}
              onChange={(event) => setSyncFilter(event.target.value as "all" | SyncState)}
              aria-label="按同步状态筛选"
            >
              <option value="all">全部状态</option>
              <option value="manual">手工创建</option>
              <option value="synced">已同步</option>
              <option value="updated">源码已更新</option>
              <option value="orphaned">源码已删除</option>
            </select>
          </div>
        ) : null}
        <div className="mt-2 grid grid-cols-2 gap-1.5">
          <button
            type="button"
            className="inline-flex h-8 min-w-0 items-center justify-center gap-1 rounded-none border border-[#0f766e] bg-[#0f766e] px-2 text-[11px] font-semibold leading-none text-white hover:bg-[#0d9488]"
            onClick={props.onCreateProject}
            title="新建项目"
          >
            <Plus size={14} strokeWidth={2.2} className="shrink-0" />
            <span className="whitespace-nowrap">新建项目</span>
          </button>
          <button
            type="button"
            className="inline-flex h-8 min-w-0 items-center justify-center gap-1 rounded-none border border-[#d8dded] bg-white px-2 text-[11px] font-semibold leading-none text-[#4f5b6f] hover:border-[#0f766e]/40 hover:bg-[#f0fdfa] hover:text-[#0f766e]"
            onClick={props.onImportCurl}
            title="导入 cURL"
          >
            <TerminalSquare size={14} strokeWidth={2} className="shrink-0" />
            <span className="whitespace-nowrap">导入 cURL</span>
          </button>
        </div>
      </div>

      <div className="pc-api-tree-scroll flex-1 min-h-0 overflow-auto py-1">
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
          const open = !collapsed.has(`project:${project.id}`);
          return (
            <div key={project.id}>
              <div
                className="group flex h-[30px] cursor-pointer select-none items-center gap-1.5 px-4 hover:bg-[#f0fdfa]"
                onClick={() => toggle(`project:${project.id}`)}
                onContextMenu={(event) => props.onContext("project", project.id, event)}
              >
                <span className="shrink-0 text-ink-faint">
                  {open ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
                </span>
                <FolderKanban size={16} className="shrink-0 text-[#a3acbd]" />
                <span className="flex-1 truncate text-[13px] font-semibold text-[#4f5b6f]" title={project.name}>
                  {project.name}
                </span>
                <span className="shrink-0 text-[11px] tabular-nums text-ink-faint">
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
                  {renderCollectionSections(projectCollections)}
                  {projectCollections.length === 0 ? (
                    <button
                      className="h-7 w-full px-5 text-left text-[11px] text-ink-faint hover:text-accent"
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
        {renderCollectionSections(
          props.tree.collections.filter(
            (collection) =>
              !collection.project_id ||
              !props.tree.projects.some((project) => project.id === collection.project_id),
          ),
        )}

        {!q && (
          <div className="mt-4 border-t border-line-soft pt-3">
            <button
              className="flex h-8 w-full items-center gap-2 px-4 text-left text-[12px] font-medium text-[#667085] hover:bg-[#f0fdfa] hover:text-[#0f766e]"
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

function CollectionSectionHeader(props: {
  protocol: CollectionProtocol;
  count: number;
  separated: boolean;
}) {
  const rpc = props.protocol === "rpc";
  return (
    <div
      className={`flex h-7 items-center gap-2 px-3 ${
        props.separated ? "mt-1 border-t border-[#e5e7eb] pt-1" : ""
      }`}
      aria-label={`${rpc ? "RPC" : "HTTP"} 接口分组`}
    >
      <span className={`text-[10px] font-bold ${rpc ? "text-[#c2410c]" : "text-[#0f766e]"}`}>
        {rpc ? "RPC" : "HTTP"}
      </span>
      <span className={`h-px min-w-2 flex-1 ${rpc ? "bg-[#fed7aa]" : "bg-[#ccfbf1]"}`} />
      <span className="text-[10px] tabular-nums text-ink-faint">{props.count}</span>
    </div>
  );
}

function CollectionNode(props: {
  collection: Collection;
  protocol: CollectionProtocol;
  treeIndex: TreeIndex;
  collapsed: Set<string>;
  matched: Set<string> | null;
  matchedFolderIds: Set<string> | null;
  activeApiId: string | null;
  onToggle: (id: string) => void;
  onOpenApi: (id: string) => void;
  onCreateFolder: (collectionId: string, parentId: string | null) => void;
  onCreateApi: (collectionId: string, folderId: string | null) => void;
  onRenameApi: (id: string) => void;
  onDeleteApi: (id: string) => void;
  onContext: (
    kind: "collection" | "folder" | "api",
    id: string,
    ev: React.MouseEvent,
  ) => void;
  dnd: TreeDnd;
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
  onMoveCollection: (id: string, targetIndex: number) => Promise<void>;
  moveUpTargetIndex: number | null;
  moveDownTargetIndex: number | null;
}) {
  const c = props.collection;
  const open = !props.collapsed.has(c.id);
  const rpc = props.protocol === "rpc";

  const rootKey = collectionNodeKey(c.id);
  const rootFolders = props.treeIndex.foldersByParent.get(rootKey) ?? [];
  const rootApis = props.treeIndex.apisByParent.get(rootKey) ?? [];

  return (
    <div>
      <div
        className={`group flex h-8 cursor-pointer select-none items-center gap-1.5 px-3 pr-2 ${
          rpc ? "hover:bg-[#fff7ed]" : "hover:bg-[#f0fdfa]"
        } ${dropClass(props.dnd.hint, `collection:${c.id}`)}`}
        onClick={() => props.onToggle(c.id)}
        onContextMenu={(e) => props.onContext("collection", c.id, e)}
        draggable
        onDragStart={(e) => props.dnd.start({ kind: "collection", id: c.id }, e)}
        onDragEnd={props.dnd.end}
        onDragOver={(e) => props.dnd.overCollection(c, e)}
        onDrop={(e) => props.dnd.dropCollection(c, e)}
      >
        <span className="text-ink-faint shrink-0">
          {open ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
        </span>
        <Package size={16} className={`shrink-0 ${rpc ? "text-[#ea580c]" : "text-[#0f766e]"}`} />
        <span className={`text-[13px] font-medium truncate flex-1 ${rpc ? "text-[#9a3412]" : "text-[#4f5b6f]"}`} title={c.name}>
          {c.name}
        </span>
        <MoveButtons
          canUp={props.moveUpTargetIndex !== null}
          canDown={props.moveDownTargetIndex !== null}
          onUp={() => {
            if (props.moveUpTargetIndex !== null) {
              void props.onMoveCollection(c.id, props.moveUpTargetIndex);
            }
          }}
          onDown={() => {
            if (props.moveDownTargetIndex !== null) {
              void props.onMoveCollection(c.id, props.moveDownTargetIndex);
            }
          }}
        />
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
          {rootFolders.map((f, index) => (
            <FolderNode
              key={f.id}
              folder={f}
              depth={1}
              treeIndex={props.treeIndex}
              collapsed={props.collapsed}
              matched={props.matched}
              matchedFolderIds={props.matchedFolderIds}
              activeApiId={props.activeApiId}
              onToggle={props.onToggle}
              onOpenApi={props.onOpenApi}
              onCreateFolder={props.onCreateFolder}
              onCreateApi={props.onCreateApi}
              onRenameApi={props.onRenameApi}
              onDeleteApi={props.onDeleteApi}
              onContext={props.onContext}
              dnd={props.dnd}
              onMoveApi={props.onMoveApi}
              onMoveFolder={props.onMoveFolder}
              moveIndex={index}
              moveCount={rootFolders.length}
            />
          ))}
          {rootApis.map((a, index) =>
            !props.matched || props.matched.has(a.id) ? (
              <ApiNode
                key={a.id}
                api={a}
                depth={1}
                active={props.activeApiId === a.id}
                collapsed={props.collapsed}
                onToggle={props.onToggle}
                onOpen={props.onOpenApi}
                onCreate={() => props.onCreateApi(c.id, null)}
                onRename={props.onRenameApi}
                onDelete={props.onDeleteApi}
                onContext={props.onContext}
                dnd={props.dnd}
                onMoveApi={props.onMoveApi}
                moveIndex={index}
                moveCount={rootApis.length}
                folderId={null}
              />
            ) : null,
          )}
        </div>
      )}
    </div>
  );
}

function FolderNode(props: {
  folder: FolderItem;
  depth: number;
  treeIndex: TreeIndex;
  collapsed: Set<string>;
  matched: Set<string> | null;
  matchedFolderIds: Set<string> | null;
  activeApiId: string | null;
  onToggle: (id: string) => void;
  onOpenApi: (id: string) => void;
  onCreateFolder: (collectionId: string, parentId: string | null) => void;
  onCreateApi: (collectionId: string, folderId: string | null) => void;
  onRenameApi: (id: string) => void;
  onDeleteApi: (id: string) => void;
  onContext: (
    kind: "collection" | "folder" | "api",
    id: string,
    ev: React.MouseEvent,
  ) => void;
  dnd: TreeDnd;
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
  moveIndex: number;
  moveCount: number;
}) {
  const f = props.folder;
  const open = !props.collapsed.has(f.id);

  const parentKey = folderNodeKey(f.id);
  const children = props.treeIndex.foldersByParent.get(parentKey) ?? [];
  const apis = props.treeIndex.apisByParent.get(parentKey) ?? [];
  if (props.matched && !props.matchedFolderIds?.has(f.id)) return null;

  return (
    <div>
      <div
        className={`group flex h-[30px] cursor-pointer select-none items-center gap-1.5 hover:bg-[#f0fdfa] ${dropClass(props.dnd.hint, `folder:${f.id}`)}`}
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
        <span className="text-[13px] truncate flex-1 text-[#4f5b6f]">{f.name}</span>
        <span className="text-[11px] text-ink-dim tabular-nums shrink-0">
          {apis.length || ""}
        </span>
        <MoveButtons
          canUp={props.moveIndex > 0}
          canDown={props.moveIndex < props.moveCount - 1}
          onUp={() => props.onMoveFolder(f.id, f.collection_id, f.parent_id ?? null, props.moveIndex - 1)}
          onDown={() => props.onMoveFolder(f.id, f.collection_id, f.parent_id ?? null, props.moveIndex + 1)}
        />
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
          {children.map((cf, index) => (
            <FolderNode
              key={cf.id}
              folder={cf}
              depth={props.depth + 1}
              treeIndex={props.treeIndex}
              collapsed={props.collapsed}
              matched={props.matched}
              matchedFolderIds={props.matchedFolderIds}
              activeApiId={props.activeApiId}
              onToggle={props.onToggle}
              onOpenApi={props.onOpenApi}
              onCreateFolder={props.onCreateFolder}
              onCreateApi={props.onCreateApi}
              onRenameApi={props.onRenameApi}
              onDeleteApi={props.onDeleteApi}
              onContext={props.onContext}
              dnd={props.dnd}
              onMoveApi={props.onMoveApi}
              onMoveFolder={props.onMoveFolder}
              moveIndex={index}
              moveCount={children.length}
            />
          ))}
          {apis.map((a, index) =>
            !props.matched || props.matched.has(a.id) ? (
              <ApiNode
                key={a.id}
                api={a}
                depth={props.depth + 1}
                active={props.activeApiId === a.id}
                collapsed={props.collapsed}
                onToggle={props.onToggle}
                onOpen={props.onOpenApi}
                onCreate={() => props.onCreateApi(f.collection_id, f.id)}
                onRename={props.onRenameApi}
                onDelete={props.onDeleteApi}
                onContext={props.onContext}
                dnd={props.dnd}
                onMoveApi={props.onMoveApi}
                moveIndex={index}
                moveCount={apis.length}
                folderId={f.id}
              />
            ) : null,
          )}
        </div>
      )}
    </div>
  );
}

type ApiNodeProps = {
  api: ApiSummary;
  depth: number;
  active: boolean;
  collapsed: Set<string>;
  onToggle: (id: string) => void;
  onOpen: (id: string) => void;
  onCreate: () => void;
  onRename: (id: string) => void;
  onDelete: (id: string) => void;
  onContext: (kind: "api", id: string, ev: React.MouseEvent) => void;
  dnd: TreeDnd;
  onMoveApi: (
    id: string,
    collectionId: string,
    folderId: string | null,
    targetIndex: number,
  ) => Promise<void>;
  moveIndex: number;
  moveCount: number;
  folderId: string | null;
};

function apiDropHint(hint: string | null, id: string) {
  if (!hint?.startsWith(`api:${id}:`)) return null;
  return hint;
}

function apiNodePropsEqual(prev: ApiNodeProps, next: ApiNodeProps) {
  const prevApi = prev.api;
  const nextApi = next.api;
  if (prevApi.id !== nextApi.id) return false;
  if (prevApi.name !== nextApi.name) return false;
  if (prevApi.url !== nextApi.url) return false;
  if (prevApi.transport !== nextApi.transport) return false;
  if (prevApi.rpc_protocol !== nextApi.rpc_protocol) return false;
  if (prevApi.sync_state !== nextApi.sync_state) return false;
  if (prevApi.has_java_ref !== nextApi.has_java_ref) return false;
  if ((prevApi.cases?.length ?? 0) !== (nextApi.cases?.length ?? 0)) return false;
  if (prev.active !== next.active) return false;
  if (prev.depth !== next.depth) return false;
  if (prev.moveIndex !== next.moveIndex) return false;
  if (prev.moveCount !== next.moveCount) return false;
  if (prev.folderId !== next.folderId) return false;
  const apiKey = `api:${prevApi.id}`;
  if (prev.collapsed.has(apiKey) !== next.collapsed.has(apiKey)) return false;
  if (apiDropHint(prev.dnd.hint, prevApi.id) !== apiDropHint(next.dnd.hint, nextApi.id)) {
    return false;
  }
  if (prev.dnd.drag?.kind === "api" && prev.dnd.drag.id === prevApi.id) return false;
  if (next.dnd.drag?.kind === "api" && next.dnd.drag.id === nextApi.id) return false;
  return true;
}

const ApiNode = memo(function ApiNode(props: ApiNodeProps) {
  const a = props.api;
  const badge = SYNC_BADGE[a.sync_state];
  const cases = a.cases ?? [];
  const casesOpen = !props.collapsed.has(`api:${a.id}`);
  const move = (targetIndex: number) =>
    props.onMoveApi(a.id, a.collection_id, props.folderId, targetIndex);
  return (
    <div>
      <div
        className={`pc-api-tree-row group flex h-[30px] items-center gap-1.5 cursor-pointer select-none ${dropClass(
          props.dnd.hint,
          `api:${a.id}`,
        )} ${
          props.active ? "bg-[#ccfbf1] text-[#0f766e]" : "hover:bg-[#f0fdfa]"
        }`}
        style={{ paddingLeft: 16 + props.depth * 16, paddingRight: 16 }}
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
          className={`flex h-5 w-3 shrink-0 items-center justify-center text-ink-faint ${cases.length ? "" : "invisible"}`}
          onClick={(event) => {
            event.stopPropagation();
            props.onToggle(`api:${a.id}`);
          }}
        >
          {casesOpen ? <ChevronDown size={11} /> : <ChevronRight size={11} />}
        </span>
        <span className="pc-api-tree-name text-[13px]">{a.name}</span>
        {a.transport === "dubbo" ? (
          <span className={`shrink-0 rounded-[3px] px-1 py-0.5 font-mono text-[8px] font-bold tracking-wide ${a.rpc_protocol === "dubbo2" ? "bg-orange-50 text-orange-700" : "bg-sky-50 text-sky-700"}`} title="RPC 接口">
            {a.rpc_protocol === "dubbo2" ? "DUBBO2" : a.rpc_protocol === "grpc" ? "GRPC" : "TRI"}
          </span>
        ) : null}
        {badge && (
          <span
            className="w-1.5 h-1.5 rounded-full shrink-0"
            style={{ background: badge.dot }}
            title={badge.title}
          />
        )}
        {a.has_java_ref && !badge && (
          <span className="text-[8px] text-ink-dim shrink-0 font-mono" title="由 IDEA 插件同步">J</span>
        )}
        <span className="hidden shrink-0 items-center gap-1.5 group-hover:flex">
          <MoveButtons
            canUp={props.moveIndex > 0}
            canDown={props.moveIndex < props.moveCount - 1}
            onUp={() => move(props.moveIndex - 1)}
            onDown={() => move(props.moveIndex + 1)}
          />
          <button type="button" className="inline-flex h-6 w-6 items-center justify-center rounded-none text-[#8a94a6] hover:bg-[#e6fffa] hover:text-[#0f766e]" title="新建同级接口" onClick={(event) => { event.stopPropagation(); props.onCreate(); }}>
            <FilePlus2 size={14} strokeWidth={1.9} />
          </button>
          <button type="button" className="inline-flex h-6 w-6 items-center justify-center rounded-none text-[#8a94a6] hover:bg-[#e6fffa] hover:text-[#0f766e]" title="重命名接口" onClick={(event) => { event.stopPropagation(); props.onRename(a.id); }}>
            <Pencil size={14} strokeWidth={1.9} />
          </button>
          <button type="button" className="inline-flex h-6 w-6 items-center justify-center rounded-none text-[#8a94a6] hover:bg-rose-50 hover:text-rose-500" title="删除接口" onClick={(event) => { event.stopPropagation(); props.onDelete(a.id); }}>
            <Trash2 size={14} strokeWidth={1.9} />
          </button>
        </span>
      </div>
      {casesOpen && cases.map((item) => (
        <button
          key={item.id}
          type="button"
          className="flex h-7 w-full items-center gap-2 text-left text-[12px] text-[#667085] hover:bg-[#f0fdfa] hover:text-[#0f766e]"
          style={{ paddingLeft: 16 + props.depth * 16 + 28, paddingRight: 16 }}
          onClick={() => props.onOpen(a.id)}
          title={`用例：${item.name}`}
        >
          <FileCheck2 size={13} className="shrink-0 text-[#0f766e]" />
          <span className="min-w-0 flex-1 truncate">{item.name}</span>
          <span className="shrink-0 font-mono text-[10px] text-[#98a2b3]">{item.status}</span>
        </button>
      ))}
    </div>
  );
}, apiNodePropsEqual);

function MoveButtons(props: {
  onUp: () => void;
  onDown: () => void;
  canUp: boolean;
  canDown: boolean;
}) {
  const btn =
    "inline-flex h-6 w-6 items-center justify-center rounded-none text-[#8a94a6] hover:bg-[#e6fffa] hover:text-[#0f766e] disabled:pointer-events-none disabled:opacity-30";
  return (
    <span className="hidden shrink-0 items-center gap-0.5 group-hover:flex">
      <button
        type="button"
        className={btn}
        title="上移"
        disabled={!props.canUp}
        onClick={(e) => {
          e.stopPropagation();
          props.onUp();
        }}
      >
        <ArrowUp size={13} strokeWidth={1.9} />
      </button>
      <button
        type="button"
        className={btn}
        title="下移"
        disabled={!props.canDown}
        onClick={(e) => {
          e.stopPropagation();
          props.onDown();
        }}
      >
        <ArrowDown size={13} strokeWidth={1.9} />
      </button>
    </span>
  );
}

function NodeActions(props: {
  onFolder: (e: React.MouseEvent) => void;
  onApi: (e: React.MouseEvent) => void;
  onMore: (e: React.MouseEvent) => void;
}) {
  const btn =
    "inline-flex h-6 w-6 items-center justify-center rounded-none text-[#8a94a6] hover:bg-[#e6fffa] hover:text-[#0f766e]";
  return (
    <span className="hidden shrink-0 items-center gap-1.5 group-hover:flex">
      <button type="button" className={btn} title="新建文件夹" onClick={props.onFolder}>
        <FolderPlus size={15} strokeWidth={1.9} />
      </button>
      <button type="button" className={btn} title="新建接口" onClick={props.onApi}>
        <FilePlus2 size={15} strokeWidth={1.9} />
      </button>
      <button type="button" className={btn} title="更多" onClick={props.onMore}>
        <MoreHorizontal size={15} strokeWidth={1.9} />
      </button>
    </span>
  );
}
