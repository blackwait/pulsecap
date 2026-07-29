import type { ReactNode } from "react";
import { useMemo, useState } from "react";
import { Plus, Save, Trash2 } from "lucide-react";
import type { HostRule, RewriteAction, RewriteRule, RuleSet } from "../types";

function uid() {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) return crypto.randomUUID();
  return `id-${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

export function RulesPage(props: {
  rules: RuleSet;
  onChange: (r: RuleSet) => void;
  onSave: () => void;
}) {
  const [tab, setTab] = useState<"hosts" | "rewrite">("hosts");
  const hosts = props.rules.hosts;
  const rewrites = props.rules.rewrites;

  const enabledHosts = useMemo(() => hosts.filter((h) => h.enabled).length, [hosts]);
  const enabledRewrites = useMemo(() => rewrites.filter((r) => r.enabled).length, [rewrites]);

  const updateHost = (id: string, patch: Partial<HostRule>) => {
    props.onChange({
      ...props.rules,
      hosts: hosts.map((h) => (h.id === id ? { ...h, ...patch } : h)),
    });
  };

  const updateRewrite = (id: string, patch: Partial<RewriteRule>) => {
    props.onChange({
      ...props.rules,
      rewrites: rewrites.map((r) => (r.id === id ? { ...r, ...patch } : r)),
    });
  };

  return (
    <div className="flex-1 min-h-0 overflow-auto p-5 space-y-4">
      <div className="flex items-center gap-3">
        <div>
          <h2 className="pc-section-title">规则 · Hosts / Rewrite</h2>
          <p className="pc-muted">
            已启用 Hosts {enabledHosts} · Rewrite {enabledRewrites}
          </p>
        </div>
        <button
          onClick={props.onSave}
          className="pc-btn-primary ml-auto h-8 px-3"
        >
          <Save size={14} /> 保存规则
        </button>
      </div>

      <div className="flex gap-2">
        <TabBtn active={tab === "hosts"} onClick={() => setTab("hosts")} label="Hosts" />
        <TabBtn active={tab === "rewrite"} onClick={() => setTab("rewrite")} label="Rewrite" />
      </div>

      {tab === "hosts" && (
        <div className="space-y-3">
          <button
            className="inline-flex items-center gap-1.5 text-sm px-3 py-1.5 rounded pc-btn-secondary !h-8"
            onClick={() =>
              props.onChange({
                ...props.rules,
                hosts: [
                  ...hosts,
                  { id: uid(), enabled: true, host: "api.example.com", target: "127.0.0.1", comment: "" },
                ],
              })
            }
          >
            <Plus size={14} /> 添加 Host
          </button>

          {hosts.length === 0 && <Empty text="暂无 Hosts 规则。可用于把域名解析到指定 IP/主机。" />}

          {hosts.map((h) => (
            <div key={h.id} className="pc-card p-3 grid grid-cols-[auto_1fr_1fr_1fr_auto] gap-2 items-center">
              <input type="checkbox" checked={h.enabled} onChange={(e) => updateHost(h.id, { enabled: e.target.checked })} />
              <input
                className="rounded bg-surface-0 border border-line-soft px-2 py-1.5 text-sm font-mono"
                value={h.host}
                placeholder="host"
                onChange={(e) => updateHost(h.id, { host: e.target.value })}
              />
              <input
                className="rounded bg-surface-0 border border-line-soft px-2 py-1.5 text-sm font-mono"
                value={h.target}
                placeholder="target ip/host"
                onChange={(e) => updateHost(h.id, { target: e.target.value })}
              />
              <input
                className="rounded bg-surface-0 border border-line-soft px-2 py-1.5 text-sm"
                value={h.comment}
                placeholder="备注"
                onChange={(e) => updateHost(h.id, { comment: e.target.value })}
              />
              <button
                className="text-rose-300 hover:text-rose-200 p-1"
                onClick={() => props.onChange({ ...props.rules, hosts: hosts.filter((x) => x.id !== h.id) })}
              >
                <Trash2 size={14} />
              </button>
            </div>
          ))}
        </div>
      )}

      {tab === "rewrite" && (
        <div className="space-y-3">
          <button
            className="inline-flex items-center gap-1.5 text-sm px-3 py-1.5 rounded pc-btn-secondary !h-8"
            onClick={() =>
              props.onChange({
                ...props.rules,
                rewrites: [
                  ...rewrites,
                  {
                    id: uid(),
                    enabled: true,
                    name: "新规则",
                    match_url: "/api/",
                    actions: [{ set_request_header: { name: "X-Debug", value: "1" } }],
                  },
                ],
              })
            }
          >
            <Plus size={14} /> 添加 Rewrite
          </button>

          {rewrites.length === 0 && (
            <Empty text="暂无 Rewrite。可改 URL、增删请求头、改响应头，或直接 Mock 响应。" />
          )}

          {rewrites.map((r) => (
            <div key={r.id} className="pc-card p-3 space-y-2">
              <div className="flex items-center gap-2">
                <input type="checkbox" checked={r.enabled} onChange={(e) => updateRewrite(r.id, { enabled: e.target.checked })} />
                <input
                  className="rounded bg-surface-0 border border-line-soft px-2 py-1.5 text-sm flex-1"
                  value={r.name}
                  onChange={(e) => updateRewrite(r.id, { name: e.target.value })}
                />
                <button
                  className="text-rose-300 hover:text-rose-200 p-1"
                  onClick={() =>
                    props.onChange({ ...props.rules, rewrites: rewrites.filter((x) => x.id !== r.id) })
                  }
                >
                  <Trash2 size={14} />
                </button>
              </div>
              <label className="block text-xs text-ink-muted">
                URL 包含匹配
                <input
                  className="mt-1 w-full rounded bg-surface-0 border border-line-soft px-2 py-1.5 text-sm font-mono"
                  value={r.match_url}
                  onChange={(e) => updateRewrite(r.id, { match_url: e.target.value })}
                  placeholder="例如 api.example.com 或 /v1/user"
                />
              </label>

              <div className="space-y-2">
                <div className="text-xs text-ink-muted">动作</div>
                {r.actions.map((a, idx) => (
                  <ActionEditor
                    key={idx}
                    action={a}
                    onChange={(next) => {
                      const actions = r.actions.slice();
                      actions[idx] = next;
                      updateRewrite(r.id, { actions });
                    }}
                    onRemove={() => {
                      const actions = r.actions.filter((_, i) => i !== idx);
                      updateRewrite(r.id, { actions });
                    }}
                  />
                ))}
                <div className="flex flex-wrap gap-2">
                  <MiniAdd
                    label="+ 改 URL"
                    onClick={() =>
                      updateRewrite(r.id, {
                        actions: [...r.actions, { replace_url: { value: "https://httpbin.org/get" } }],
                      })
                    }
                  />
                  <MiniAdd
                    label="+ 请求头"
                    onClick={() =>
                      updateRewrite(r.id, {
                        actions: [...r.actions, { set_request_header: { name: "X-Token", value: "demo" } }],
                      })
                    }
                  />
                  <MiniAdd
                    label="+ 删请求头"
                    onClick={() =>
                      updateRewrite(r.id, {
                        actions: [...r.actions, { remove_request_header: { name: "Cookie" } }],
                      })
                    }
                  />
                  <MiniAdd
                    label="+ 响应头"
                    onClick={() =>
                      updateRewrite(r.id, {
                        actions: [
                          ...r.actions,
                          { set_response_header: { name: "X-PulseCap", value: "1" } },
                        ],
                      })
                    }
                  />
                  <MiniAdd
                    label="+ Mock"
                    onClick={() =>
                      updateRewrite(r.id, {
                        actions: [
                          ...r.actions,
                          {
                            mock_response: {
                              status: 200,
                              content_type: "application/json",
                              body: '{"ok":true}',
                            },
                          },
                        ],
                      })
                    }
                  />
                </div>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

function ActionEditor(props: {
  action: RewriteAction;
  onChange: (a: RewriteAction) => void;
  onRemove: () => void;
}) {
  const a = props.action;
  if ("replace_url" in a) {
    return (
      <Row label="Replace URL" onRemove={props.onRemove}>
        <input
          className="w-full rounded bg-surface-0 border border-line-soft px-2 py-1 text-sm font-mono"
          value={a.replace_url.value}
          onChange={(e) => props.onChange({ replace_url: { value: e.target.value } })}
        />
      </Row>
    );
  }
  if ("set_request_header" in a) {
    return (
      <Row label="Set Req Header" onRemove={props.onRemove}>
        <div className="grid grid-cols-2 gap-2">
          <input
            className="rounded bg-surface-0 border border-line-soft px-2 py-1 text-sm font-mono"
            value={a.set_request_header.name}
            onChange={(e) =>
              props.onChange({
                set_request_header: { ...a.set_request_header, name: e.target.value },
              })
            }
          />
          <input
            className="rounded bg-surface-0 border border-line-soft px-2 py-1 text-sm font-mono"
            value={a.set_request_header.value}
            onChange={(e) =>
              props.onChange({
                set_request_header: { ...a.set_request_header, value: e.target.value },
              })
            }
          />
        </div>
      </Row>
    );
  }
  if ("remove_request_header" in a) {
    return (
      <Row label="Remove Req Header" onRemove={props.onRemove}>
        <input
          className="w-full rounded bg-surface-0 border border-line-soft px-2 py-1 text-sm font-mono"
          value={a.remove_request_header.name}
          onChange={(e) => props.onChange({ remove_request_header: { name: e.target.value } })}
        />
      </Row>
    );
  }
  if ("set_response_header" in a) {
    return (
      <Row label="Set Res Header" onRemove={props.onRemove}>
        <div className="grid grid-cols-2 gap-2">
          <input
            className="rounded bg-surface-0 border border-line-soft px-2 py-1 text-sm font-mono"
            value={a.set_response_header.name}
            onChange={(e) =>
              props.onChange({
                set_response_header: { ...a.set_response_header, name: e.target.value },
              })
            }
          />
          <input
            className="rounded bg-surface-0 border border-line-soft px-2 py-1 text-sm font-mono"
            value={a.set_response_header.value}
            onChange={(e) =>
              props.onChange({
                set_response_header: { ...a.set_response_header, value: e.target.value },
              })
            }
          />
        </div>
      </Row>
    );
  }
  return (
    <Row label="Mock Response" onRemove={props.onRemove}>
      <div className="grid grid-cols-[80px_1fr] gap-2 mb-2">
        <input
          type="number"
          className="rounded bg-surface-0 border border-line-soft px-2 py-1 text-sm font-mono"
          value={a.mock_response.status}
          onChange={(e) =>
            props.onChange({
              mock_response: { ...a.mock_response, status: Number(e.target.value) || 200 },
            })
          }
        />
        <input
          className="rounded bg-surface-0 border border-line-soft px-2 py-1 text-sm font-mono"
          value={a.mock_response.content_type}
          onChange={(e) =>
            props.onChange({
              mock_response: { ...a.mock_response, content_type: e.target.value },
            })
          }
        />
      </div>
      <textarea
        className="w-full min-h-[80px] rounded bg-surface-0 border border-line-soft px-2 py-1 text-sm font-mono"
        value={a.mock_response.body}
        onChange={(e) =>
          props.onChange({
            mock_response: { ...a.mock_response, body: e.target.value },
          })
        }
      />
    </Row>
  );
}

function Row(props: { label: string; children: ReactNode; onRemove: () => void }) {
  return (
    <div className="rounded border border-line-soft/80 bg-surface-0/60 p-2">
      <div className="flex items-center mb-1">
        <span className="text-[11px] text-ink-muted">{props.label}</span>
        <button onClick={props.onRemove} className="ml-auto text-xs text-rose-300">
          删除
        </button>
      </div>
      {props.children}
    </div>
  );
}

function MiniAdd(props: { label: string; onClick: () => void }) {
  return (
    <button onClick={props.onClick} className="text-xs px-2 py-1 rounded pc-btn-secondary !h-8">
      {props.label}
    </button>
  );
}

function TabBtn(props: { active: boolean; label: string; onClick: () => void }) {
  return (
    <button
      onClick={props.onClick}
      className={`px-3 py-1.5 rounded text-sm ${
        props.active ? "pc-tab-active bg-surface-3 text-ink-primary" : "bg-surface-3 text-ink-secondary"
      }`}
    >
      {props.label}
    </button>
  );
}

function Empty(props: { text: string }) {
  return <div className="text-sm text-ink-faint border border-dashed border-line rounded-lg p-6">{props.text}</div>;
}
