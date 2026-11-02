import { useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  Check,
  ChevronRight,
  FileCode2,
  Loader2,
  Plus,
  Save,
  Search,
  ToggleLeft,
  ToggleRight,
  Trash2,
  X,
} from "lucide-react";
import type {
  ScriptLibraryItem,
  ScriptLibraryKind,
  WorkspaceProject,
} from "../../workspaceTypes";

export type ScriptApplyTarget = "pre" | "post";
type BusyAction = "save" | "delete" | "reorder" | "apply" | null;

const KIND_META: Record<ScriptLibraryKind, { label: string; marker: string }> = {
  pre: { label: "前置脚本", marker: "PRE" },
  post: { label: "后置脚本", marker: "POST" },
  common: { label: "通用脚本", marker: "JS" },
};

export function ScriptLibraryDialog(props: {
  projects: WorkspaceProject[];
  scripts: ScriptLibraryItem[];
  initialProjectId?: string;
  applyTarget?: ScriptApplyTarget;
  applyLabel?: string;
  onClose: () => void;
  onSave: (item: ScriptLibraryItem) => Promise<void>;
  onDelete: (id: string) => Promise<void>;
  onReorder: (projectId: string, ids: string[]) => Promise<void>;
  onApply: (
    item: ScriptLibraryItem,
    target: ScriptApplyTarget,
  ) => Promise<boolean | void> | boolean | void;
  onToast: (message: string) => void;
}) {
  const initialProjectId = resolveProjectId(props.projects, props.initialProjectId);
  const [projectId, setProjectId] = useState(initialProjectId);
  const [query, setQuery] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [draft, setDraft] = useState<ScriptLibraryItem | null>(null);
  const [busyAction, setBusyAction] = useState<BusyAction>(null);
  const [deleteArmed, setDeleteArmed] = useState(false);

  const projectScripts = useMemo(
    () =>
      props.scripts
        .filter((item) => item.project_id === projectId)
        .sort((left, right) => left.sort - right.sort || left.created_at - right.created_at),
    [projectId, props.scripts],
  );

  const applicableScripts = useMemo(
    () =>
      props.applyTarget
        ? projectScripts.filter(
            (item) => item.kind === "common" || item.kind === props.applyTarget,
          )
        : projectScripts,
    [projectScripts, props.applyTarget],
  );

  const visibleScripts = useMemo(() => {
    const needle = query.trim().toLocaleLowerCase();
    if (!needle) return applicableScripts;
    return applicableScripts.filter((item) =>
      `${item.name} ${item.description} ${KIND_META[item.kind].label} ${item.code}`
        .toLocaleLowerCase()
        .includes(needle),
    );
  }, [applicableScripts, query]);

  const selectedSource = useMemo(
    () => props.scripts.find((item) => item.id === selectedId) ?? null,
    [props.scripts, selectedId],
  );
  const isNewDraft = Boolean(draft && !props.scripts.some((item) => item.id === draft.id));
  const isDirty = Boolean(draft && (!selectedSource || !sameEditableFields(draft, selectedSource)));
  const isBusy = busyAction !== null;
  const canSave = Boolean(draft?.name.trim() && draft.project_id && isDirty && !isBusy);
  const canApply = Boolean(
    draft
      && draft.enabled
      && draft.code.trim()
      && !isNewDraft
      && !isDirty
      && !isBusy
      && (!props.applyTarget || draft.kind === "common" || draft.kind === props.applyTarget),
  );
  const canApplyTo = (target: ScriptApplyTarget) =>
    canApply && Boolean(draft && (draft.kind === "common" || draft.kind === target));

  useEffect(() => {
    const nextProjectId = resolveProjectId(props.projects, projectId || props.initialProjectId);
    if (nextProjectId !== projectId) setProjectId(nextProjectId);
  }, [projectId, props.initialProjectId, props.projects]);

  useEffect(() => {
    if (selectedSource) setDraft(selectedSource);
  }, [selectedSource]);

  useEffect(() => {
    if (draft?.project_id === projectId) return;
    const first = applicableScripts[0] ?? null;
    setSelectedId(first?.id ?? null);
    setDraft(first);
    setDeleteArmed(false);
  }, [applicableScripts, draft?.project_id, projectId]);

  // 处理器经 ref 转发，keydown 订阅只挂一次（不再每次渲染 remove/add）
  const keydownRef = useRef<(event: KeyboardEvent) => void>(() => {});
  keydownRef.current = (event: KeyboardEvent) => {
    if (event.key === "Escape" && !isBusy) requestClose();
    if ((event.metaKey || event.ctrlKey) && event.key.toLocaleLowerCase() === "s") {
      event.preventDefault();
      if (canSave) void saveDraft();
    }
  };

  useEffect(() => {
    const handler = (event: KeyboardEvent) => keydownRef.current(event);
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, []);

  const selectScript = (item: ScriptLibraryItem) => {
    if (isBusy || item.id === selectedId || !confirmDiscard()) return;
    setSelectedId(item.id);
    setDraft(item);
    setDeleteArmed(false);
  };

  const createScript = () => {
    if (!projectId || isBusy || !confirmDiscard()) return;
    const now = Date.now();
    const item: ScriptLibraryItem = {
      id: createId(),
      project_id: projectId,
      name: "未命名脚本",
      description: "",
      kind: "common",
      code: "",
      enabled: true,
      sort: projectScripts.length,
      created_at: now,
      updated_at: now,
    };
    setSelectedId(item.id);
    setDraft(item);
    setDeleteArmed(false);
  };

  const updateDraft = (patch: Partial<ScriptLibraryItem>) => {
    setDraft((current) => (current ? { ...current, ...patch, updated_at: Date.now() } : current));
    setDeleteArmed(false);
  };

  async function saveDraft() {
    if (!draft || !draft.name.trim() || !draft.project_id || !isDirty || isBusy) return;
    const item = { ...draft, name: draft.name.trim(), updated_at: Date.now() };
    setBusyAction("save");
    try {
      await props.onSave(item);
      setDraft(item);
      props.onToast(isNewDraft ? "脚本已创建" : "脚本已保存");
    } catch (error) {
      props.onToast(`保存脚本失败：${String(error)}`);
    } finally {
      setBusyAction(null);
    }
  }

  const deleteDraft = async () => {
    if (!draft || isBusy) return;
    if (isNewDraft) {
      const first = projectScripts[0] ?? null;
      setSelectedId(first?.id ?? null);
      setDraft(first);
      setDeleteArmed(false);
      return;
    }
    if (!deleteArmed) {
      setDeleteArmed(true);
      return;
    }
    setBusyAction("delete");
    try {
      await props.onDelete(draft.id);
      const remaining = projectScripts.filter((item) => item.id !== draft.id);
      const next = remaining[0] ?? null;
      setSelectedId(next?.id ?? null);
      setDraft(next);
      setDeleteArmed(false);
      props.onToast("脚本已删除");
    } catch (error) {
      props.onToast(`删除脚本失败：${String(error)}`);
    } finally {
      setBusyAction(null);
    }
  };

  const reorder = async (direction: -1 | 1) => {
    if (!draft || isNewDraft || isDirty || isBusy || !projectId) return;
    const index = projectScripts.findIndex((item) => item.id === draft.id);
    const targetIndex = index + direction;
    if (index < 0 || targetIndex < 0 || targetIndex >= projectScripts.length) return;
    const ids = projectScripts.map((item) => item.id);
    [ids[index], ids[targetIndex]] = [ids[targetIndex], ids[index]];
    setBusyAction("reorder");
    try {
      await props.onReorder(projectId, ids);
    } catch (error) {
      props.onToast(`调整顺序失败：${String(error)}`);
    } finally {
      setBusyAction(null);
    }
  };

  const apply = async (target: ScriptApplyTarget) => {
    if (!draft || !canApplyTo(target)) return;
    setBusyAction("apply");
    try {
      if (await props.onApply(draft, target) === false) return;
      props.onToast(
        props.applyLabel
          ? `已将「${draft.name}」应用到${props.applyLabel}`
          : target === "pre"
            ? "已应用到前置脚本"
            : "已应用到后置脚本",
      );
    } catch (error) {
      props.onToast(`应用脚本失败：${String(error)}`);
    } finally {
      setBusyAction(null);
    }
  };

  const confirmDiscard = () => !isDirty || window.confirm("当前脚本有未保存修改，确认放弃并继续？");

  const requestClose = () => {
    if (!isBusy && confirmDiscard()) props.onClose();
  };

  const selectedIndex = draft
    ? projectScripts.findIndex((item) => item.id === draft.id)
    : -1;

  return (
    <div
      className="fixed inset-0 z-[10040] flex items-center justify-center bg-[#211f1a]/45 p-4 backdrop-blur-[2px]"
      role="dialog"
      aria-modal="true"
      aria-label="脚本库"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) requestClose();
      }}
    >
      <section className="flex h-[min(720px,90vh)] w-[min(1060px,94vw)] flex-col overflow-hidden rounded-[8px] border border-[#d8d2c7] bg-[#fbfaf6] text-[#191814] shadow-[0_24px_80px_rgba(40,35,27,0.24)]">
        <header className="flex h-11 shrink-0 items-center gap-2 border-b border-[#ded8ce] bg-[#f4f1e9] px-3">
          <FileCode2 size={15} className="text-[#2f6f61]" />
          <h2 className="text-[12px] font-semibold">
            {props.applyLabel ? `选择${props.applyLabel}脚本` : "项目脚本库"}
          </h2>
          <label className="ml-auto flex items-center gap-2 text-[10px] text-[#746f65]">
            <span>项目</span>
            <select
              className="pc-input !h-7 !w-[190px] !border-[#d8d2c7] !bg-[#fffefa] !text-[11px] !text-[#191814]"
              value={projectId}
              disabled={isBusy || props.projects.length === 0}
              onChange={(event) => {
                if (!confirmDiscard()) return;
                setProjectId(event.target.value);
                setQuery("");
              }}
            >
              {props.projects.length === 0 ? <option value="">暂无项目</option> : null}
              {props.projects.map((project) => (
                <option key={project.id} value={project.id}>{project.name}</option>
              ))}
            </select>
          </label>
          <button className="pc-btn-icon !h-7 !w-7 !text-[#4d4941]" title="关闭" disabled={isBusy} onClick={requestClose}>
            <X size={14} />
          </button>
        </header>

        <div className="grid min-h-0 flex-1 grid-cols-[280px_minmax(0,1fr)]">
          <aside className="flex min-h-0 flex-col border-r border-[#ded8ce] bg-[#f7f4ed]">
            <div className="flex gap-1.5 border-b border-[#e5dfd5] p-2">
              <div className="relative min-w-0 flex-1">
                <Search size={13} className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-[#8b857a]" />
                <input
                  className="pc-input !h-7 !border-[#d8d2c7] !bg-[#fffefa] !pl-7 !text-[10px] !text-[#191814]"
                  value={query}
                  disabled={isBusy || !projectId}
                  placeholder="搜索脚本"
                  onChange={(event) => setQuery(event.target.value)}
                />
              </div>
              <button
                className="pc-btn-secondary !h-7 !w-7 !border-[#cbc4b8] !p-0"
                title="新建脚本"
                disabled={isBusy || !projectId}
                onClick={createScript}
              >
                <Plus size={13} />
              </button>
            </div>

            <div className="min-h-0 flex-1 overflow-auto p-1.5">
              {visibleScripts.map((item) => {
                const active = item.id === selectedId;
                return (
                  <button
                    key={item.id}
                    className={`mb-1 grid min-h-11 w-full grid-cols-[34px_minmax(0,1fr)_16px] items-center rounded-[6px] border px-1.5 text-left transition-colors ${
                      active
                        ? "border-[#b7c9c1] bg-[#e7eee9]"
                        : "border-transparent hover:border-[#ddd6ca] hover:bg-[#fffefa]"
                    }`}
                    disabled={isBusy}
                    onClick={() => selectScript(item)}
                  >
                    <span className={`text-[8px] font-bold ${item.enabled ? "text-[#2f6f61]" : "text-[#9a9489]"}`}>
                      {KIND_META[item.kind].marker}
                    </span>
                    <span className="min-w-0">
                      <span className={`block truncate text-[11px] font-medium ${item.enabled ? "text-[#191814]" : "text-[#8b857a]"}`}>
                        {item.name}
                      </span>
                      <span className="mt-0.5 block truncate text-[9px] text-[#817b70]">
                        {item.description || KIND_META[item.kind].label}
                      </span>
                    </span>
                    <ChevronRight size={12} className={active ? "text-[#2f6f61]" : "text-[#aaa398]"} />
                  </button>
                );
              })}

              {projectId && visibleScripts.length === 0 ? (
                <div className="flex h-full min-h-32 flex-col items-center justify-center px-5 text-center text-[10px] leading-5 text-[#817b70]">
                  <FileCode2 size={20} className="mb-2 text-[#aaa398]" />
                  {query.trim()
                    ? "没有匹配的脚本"
                    : props.applyTarget
                      ? `当前项目没有可用的${props.applyTarget === "pre" ? "前置或通用" : "后置或通用"}脚本`
                      : "当前项目还没有脚本"}
                  {!query.trim() ? (
                    <button className="mt-2 text-[#2f6f61] hover:underline" onClick={createScript}>新建第一个脚本</button>
                  ) : null}
                </div>
              ) : null}

              {!projectId ? (
                <div className="flex h-full min-h-32 items-center justify-center px-5 text-center text-[10px] leading-5 text-[#817b70]">
                  请先新建项目，再维护项目脚本。
                </div>
              ) : null}
            </div>
          </aside>

          <main className="flex min-h-0 min-w-0 flex-col bg-[#fffefa]">
            {draft ? (
              <>
                <div className="grid shrink-0 grid-cols-[minmax(0,1fr)_150px_auto] items-end gap-2 border-b border-[#e5dfd5] bg-[#fbfaf6] p-3">
                  <label className="min-w-0">
                    <span className="mb-1 block text-[9px] font-medium text-[#746f65]">脚本名称</span>
                    <input
                      className="pc-input !h-7 !border-[#d8d2c7] !bg-[#fffefa] !text-[11px] !text-[#191814]"
                      value={draft.name}
                      maxLength={120}
                      disabled={isBusy}
                      onChange={(event) => updateDraft({ name: event.target.value })}
                    />
                  </label>
                  <label>
                    <span className="mb-1 block text-[9px] font-medium text-[#746f65]">用途</span>
                    <select
                      className="pc-input !h-7 !border-[#d8d2c7] !bg-[#fffefa] !text-[10px] !text-[#191814]"
                      value={draft.kind}
                      disabled={isBusy}
                      onChange={(event) => updateDraft({ kind: event.target.value as ScriptLibraryKind })}
                    >
                      {(Object.keys(KIND_META) as ScriptLibraryKind[]).map((kind) => (
                        <option key={kind} value={kind}>{KIND_META[kind].label}</option>
                      ))}
                    </select>
                  </label>
                  <button
                    className={`flex h-7 items-center gap-1.5 rounded-[5px] border px-2 text-[10px] font-medium ${
                      draft.enabled
                        ? "border-[#9ebbb0] bg-[#e7eee9] text-[#24584d]"
                        : "border-[#d5cfc4] bg-[#f4f1e9] text-[#746f65]"
                    }`}
                    disabled={isBusy}
                    title={draft.enabled ? "点击停用" : "点击启用"}
                    onClick={() => updateDraft({ enabled: !draft.enabled })}
                  >
                    {draft.enabled ? <ToggleRight size={15} /> : <ToggleLeft size={15} />}
                    {draft.enabled ? "已启用" : "已停用"}
                  </button>
                  <label className="col-span-full">
                    <span className="mb-1 block text-[9px] font-medium text-[#746f65]">说明</span>
                    <input
                      className="pc-input !h-7 !border-[#d8d2c7] !bg-[#fffefa] !text-[10px] !text-[#191814]"
                      value={draft.description}
                      maxLength={240}
                      disabled={isBusy}
                      placeholder="说明脚本用途或依赖的变量"
                      onChange={(event) => updateDraft({ description: event.target.value })}
                    />
                  </label>
                </div>

                <div className="flex min-h-0 flex-1 flex-col p-3 pt-2">
                  <div className="mb-1.5 flex h-6 shrink-0 items-center text-[9px] text-[#746f65]">
                    <span className="font-medium">JavaScript</span>
                    {isDirty ? <span className="ml-auto flex items-center gap-1 text-[#8a5d18]"><span className="h-1.5 w-1.5 rounded-full bg-[#b7791f]" />未保存</span> : <span className="ml-auto flex items-center gap-1 text-[#52766d]"><Check size={11} />已保存</span>}
                  </div>
                  <textarea
                    className="pc-input min-h-0 flex-1 resize-none !border-[#d8d2c7] !bg-[#fdfcf8] !p-3 font-mono !text-[11px] !leading-[1.55] !text-[#191814] focus:!border-[#7fa497]"
                    value={draft.code}
                    disabled={isBusy}
                    spellCheck={false}
                    placeholder={'// 在这里编写脚本\nconsole.log("request ready");'}
                    onChange={(event) => updateDraft({ code: event.target.value })}
                  />
                </div>

                <footer className="flex h-12 shrink-0 items-center gap-1.5 border-t border-[#ded8ce] bg-[#f4f1e9] px-3">
                  <button
                    className="pc-btn-icon !h-7 !w-7"
                    title="上移"
                    disabled={isBusy || isNewDraft || isDirty || selectedIndex <= 0}
                    onClick={() => void reorder(-1)}
                  >
                    {busyAction === "reorder" ? <Loader2 size={13} className="animate-spin" /> : <ArrowUp size={13} />}
                  </button>
                  <button
                    className="pc-btn-icon !h-7 !w-7"
                    title="下移"
                    disabled={isBusy || isNewDraft || isDirty || selectedIndex < 0 || selectedIndex >= projectScripts.length - 1}
                    onClick={() => void reorder(1)}
                  >
                    <ArrowDown size={13} />
                  </button>
                  <button
                    className={`ml-1 flex h-7 items-center gap-1.5 rounded-[5px] border px-2 text-[10px] ${deleteArmed ? "border-[#c67b72] bg-[#f8e9e6] text-[#8f3027]" : "border-[#d5cfc4] bg-[#fffefa] text-[#625d54] hover:border-[#bdaaa2]"}`}
                    disabled={isBusy}
                    title={isNewDraft ? "放弃新脚本" : "删除脚本"}
                    onClick={() => void deleteDraft()}
                  >
                    {busyAction === "delete" ? <Loader2 size={12} className="animate-spin" /> : <Trash2 size={12} />}
                    {isNewDraft ? "放弃" : deleteArmed ? "再次确认" : "删除"}
                  </button>

                  <div className="ml-auto flex items-center gap-1.5">
                    {props.applyTarget ? (
                      <button
                        className="pc-btn-secondary !h-7 min-w-[112px] px-2.5 !text-[10px]"
                        disabled={!canApplyTo(props.applyTarget)}
                        title={!draft.enabled ? "请先启用并保存脚本" : isDirty || isNewDraft ? "请先保存脚本" : undefined}
                        onClick={() => void apply(props.applyTarget!)}
                      >
                        {busyAction === "apply" ? <Loader2 size={12} className="animate-spin" /> : <Check size={12} />}
                        {busyAction === "apply" ? "应用中" : `应用到${props.applyLabel ?? (props.applyTarget === "pre" ? "前置" : "后置")}`}
                      </button>
                    ) : (
                      <>
                        <button
                          className="pc-btn-secondary !h-7 px-2.5 !text-[10px]"
                          disabled={!canApplyTo("pre")}
                          onClick={() => void apply("pre")}
                        >
                          应用到前置
                        </button>
                        <button
                          className="pc-btn-secondary !h-7 px-2.5 !text-[10px]"
                          disabled={!canApplyTo("post")}
                          onClick={() => void apply("post")}
                        >
                          应用到后置
                        </button>
                      </>
                    )}
                    <button
                      className="pc-btn-primary !h-7 min-w-[70px] px-2.5 !text-[10px]"
                      disabled={!canSave}
                      onClick={() => void saveDraft()}
                    >
                      {busyAction === "save" ? <Loader2 size={12} className="animate-spin" /> : <Save size={12} />}
                      {busyAction === "save" ? "保存中" : "保存"}
                    </button>
                  </div>
                </footer>
              </>
            ) : (
              <div className="flex h-full flex-col items-center justify-center text-center text-[10px] leading-5 text-[#817b70]">
                <FileCode2 size={24} className="mb-2 text-[#aaa398]" />
                <span>{projectId ? "选择一个脚本开始编辑" : "当前没有可用项目"}</span>
                {projectId ? (
                  <button className="mt-2 flex items-center gap-1 text-[#2f6f61] hover:underline" onClick={createScript}>
                    <Plus size={12} />新建脚本
                  </button>
                ) : null}
              </div>
            )}
          </main>
        </div>
      </section>
    </div>
  );
}

function resolveProjectId(projects: WorkspaceProject[], preferred?: string): string {
  if (preferred && projects.some((project) => project.id === preferred)) return preferred;
  return projects[0]?.id ?? "";
}

function sameEditableFields(left: ScriptLibraryItem, right: ScriptLibraryItem): boolean {
  return left.project_id === right.project_id
    && left.name === right.name
    && left.description === right.description
    && left.kind === right.kind
    && left.code === right.code
    && left.enabled === right.enabled;
}

function createId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `script-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
}
