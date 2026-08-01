import { useEffect, useMemo, useState } from "react";
import { Cookie, Plus, Save, Search, Trash2 } from "lucide-react";
import type { StoredCookie } from "../../workspaceTypes";

export function CookieJarPanel(props: {
  cookies: StoredCookie[];
  onSave: (cookie: StoredCookie) => void;
  onDelete: (id: string) => void;
  onClear: () => void;
}) {
  const [query, setQuery] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [draft, setDraft] = useState<StoredCookie | null>(null);

  const filtered = useMemo(() => {
    const normalized = query.trim().toLowerCase();
    if (!normalized) return props.cookies;
    return props.cookies.filter((cookie) =>
      `${cookie.name} ${cookie.domain} ${cookie.path}`.toLowerCase().includes(normalized),
    );
  }, [props.cookies, query]);

  useEffect(() => {
    if (!selectedId) return;
    const current = props.cookies.find((cookie) => cookie.id === selectedId);
    if (current) setDraft(current);
    else if (draft?.id !== selectedId) {
      setSelectedId(null);
      setDraft(null);
    }
  }, [props.cookies, selectedId, draft?.id]);

  const patch = (next: Partial<StoredCookie>) => {
    setDraft((current) => (current ? { ...current, ...next } : current));
  };

  const createCookie = () => {
    const cookie: StoredCookie = {
      id: newId(),
      name: "",
      value: "",
      domain: "localhost",
      path: "/",
      expires: null,
      http_only: false,
      secure: false,
      host_only: true,
      enabled: true,
    };
    setSelectedId(cookie.id);
    setDraft(cookie);
  };

  return (
    <div className="flex flex-col h-full min-h-0">
      <div className="px-2 py-2 border-b border-line-soft shrink-0 space-y-1.5">
        <div className="relative">
          <Search
            size={12}
            className="absolute left-2 top-1/2 -translate-y-1/2 text-ink-faint pointer-events-none"
          />
          <input
            className="pc-input !h-7 !pl-7 !text-[11px]"
            placeholder="搜索 Cookie"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        </div>
        <div className="flex gap-1.5">
          <button className="pc-btn-secondary !h-7 flex-1 !text-[11px]" onClick={createCookie}>
            <Plus size={12} /> 新建
          </button>
          <button
            className="pc-btn-icon !w-7 !h-7 hover:!text-rose-300"
            title="清空 Cookie Jar"
            disabled={props.cookies.length === 0}
            onClick={() => {
              setSelectedId(null);
              setDraft(null);
              props.onClear();
            }}
          >
            <Trash2 size={12} />
          </button>
        </div>
      </div>

      <div className="max-h-[40%] min-h-[90px] overflow-auto border-b border-line-soft shrink-0 py-1">
        {filtered.length === 0 ? (
          <div className="pc-empty !min-h-[80px] text-[11px]">
            {query ? "没有匹配的 Cookie" : "Cookie Jar 为空"}
          </div>
        ) : null}
        {filtered.map((cookie) => (
          <button
            key={cookie.id}
            className={`w-full grid grid-cols-[auto_minmax(0,1fr)] gap-1.5 px-2.5 py-1.5 text-left border-b border-line-soft/60 ${
              selectedId === cookie.id
                ? "bg-[rgba(78,161,211,0.18)]"
                : "hover:bg-white/[0.04]"
            }`}
            onClick={() => {
              setSelectedId(cookie.id);
              setDraft(cookie);
            }}
          >
            <input
              type="checkbox"
              checked={cookie.enabled}
              title="启用"
              onClick={(event) => event.stopPropagation()}
              onChange={(event) => props.onSave({ ...cookie, enabled: event.target.checked })}
            />
            <span className="min-w-0">
              <span className="flex items-center gap-1 min-w-0">
                <Cookie size={10} className="text-ink-faint shrink-0" />
                <span className="text-[11px] font-mono truncate">{cookie.name}</span>
              </span>
              <span className="block text-[9px] text-ink-faint font-mono truncate mt-0.5">
                {cookie.domain}{cookie.path}
              </span>
            </span>
          </button>
        ))}
      </div>

      <div className="flex-1 min-h-0 overflow-auto">
        {draft ? (
          <div className="p-2 space-y-1.5">
            <CookieField label="名称">
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                value={draft.name}
                onChange={(event) => patch({ name: event.target.value })}
              />
            </CookieField>
            <CookieField label="值">
              <textarea
                className="pc-input !h-[52px] !text-[11px] font-mono resize-none py-1.5"
                value={draft.value}
                onChange={(event) => patch({ value: event.target.value })}
              />
            </CookieField>
            <div className="grid grid-cols-[1fr_72px] gap-1.5">
              <CookieField label="Domain">
                <input
                  className="pc-input !h-7 !text-[11px] font-mono"
                  value={draft.domain}
                  onChange={(event) => patch({ domain: event.target.value })}
                />
              </CookieField>
              <CookieField label="Path">
                <input
                  className="pc-input !h-7 !text-[11px] font-mono"
                  value={draft.path}
                  onChange={(event) => patch({ path: event.target.value })}
                />
              </CookieField>
            </div>
            <CookieField label="Expires / Max-Age">
              <input
                className="pc-input !h-7 !text-[11px] font-mono"
                placeholder="Wed, 21 Oct 2026 07:28:00 GMT"
                value={draft.expires ?? ""}
                onChange={(event) => patch({ expires: event.target.value || null })}
              />
            </CookieField>
            <div className="flex flex-wrap gap-x-3 gap-y-1 py-1 text-[10px] text-ink-secondary">
              <Flag label="启用" checked={draft.enabled} onChange={(enabled) => patch({ enabled })} />
              <Flag label="Secure" checked={draft.secure} onChange={(secure) => patch({ secure })} />
              <Flag
                label="HttpOnly"
                checked={draft.http_only}
                onChange={(http_only) => patch({ http_only })}
              />
              <Flag
                label="Host only"
                checked={draft.host_only}
                onChange={(host_only) => patch({ host_only })}
              />
            </div>
            <div className="flex gap-1.5 pt-1">
              <button
                className="pc-btn-primary !h-7 flex-1 !text-[11px]"
                disabled={!draft.name.trim() || !draft.domain.trim()}
                onClick={() => props.onSave(draft)}
              >
                <Save size={12} /> 保存
              </button>
              <button
                className="pc-btn-icon !w-7 !h-7 hover:!text-rose-300"
                title="删除 Cookie"
                onClick={() => {
                  setSelectedId(null);
                  setDraft(null);
                  props.onDelete(draft.id);
                }}
              >
                <Trash2 size={12} />
              </button>
            </div>
          </div>
        ) : (
          <div className="pc-empty !min-h-[100px] text-[11px]">选择一个 Cookie</div>
        )}
      </div>
    </div>
  );
}

function CookieField(props: { label: string; children: React.ReactNode }) {
  return (
    <label className="block">
      <span className="text-[9px] text-ink-faint">{props.label}</span>
      <span className="block mt-0.5">{props.children}</span>
    </label>
  );
}

function Flag(props: { label: string; checked: boolean; onChange: (checked: boolean) => void }) {
  return (
    <label className="flex items-center gap-1.5">
      <input
        type="checkbox"
        checked={props.checked}
        onChange={(event) => props.onChange(event.target.checked)}
      />
      {props.label}
    </label>
  );
}

function newId() {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) return crypto.randomUUID();
  return `cookie-${Date.now()}-${Math.random().toString(16).slice(2)}`;
}
