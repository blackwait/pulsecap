import { useEffect, useMemo, useRef, useState } from "react";
import {
  Check,
  Globe2,
  MoreHorizontal,
  Plus,
  Shield,
  Trash2,
  X,
} from "lucide-react";
import type { EnvVar, Environment, WorkspaceTree } from "../../workspaceTypes";

type SelectedPanel = "global-vars" | "global-params" | "vault" | `env:${string}`;
type ShareScope = "project" | "team";
type ParamTab = "Header" | "Cookie" | "Query" | "Body";

const PARAM_TABS: ParamTab[] = ["Header", "Cookie", "Query", "Body"];
const BASE_URL_NAMES = new Set(["baseUrl", "base_url", "BASE_URL", "url", "host"]);

/** PulseCap 原创风格环境管理弹窗。数据仍复用现有全局变量 / 环境变量持久化模型。 */
export function EnvironmentPanel(props: {
  tree: WorkspaceTree;
  onCreateEnv: (name: string) => void | Promise<void>;
  onSaveEnv: (env: Environment) => void | Promise<void>;
  onDeleteEnv: (id: string) => void | Promise<void>;
  onActivate: (id: string | null) => void | Promise<void>;
  onSaveGlobals: (globals: EnvVar[]) => void | Promise<void>;
  onClose?: () => void;
}) {
  const [selected, setSelected] = useState<SelectedPanel>("global-vars");
  const [shareScope, setShareScope] = useState<ShareScope>("project");
  const [paramTab, setParamTab] = useState<ParamTab>("Header");
  const [globalDraft, setGlobalDraft] = useState<EnvVar[]>(() => cloneVars(props.tree.globals));
  const [envDrafts, setEnvDrafts] = useState<Record<string, Environment>>(() =>
    indexEnvironments(props.tree.environments),
  );
  const [envMenu, setEnvMenu] = useState<{ id: string | null; x: number; y: number } | null>(null);
  // 上次同步快照：草稿与快照一致 = 用户未编辑，reload 可安全覆盖；不一致 = 有未保存修改，保留草稿
  const lastSyncedGlobals = useRef<EnvVar[]>(cloneVars(props.tree.globals));
  const lastSyncedEnvs = useRef<Record<string, Environment>>(indexEnvironments(props.tree.environments));

  useEffect(() => {
    const incoming = cloneVars(props.tree.globals);
    setGlobalDraft((current) =>
      sameJson(current, lastSyncedGlobals.current) ? incoming : current,
    );
    lastSyncedGlobals.current = incoming;
  }, [props.tree.globals]);

  useEffect(() => {
    const incoming = indexEnvironments(props.tree.environments);
    setEnvDrafts((current) => {
      const next: Record<string, Environment> = {};
      for (const [id, env] of Object.entries(incoming)) {
        const draft = current[id];
        // 无草稿或草稿与上次同步值相同（未编辑）→ 接受新数据；否则保留草稿
        next[id] = !draft || sameJson(draft, lastSyncedEnvs.current[id]) ? env : draft;
      }
      return next;
    });
    lastSyncedEnvs.current = incoming;
  }, [props.tree.environments]);

  useEffect(() => {
    if (!selected.startsWith("env:")) return;
    const id = selected.slice(4);
    if (!props.tree.environments.some((env) => env.id === id)) setSelected("global-vars");
  }, [props.tree.environments, selected]);

  const selectedEnvId = selected.startsWith("env:") ? selected.slice(4) : null;
  const selectedEnv = selectedEnvId ? envDrafts[selectedEnvId] ?? null : null;
  const envList = useMemo(
    () => props.tree.environments.map((env) => envDrafts[env.id] ?? env),
    [envDrafts, props.tree.environments],
  );
  const globalVariables = globalDraft.filter(
    (item) => (item.kind ?? "variable") === "variable" && (item.share_scope ?? "project") === shareScope,
  );
  const parameterKind = paramTab.toLowerCase() as "header" | "cookie" | "query" | "body";
  const globalParameters = globalDraft.filter(
    (item) => item.kind === parameterKind && (item.share_scope ?? "project") === shareScope,
  );
  const replaceGlobalRows = (kind: EnvVar["kind"], rows: EnvVar[]) => {
    setGlobalDraft((current) => [
      ...current.filter((item) => (item.kind ?? "variable") !== kind || (item.share_scope ?? "project") !== shareScope),
      ...rows.map((item) => ({ ...item, kind, share_scope: shareScope })),
    ]);
  };

  const saveCurrent = async (closeAfterSave: boolean) => {
    if (selected === "global-vars" || selected === "global-params" || selected === "vault") {
      await props.onSaveGlobals(compactVars(globalDraft));
      // 保存成功后把快照推进到当前草稿，避免 reload 被误判为"有未保存修改"
      lastSyncedGlobals.current = cloneVars(globalDraft);
    } else if (selectedEnv) {
      await props.onSaveEnv({ ...selectedEnv, variables: compactVars(selectedEnv.variables) });
      lastSyncedEnvs.current = { ...lastSyncedEnvs.current, [selectedEnv.id]: { ...selectedEnv } };
    }
    if (closeAfterSave) props.onClose?.();
  };

  const createEnv = async () => {
    const name = window.prompt("环境名称", "开发环境");
    if (name?.trim()) await props.onCreateEnv(name.trim());
  };

  const setEnvDraft = (envId: string, next: Environment) => {
    setEnvDrafts((current) => ({ ...current, [envId]: next }));
  };

  const updateEnvVar = (envId: string, index: number, patch: Partial<EnvVar>) => {
    const env = envDrafts[envId];
    if (!env) return;
    const variables = cloneVars(env.variables);
    variables[index] = { ...variables[index], ...patch };
    setEnvDraft(envId, { ...env, variables });
  };

  const setEnvBaseUrl = (env: Environment, value: string) => {
    const variables = cloneVars(env.variables);
    const baseIndex = getBaseUrlIndex(variables);
    if (baseIndex >= 0) {
      variables[baseIndex] = { ...variables[baseIndex], value, enabled: true };
    } else {
      variables.unshift({ name: "baseUrl", value, enabled: true, secret: false });
    }
    setEnvDraft(env.id, { ...env, variables });
  };

  return (
    <div className="flex h-full max-h-full w-full flex-col overflow-hidden rounded-[12px] border border-[#edf0f6] bg-white shadow-[0_18px_50px_rgba(20,30,50,0.16)]">
      <div className="flex h-11 shrink-0 items-center border-b border-[#edf0f6] px-4">
        <div className="text-[15px] font-bold tracking-[-0.01em] text-[#344054]">环境管理</div>
        {props.onClose ? (
          <button
            className="ml-auto flex h-8 w-8 items-center justify-center rounded-[8px] text-[#4f5b6f] hover:bg-[#ecfdf5] hover:text-[#0f766e]"
            aria-label="关闭环境管理"
            onClick={props.onClose}
          >
            <X size={24} strokeWidth={2.1} />
          </button>
        ) : null}
      </div>

      <div className="flex min-h-0 flex-1">
        <aside className="flex w-[260px] shrink-0 flex-col border-r border-[#edf0f6] bg-white">
          <div className="min-h-0 flex-1 overflow-y-auto px-3 py-3">
            <SectionLabel text="全局" />
            <SidebarItem
              active={selected === "global-vars"}
              icon={<Badge text="V" tone="slate" />}
              label="全局变量"
              onClick={() => setSelected("global-vars")}
            />
            <SidebarItem
              active={selected === "global-params"}
              icon={<Badge text="P" tone="slate" />}
              label="全局参数"
              onClick={() => setSelected("global-params")}
            />
            <SidebarItem
              active={selected === "vault"}
              icon={<Shield size={21} strokeWidth={1.9} />}
              label="Vault Secrets（密钥库）"
              onClick={() => setSelected("vault")}
            />

            <div className="mt-9 flex items-center">
              <SectionLabel text="环境" compact />
              <button
                className="ml-auto mr-1 flex h-8 w-8 items-center justify-center rounded-[8px] text-[#98a2b3] hover:bg-[#ecfdf5] hover:text-[#0f766e]"
                aria-label="新建环境"
                title="新建环境"
                onClick={() => void createEnv()}
              >
                <Plus size={18} />
              </button>
              <button
                className="flex h-8 w-8 items-center justify-center rounded-[8px] text-[#98a2b3] hover:bg-[#ecfdf5] hover:text-[#0f766e]"
                aria-label="环境更多操作"
                title="更多"
                onClick={(event) => {
                  const rect = event.currentTarget.getBoundingClientRect();
                  setEnvMenu({ id: null, x: rect.right - 180, y: rect.bottom + 4 });
                }}
              >
                <MoreHorizontal size={18} />
              </button>
            </div>

            {envList.length === 0 ? (
              <div className="mt-3 rounded-[8px] border border-dashed border-[#e5e8f0] px-3 py-3 text-[12px] leading-relaxed text-[#98a2b3]">
                暂无环境。点击右上角 + 创建，或通过项目导入自动生成。
              </div>
            ) : (
              <div className="space-y-1.5">
                {envList.map((env) => {
                  const active = props.tree.active_env_id === env.id;
                  return (
                    <SidebarItem
                      key={env.id}
                      active={selected === `env:${env.id}`}
                      icon={<Badge text={envBadgeText(env.name)} tone={envBadgeTone(env.name)} />}
                      label={env.name}
                      prefix={selected === `env:${env.id}` ? <span className="mr-1 text-[#98a2b3]">⁝⁝</span> : null}
                      onClick={() => {
                        setSelected(`env:${env.id}`);
                        if (!active) void props.onActivate(env.id);
                      }}
                      right={
                        <div className="ml-auto flex items-center gap-1.5">
                          <button
                            className={`flex h-7 w-7 items-center justify-center rounded-[7px] ${
                              active ? "text-[#0f766e]" : "text-[#b8c0cc] opacity-0 group-hover:opacity-100"
                            } hover:bg-[#ecfdf5] hover:text-[#0f766e]`}
                            aria-label={active ? "取消当前环境" : "设为当前环境"}
                            title={active ? "当前生效" : "设为生效环境"}
                            onClick={(event) => {
                              event.stopPropagation();
                              void props.onActivate(active ? null : env.id);
                            }}
                          >
                            <Check size={17} strokeWidth={2.2} />
                          </button>
                          <button
                            className="flex h-7 w-7 items-center justify-center rounded-[7px] text-[#98a2b3] opacity-0 hover:bg-[#ecfdf5] hover:text-[#0f766e] group-hover:opacity-100"
                            aria-label="环境更多操作"
                            title="更多"
                            onClick={(event) => {
                              event.stopPropagation();
                              const rect = event.currentTarget.getBoundingClientRect();
                              setEnvMenu({ id: env.id, x: rect.right - 180, y: rect.bottom + 4 });
                            }}
                          >
                            <MoreHorizontal size={16} />
                          </button>
                        </div>
                      }
                    />
                  );
                })}
              </div>
            )}
          </div>
        </aside>

        <main className="flex min-w-0 flex-1 flex-col bg-white">
          <div className="min-h-0 flex-1 overflow-y-auto px-4 py-4">
            {selected === "global-vars" ? (
              <GlobalVariablesView
                vars={globalVariables}
                scope={shareScope}
                onScopeChange={setShareScope}
                onChange={(rows) => replaceGlobalRows("variable", rows)}
              />
            ) : null}
            {selected === "global-params" ? (
              <GlobalParamsView
                vars={globalParameters}
                tab={paramTab}
                scope={shareScope}
                headerCount={globalDraft.filter((item) => item.kind === "header").length}
                onScopeChange={setShareScope}
                onTabChange={setParamTab}
                onChange={(rows) => replaceGlobalRows(parameterKind, rows)}
              />
            ) : null}
            {selected === "vault" ? (
              <VaultSecretsView vars={globalDraft} onChange={setGlobalDraft} />
            ) : null}
            {selectedEnv ? (
              <EnvironmentDetailView
                env={selectedEnv}
                active={props.tree.active_env_id === selectedEnv.id}
                onActivate={() => void props.onActivate(selectedEnv.id)}
                onDelete={async () => {
                  if (!window.confirm(`删除环境「${selectedEnv.name}」？`)) return;
                  await props.onDeleteEnv(selectedEnv.id);
                  setSelected("global-vars");
                }}
                onRename={(name) => setEnvDraft(selectedEnv.id, { ...selectedEnv, name })}
                onBaseUrlChange={(value) => setEnvBaseUrl(selectedEnv, value)}
                onVarChange={(index, patch) => updateEnvVar(selectedEnv.id, index, patch)}
                onVarRemove={(index) => {
                  const variables = selectedEnv.variables.filter((_, i) => i !== index);
                  setEnvDraft(selectedEnv.id, { ...selectedEnv, variables });
                }}
                onVarAdd={() =>
                  setEnvDraft(selectedEnv.id, {
                    ...selectedEnv,
                    variables: [
                      ...selectedEnv.variables,
                      { name: "", value: "", enabled: true, secret: false },
                    ],
                  })
                }
              />
            ) : null}
          </div>

          <div className="flex h-14 shrink-0 items-center justify-end gap-2 border-t border-[#edf0f6] bg-white px-4">
            <button
              className="h-8 rounded-[8px] bg-[#f0fdfa] px-3.5 text-[12px] font-semibold text-[#0f766e] transition-colors hover:bg-[#ccfbf1]"
              onClick={() => void saveCurrent(true)}
            >
              保存并关闭
            </button>
            <button
              className="h-8 rounded-[8px] bg-[#0f766e] px-4 text-[12px] font-semibold text-white shadow-[0_6px_14px_rgba(15,118,110,0.18)] transition-colors hover:bg-[#0d9488]"
              onClick={() => void saveCurrent(false)}
            >
              保存
            </button>
          </div>
        </main>
      </div>
      {envMenu ? (
        <>
          <button className="fixed inset-0 z-[180] cursor-default" aria-label="关闭环境菜单" onClick={() => setEnvMenu(null)} />
          <div className="fixed z-[181] w-[180px] overflow-hidden rounded-[9px] border border-[#e5e8f0] bg-white py-1 shadow-[0_14px_36px_rgba(30,39,56,0.18)]" style={{ left: Math.max(8, envMenu.x), top: Math.max(8, envMenu.y) }}>
            {envMenu.id == null ? (
              <>
                <EnvMenuItem label="新建环境" onClick={() => { setEnvMenu(null); void createEnv(); }} />
                <EnvMenuItem label="停用当前环境" disabled={!props.tree.active_env_id} onClick={() => { setEnvMenu(null); void props.onActivate(null); }} />
              </>
            ) : (() => {
              const env = envDrafts[envMenu.id] ?? props.tree.environments.find((item) => item.id === envMenu.id);
              if (!env) return null;
              const active = props.tree.active_env_id === env.id;
              return (
                <>
                  <EnvMenuItem label="编辑环境" onClick={() => { setSelected(`env:${env.id}`); setEnvMenu(null); }} />
                  <EnvMenuItem label="复制环境" onClick={() => {
                    const copy = { ...env, id: crypto.randomUUID(), name: `${env.name} 副本`, variables: cloneVars(env.variables) };
                    setEnvMenu(null);
                    void props.onSaveEnv(copy);
                  }} />
                  <EnvMenuItem label={active ? "停用当前环境" : "设为当前环境"} onClick={() => { setEnvMenu(null); void props.onActivate(active ? null : env.id); }} />
                  <EnvMenuItem danger label="删除环境" onClick={() => {
                    setEnvMenu(null);
                    if (window.confirm(`删除环境「${env.name}」？`)) void props.onDeleteEnv(env.id);
                  }} />
                </>
              );
            })()}
          </div>
        </>
      ) : null}
    </div>
  );
}

function EnvMenuItem(props: { label: string; onClick: () => void; danger?: boolean; disabled?: boolean }) {
  return <button className={`flex h-8 w-full items-center px-3 text-left text-[12px] ${props.danger ? "text-rose-600 hover:bg-rose-50" : "text-[#344054] hover:bg-[#f0fdfa]"}`} disabled={props.disabled} onClick={props.onClick}>{props.label}</button>;
}

function GlobalVariablesView(props: {
  vars: EnvVar[];
  scope: ShareScope;
  onScopeChange: (scope: ShareScope) => void;
  onChange: (vars: EnvVar[]) => void;
}) {
  const update = (index: number, patch: Partial<EnvVar>) => {
    const next = cloneVars(props.vars);
    next[index] = { ...next[index], ...patch };
    props.onChange(next);
  };

  return (
    <div>
      <PageTitle title="全局变量" />
      <ShareTabs value={props.scope} onChange={props.onScopeChange} />
      <div className="mt-3 overflow-hidden rounded-[12px] border border-[#e9edf5]">
        <div className="grid h-9 grid-cols-[1.1fr_1.65fr_1.9fr] border-b border-[#edf0f6] bg-white text-[12px] font-semibold text-[#667085]">
          <TableHeaderCell>变量名</TableHeaderCell>
          <TableHeaderCell>远程值 <HelpMark /></TableHeaderCell>
          <TableHeaderCell>本地值 <HelpMark /></TableHeaderCell>
        </div>
        {props.vars.map((variable, index) => (
          <div
            key={index}
            className="grid min-h-9 grid-cols-[1.1fr_1.65fr_1.9fr] border-b border-[#f0f2f7] text-[12px] text-[#344054]"
          >
            <EditableCell
              placeholder="变量名"
              value={variable.name}
              onChange={(value) => update(index, { name: value })}
            />
            <EditableCell
              placeholder="远程值"
              type={variable.secret ? "password" : "text"}
              value={variable.value}
              onChange={(value) => update(index, { value })}
              right={
                <button
                  className={`rounded-[6px] px-2 py-0.5 text-[12px] ${
                    variable.secret ? "bg-[#fff7ed] text-[#f97316]" : "bg-[#f2f4f7] text-[#98a2b3]"
                  }`}
                  title="标记为敏感值"
                  onClick={() => update(index, { secret: !variable.secret })}
                >
                  密
                </button>
              }
            />
            <EditableCell
              placeholder="留空使用远程值"
              type={variable.secret ? "password" : "text"}
              value={variable.local_value ?? ""}
              onChange={(value) => update(index, { local_value: value || null })}
              right={<button className="ml-2 flex h-8 w-8 items-center justify-center rounded-full text-[#98a2b3] hover:bg-[#fff1f2] hover:text-[#ef4444]" aria-label="删除变量" onClick={() => props.onChange(props.vars.filter((_, i) => i !== index))}><Trash2 size={16} /></button>}
            />
          </div>
        ))}
        <AddRow label="添加变量" onClick={() => props.onChange([...props.vars, emptyVar()])} />
      </div>
    </div>
  );
}

function GlobalParamsView(props: {
  vars: EnvVar[];
  tab: ParamTab;
  scope: ShareScope;
  headerCount: number;
  onScopeChange: (scope: ShareScope) => void;
  onTabChange: (tab: ParamTab) => void;
  onChange: (vars: EnvVar[]) => void;
}) {
  const update = (index: number, patch: Partial<EnvVar>) => {
    const next = cloneVars(props.vars);
    next[index] = { ...next[index], ...patch };
    props.onChange(next);
  };

  return (
    <div>
      <PageTitle title="全局参数" />
      <ShareTabs value={props.scope} onChange={props.onScopeChange} />
      <div className="mt-2 flex h-9 items-center gap-5 border-b border-[#edf0f6]">
        {PARAM_TABS.map((tab) => (
          <button
            key={tab}
            className={`relative h-full text-[13px] font-semibold ${
              props.tab === tab ? "text-[#0f766e]" : "text-[#667085] hover:text-[#0f766e]"
            }`}
            onClick={() => props.onTabChange(tab)}
          >
            {tab}
            {tab === "Header" ? (
              <span className="ml-1.5 rounded-full bg-[#eafaf2] px-1.5 py-0.5 text-[11px] text-[#16a34a]">
                {props.headerCount}
              </span>
            ) : null}
            {props.tab === tab ? (
              <span className="absolute -bottom-px left-0 right-0 h-[3px] rounded-full bg-[#0f766e]" />
            ) : null}
          </button>
        ))}
      </div>

      <div className="overflow-hidden border-b border-[#edf0f6]">
        <div className="grid h-9 grid-cols-[1.2fr_0.78fr_1.65fr_0.62fr_1.9fr_40px] text-[12px] font-semibold text-[#667085]">
          <TableHeaderCell>参数名</TableHeaderCell>
          <TableHeaderCell>类型</TableHeaderCell>
          <TableHeaderCell>默认值</TableHeaderCell>
          <TableHeaderCell>默认启用</TableHeaderCell>
          <TableHeaderCell>说明</TableHeaderCell>
          <span />
        </div>
        {props.vars.map((variable, index) => (
          <div
            key={index}
            className="grid min-h-9 grid-cols-[1.2fr_0.78fr_1.65fr_0.62fr_1.9fr_40px] border-t border-[#edf0f6] text-[12px] text-[#344054]"
          >
            <EditableCell
              placeholder="参数名"
              value={variable.name}
              onChange={(value) => update(index, { name: value })}
            />
            <div className="flex items-center px-4 text-[#15a064]">string</div>
            <EditableCell
              placeholder="建议填变量，如 {{token}}"
              value={variable.value}
              onChange={(value) => update(index, { value })}
            />
            <div className="flex items-center justify-center">
              <Toggle checked={variable.enabled} onChange={(enabled) => update(index, { enabled })} />
            </div>
            <EditableCell placeholder="请输入说明" value={variable.description ?? ""} onChange={(description) => update(index, { description })} />
            <RowMinus onClick={() => props.onChange(props.vars.filter((_, i) => i !== index))} />
          </div>
        ))}
        <AddRow
          label={`添加 ${props.tab} 参数`}
          onClick={() => props.onChange([...props.vars, { ...emptyVar(), kind: props.tab.toLowerCase() as EnvVar["kind"], name: "", value: "" }])}
        />
      </div>
    </div>
  );
}

function VaultSecretsView(props: {
  vars: EnvVar[];
  onChange: (vars: EnvVar[]) => void;
}) {
  const secretRows = props.vars
    .map((variable, index) => ({ variable, index }))
    .filter(({ variable }) => variable.secret);

  const update = (index: number, patch: Partial<EnvVar>) => {
    const next = cloneVars(props.vars);
    next[index] = { ...next[index], ...patch, secret: true };
    props.onChange(next);
  };

  return (
    <div>
      <PageTitle title="Vault Secrets（密钥库）" />
      <div className="mt-4 rounded-[10px] border border-[#e9edf5] bg-[#fbfcff] p-3 text-[12px] leading-relaxed text-[#667085]">
        敏感值仍使用现有变量模型持久化，界面会以密码框展示，适合存放 token、密钥和 Cookie。
      </div>
      <div className="mt-5 overflow-hidden rounded-[12px] border border-[#e9edf5]">
        <div className="grid h-9 grid-cols-[1.1fr_2fr_40px] border-b border-[#edf0f6] text-[12px] font-semibold text-[#667085]">
          <TableHeaderCell>密钥名</TableHeaderCell>
          <TableHeaderCell>密钥值</TableHeaderCell>
          <span />
        </div>
        {secretRows.map(({ variable, index }) => (
          <div
            key={index}
            className="grid min-h-9 grid-cols-[1.1fr_2fr_40px] border-b border-[#edf0f6] text-[12px] text-[#344054]"
          >
            <EditableCell
              placeholder="secretName"
              value={variable.name}
              onChange={(value) => update(index, { name: value })}
            />
            <EditableCell
              placeholder="secretValue"
              type="password"
              value={variable.value}
              onChange={(value) => update(index, { value })}
            />
            <RowMinus onClick={() => props.onChange(props.vars.filter((_, i) => i !== index))} />
          </div>
        ))}
        <AddRow
          label="添加密钥"
          onClick={() => props.onChange([...props.vars, { ...emptyVar(), secret: true }])}
        />
      </div>
    </div>
  );
}

function EnvironmentDetailView(props: {
  env: Environment;
  active: boolean;
  onActivate: () => void;
  onDelete: () => void | Promise<void>;
  onRename: (name: string) => void;
  onBaseUrlChange: (value: string) => void;
  onVarChange: (index: number, patch: Partial<EnvVar>) => void;
  onVarRemove: (index: number) => void;
  onVarAdd: () => void;
}) {
  const baseIndex = getBaseUrlIndex(props.env.variables);
  const baseUrl = baseIndex >= 0 ? props.env.variables[baseIndex].value : "";
  const variableRows = props.env.variables
    .map((variable, index) => ({ variable, index }))
    .filter(({ index }) => index !== baseIndex);

  return (
    <div>
      <div className="flex items-center">
        <Badge text={envBadgeText(props.env.name)} tone={envBadgeTone(props.env.name)} large />
        <input
          className="ml-2 h-8 min-w-0 flex-1 rounded-[8px] px-2 text-[14px] font-semibold text-[#344054] outline-none hover:bg-[#f8f9fc] focus:bg-[#f8f5ff]"
          value={props.env.name}
          onChange={(event) => props.onRename(event.target.value)}
        />
        {props.active ? (
          <span className="ml-auto flex h-8 items-center gap-1.5 rounded-[8px] bg-[#f0fdfa] px-2.5 text-[12px] font-semibold text-[#0f766e]">
            <Check size={19} />
            当前环境
          </span>
        ) : (
          <button
            className="ml-auto flex h-8 items-center gap-1.5 rounded-[8px] px-2.5 text-[12px] font-semibold text-[#344054] hover:bg-[#ecfdf5] hover:text-[#0f766e]"
            onClick={props.onActivate}
          >
            <Globe2 size={21} />
            设为当前
          </button>
        )}
        <button
          className="ml-2 flex h-8 w-8 items-center justify-center rounded-[8px] text-[#98a2b3] hover:bg-[#fff1f2] hover:text-[#ef4444]"
          aria-label="删除环境"
          title="删除环境"
          onClick={() => void props.onDelete()}
        >
          <Trash2 size={18} />
        </button>
      </div>

      <section className="mt-8">
        <SubTitle title="前置 URL" />
        <div className="mt-4 overflow-hidden rounded-[12px] border border-[#e9edf5]">
          <div className="grid h-9 grid-cols-[0.75fr_3fr] border-b border-[#edf0f6] text-[12px] font-semibold text-[#667085]">
            <TableHeaderCell>模块</TableHeaderCell>
            <TableHeaderCell>前置 URL</TableHeaderCell>
          </div>
          <div className="grid min-h-9 grid-cols-[0.75fr_3fr] text-[12px] text-[#344054]">
            <div className="flex items-center px-5">默认模块</div>
            <EditableCell
              placeholder="https://example.com"
              value={baseUrl}
              onChange={props.onBaseUrlChange}
            />
          </div>
        </div>
      </section>

      <section className="mt-8">
        <SubTitle title="环境变量" />
        <div className="mt-8 overflow-hidden rounded-[12px] border border-[#e9edf5]">
          <div className="grid h-9 grid-cols-[1.1fr_1.65fr_1.9fr_40px] border-b border-[#edf0f6] bg-white text-[12px] font-semibold text-[#667085]">
            <TableHeaderCell>变量名</TableHeaderCell>
            <TableHeaderCell>远程值 <HelpMark /></TableHeaderCell>
            <TableHeaderCell>本地值 <HelpMark /></TableHeaderCell>
            <span />
          </div>
          {variableRows.map(({ variable, index }) => (
            <div
              key={index}
              className="grid min-h-9 grid-cols-[1.1fr_1.65fr_1.9fr_40px] border-b border-[#edf0f6] text-[12px] text-[#344054]"
            >
              <EditableCell
                placeholder="变量名"
                value={variable.name}
                onChange={(value) => props.onVarChange(index, { name: value })}
              />
              <EditableCell
                placeholder="远程值"
                type={variable.secret ? "password" : "text"}
                value={variable.value}
                onChange={(value) => props.onVarChange(index, { value })}
                right={
                  <button
                    className={`rounded-[6px] px-2 py-0.5 text-[12px] ${
                      variable.secret ? "bg-[#fff7ed] text-[#f97316]" : "bg-[#f2f4f7] text-[#98a2b3]"
                    }`}
                    title="标记为敏感值"
                    onClick={() => props.onVarChange(index, { secret: !variable.secret })}
                  >
                    密
                  </button>
                }
              />
              <EditableCell
                placeholder="留空使用远程值"
                type={variable.secret ? "password" : "text"}
                value={variable.local_value ?? ""}
                onChange={(value) => props.onVarChange(index, { local_value: value || null })}
              />
              <RowMinus onClick={() => props.onVarRemove(index)} />
            </div>
          ))}
          <AddRow label="添加变量" onClick={props.onVarAdd} />
        </div>
      </section>
    </div>
  );
}

function SidebarItem(props: {
  active: boolean;
  icon: React.ReactNode;
  label: string;
  onClick: () => void;
  prefix?: React.ReactNode;
  right?: React.ReactNode;
}) {
  return (
    <button
      className={`group mt-0.5 flex h-9 w-full items-center rounded-[8px] px-2 text-left text-[13px] font-semibold transition-colors ${
        props.active ? "bg-[#f2f4f8] text-[#344054]" : "text-[#445066] hover:bg-[#f8f9fc]"
      }`}
      onClick={props.onClick}
    >
      {props.prefix}
      <span className="mr-3 flex h-8 w-8 shrink-0 items-center justify-center text-[#445066]">{props.icon}</span>
      <span className="min-w-0 truncate">{props.label}</span>
      {props.right ?? (props.active ? <MoreHorizontal className="ml-auto text-[#344054]" size={22} /> : null)}
    </button>
  );
}

function SectionLabel(props: { text: string; compact?: boolean }) {
  return (
    <div className={`text-[12px] font-medium text-[#98a2b3] ${props.compact ? "" : "mb-4"}`}>
      {props.text}
    </div>
  );
}

function PageTitle(props: { title: string }) {
  return <h2 className="text-[15px] font-bold tracking-[-0.01em] text-[#344054]">{props.title}</h2>;
}

function SubTitle(props: { title: string }) {
  return <h3 className="text-[13px] font-bold text-[#344054]">{props.title}</h3>;
}

function ShareTabs(props: { value: ShareScope; onChange: (scope: ShareScope) => void }) {
  return (
    <div className="mt-3 flex h-9 items-center gap-5 border-b border-[#edf0f6]">
      {[
        ["project", "项目内共享"],
        ["team", "团队内共享"],
      ].map(([scope, label]) => (
        <button
          key={scope}
          className={`relative h-full text-[13px] font-semibold ${
            props.value === scope ? "text-[#0f766e]" : "text-[#667085] hover:text-[#0f766e]"
          }`}
          onClick={() => props.onChange(scope as ShareScope)}
        >
          {label}
          {props.value === scope ? (
            <span className="absolute -bottom-px left-0 right-0 h-[3px] rounded-full bg-[#0f766e]" />
          ) : null}
        </button>
      ))}
    </div>
  );
}

function TableHeaderCell(props: { children: React.ReactNode }) {
  return <div className="flex items-center gap-2 border-l border-[#edf0f6] px-4 first:border-l-0">{props.children}</div>;
}

function EditableCell(props: {
  value: string;
  placeholder: string;
  onChange: (value: string) => void;
  type?: "text" | "password";
  muted?: boolean;
  right?: React.ReactNode;
}) {
  return (
    <div className="flex min-w-0 items-center border-l border-[#edf0f6] px-4 first:border-l-0">
      <input
        className={`h-8 min-w-0 flex-1 rounded-[6px] bg-transparent px-0 text-[12px] outline-none placeholder:text-[#c5cad4] focus:bg-[#f8f5ff] focus:px-2 ${
          props.muted ? "text-[#98a2b3]" : ""
        }`}
        type={props.type ?? "text"}
        placeholder={props.placeholder}
        value={props.value}
        onChange={(event) => props.onChange(event.target.value)}
        readOnly={props.muted}
      />
      {props.right}
    </div>
  );
}

function AddRow(props: { label: string; onClick: () => void }) {
  return (
    <button
      className="flex h-9 w-full items-center px-3 text-left text-[12px] text-[#c5cad4] hover:bg-[#f8fbff] hover:text-[#0f766e]"
      onClick={props.onClick}
    >
      {props.label}
    </button>
  );
}

function Toggle(props: { checked: boolean; onChange: (checked: boolean) => void }) {
  return (
    <button
      className={`relative h-[28px] w-[46px] rounded-full transition-colors ${
        props.checked ? "bg-[#0f766e]" : "bg-[#d0d5dd]"
      }`}
      aria-pressed={props.checked}
      onClick={() => props.onChange(!props.checked)}
    >
      <span
        className={`absolute top-[4px] h-5 w-5 rounded-full bg-white shadow-sm transition-transform ${
          props.checked ? "translate-x-[20px]" : "translate-x-[4px]"
        }`}
      />
    </button>
  );
}

function RowMinus(props: { onClick: () => void }) {
  return (
    <button
      className="flex items-center justify-center text-[#98a2b3] hover:bg-[#fff1f2] hover:text-[#ef4444]"
      aria-label="删除行"
      onClick={props.onClick}
    >
      <span className="flex h-4 w-4 items-center justify-center rounded-full border border-current text-[11px] leading-none">
        −
      </span>
    </button>
  );
}

function HelpMark() {
  return (
    <span className="inline-flex h-[18px] w-[18px] items-center justify-center rounded-full border border-[#c5cad4] text-[13px] text-[#98a2b3]">
      ?
    </span>
  );
}

function Badge(props: { text: string; tone: "slate" | "purple" | "cyan" | "orange" | "blue"; large?: boolean }) {
  const colors = {
    slate: "bg-[#f2f4f7] text-[#344054]",
    purple: "bg-[#ecfdf5] text-[#9b7af8]",
    cyan: "bg-[#ecfeff] text-[#14b8a6]",
    orange: "bg-[#fff4ed] text-[#ff7849]",
    blue: "bg-[#eff8ff] text-[#5eead4]",
  };
  return (
    <span
      className={`inline-flex shrink-0 items-center justify-center rounded-[8px] font-bold ${
        props.large ? "h-8 w-8 text-[14px]" : "h-7 w-7 text-[13px]"
      } ${colors[props.tone]}`}
    >
      {props.text}
    </span>
  );
}

function cloneVars(vars: EnvVar[]): EnvVar[] {
  return vars.map((variable) => ({ ...variable }));
}

/** JSON 序列化比较：字段同源克隆，顺序稳定，量小可用。 */
function sameJson(left: unknown, right: unknown): boolean {
  return JSON.stringify(left) === JSON.stringify(right);
}

function compactVars(vars: EnvVar[]): EnvVar[] {
  return vars
    .map((variable) => ({
      ...variable,
      name: variable.name.trim(),
      value: variable.value,
      enabled: variable.enabled,
      secret: variable.secret,
    }))
    .filter((variable) => variable.name || variable.value);
}

function indexEnvironments(environments: Environment[]): Record<string, Environment> {
  return Object.fromEntries(
    environments.map((env) => [
      env.id,
      {
        ...env,
        variables: cloneVars(env.variables),
      },
    ]),
  );
}

function emptyVar(): EnvVar {
  return { name: "", value: "", enabled: true, secret: false };
}

function getBaseUrlIndex(vars: EnvVar[]): number {
  return vars.findIndex((variable) => BASE_URL_NAMES.has(variable.name.trim()));
}

function envBadgeText(name: string): string {
  if (name.includes("开发")) return "开";
  if (name.includes("测试")) return "测";
  if (name.includes("正式") || name.includes("生产") || name.toUpperCase().includes("PROD")) return "正";
  if (name.includes("本地")) return "本";
  if (name.includes("云")) return "云";
  if (name.includes("自托管")) return "自";
  return "端";
}

function envBadgeTone(name: string): "slate" | "purple" | "cyan" | "orange" | "blue" {
  if (name.includes("本地")) return "cyan";
  if (name.includes("云")) return "orange";
  if (name.includes("自托管")) return "blue";
  return "purple";
}
