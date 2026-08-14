import { useState } from "react";
import {
  ArrowDown,
  ArrowUp,
  Code2,
  Plus,
  Trash2,
  X,
} from "lucide-react";
import type {
  PreRequestOperation,
  PreRequestOperationKind,
  ScriptLibraryItem,
} from "../../workspaceTypes";
import { HTTP_METHODS, METHOD_COLORS } from "../../workspaceTypes";
import { PreRequestScriptPickerDialog } from "./PreRequestScriptPickerDialog";

export interface InheritedOperationGroup {
  label: string;
  legacyScript: string;
  operations: PreRequestOperation[];
}

export function createPreRequestOperation(
  kind: PreRequestOperationKind,
  scriptId?: string,
): PreRequestOperation {
  return {
    id: createId(),
    enabled: true,
    kind,
    script_id: scriptId ?? null,
    name: kind === "assertion" ? "variable_exists" : "",
    value: "",
    method: kind === "sub_request" ? "GET" : "",
    url: "",
  };
}

export function PreRequestOperationsEditor(props: {
  operations: PreRequestOperation[];
  scripts: ScriptLibraryItem[];
  legacyScript?: string;
  inheritedGroups?: InheritedOperationGroup[];
  inheritParent?: boolean;
  onChange: (operations: PreRequestOperation[]) => void;
  onInheritParentChange?: (inherit: boolean) => void;
  onOpenScriptLibrary: () => void;
  onClearLegacy?: () => void;
  compact?: boolean;
}) {
  const [scriptPickerOpen, setScriptPickerOpen] = useState(false);

  const update = (index: number, patch: Partial<PreRequestOperation>) => {
    props.onChange(
      props.operations.map((operation, current) =>
        current === index ? { ...operation, ...patch } : operation,
      ),
    );
  };

  const move = (index: number, direction: -1 | 1) => {
    const target = index + direction;
    if (target < 0 || target >= props.operations.length) return;
    const next = [...props.operations];
    [next[index], next[target]] = [next[target], next[index]];
    props.onChange(next);
  };

  const addScripts = (scriptIds: string[]) => {
    const existingIds = new Set(
      props.operations
        .filter((operation) => operation.kind === "script_ref")
        .map((operation) => operation.script_id),
    );
    const additions = scriptIds
      .filter((scriptId) => !existingIds.has(scriptId))
      .map((scriptId) => createPreRequestOperation("script_ref", scriptId));
    if (additions.length > 0) props.onChange([...props.operations, ...additions]);
  };

  const inheritedGroups = (props.inheritedGroups ?? []).filter(
    (group) => group.legacyScript.trim() || group.operations.length > 0,
  );

  return (
    <div className={props.compact ? "space-y-3" : "min-h-full bg-[#fafbff] px-4 py-4"}>
      {props.inheritParent !== undefined && props.onInheritParentChange ? (
        <div className="mb-3 flex min-h-10 items-center gap-3 border-b border-[#e2e6ee] pb-3">
          <button
            className={`relative h-5 w-9 shrink-0 rounded-full transition-colors ${props.inheritParent ? "bg-[#0f766e]" : "bg-[#c8ced8]"}`}
            onClick={() => props.onInheritParentChange?.(!props.inheritParent)}
            title={props.inheritParent ? "关闭父级前置操作继承" : "启用父级前置操作继承"}
            aria-label={props.inheritParent ? "关闭父级前置操作继承" : "启用父级前置操作继承"}
          >
            <span className={`absolute top-0.5 h-4 w-4 rounded-full bg-white shadow transition-all ${props.inheritParent ? "left-[18px]" : "left-0.5"}`} />
          </button>
          <span className="text-[11px] font-semibold text-[#344054]">继承项目和集合的前置操作</span>
          <span className="ml-auto text-[10px] text-[#98a2b3]">{props.inheritParent ? "已启用" : "已关闭"}</span>
        </div>
      ) : null}

      {props.inheritParent !== false && inheritedGroups.length > 0 ? (
        <section className="mb-3 space-y-2">
          <div className="text-[11px] font-semibold text-[#667085]">继承的前置操作</div>
          {inheritedGroups.map((group) => (
            <div key={group.label} className="overflow-hidden rounded-[7px] border border-[#e2e6ee] bg-[#f5f7fa]">
              <div className="border-b border-[#e2e6ee] px-3 py-2 text-[11px] font-semibold text-[#475467]">
                {group.label}
              </div>
              {group.legacyScript.trim() ? (
                <ReadonlyRow label="旧版内联脚本" detail="兼容执行" />
              ) : null}
              {group.operations.map((operation) => (
                <ReadonlyRow
                  key={operation.id}
                  label={operationLabel(operation, props.scripts)}
                  detail={operation.enabled ? operationDetail(operation) : "已停用"}
                />
              ))}
            </div>
          ))}
        </section>
      ) : null}

      {props.legacyScript?.trim() ? (
        <div className="mb-3 flex items-center gap-3 rounded-[7px] border border-amber-200 bg-amber-50 px-3 py-2">
          <Code2 size={14} className="shrink-0 text-amber-700" />
          <div className="min-w-0 flex-1">
            <div className="text-[11px] font-semibold text-[#344054]">旧版内联脚本</div>
            <div className="text-[10px] text-[#667085]">继续兼容执行，脚本正文仅在脚本库中新建后迁移</div>
          </div>
          {props.onClearLegacy ? (
            <button
              className="h-7 rounded-[6px] border border-amber-300 bg-white px-2 text-[10px] font-semibold text-amber-800 hover:bg-amber-100"
              onClick={props.onClearLegacy}
            >
              删除旧脚本
            </button>
          ) : null}
        </div>
      ) : null}

      <div className="space-y-2">
        {props.operations.map((operation, index) => (
          <OperationRow
            key={operation.id}
            operation={operation}
            script={props.scripts.find((script) => script.id === operation.script_id)}
            first={index === 0}
            last={index === props.operations.length - 1}
            onChange={(patch) => update(index, patch)}
            onMove={(direction) => move(index, direction)}
            onDelete={() => props.onChange(props.operations.filter((_, current) => current !== index))}
          />
        ))}
      </div>

      {props.operations.length === 0 && !props.legacyScript?.trim() ? (
        <div className="mb-3 rounded-[7px] border border-dashed border-[#d5dae4] bg-white px-4 py-6 text-center text-[11px] text-[#98a2b3]">
          当前层级没有前置操作
        </div>
      ) : null}

      <div className="mt-3">
        <button
          className="flex h-9 w-full items-center justify-center rounded-[7px] border border-dashed border-[#b8c3d2] bg-white text-[12px] font-semibold text-[#0f766e] hover:border-[#0f766e] hover:bg-[#f0fdfa]"
          onClick={() => setScriptPickerOpen(true)}
        >
          <Plus size={14} className="mr-1.5" /> 添加脚本
        </button>
      </div>

      {scriptPickerOpen ? (
        <PreRequestScriptPickerDialog
          scripts={props.scripts}
          existingScriptIds={props.operations
            .filter((operation) => operation.kind === "script_ref" && operation.script_id)
            .map((operation) => operation.script_id!)}
          onAdd={addScripts}
          onManageScriptLibrary={props.onOpenScriptLibrary}
          onClose={() => setScriptPickerOpen(false)}
        />
      ) : null}
    </div>
  );
}

export function PreRequestOperationsDialog(props: {
  title: string;
  operations: PreRequestOperation[];
  scripts: ScriptLibraryItem[];
  legacyScript: string;
  inheritedGroups?: InheritedOperationGroup[];
  busy: boolean;
  onChange: (operations: PreRequestOperation[]) => void;
  onOpenScriptLibrary: () => void;
  onClearLegacy: () => void;
  onSave: () => void;
  onClose: () => void;
}) {
  return (
    <div
      className="fixed inset-0 z-[10020] flex items-center justify-center bg-[#211f1a]/45 p-4 backdrop-blur-[2px]"
      role="dialog"
      aria-modal="true"
      aria-label={props.title}
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && !props.busy) props.onClose();
      }}
    >
      <section className="flex h-[min(680px,88vh)] w-[min(760px,94vw)] flex-col overflow-hidden rounded-[8px] border border-[#d8d2c7] bg-[#fbfaf6] shadow-[0_24px_80px_rgba(40,35,27,0.24)]">
        <header className="flex h-11 shrink-0 items-center border-b border-[#ded8ce] bg-[#f4f1e9] px-4">
          <h2 className="text-[12px] font-semibold text-[#191814]">{props.title}</h2>
          <button className="ml-auto pc-btn-icon !h-7 !w-7" disabled={props.busy} onClick={props.onClose} title="关闭">
            <X size={14} />
          </button>
        </header>
        <div className="min-h-0 flex-1 overflow-auto p-4">
          <PreRequestOperationsEditor
            compact
            operations={props.operations}
            scripts={props.scripts}
            legacyScript={props.legacyScript}
            inheritedGroups={props.inheritedGroups}
            onChange={props.onChange}
            onOpenScriptLibrary={props.onOpenScriptLibrary}
            onClearLegacy={props.onClearLegacy}
          />
        </div>
        <footer className="flex h-13 shrink-0 items-center justify-end gap-2 border-t border-[#ded8ce] bg-[#f4f1e9] px-4 py-2">
          <button className="pc-btn-secondary !h-8" disabled={props.busy} onClick={props.onClose}>取消</button>
          <button className="pc-btn-primary !h-8" disabled={props.busy} onClick={props.onSave}>
            {props.busy ? "保存中..." : "保存"}
          </button>
        </footer>
      </section>
    </div>
  );
}

function OperationRow(props: {
  operation: PreRequestOperation;
  script?: ScriptLibraryItem;
  first: boolean;
  last: boolean;
  onChange: (patch: Partial<PreRequestOperation>) => void;
  onMove: (direction: -1 | 1) => void;
  onDelete: () => void;
}) {
  const operation = props.operation;
  return (
    <div className={`rounded-[7px] border bg-white ${operation.enabled ? "border-[#dce1e9]" : "border-[#e5e7eb] opacity-65"}`}>
      <div className="flex min-h-10 items-center gap-2 border-b border-[#edf0f4] px-3 py-2">
        <button
          className={`relative h-5 w-9 shrink-0 rounded-full transition-colors ${operation.enabled ? "bg-[#0f766e]" : "bg-[#c8ced8]"}`}
          onClick={() => props.onChange({ enabled: !operation.enabled })}
          title={operation.enabled ? "停用" : "启用"}
          aria-label={operation.enabled ? "停用操作" : "启用操作"}
        >
          <span className={`absolute top-0.5 h-4 w-4 rounded-full bg-white shadow transition-all ${operation.enabled ? "left-[18px]" : "left-0.5"}`} />
        </button>
        <span className="min-w-0 flex-1 truncate text-[11px] font-semibold text-[#344054]">
          {operationLabel(operation, props.script ? [props.script] : [])}
        </span>
        <button className="pc-btn-icon !h-7 !w-7" disabled={props.first} onClick={() => props.onMove(-1)} title="上移"><ArrowUp size={13} /></button>
        <button className="pc-btn-icon !h-7 !w-7" disabled={props.last} onClick={() => props.onMove(1)} title="下移"><ArrowDown size={13} /></button>
        <button className="pc-btn-icon !h-7 !w-7 hover:!border-rose-200 hover:!text-rose-500" onClick={props.onDelete} title="删除"><Trash2 size={13} /></button>
      </div>
      <div className="grid min-w-0 gap-2 px-3 py-3">
        {operation.kind === "script_ref" ? (
          <div className="flex min-w-0 items-center gap-2 text-[11px]">
            <Code2 size={14} className="shrink-0 text-[#0f766e]" />
            <span className="truncate font-medium text-[#344054]">{props.script?.name ?? "引用脚本已不存在"}</span>
            <span className={`ml-auto shrink-0 ${props.script?.enabled ? "text-[#0f766e]" : "text-amber-700"}`}>
              {props.script ? (props.script.enabled ? "动态引用" : "脚本已停用") : "引用失效"}
            </span>
          </div>
        ) : null}
        {operation.kind === "set_variable" ? (
          <div className="grid grid-cols-[minmax(120px,0.7fr)_minmax(160px,1.3fr)] gap-2">
            <input className="pc-input !h-8 !text-[11px]" placeholder="变量名" value={operation.name} onChange={(event) => props.onChange({ name: event.target.value })} />
            <input className="pc-input !h-8 !text-[11px]" placeholder="变量值" value={operation.value} onChange={(event) => props.onChange({ value: event.target.value })} />
          </div>
        ) : null}
        {operation.kind === "assertion" ? (
          <div className="grid grid-cols-[170px_minmax(160px,1fr)] gap-2">
            <select className="pc-input !h-8 !text-[11px]" value={operation.name || "variable_exists"} onChange={(event) => props.onChange({ name: event.target.value })}>
              <option value="variable_exists">变量已设置</option>
              <option value="url_contains">URL 包含内容</option>
            </select>
            <input className="pc-input !h-8 !text-[11px]" placeholder={operation.name === "url_contains" ? "URL 中应包含的内容" : "变量名"} value={operation.value} onChange={(event) => props.onChange({ value: event.target.value })} />
          </div>
        ) : null}
        {operation.kind === "sub_request" ? (
          <div className="grid grid-cols-[100px_minmax(180px,1fr)] gap-2">
            <select className="pc-input !h-8 !text-[11px] font-semibold" style={{ color: METHOD_COLORS[operation.method] }} value={operation.method || "GET"} onChange={(event) => props.onChange({ method: event.target.value })}>
              {HTTP_METHODS.map((method) => <option key={method} value={method}>{method}</option>)}
            </select>
            <input className="pc-input !h-8 !text-[11px] font-mono" placeholder="https://example.com/api" value={operation.url} onChange={(event) => props.onChange({ url: event.target.value })} />
          </div>
        ) : null}
      </div>
    </div>
  );
}

function ReadonlyRow(props: { label: string; detail: string }) {
  return (
    <div className="flex items-center gap-2 border-b border-[#e8ebf0] px-3 py-2 last:border-b-0">
      <span className="h-1.5 w-1.5 rounded-full bg-[#98a2b3]" />
      <span className="min-w-0 flex-1 truncate text-[10px] text-[#475467]">{props.label}</span>
      <span className="shrink-0 text-[10px] text-[#98a2b3]">{props.detail}</span>
    </div>
  );
}

function operationLabel(operation: PreRequestOperation, scripts: ScriptLibraryItem[]): string {
  if (operation.kind === "script_ref") {
    return scripts.find((script) => script.id === operation.script_id)?.name ?? "脚本引用";
  }
  if (operation.kind === "set_variable") return operation.name ? `设置变量 · ${operation.name}` : "设置变量";
  if (operation.kind === "assertion") return operation.name === "url_contains" ? "断言 · URL 包含内容" : "断言 · 变量已设置";
  return `发送子请求 · ${operation.method || "GET"}`;
}

function operationDetail(operation: PreRequestOperation): string {
  if (operation.kind === "set_variable" || operation.kind === "assertion") return operation.value || "待配置";
  if (operation.kind === "sub_request") return operation.url || "待配置";
  return "动态引用";
}

function createId(): string {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) return crypto.randomUUID();
  return `operation-${Date.now()}-${Math.random().toString(16).slice(2)}`;
}
