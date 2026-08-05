import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Cookie as CookieIcon, ChevronDown, Code2, FolderTree, Globe2, History, LibraryBig, Menu, Pin, PinOff, Plus, RadioTower, ServerCog, X } from "lucide-react";
import { CollectionTree } from "./CollectionTree";
import { EnvironmentPanel } from "./EnvironmentPanel";
import { RequestEditor, type EditorTab } from "./RequestEditor";
import { ResponsePanel } from "./ResponsePanel";
import { HistoryPanel } from "./HistoryPanel";
import { CollectionAuthDialog } from "./CollectionAuthDialog";
import { CookieJarPanel } from "./CookieJarPanel";
import { RunnerDialog } from "./RunnerDialog";
import { CodeSnippetDialog } from "./CodeSnippetDialog";
import { ProtocolDialog } from "./ProtocolDialog";
import { SearchReplaceDialog } from "./SearchReplaceDialog";
import { CommandPalette, type PaletteCommand } from "./CommandPalette";
import { ShortcutSettingsDialog } from "./ShortcutSettingsDialog";
import { MockServerDialog } from "./MockServerDialog";
import { CurlImportDialog } from "./CurlImportDialog";
import { ScriptLibraryDialog, type ScriptApplyTarget } from "./ScriptLibraryDialog";
import {
  createPreRequestOperation,
  PreRequestOperationsDialog,
  type InheritedOperationGroup,
} from "./PreRequestOperationsEditor";
import { WorkspaceRenameDialog, type RenameKind } from "./WorkspaceRenameDialog";
import { WorkspaceAlertDialog } from "./WorkspaceAlertDialog";
import {
  WorkspaceCreateDialog,
  type CreateTarget,
  type WorkspaceCreateValues,
} from "./WorkspaceCreateDialog";
import {
  loadWorkspaceShortcuts,
  matchesShortcut,
  shortcutLabel,
  type WorkspaceShortcuts,
} from "./workspaceShortcuts";
import { ContextMenu, type CtxItem } from "../ContextMenu";
import * as api from "../../lib/tauri";
import type {
  ApiItem,
  EnvVar,
  Environment,
  HistoryEntry,
  OpenTab,
  PcasDocument,
  PreRequestOperation,
  RequestSpec,
  StoredCookie,
  CodeSnippet,
  WorkspaceTree,
} from "../../workspaceTypes";
import {
  METHOD_COLORS,
  defaultRequestOptions,
  emptyTree,
  isDynamicVariable,
} from "../../workspaceTypes";
import { formatJsonBodyText, tryFormatJson } from "../../lib/jsonFormat";

type SideTab = "collections" | "env" | "history" | "cookies";
type TreeNodeKind = RenameKind;

const STUDIO_SIDEBAR_MIN = 220;
const STUDIO_SIDEBAR_MAX = 560;
const STUDIO_SIDEBAR_DEFAULT = 280;
const STUDIO_SIDEBAR_KEY = "pulsecap.studio.sidebar.width.v1";
const STUDIO_RESPONSE_RATIO_MIN = 0.2;
const STUDIO_RESPONSE_RATIO_MAX = 0.72;
const STUDIO_RESPONSE_RATIO_DEFAULT = 0.4;
const STUDIO_RESPONSE_RATIO_KEY = "pulsecap.studio.response.ratio.v1";

function uid() {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) return crypto.randomUUID();
  return `id-${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

function appendScript(current: string | undefined, code: string): string {
  return current?.trim() ? `${current}\n\n${code}` : code;
}

function missingRequiredFields(api: ApiItem, vars: Record<string, string>): string[] {
  const missing = api.query
    .filter((param) => param.required && (!param.enabled || !param.value.trim()))
    .map((param) => `Query: ${param.name}`);

  const urlVariables = Array.from(api.url.matchAll(/\{\{\s*([^{}]+?)\s*}}/g), (match) =>
    match[1].trim(),
  );
  for (const name of urlVariables) {
    if (!isDynamicVariable(name) && !vars[name]?.trim()) missing.push(`URL 变量: ${name}`);
  }

  if (api.body.mode !== "raw" || !api.body.content_type.toLowerCase().includes("json")) {
    return Array.from(new Set(missing));
  }
  let body: unknown;
  try {
    body = JSON.parse(api.body.text);
  } catch {
    return Array.from(new Set(missing));
  }
  for (const field of api.schema?.request_fields ?? []) {
    if (!field.required || field.sync_state === "removed") continue;
    if (!hasJsonPathValue(body, field.path)) missing.push(`Body: ${field.path}`);
  }
  return Array.from(new Set(missing));
}

function hasJsonPathValue(value: unknown, path: string): boolean {
  const parts = path.split(".").filter(Boolean);
  let current: unknown = value;
  for (const rawPart of parts) {
    const isArray = rawPart.endsWith("[]");
    const part = isArray ? rawPart.slice(0, -2) : rawPart;
    if (typeof current !== "object" || current == null || !(part in current)) return false;
    current = (current as Record<string, unknown>)[part];
    if (isArray) {
      if (!Array.isArray(current) || current.length === 0) return false;
      current = current[0];
    }
  }
  return current !== null && current !== undefined && current !== "";
}


function formatApiDraftJsonBodies<T extends { body: any }>(api: T): T {
  const body = api.body;
  if (!body || typeof body !== "object") return api;
  if (body.mode === "raw" && typeof body.text === "string") {
    const formatted = formatJsonBodyText(body.text, body.content_type);
    if (formatted && formatted !== body.text) {
      return { ...api, body: { ...body, text: formatted } };
    }
  }
  if (body.mode === "graph_ql" && typeof body.variables === "string") {
    const formatted = tryFormatJson(body.variables);
    if (formatted && formatted !== body.variables) {
      return { ...api, body: { ...body, variables: formatted } };
    }
  }
  return api;
}

export function WorkspacePage(props: { onToast: (msg: string) => void }) {
  const [tree, setTree] = useState<WorkspaceTree>(emptyTree);
  const [sideTab, setSideTab] = useState<SideTab>("collections");
  const [tabs, setTabs] = useState<OpenTab[]>([]);
  const [activeKey, setActiveKey] = useState<string | null>(null);
  const [vars, setVars] = useState<Record<string, string>>({});
  const [treeMenu, setTreeMenu] = useState<{
    kind: TreeNodeKind;
    id: string;
    x: number;
    y: number;
  } | null>(null);
  const [treeClipboard, setTreeClipboard] = useState<{
    kind: TreeNodeKind;
    id: string;
  } | null>(null);
  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const [historyQuery, setHistoryQuery] = useState("");
  const [historyLoading, setHistoryLoading] = useState(false);
  const [authCollectionId, setAuthCollectionId] = useState<string | null>(null);
  const [runnerTarget, setRunnerTarget] = useState<{
    collectionId: string;
    folderId: string | null;
  } | null>(null);
  const [cookies, setCookies] = useState<StoredCookie[]>([]);
  const [codeSnippets, setCodeSnippets] = useState<CodeSnippet[] | null>(null);
  const [protocolDialogOpen, setProtocolDialogOpen] = useState(false);
  const [searchReplaceOpen, setSearchReplaceOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [shortcutSettingsOpen, setShortcutSettingsOpen] = useState(false);
  const [mockServerOpen, setMockServerOpen] = useState(false);
  const [environmentOpen, setEnvironmentOpen] = useState(false);
  const [createTarget, setCreateTarget] = useState<CreateTarget | null>(null);
  const [createBusy, setCreateBusy] = useState(false);
  const [renameTarget, setRenameTarget] = useState<{
    kind: TreeNodeKind;
    id: string;
    name: string;
  } | null>(null);
  const [renameBusy, setRenameBusy] = useState(false);
  const [successAlert, setSuccessAlert] = useState<string | null>(null);
  const [curlImportOpen, setCurlImportOpen] = useState(false);
  const [curlImportBusy, setCurlImportBusy] = useState(false);
  const [studioMode, setStudioMode] = useState<"编排" | "发送" | "校验" | "Mock Lab">("发送");
  const [editorFocus, setEditorFocus] = useState<{ tab: EditorTab; version: number } | null>(null);
  const [runValidation, setRunValidation] = useState(true);
  const [scriptLibraryOpen, setScriptLibraryOpen] = useState(false);
  const [scriptApplyContext, setScriptApplyContext] = useState<{
    scope: "draft" | "scope_editor";
    id: string;
    projectId: string;
    target: ScriptApplyTarget;
    label: string;
  } | null>(null);
  const [scopeOperationsEditor, setScopeOperationsEditor] = useState<{
    scope: "project" | "collection";
    id: string;
    projectId: string | null;
    title: string;
    initialLegacyScript: string;
    legacyScript: string;
    operations: PreRequestOperation[];
    inheritedGroups: InheritedOperationGroup[];
  } | null>(null);
  const [scopeOperationsSaving, setScopeOperationsSaving] = useState(false);
  const [treeReveal, setTreeReveal] = useState<{ kind: string; id: string; version: number } | null>(null);
  const [shortcuts, setShortcuts] = useState<WorkspaceShortcuts>(loadWorkspaceShortcuts);
  const [sidebarWidth, setSidebarWidth] = useState(() => {
    const saved = Number(localStorage.getItem(STUDIO_SIDEBAR_KEY));
    return saved >= STUDIO_SIDEBAR_MIN && saved <= STUDIO_SIDEBAR_MAX
      ? saved
      : STUDIO_SIDEBAR_DEFAULT;
  });
  const sidebarWidthRef = useRef(sidebarWidth);
  const sidebarDrag = useRef<{ startX: number; startWidth: number } | null>(null);
  const [responseRatio, setResponseRatio] = useState(() => {
    const saved = Number(localStorage.getItem(STUDIO_RESPONSE_RATIO_KEY));
    return saved >= STUDIO_RESPONSE_RATIO_MIN && saved <= STUDIO_RESPONSE_RATIO_MAX
      ? saved
      : STUDIO_RESPONSE_RATIO_DEFAULT;
  });
  const responseRatioRef = useRef(responseRatio);
  const responseSplitRef = useRef<HTMLDivElement>(null);
  const responseSplitDrag = useRef(false);

  const active = tabs.find((t) => t.key === activeKey) ?? null;
  const activePreRequestGroups = useMemo<InheritedOperationGroup[]>(() => {
    if (!active) return [];
    const collection = tree.collections.find(
      (item) => item.id === active.draft.collection_id,
    );
    if (!collection) return [];
    const project = tree.projects.find((item) => item.id === collection.project_id);
    return [
      ...(project
        ? [{
            label: `项目 · ${project.name}`,
            legacyScript: project.pre_request_script,
            operations: project.pre_request_operations,
          }]
        : []),
      {
        label: `集合 · ${collection.name}`,
        legacyScript: collection.pre_request_script,
        operations: collection.pre_request_operations,
      },
    ];
  }, [active, tree.collections, tree.projects]);

  const updateSidebarWidth = useCallback((value: number) => {
    const viewportMax = Math.max(
      STUDIO_SIDEBAR_MIN,
      Math.min(STUDIO_SIDEBAR_MAX, window.innerWidth - 520),
    );
    const next = Math.round(Math.max(STUDIO_SIDEBAR_MIN, Math.min(viewportMax, value)));
    sidebarWidthRef.current = next;
    setSidebarWidth(next);
  }, []);

  const updateResponseRatio = useCallback((value: number) => {
    const next = Math.max(
      STUDIO_RESPONSE_RATIO_MIN,
      Math.min(STUDIO_RESPONSE_RATIO_MAX, value),
    );
    responseRatioRef.current = next;
    setResponseRatio(next);
  }, []);

  useEffect(() => {
    const onPointerMove = (event: PointerEvent) => {
      const drag = sidebarDrag.current;
      if (!drag) return;
      updateSidebarWidth(drag.startWidth + event.clientX - drag.startX);
    };
    const finishResize = () => {
      if (!sidebarDrag.current) return;
      sidebarDrag.current = null;
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      localStorage.setItem(STUDIO_SIDEBAR_KEY, String(sidebarWidthRef.current));
    };
    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", finishResize);
    window.addEventListener("pointercancel", finishResize);
    return () => {
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", finishResize);
      window.removeEventListener("pointercancel", finishResize);
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
    };
  }, [updateSidebarWidth]);

  useEffect(() => {
    const onPointerMove = (event: PointerEvent) => {
      if (!responseSplitDrag.current || !responseSplitRef.current) return;
      const rect = responseSplitRef.current.getBoundingClientRect();
      if (rect.height <= 0) return;
      updateResponseRatio((rect.bottom - event.clientY) / rect.height);
    };
    const finishResize = () => {
      if (!responseSplitDrag.current) return;
      responseSplitDrag.current = false;
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      localStorage.setItem(STUDIO_RESPONSE_RATIO_KEY, String(responseRatioRef.current));
    };
    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", finishResize);
    window.addEventListener("pointercancel", finishResize);
    return () => {
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", finishResize);
      window.removeEventListener("pointercancel", finishResize);
    };
  }, [updateResponseRatio]);

  const reload = useCallback(async () => {
    try {
      setTree(await api.wsGetTree());
    } catch {
      /* 浏览器预览环境无后端 */
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  const loadHistory = useCallback(async (query: string) => {
    setHistoryLoading(true);
    try {
      setHistory(await api.wsListHistory(query));
    } catch {
      setHistory([]);
    } finally {
      setHistoryLoading(false);
    }
  }, []);

  useEffect(() => {
    if (sideTab !== "history") return;
    const timer = window.setTimeout(() => void loadHistory(historyQuery), 160);
    return () => window.clearTimeout(timer);
  }, [sideTab, historyQuery, loadHistory]);

  const loadCookies = useCallback(async () => {
    try {
      setCookies(await api.wsListCookies());
    } catch {
      setCookies([]);
    }
  }, []);

  useEffect(() => {
    if (sideTab === "cookies") void loadCookies();
  }, [sideTab, active?.response, loadCookies]);

  // 变量表随集合切换与环境变更刷新，用于未定义变量提示
  useEffect(() => {
    const cid = active?.draft.collection_id ?? null;
    api
      .wsResolveVars(cid)
      .then(setVars)
      .catch(() => setVars({}));
  }, [active?.draft.collection_id, tree.active_env_id, tree.globals, tree.environments]);

  const patchTab = useCallback(
    (key: string, patch: Partial<OpenTab>) => {
      setTabs((prev) => prev.map((t) => (t.key === key ? { ...t, ...patch } : t)));
    },
    [],
  );

  const openApi = useCallback(
    async (id: string) => {
      const existing = tabs.find((t) => t.apiId === id);
      if (existing) {
        setActiveKey(existing.key);
        return;
      }
      try {
        const item = await api.wsGetApi(id);
        const draft = formatApiDraftJsonBodies(item);
        const tab: OpenTab = {
          apiId: id,
          key: `api:${id}`,
          draft,
          dirty: false,
          response: null,
          error: null,
          loading: false,
        };
        setTabs((prev) => [...prev, tab]);
        setActiveKey(tab.key);
      } catch (e) {
        props.onToast(String(e));
      }
    },
    [tabs, props],
  );

  const importPcasDocument = useCallback(
    async (document: PcasDocument) => {
      const preview = await api.wsPreviewPcasImport(document);
      const selected = preview.items
        .filter((item) => item.kind !== "unchanged")
        .map((item) => item.java_ref);
      if (selected.length === 0) {
        props.onToast("PCAS 文档没有需要同步的变更");
        return;
      }
      if (
        !window.confirm(
          `导入预览：新增 ${preview.added}，变更 ${preview.changed}，移除 ${preview.removed}。\n\n确认导入全部变更？`,
        )
      ) {
        return;
      }
      const result = await api.wsApplyPcasImport(document, selected);
      await reload();
      if (result.open_api_id) await openApi(result.open_api_id);
      props.onToast(`已导入 ${result.applied} 个 API 变更`);
    },
    [openApi, props, reload],
  );

  useEffect(() => {
    const onPaste = (event: ClipboardEvent) => {
      const target = event.target as HTMLElement | null;
      if (target?.isContentEditable || target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
        return;
      }
      const text = event.clipboardData?.getData("text/plain").trim();
      if (!text?.startsWith("{")) return;
      try {
        const document = JSON.parse(text) as PcasDocument;
        if (document.pcas_version !== "1.0") return;
        event.preventDefault();
        void importPcasDocument(document).catch((error) => props.onToast(String(error)));
      } catch {
        return;
      }
    };
    window.addEventListener("paste", onPaste);
    return () => window.removeEventListener("paste", onPaste);
  }, [importPcasDocument, props]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void api
      .onPcasImported((result) => {
        void reload().then(() => {
          if (result.open_api_id) void openApi(result.open_api_id);
          props.onToast(`IDEA 已同步 ${result.applied} 个 API 变更`);
        });
      })
      .then((stop) => {
        if (disposed) stop();
        else unlisten = stop;
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [openApi, props, reload]);

  const closeTab = useCallback(
    (key: string) => {
      const t = tabs.find((x) => x.key === key);
      if (t?.pinned) return;
      if (t?.dirty && !window.confirm("该接口有未保存的修改，仍然关闭？")) return;
      setTabs((prev) => {
        const next = prev.filter((x) => x.key !== key);
        if (activeKey === key) {
          setActiveKey(next.length ? next[next.length - 1].key : null);
        }
        return next;
      });
    },
    [tabs, activeKey],
  );

  const onCreateProject = useCallback(() => {
    setCreateTarget({ kind: "project" });
  }, []);

  const onCreateCollection = useCallback((projectId?: string | null) => {
    setCreateTarget({ kind: "collection", projectId: projectId ?? null });
  }, []);

  const onImportFile = useCallback(
    async (file: File) => {
      try {
        const content = await file.text();
        if (file.name.toLowerCase().endsWith(".pulsecap.json")) {
          await api.wsImportWorkspaceBackup(content);
          await reload();
          props.onToast("PulseCap 集合备份已导入");
          return;
        }
        const result = await api.wsImportContent(file.name, content);
        await reload();
        props.onToast(
          `已导入 ${result.format}：${result.collections} 个集合、${result.requests} 个请求、${result.environments} 个环境`,
        );
      } catch (error) {
        props.onToast(`导入失败：${String(error)}`);
      }
    },
    [props, reload],
  );

  const onCreateFolder = useCallback((collectionId: string, parentId: string | null) => {
    setCreateTarget({ kind: "folder", collectionId, parentId });
  }, []);

  const onCreateApi = useCallback((collectionId: string, folderId: string | null) => {
    setCreateTarget({ kind: "api", collectionId, folderId });
  }, []);

  const submitCreate = useCallback(
    async ({ name, projectId, method, url }: WorkspaceCreateValues) => {
      if (!createTarget) return;
      setCreateBusy(true);
      try {
        if (createTarget.kind === "project") {
          const project = await api.wsCreateProject(name);
          await reload();
          setCreateTarget({ kind: "collection", projectId: project.id });
          props.onToast("项目已创建，请继续创建集合");
          return;
        }
        if (createTarget.kind === "collection") {
          const collection = await api.wsCreateCollection(name, projectId);
          await reload();
          setCreateTarget({ kind: "api", collectionId: collection.id, folderId: null });
          props.onToast("集合已创建，请继续创建 API");
          return;
        } else if (createTarget.kind === "folder") {
          await api.wsCreateFolder(createTarget.collectionId, createTarget.parentId, name);
        } else {
          const item = await api.wsCreateApi(
            createTarget.collectionId,
            createTarget.folderId,
            name,
            method,
            url,
          );
          await reload();
          setCreateTarget(null);
          await openApi(item.id);
          return;
        }
        await reload();
        setCreateTarget(null);
      } catch (error) {
        props.onToast(String(error));
      } finally {
        setCreateBusy(false);
      }
    },
    [createTarget, openApi, props, reload],
  );

  const onContext = (
    kind: TreeNodeKind,
    id: string,
    ev: React.MouseEvent,
  ) => {
    ev.preventDefault();
    ev.stopPropagation();
    setTreeMenu({ kind, id, x: ev.clientX, y: ev.clientY });
  };

  const runTreeAction = (action: () => Promise<void>) => {
    void action().catch((error) => props.onToast(String(error)));
  };

  const openNodePreRequestOperations = (
    scope: "project" | "collection" | "api",
    id: string,
  ) => {
    if (scope === "api") {
      void openApi(id).then(() => {
        setEditorFocus({ tab: "pre", version: Date.now() });
      });
      return;
    }
    if (scope === "project") {
      const project = tree.projects.find((item) => item.id === id);
      if (!project) return;
      setScopeOperationsEditor({
        scope,
        id,
        projectId: id,
        title: `项目前置操作 · ${project.name}`,
        initialLegacyScript: project.pre_request_script,
        legacyScript: project.pre_request_script,
        operations: [...project.pre_request_operations],
        inheritedGroups: [],
      });
      return;
    }
    const collection = tree.collections.find((item) => item.id === id);
    if (!collection) return;
    const project = tree.projects.find((item) => item.id === collection.project_id);
    setScopeOperationsEditor({
      scope,
      id,
      projectId: project?.id ?? null,
      title: `集合前置操作 · ${collection.name}`,
      initialLegacyScript: collection.pre_request_script,
      legacyScript: collection.pre_request_script,
      operations: [...collection.pre_request_operations],
      inheritedGroups: project ? [{
        label: `项目 · ${project.name}`,
        legacyScript: project.pre_request_script,
        operations: project.pre_request_operations,
      }] : [],
    });
  };

  const duplicateNode = async (
    kind: TreeNodeKind,
    id: string,
    targetCollectionId?: string,
    targetFolderId?: string,
  ) => {
    if (kind === "collection") {
      await api.wsDuplicateCollection(id);
    } else if (kind === "folder") {
      await api.wsDuplicateFolder(id, targetCollectionId, targetFolderId);
    } else {
      const copied = await api.wsDuplicateApi(id, targetCollectionId, targetFolderId);
      await reload();
      await openApi(copied.id);
      return;
    }
    await reload();
  };

  const pasteNode = async (targetKind: "collection" | "folder", targetId: string) => {
    if (!treeClipboard) return;
    if (treeClipboard.kind === "collection") {
      await duplicateNode("collection", treeClipboard.id);
      return;
    }
    const folder = targetKind === "folder" ? tree.folders.find((item) => item.id === targetId) : null;
    const collectionId = folder?.collection_id ?? targetId;
    const folderId = folder?.id;
    await duplicateNode(treeClipboard.kind, treeClipboard.id, collectionId, folderId);
  };

  const deleteNode = async (kind: TreeNodeKind, id: string) => {
    if (kind === "project") {
      const project = tree.projects.find((item) => item.id === id);
      if (!project || !window.confirm(`删除项目「${project.name}」？项目中的集合将移到未分组区域。`)) return;
      await api.wsDeleteProject(id);
    } else if (kind === "collection") {
      const collection = tree.collections.find((item) => item.id === id);
      if (!collection) return;
      if (!window.confirm(`删除集合「${collection.name}」及其下所有内容？该操作不可撤销。`)) return;
      await api.wsDeleteCollection(id);
      setTabs((prev) => prev.filter((tab) => tab.draft.collection_id !== id));
    } else if (kind === "folder") {
      const folder = tree.folders.find((item) => item.id === id);
      if (!folder || !window.confirm(`删除文件夹「${folder.name}」及其下所有接口？`)) return;
      await api.wsDeleteFolder(id);
    } else {
      const item = tree.apis.find((apiItem) => apiItem.id === id);
      if (!item || !window.confirm(`删除接口「${item.name}」？`)) return;
      await api.wsDeleteApis([id]);
      setTabs((prev) => {
        const next = prev.filter((tab) => tab.apiId !== id);
        if (activeKey === `api:${id}`) {
          setActiveKey(next.length ? next[next.length - 1].key : null);
        }
        return next;
      });
    }
    await reload();
  };

  const beginRename = (kind: TreeNodeKind, id: string) => {
    const currentName =
      kind === "project"
        ? tree.projects.find((item) => item.id === id)?.name
        : kind === "collection"
        ? tree.collections.find((item) => item.id === id)?.name
        : kind === "folder"
          ? tree.folders.find((item) => item.id === id)?.name
          : tree.apis.find((item) => item.id === id)?.name;
    if (currentName) setRenameTarget({ kind, id, name: currentName });
  };

  const submitRename = async (name: string) => {
    if (!renameTarget || renameBusy) return;
    const { kind, id } = renameTarget;
    setRenameBusy(true);
    try {
      if (kind === "project") await api.wsRenameProject(id, name);
      else if (kind === "collection") await api.wsRenameCollection(id, name);
      else if (kind === "folder") await api.wsRenameFolder(id, name);
      else {
        const item = await api.wsGetApi(id);
        const saved = await api.wsSaveApi({ ...item, name });
        setTabs((current) => current.map((tab) => tab.apiId === id ? { ...tab, draft: saved, dirty: false } : tab));
      }
      await reload();
      setRenameTarget(null);
      props.onToast("重命名成功");
    } catch (error) {
      props.onToast(String(error));
    } finally {
      setRenameBusy(false);
    }
  };

  const treeMenuItems = (): CtxItem[] => {
    if (!treeMenu) return [];
    const { kind, id } = treeMenu;
    const items: CtxItem[] = [];
    if (kind === "project") {
      items.push(
        {
          type: "item",
          key: "new-collection",
          label: "新建集合",
          onClick: () => onCreateCollection(id),
        },
        { type: "sep", key: "project-create-sep" },
        {
          type: "item",
          key: "pre-request-script",
          label: "前置操作",
          onClick: () => openNodePreRequestOperations("project", id),
        },
        { type: "sep", key: "project-script-sep" },
        {
          type: "item",
          key: "rename",
          label: "重命名",
          onClick: () => beginRename("project", id),
        },
        {
          type: "item",
          key: "delete",
          label: "删除项目",
          danger: true,
          onClick: () => runTreeAction(() => deleteNode("project", id)),
        },
      );
      return items;
    }
    if (kind === "collection" || kind === "folder") {
      const collectionId =
        kind === "collection"
          ? id
          : tree.folders.find((folder) => folder.id === id)?.collection_id;
      if (collectionId) {
        items.push(
          {
            type: "item",
            key: "new-folder",
            label: "新建文件夹",
            onClick: () => onCreateFolder(collectionId, kind === "folder" ? id : null),
          },
          {
            type: "item",
            key: "new-api",
            label: "新建接口",
            onClick: () => onCreateApi(collectionId, kind === "folder" ? id : null),
          },
          { type: "sep", key: "create-sep" },
        );
      }
      if (collectionId) {
        items.push({
          type: "item",
          key: "run",
          label: kind === "collection" ? "运行集合" : "运行文件夹",
          onClick: () =>
            setRunnerTarget({
              collectionId,
              folderId: kind === "folder" ? id : null,
            }),
        });
        items.push({ type: "sep", key: "run-sep" });
      }
    }
    if (kind === "collection") {
      items.push({
        type: "item",
        key: "export",
        label: "导出集合",
        children: [
          {
            type: "item",
            key: "export-postman",
            label: "Postman Collection v2.1",
            onClick: () =>
              runTreeAction(async () => {
                const path = await api.wsExportCollection(id, "postman");
                props.onToast(`已导出：${path}`);
              }),
          },
          {
            type: "item",
            key: "export-openapi",
            label: "OpenAPI 3",
            onClick: () =>
              runTreeAction(async () => {
                const path = await api.wsExportCollection(id, "openapi");
                props.onToast(`已导出：${path}`);
              }),
          },
          {
            type: "item",
            key: "export-backup",
            label: "PulseCap 单文件备份",
            onClick: () =>
              runTreeAction(async () => {
                const path = await api.wsExportWorkspaceBackup(id);
                props.onToast(`已导出：${path}`);
              }),
          },
          {
            type: "item",
            key: "export-docs-markdown",
            label: "Markdown 文档",
            onClick: () =>
              runTreeAction(async () => {
                const path = await api.wsExportCollectionDocs(id, "markdown");
                props.onToast(`已导出：${path}`);
              }),
          },
          {
            type: "item",
            key: "export-docs-html",
            label: "HTML 文档",
            onClick: () =>
              runTreeAction(async () => {
                const path = await api.wsExportCollectionDocs(id, "html");
                props.onToast(`已导出：${path}`);
              }),
          },
        ],
      });
      items.push({ type: "sep", key: "export-sep" });
    }
    if (kind === "api") {
      items.push({
        type: "item",
        key: "export-curl",
        label: "导出 cURL",
        onClick: () =>
          runTreeAction(async () => {
            const path = await api.wsExportRequest(id, "curl");
            props.onToast(`已导出：${path}`);
          }),
      });
      items.push({
        type: "item",
        key: "generate-code",
        label: "生成代码片段",
        onClick: () =>
          runTreeAction(async () => {
            setCodeSnippets(await api.wsGenerateCodeSnippets(id));
          }),
      });
      items.push({ type: "sep", key: "request-export-sep" });
    }
    if (kind === "collection" || kind === "api") {
      items.push({
        type: "item",
        key: "pre-request-script",
        label: "前置操作",
        onClick: () => openNodePreRequestOperations(kind, id),
      });
      items.push({ type: "sep", key: "script-sep" });
    }
    items.push({
      type: "item",
      key: "copy",
      label: "复制",
      shortcut: "Ctrl+C",
      onClick: () => setTreeClipboard({ kind, id }),
    });
    if (kind !== "api") {
      items.push({
        type: "item",
        key: "paste",
        label: "粘贴",
        shortcut: "Ctrl+V",
        disabled: !treeClipboard,
        onClick: () => runTreeAction(() => pasteNode(kind, id)),
      });
    }
    items.push({
      type: "item",
      key: "duplicate",
      label: "创建副本",
      onClick: () => runTreeAction(() => duplicateNode(kind, id)),
    });
    if (kind === "api" && tree.apis.find((item) => item.id === id)?.has_java_ref) {
      items.push({
        type: "item",
        key: "open-source",
        label: "跳到源码",
        onClick: () =>
          runTreeAction(async () => {
            const result = await api.wsOpenSource(id);
            if (result.opened) {
              props.onToast("已在 IDEA 中定位源码");
              return;
            }
            await navigator.clipboard.writeText(result.fallback);
            props.onToast("IDEA 未连接，已复制 java_ref");
          }),
      });
    }
    items.push({ type: "sep", key: "edit-sep" });
    if (kind !== "api") {
      if (kind === "collection") {
        items.push({
          type: "item",
          key: "auth",
          label: "集合认证",
          onClick: () => setAuthCollectionId(id),
        });
      }
    }
    items.push({
      type: "item",
      key: "rename",
      label: "重命名",
      onClick: () => beginRename(kind, id),
    });
    items.push({
      type: "item",
      key: "delete",
      label: "删除",
      danger: true,
      onClick: () => runTreeAction(() => deleteNode(kind, id)),
    });
    return items;
  };

  const onSave = useCallback(
    async (tab: OpenTab) => {
      const name = tab.draft.name.trim();
      if (!name) {
        props.onToast("接口名称不能为空");
        return;
      }
      try {
        const saved = await api.wsSaveApi({ ...tab.draft, name });
        patchTab(tab.key, { draft: formatApiDraftJsonBodies(saved), dirty: false });
        await reload();
        setSuccessAlert("修改成功");
      } catch (e) {
        props.onToast(String(e));
      }
    },
    [patchTab, reload, props],
  );

  const onSaveAs = useCallback(
    async (tab: OpenTab) => {
      if (!tab.apiId) {
        const collectionId = tab.draft.collection_id || tree.collections[0]?.id;
        if (!collectionId) {
          setCreateTarget({ kind: "collection", projectId: null });
          props.onToast("请先创建集合，再保存快捷请求");
          return;
        }
        const name = window.prompt("接口名称", tab.draft.name || "新建接口")?.trim();
        if (!name) return;
        try {
          const created = await api.wsCreateApi(collectionId, tab.draft.folder_id ?? null, name);
          const saved = await api.wsSaveApi({
            ...tab.draft,
            id: created.id,
            collection_id: collectionId,
            name,
            created_at: created.created_at,
            updated_at: created.updated_at,
          });
          const key = `api:${saved.id}`;
          setTabs((current) => current.map((item) => item.key === tab.key ? { ...item, key, apiId: saved.id, draft: saved, dirty: false } : item));
          setActiveKey(key);
          await reload();
          props.onToast("快捷请求已保存为接口");
        } catch (error) {
          props.onToast(String(error));
        }
        return;
      }

      const name = window.prompt("用例名称", `用例 ${(tab.draft.schema?.examples?.length ?? 0) + 1}`)?.trim();
      if (!name) return;
      const response = tab.response;
      const example = {
        id: uid(),
        name,
        status: response?.status ?? 200,
        headers: response?.headers ?? [{ name: "Content-Type", value: "application/json" }],
        body: response?.body_text ?? tab.draft.schema?.response_example ?? "",
        enabled: true,
      };
      const schema = {
        request_fields: tab.draft.schema?.request_fields ?? [],
        response_fields: tab.draft.schema?.response_fields ?? [],
        request_example: tab.draft.schema?.request_example ?? null,
        response_example: tab.draft.schema?.response_example ?? null,
        examples: [...(tab.draft.schema?.examples ?? []), example],
      };
      const saved = await api.wsSaveApi({ ...tab.draft, schema });
      patchTab(tab.key, { draft: saved, dirty: false });
      await reload();
      props.onToast("响应已保存为用例");
    },
    [patchTab, props, reload, tree.collections],
  );

  const onSend = useCallback(
    async (tab: OpenTab) => {
      const d = tab.draft;
      const missing = missingRequiredFields(d, vars);
      if (
        missing.length > 0 &&
        !window.confirm(`以下必填项尚未填写：\n${missing.join("\n")}\n\n仍要发送吗？`)
      ) {
        return;
      }
      const execId = uid();
      patchTab(tab.key, { loading: true, error: null, execId });

      const spec: RequestSpec = {
        exec_id: execId,
        method: d.method,
        url: d.url,
        headers: d.headers.filter((h) => h.name.trim()),
        query: d.query,
        body: d.body,
        auth: d.auth ?? null,
        options: d.options ?? defaultRequestOptions,
        vars: {},
      };

      try {
        const res = await api.wsSendRequest(
          spec,
          d.collection_id || null,
          tab.apiId,
          runValidation,
          d.pre_request_script,
          d.test_script,
          d.pre_request_operations,
        );
        patchTab(tab.key, {
          loading: false,
          previousResponse: tab.response ?? tab.previousResponse ?? null,
          response: res,
          error: null,
          execId: null,
        });
      } catch (e) {
        patchTab(tab.key, {
          loading: false,
          error: String(e),
          response: null,
          execId: null,
        });
      }
    },
    [patchTab, runValidation, vars],
  );

  const onCancel = useCallback(
    async (tab: OpenTab) => {
      if (!tab.execId) return;
      await api.wsCancelRequest(tab.execId).catch(() => false);
      patchTab(tab.key, { loading: false, execId: null });
    },
    [patchTab],
  );

  const activateRelativeTab = useCallback(
    (offset: number) => {
      if (tabs.length < 2) return;
      const current = tabs.findIndex((item) => item.key === activeKey);
      const next = (Math.max(current, 0) + offset + tabs.length) % tabs.length;
      setActiveKey(tabs[next].key);
    },
    [activeKey, tabs],
  );

  // 工作台快捷键均从本地配置读取。
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (matchesShortcut(e, shortcuts.palette)) {
        e.preventDefault();
        setPaletteOpen(true);
      } else if (active && matchesShortcut(e, shortcuts.save)) {
        e.preventDefault();
        if (active.apiId) {
          if (active.dirty) void onSave(active);
        } else {
          void onSaveAs(active);
        }
      } else if (active && matchesShortcut(e, shortcuts.send)) {
        e.preventDefault();
        if (!active.loading) void onSend(active);
      } else if (active && matchesShortcut(e, shortcuts.close_tab)) {
        e.preventDefault();
        closeTab(active.key);
      } else if (matchesShortcut(e, shortcuts.next_tab)) {
        e.preventDefault();
        activateRelativeTab(1);
      } else if (matchesShortcut(e, shortcuts.previous_tab)) {
        e.preventDefault();
        activateRelativeTab(-1);
      } else if (active?.loading && matchesShortcut(e, shortcuts.cancel)) {
        e.preventDefault();
        void onCancel(active);
      } else if (matchesShortcut(e, shortcuts.new_collection)) {
        e.preventDefault();
        void onCreateCollection();
      } else if (matchesShortcut(e, shortcuts.search_replace)) {
        e.preventDefault();
        setSearchReplaceOpen(true);
      } else if (matchesShortcut(e, shortcuts.protocols)) {
        e.preventDefault();
        setProtocolDialogOpen(true);
      } else if (matchesShortcut(e, shortcuts.mock_server)) {
        e.preventDefault();
        setMockServerOpen(true);
      } else if (matchesShortcut(e, shortcuts.show_collections)) {
        e.preventDefault();
        setSideTab("collections");
      } else if (matchesShortcut(e, shortcuts.show_environments)) {
        e.preventDefault();
        setEnvironmentOpen(true);
      } else if (matchesShortcut(e, shortcuts.show_history)) {
        e.preventDefault();
        setSideTab("history");
      } else if (matchesShortcut(e, shortcuts.show_cookies)) {
        e.preventDefault();
        setSideTab("cookies");
      } else if (matchesShortcut(e, shortcuts.shortcut_settings)) {
        e.preventDefault();
        setShortcutSettingsOpen(true);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [activateRelativeTab, active, closeTab, onCancel, onCreateCollection, onSave, onSaveAs, onSend, shortcuts]);

  const paletteCommands = useMemo<PaletteCommand[]>(() => {
    const commands: PaletteCommand[] = [
      { id: "new-project", group: "工作台", label: "新建项目", run: onCreateProject },
      { id: "new-collection", group: "工作台", label: "新建集合", run: () => void onCreateCollection() },
      { id: "import-curl", group: "工作台", label: "导入 cURL 请求", run: () => setCurlImportOpen(true) },
      { id: "protocols", group: "工具", label: "打开高级协议", run: () => setProtocolDialogOpen(true) },
      { id: "mock-server", group: "工具", label: "打开 Mock Server", run: () => setMockServerOpen(true) },
      { id: "environment", group: "工具", label: "打开环境管理", run: () => setEnvironmentOpen(true) },
      { id: "search-replace", group: "工具", label: "跨集合搜索替换", run: () => setSearchReplaceOpen(true) },
      { id: "history", group: "视图", label: "打开请求历史", run: () => setSideTab("history") },
      { id: "shortcuts", group: "设置", label: "配置快捷键", run: () => setShortcutSettingsOpen(true) },
    ];
    commands.push(
      { id: "send", group: "请求", label: "发送当前请求", shortcut: shortcutLabel(shortcuts.send), run: () => active && void onSend(active) },
      { id: "save", group: "请求", label: "保存当前请求", shortcut: shortcutLabel(shortcuts.save), run: () => active && void (active.apiId ? onSave(active) : onSaveAs(active)) },
    );
    for (const item of tree.apis) {
      commands.push({ id: `api-${item.id}`, group: item.method, label: item.name, run: () => void openApi(item.id) });
    }
    return commands;
  }, [active, onCreateCollection, onCreateProject, onSave, onSaveAs, onSend, openApi, shortcuts.save, shortcuts.send, tree.apis]);

  const activeEnvName = useMemo(() => {
    const e = tree.environments.find((x) => x.id === tree.active_env_id);
    return e?.name ?? "无环境";
  }, [tree.environments, tree.active_env_id]);


  const createQuickRequest = useCallback(() => {
    const id = uid();
    const collectionId = tree.collections[0]?.id ?? "";
    const now = Date.now();
    const draft: ApiItem = {
      id: `quick-${id}`,
      collection_id: collectionId,
      folder_id: null,
      name: "快捷请求",
      method: "GET",
      url: "",
      headers: [],
      query: [],
      body: { mode: "none" },
      auth: null,
      options: defaultRequestOptions,
      description: "",
      pre_request_script: "",
      pre_request_operations: [],
      test_script: "",
      java_ref: null,
      schema: null,
      source: null,
      sync_state: "manual",
      source_hash: null,
      sort: 0,
      created_at: now,
      updated_at: now,
    };
    const tab: OpenTab = {
      apiId: null,
      key: `quick:${id}`,
      draft,
      dirty: false,
      response: null,
      error: null,
      loading: false,
    };
    setTabs((prev) => [...prev, tab]);
    setActiveKey(tab.key);
  }, [tree.collections]);

  const openHistoryEntry = useCallback(
    async (entry: HistoryEntry) => {
      if (entry.api_id && tree.apis.some((item) => item.id === entry.api_id)) {
        await openApi(entry.api_id);
        return;
      }

      const id = uid();
      const now = Date.now();
      const collectionId =
        tree.collections.find((item) => item.id === entry.collection_id)?.id ??
        tree.collections[0]?.id ??
        "";
      const draft: ApiItem = {
        id: `history-${id}`,
        collection_id: collectionId,
        folder_id: null,
        name: entry.name || "历史请求",
        method: entry.request.method,
        url: entry.request.url,
        headers: entry.request.headers,
        query: entry.request.query,
        body: entry.request.body,
        auth: entry.request.auth ?? null,
        options: entry.request.options,
        description: "从请求历史恢复",
        pre_request_script: "",
        pre_request_operations: [],
        test_script: "",
        java_ref: null,
        schema: null,
        source: null,
        sync_state: "manual",
        source_hash: null,
        sort: 0,
        created_at: now,
        updated_at: now,
      };
      const tab: OpenTab = {
        apiId: null,
        key: `history:${id}`,
        draft,
        dirty: false,
        response: null,
        error: null,
        loading: false,
      };
      setTabs((current) => [...current, tab]);
      setActiveKey(tab.key);
      props.onToast("历史请求已恢复为快捷请求");
    },
    [openApi, props, tree.apis, tree.collections],
  );

  return (
    <div
      className="pc-main-body"
      onDragOver={(event) => {
        if (event.dataTransfer.types.includes("Files")) event.preventDefault();
      }}
      onDrop={(event) => {
        const file = Array.from(event.dataTransfer.files).find((item) =>
          item.name.toLowerCase().endsWith(".pcap-api.json"),
        );
        if (!file) return;
        event.preventDefault();
        void file
          .text()
          .then((text) => importPcasDocument(JSON.parse(text) as PcasDocument))
          .catch((error) => props.onToast(String(error)));
      }}
    >
      <div className="pc-studio-layout">
        <aside className="pc-studio-sidebar" style={{ width: sidebarWidth }}>
          <div className="pc-studio-sidebar-head">
            <div>
              <div className="pc-studio-eyebrow">API Studio</div>
              <div className="pc-studio-title">接口工坊</div>
            </div>
          </div>

          <div className="flex-1 min-h-0">
            {sideTab === "collections" && (
              <CollectionTree
                tree={tree}
                activeApiId={active?.apiId ?? null}
                onOpenApi={openApi}
                onCreateProject={onCreateProject}
                onCreateCollection={onCreateCollection}
                onImport={(file) => void onImportFile(file)}
                onImportCurl={() => setCurlImportOpen(true)}
                onQuickRequest={createQuickRequest}
                reveal={treeReveal}
                onCreateFolder={onCreateFolder}
                onCreateApi={onCreateApi}
                onRenameApi={(id) => beginRename("api", id)}
                onDeleteApi={(id) => runTreeAction(() => deleteNode("api", id))}
                onContext={onContext}
                onMoveApi={async (id, collectionId, folderId, targetIndex) => {
                  try {
                    await api.wsMoveApi(id, collectionId, folderId, targetIndex);
                    await reload();
                  } catch (error) {
                    props.onToast(String(error));
                    await reload();
                  }
                }}
                onMoveFolder={async (id, collectionId, parentId, targetIndex) => {
                  try {
                    await api.wsMoveFolder(id, collectionId, parentId, targetIndex);
                    await reload();
                  } catch (error) {
                    props.onToast(String(error));
                    await reload();
                  }
                }}
              />
            )}
            {sideTab === "env" && (
              <div className="flex h-full flex-col items-center justify-center px-8 text-center">
                <div className="flex h-14 w-14 items-center justify-center rounded-2xl bg-[#ecfdf5] text-[#0f766e]">
                  <Globe2 size={28} />
                </div>
                <div className="mt-3 text-[16px] font-bold text-[#344054]">环境管理已升级为弹窗</div>
                <p className="mt-1.5 text-[12px] leading-relaxed text-[#8a94a6]">
                  打开 PulseCap 原创环境管理面板，统一管理变量、前置 URL 和密钥。
                </p>
                <button className="mt-3 h-8 rounded-[9px] bg-[#0f766e] px-4 text-[12px] font-semibold text-white hover:bg-[#0d9488]" onClick={() => setEnvironmentOpen(true)}>
                  打开环境管理
                </button>
              </div>
            )}
            {sideTab === "history" && (
              <HistoryPanel
                items={history}
                query={historyQuery}
                loading={historyLoading}
                onQueryChange={setHistoryQuery}
                onRefresh={() => void loadHistory(historyQuery)}
                onOpen={(entry) => void openHistoryEntry(entry)}
                onResend={(entry) => {
                  runTreeAction(async () => {
                    const response = await api.wsSendRequest(
                      { ...entry.request, exec_id: uid(), vars: {} },
                      entry.collection_id,
                      entry.api_id,
                    );
                    props.onToast(`重发完成：${response.status} ${response.status_text}`);
                    await loadHistory(historyQuery);
                  });
                }}
                onClear={() => {
                  if (!window.confirm("清空全部请求历史？")) return;
                  runTreeAction(async () => {
                    await api.wsClearHistory();
                    await loadHistory(historyQuery);
                  });
                }}
              />
            )}
            {sideTab === "cookies" && (
              <CookieJarPanel
                cookies={cookies}
                onSave={(cookie) => {
                  runTreeAction(async () => {
                    await api.wsSaveCookie(cookie);
                    await loadCookies();
                    props.onToast("Cookie 已保存");
                  });
                }}
                onDelete={(id) => {
                  runTreeAction(async () => {
                    await api.wsDeleteCookie(id);
                    await loadCookies();
                  });
                }}
                onClear={() => {
                  if (!window.confirm("清空 Cookie Jar？后续请求将不再携带当前登录态。")) return;
                  runTreeAction(async () => {
                    await api.wsClearCookies();
                    await loadCookies();
                  });
                }}
              />
            )}
          </div>

          <div className="pc-studio-switcher">
            <SideTabBtn active={sideTab === "collections"} onClick={() => setSideTab("collections")} icon={<FolderTree size={14} />} label="接口" />
            <SideTabBtn active={environmentOpen} onClick={() => setEnvironmentOpen(true)} icon={<Globe2 size={14} />} label="环境" />
            <SideTabBtn active={sideTab === "history"} onClick={() => setSideTab("history")} icon={<History size={14} />} label="历史" />
            <SideTabBtn active={sideTab === "cookies"} onClick={() => setSideTab("cookies")} icon={<CookieIcon size={14} />} label="Cookie" />
          </div>
        </aside>

        <div
          className="pc-studio-resizer"
          role="separator"
          aria-label="调整接口面板宽度"
          aria-orientation="vertical"
          aria-valuemin={STUDIO_SIDEBAR_MIN}
          aria-valuemax={STUDIO_SIDEBAR_MAX}
          aria-valuenow={sidebarWidth}
          tabIndex={0}
          title="拖拽调整宽度，双击恢复默认"
          onPointerDown={(event) => {
            if (event.button !== 0) return;
            event.preventDefault();
            sidebarDrag.current = { startX: event.clientX, startWidth: sidebarWidthRef.current };
            event.currentTarget.setPointerCapture(event.pointerId);
            document.body.style.cursor = "col-resize";
            document.body.style.userSelect = "none";
          }}
          onDoubleClick={() => {
            updateSidebarWidth(STUDIO_SIDEBAR_DEFAULT);
            localStorage.setItem(STUDIO_SIDEBAR_KEY, String(STUDIO_SIDEBAR_DEFAULT));
          }}
          onKeyDown={(event) => {
            if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
            event.preventDefault();
            const step = event.shiftKey ? 32 : 8;
            updateSidebarWidth(sidebarWidthRef.current + (event.key === "ArrowRight" ? step : -step));
            localStorage.setItem(STUDIO_SIDEBAR_KEY, String(sidebarWidthRef.current));
          }}
        />

        <section className="pc-studio-main">
          <div className="pc-request-tabbar">
            <div className="flex min-w-0 flex-1 items-stretch overflow-x-auto">
              {tabs.length === 0 && (
                <span className="flex items-center px-4 text-[12px] text-ink-faint">
                  左侧选择接口，或新建一个
                </span>
              )}
              {tabs.map((t) => (
                <div
                  key={t.key}
                  className={`pc-request-tab group ${
                    activeKey === t.key
                      ? "is-active"
                      : ""
                  }`}
                  onClick={() => setActiveKey(t.key)}
                  draggable
                  onDragStart={(event) => event.dataTransfer.setData("application/x-pulsecap-tab", t.key)}
                  onDragOver={(event) => {
                    if (event.dataTransfer.types.includes("application/x-pulsecap-tab")) event.preventDefault();
                  }}
                  onDrop={(event) => {
                    const sourceKey = event.dataTransfer.getData("application/x-pulsecap-tab");
                    if (!sourceKey || sourceKey === t.key) return;
                    event.preventDefault();
                    setTabs((current) => {
                      const source = current.findIndex((item) => item.key === sourceKey);
                      const target = current.findIndex((item) => item.key === t.key);
                      if (source < 0 || target < 0) return current;
                      if (current[source].pinned !== current[target].pinned) return current;
                      const next = [...current];
                      const [moved] = next.splice(source, 1);
                      next.splice(target, 0, moved);
                      return next;
                    });
                  }}
                >
                  <span
                    className="text-[11px] font-bold shrink-0"
                    style={{ color: METHOD_COLORS[t.draft.method] || "#98a2b3" }}
                  >
                    {t.draft.method}
                  </span>
                  <span className="min-w-0 flex-1 truncate text-[12px] font-semibold" title={t.draft.name}>
                    {t.draft.name}
                  </span>
                  {t.dirty && <span className="h-2 w-2 shrink-0 rounded-full bg-accent" />}
                  <button
                    className={`shrink-0 rounded p-1 hover:bg-[#f3f0ff] hover:text-[#0f766e] ${t.pinned ? "text-accent" : "text-ink-dim opacity-0 group-hover:opacity-100"}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      setTabs((current) => {
                        const selected = current.find((item) => item.key === t.key);
                        if (!selected) return current;
                        const nextPinned = !selected.pinned;
                        const remaining = current.filter((item) => item.key !== t.key);
                        const boundary = remaining.filter((item) => item.pinned).length;
                        const next = [...remaining];
                        next.splice(boundary, 0, { ...selected, pinned: nextPinned });
                        return next;
                      });
                    }}
                    title={t.pinned ? "取消固定" : "固定标签"}
                  >
                    {t.pinned ? <PinOff size={14} /> : <Pin size={14} />}
                  </button>
                  {!t.pinned ? (
                    <button
                      className="shrink-0 rounded p-1 text-ink-dim opacity-0 hover:bg-[#fff1f2] hover:text-rose-500 group-hover:opacity-100"
                      onClick={(e) => {
                        e.stopPropagation();
                        closeTab(t.key);
                      }}
                      title="关闭标签"
                    >
                      <X size={15} />
                    </button>
                  ) : null}
                </div>
              ))}
              <button
                className="pc-tabbar-action"
                onClick={createQuickRequest}
                title="快捷请求"
              >
                <Plus size={24} />
              </button>
            </div>
            <div className="pc-studio-top-actions">
              <button
                className="pc-env-trigger"
                onClick={() => setEnvironmentOpen(true)}
                title="请选择环境"
              >
                <span>{activeEnvName === "无环境" ? "请选择环境" : activeEnvName}</span>
                <ChevronDown size={18} />
              </button>
              <button className="pc-icon-tile" onClick={() => setProtocolDialogOpen(true)} title="高级协议">
                <Menu size={24} />
              </button>
            </div>
          </div>

          <div className="pc-mode-strip">
            {["编排", "发送", "校验", "Mock Lab"].map((item) => (
              <button
                key={item}
                className={`relative mr-3 h-full text-[13px] font-semibold ${
                  item === studioMode
                    ? "is-active"
                    : ""
                }`}
                onClick={() => {
                  const mode = item as typeof studioMode;
                  setStudioMode(mode);
                  if (mode === "编排") {
                    if (active?.draft.collection_id) setRunnerTarget({ collectionId: active.draft.collection_id, folderId: active.draft.folder_id ?? null });
                    else props.onToast("请先打开集合中的接口");
                  } else if (mode === "校验") {
                    setEditorFocus({ tab: "tests", version: Date.now() });
                  } else if (mode === "Mock Lab") setMockServerOpen(true);
                }}
              >
                {item}
              </button>
            ))}
            <div className="pc-mode-actions">
              <button
                className="pc-btn-icon !h-7 !w-7"
                title="项目脚本库"
                onClick={() => {
                  setScriptApplyContext(null);
                  setScriptLibraryOpen(true);
                }}
              >
                <LibraryBig size={18} />
              </button>
              <button
                className="pc-btn-icon !h-7 !w-7"
                title="生成代码片段"
                onClick={() => {
                  if (!active?.apiId) {
                    props.onToast("请先保存当前接口再生成代码");
                    return;
                  }
                  runTreeAction(async () => setCodeSnippets(await api.wsGenerateCodeSnippets(active.apiId!)));
                }}
              ><Code2 size={18} /></button>
              <button className="pc-btn-icon !h-7 !w-7" title="Mock Server" onClick={() => setMockServerOpen(true)}><ServerCog size={18} /></button>
              <button className="pc-btn-icon !h-7 !w-7" title="高级协议" onClick={() => setProtocolDialogOpen(true)}><RadioTower size={18} /></button>
            </div>
          </div>

          {active ? (
            <div ref={responseSplitRef} className="pc-workspace-vsplit">
              <div
                className="pc-workspace-request"
                style={{ flexGrow: 1 - responseRatio, flexBasis: 0 }}
              >
                <RequestEditor
                  draft={active.draft}
                  dirty={active.dirty}
                  loading={!!active.loading}
                  vars={vars}
                  collectionAuth={
                    tree.collections.find(
                      (collection) => collection.id === active.draft.collection_id,
                    )?.auth ?? null
                  }
                  onChange={(patch) =>
                    patchTab(active.key, {
                      draft: { ...active.draft, ...patch },
                      dirty: true,
                    })
                  }
                  onSend={() => void onSend(active)}
                  onCancel={() => void onCancel(active)}
                  onSave={() => void onSave(active)}
                  onSaveAs={() => void onSaveAs(active)}
                  onCreateSibling={() => onCreateApi(active.draft.collection_id, active.draft.folder_id ?? null)}
                  onDelete={() => {
                    if (active.apiId) runTreeAction(() => deleteNode("api", active.apiId!));
                  }}
                  isQuickRequest={!active.apiId}
                  focusTab={editorFocus?.tab ?? null}
                  focusTabVersion={editorFocus?.version}
                  scripts={tree.scripts}
                  inheritedPreRequestGroups={activePreRequestGroups}
                  onOpenScriptLibrary={(target) => {
                    const projectId = tree.collections.find(
                      (collection) => collection.id === active.draft.collection_id,
                    )?.project_id;
                    if (!projectId) {
                      props.onToast("请先将集合归入项目，再选择项目脚本");
                      return;
                    }
                    setScriptApplyContext({
                      scope: "draft",
                      id: active.key,
                      projectId,
                      target,
                      label: target === "pre" ? "接口前置" : "接口后置",
                    });
                    setScriptLibraryOpen(true);
                  }}
                  onNotify={props.onToast}
                />
              </div>
              <div
                className="pc-workspace-vsplit-handle"
                role="separator"
                aria-label="调整请求与响应区域高度"
                aria-orientation="horizontal"
                aria-valuemin={Math.round(STUDIO_RESPONSE_RATIO_MIN * 100)}
                aria-valuemax={Math.round(STUDIO_RESPONSE_RATIO_MAX * 100)}
                aria-valuenow={Math.round(responseRatio * 100)}
                tabIndex={0}
                title="上下拖动调整请求和响应区域，双击恢复默认"
                onPointerDown={(event) => {
                  if (event.button !== 0) return;
                  event.preventDefault();
                  responseSplitDrag.current = true;
                  event.currentTarget.setPointerCapture(event.pointerId);
                  document.body.style.cursor = "row-resize";
                  document.body.style.userSelect = "none";
                }}
                onDoubleClick={() => {
                  updateResponseRatio(STUDIO_RESPONSE_RATIO_DEFAULT);
                  localStorage.setItem(
                    STUDIO_RESPONSE_RATIO_KEY,
                    String(STUDIO_RESPONSE_RATIO_DEFAULT),
                  );
                }}
                onKeyDown={(event) => {
                  if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
                  event.preventDefault();
                  const step = event.shiftKey ? 0.08 : 0.03;
                  updateResponseRatio(
                    responseRatioRef.current + (event.key === "ArrowUp" ? step : -step),
                  );
                  localStorage.setItem(
                    STUDIO_RESPONSE_RATIO_KEY,
                    String(responseRatioRef.current),
                  );
                }}
              />
              <div
                className="pc-response-dock"
                style={{ flexGrow: responseRatio, flexBasis: 0 }}
              >
                <div className="pc-response-head">
                  <span>响应控制台</span>
                  <div className="pc-response-meta">
                    <span>校验</span>
                    <button
                      className={`relative inline-flex h-7 w-12 items-center rounded-full ${runValidation ? "bg-[#0f766e]" : "bg-[#98a2b3]"}`}
                      aria-pressed={runValidation}
                      title={runValidation ? "发送时执行后置校验" : "发送时跳过后置校验"}
                      onClick={() => setRunValidation((value) => !value)}
                    ><span className={`h-5 w-5 rounded-full bg-white shadow transition-transform ${runValidation ? "translate-x-6" : "translate-x-1"}`} /></button>
                    <span>{active.response ? `HTTP ${active.response.status}` : "Standby"}</span>
                  </div>
                </div>
                <div className="min-h-0 flex-1">
                  <ResponsePanel
                    response={active.response ?? null}
                    previousResponse={active.previousResponse ?? null}
                    error={active.error ?? null}
                    loading={!!active.loading}
                    schema={active.draft.schema ?? null}
                  />
                </div>
              </div>
            </div>
          ) : (
            <div className="pc-empty flex-col gap-3">
              <span className="text-[14px] font-semibold">API Studio</span>
              <span className="max-w-[360px] text-center text-[14px] leading-relaxed text-ink-faint">
                在左侧创建接口资产，或把 cURL / 抓包会话转成可复用请求。
              </span>
            </div>
          )}
        </section>
      </div>
      {treeMenu ? (
        <ContextMenu
          x={treeMenu.x}
          y={treeMenu.y}
          items={treeMenuItems()}
          onClose={() => setTreeMenu(null)}
        />
      ) : null}
      {successAlert ? (
        <WorkspaceAlertDialog
          title="提示"
          message={successAlert}
          confirmLabel="知道了"
          onClose={() => setSuccessAlert(null)}
        />
      ) : null}
      {renameTarget ? (
        <WorkspaceRenameDialog
          key={`${renameTarget.kind}:${renameTarget.id}`}
          kind={renameTarget.kind}
          initialName={renameTarget.name}
          busy={renameBusy}
          onClose={() => {
            if (!renameBusy) setRenameTarget(null);
          }}
          onSubmit={(name) => void submitRename(name)}
        />
      ) : null}
      {authCollectionId ? (
        <CollectionAuthDialog
          key={authCollectionId}
          collection={tree.collections.find((item) => item.id === authCollectionId)!}
          onClose={() => setAuthCollectionId(null)}
          onSave={(collection) => {
            runTreeAction(async () => {
              await api.wsSaveCollection(collection);
              setAuthCollectionId(null);
              await reload();
              props.onToast("集合认证已保存");
            });
          }}
        />
      ) : null}
      {runnerTarget ? (
        <RunnerDialog
          tree={tree}
          collectionId={runnerTarget.collectionId}
          folderId={runnerTarget.folderId}
          onClose={() => setRunnerTarget(null)}
          onToast={props.onToast}
        />
      ) : null}
      {codeSnippets ? (
        <CodeSnippetDialog snippets={codeSnippets} onClose={() => setCodeSnippets(null)} />
      ) : null}
      {protocolDialogOpen ? (
        <ProtocolDialog onClose={() => setProtocolDialogOpen(false)} onToast={props.onToast} />
      ) : null}
      {mockServerOpen ? (
        <MockServerDialog
          tree={tree}
          onClose={() => setMockServerOpen(false)}
          onOpenApi={openApi}
          onToast={props.onToast}
        />
      ) : null}
      {environmentOpen ? (
        <div
          className="fixed inset-0 z-[150] flex items-center justify-center bg-[#f6f7fb]/78 p-6 backdrop-blur-[2px]"
          onMouseDown={() => setEnvironmentOpen(false)}
        >
          <div
            className="h-[calc(100vh-48px)] max-h-[1120px] min-h-[560px] w-[calc(100vw-48px)] max-w-[1900px]"
            onMouseDown={(event) => event.stopPropagation()}
          >
            <EnvironmentPanel
              tree={tree}
              onClose={() => setEnvironmentOpen(false)}
              onCreateEnv={async (name) => {
                const env: Environment = {
                  id: uid(),
                  name,
                  variables: [
                    { name: "baseUrl", value: "http://localhost:8080", enabled: true, secret: false },
                  ],
                  collection_id: null,
                };
                await api.wsSaveEnvironment(env).catch((error) => {
                  props.onToast(`创建环境失败：${String(error)}`);
                  throw error;
                });
                await reload();
              }}
              onSaveEnv={async (env) => {
                await api.wsSaveEnvironment(env).catch((error) => {
                  props.onToast(`保存环境失败：${String(error)}`);
                  throw error;
                });
                await reload();
                props.onToast("环境已保存");
              }}
              onDeleteEnv={async (id) => {
                await api.wsDeleteEnvironment(id).catch((error) => {
                  props.onToast(`删除环境失败：${String(error)}`);
                  throw error;
                });
                await reload();
                props.onToast("环境已删除");
              }}
              onActivate={async (id) => {
                await api.wsSetActiveEnv(id).catch((error) => {
                  props.onToast(`切换环境失败：${String(error)}`);
                  throw error;
                });
                await reload();
              }}
              onSaveGlobals={async (globals: EnvVar[]) => {
                await api.wsSaveGlobals(globals).catch((error) => {
                  props.onToast(`保存全局配置失败：${String(error)}`);
                  throw error;
                });
                await reload();
                props.onToast("全局配置已保存");
              }}
            />
          </div>
        </div>
      ) : null}
      {searchReplaceOpen ? (
        <SearchReplaceDialog
          tree={tree}
          onClose={() => setSearchReplaceOpen(false)}
          onChanged={reload}
          onOpenApi={openApi}
          onReveal={(kind, id) => {
            setSideTab("collections");
            setTreeReveal({ kind, id, version: Date.now() });
          }}
          onToast={props.onToast}
        />
      ) : null}
      {paletteOpen ? <CommandPalette commands={paletteCommands} onClose={() => setPaletteOpen(false)} /> : null}
      {shortcutSettingsOpen ? (
        <ShortcutSettingsDialog value={shortcuts} onChange={setShortcuts} onClose={() => setShortcutSettingsOpen(false)} />
      ) : null}
      {createTarget ? (
        <WorkspaceCreateDialog
          target={createTarget}
          projects={tree.projects}
          busy={createBusy}
          onClose={() => {
            if (!createBusy) setCreateTarget(null);
          }}
          onSubmit={(values) => void submitCreate(values)}
        />
      ) : null}
      {curlImportOpen ? (
        <CurlImportDialog
          projects={tree.projects}
          collections={tree.collections}
          busy={curlImportBusy}
          onClose={() => {
            if (!curlImportBusy) setCurlImportOpen(false);
          }}
          onImport={(content, collectionId) => {
            setCurlImportBusy(true);
            void api
              .wsImportCurl(content, collectionId)
              .then(async (result) => {
                await reload();
                setCurlImportOpen(false);
                props.onToast(`cURL 已导入：${result.requests} 个请求`);
                if (result.first_api_id) await openApi(result.first_api_id);
              })
              .catch((error) => props.onToast(`cURL 导入失败：${String(error)}`))
              .finally(() => setCurlImportBusy(false));
          }}
        />
      ) : null}
      {scopeOperationsEditor ? (
        <PreRequestOperationsDialog
          title={scopeOperationsEditor.title}
          operations={scopeOperationsEditor.operations}
          scripts={tree.scripts}
          legacyScript={scopeOperationsEditor.legacyScript}
          inheritedGroups={scopeOperationsEditor.inheritedGroups}
          busy={scopeOperationsSaving}
          onChange={(operations) =>
            setScopeOperationsEditor((current) => current ? { ...current, operations } : current)
          }
          onOpenScriptLibrary={() => {
            if (!scopeOperationsEditor.projectId) {
              props.onToast("请先将集合归入项目，再选择项目脚本");
              return;
            }
            setScriptApplyContext({
              scope: "scope_editor",
              id: scopeOperationsEditor.id,
              projectId: scopeOperationsEditor.projectId,
              target: "pre",
              label: scopeOperationsEditor.scope === "project" ? "项目前置" : "集合前置",
            });
            setScriptLibraryOpen(true);
          }}
          onClearLegacy={() =>
            setScopeOperationsEditor((current) => current ? { ...current, legacyScript: "" } : current)
          }
          onSave={() => {
            const editor = scopeOperationsEditor;
            setScopeOperationsSaving(true);
            void api.wsSetPreRequestOperations(editor.scope, editor.id, editor.operations)
              .then(async () => {
                if (editor.legacyScript !== editor.initialLegacyScript) {
                  await api.wsSetPreRequestScript(editor.scope, editor.id, editor.legacyScript);
                }
                await reload();
                setScopeOperationsEditor(null);
                props.onToast("前置操作已保存");
              })
              .catch((error) => props.onToast(`保存前置操作失败：${String(error)}`))
              .finally(() => setScopeOperationsSaving(false));
          }}
          onClose={() => {
            if (!scopeOperationsSaving) setScopeOperationsEditor(null);
          }}
        />
      ) : null}
      {scriptLibraryOpen ? (
        <ScriptLibraryDialog
          projects={tree.projects}
          scripts={tree.scripts}
          initialProjectId={
            scriptApplyContext?.projectId
            ?? tree.collections.find((collection) => collection.id === active?.draft.collection_id)?.project_id
            ?? tree.projects[0]?.id
          }
          applyTarget={scriptApplyContext?.target}
          applyLabel={scriptApplyContext?.label}
          onClose={() => {
            setScriptLibraryOpen(false);
            setScriptApplyContext(null);
          }}
          onSave={async (script) => {
            await api.wsSaveScript(script);
            await reload();
          }}
          onDelete={async (id) => {
            await api.wsDeleteScript(id);
            await reload();
          }}
          onReorder={async (projectId, orderedIds) => {
            await api.wsReorderScripts(projectId, orderedIds);
            await reload();
          }}
          onApply={async (script, target) => {
            const context = scriptApplyContext;
            const expectedProjectId = context?.projectId
              ?? tree.collections.find(
                (collection) => collection.id === active?.draft.collection_id,
              )?.project_id;
            if (target === "pre" && script.project_id !== expectedProjectId) {
              props.onToast("前置操作只能引用当前项目的脚本");
              return false;
            }
            if (context) {
              if (context.target !== target) return false;
              if (context.scope === "draft") {
                const tab = tabs.find((item) => item.key === context.id);
                if (!tab) {
                  props.onToast("目标接口草稿已关闭");
                  return false;
                }
                if (target === "pre") {
                  patchTab(tab.key, {
                    draft: {
                      ...tab.draft,
                      pre_request_operations: [
                        ...tab.draft.pre_request_operations,
                        createPreRequestOperation("script_ref", script.id),
                      ],
                    },
                    dirty: true,
                  });
                } else {
                  patchTab(tab.key, {
                    draft: {
                      ...tab.draft,
                      test_script: appendScript(tab.draft.test_script, script.code),
                    },
                    dirty: true,
                  });
                }
              } else {
                setScopeOperationsEditor((current) => {
                  if (!current || current.id !== context.id) return current;
                  return {
                    ...current,
                    operations: [
                      ...current.operations,
                      createPreRequestOperation("script_ref", script.id),
                    ],
                  };
                });
              }
              setScriptLibraryOpen(false);
              setScriptApplyContext(null);
              return true;
            }
            if (!active) {
              props.onToast("请先打开接口，再应用脚本");
              return false;
            }
            patchTab(active.key, {
              draft: target === "pre"
                ? {
                    ...active.draft,
                    pre_request_operations: [
                      ...active.draft.pre_request_operations,
                      createPreRequestOperation("script_ref", script.id),
                    ],
                  }
                : {
                    ...active.draft,
                    test_script: appendScript(active.draft.test_script, script.code),
                  },
              dirty: true,
            });
            setScriptLibraryOpen(false);
            return true;
          }}
          onToast={props.onToast}
        />
      ) : null}
    </div>
  );
}

function SideTabBtn(props: {
  active: boolean;
  onClick: () => void;
  icon: React.ReactNode;
  label: string;
}) {
  return (
    <button
      onClick={props.onClick}
      className={`pc-studio-switch-button ${props.active ? "is-active" : ""}`}
    >
      {props.icon}
      {props.label}
    </button>
  );
}

export type { ApiItem };
