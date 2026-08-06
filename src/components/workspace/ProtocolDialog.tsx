import { useMemo, useRef, useState } from "react";
import { FileCode2, FolderInput, Play, RadioTower, RefreshCw, X } from "lucide-react";
import * as api from "../../lib/tauri";
import type { GrpcSchema, ProtocolResult } from "../../workspaceTypes";

type ProtocolTab = "websocket" | "sse" | "grpc" | "mqtt";

const inputClass =
  "h-8 w-full border border-line-soft bg-surface-0 px-2 text-[11px] text-ink-primary outline-none focus:border-accent";
const textareaClass =
  "w-full resize-none border border-line-soft bg-surface-0 px-2 py-1.5 font-mono text-[11px] text-ink-primary outline-none focus:border-accent";

function parseHeaders(value: string): Record<string, string> {
  if (!value.trim()) return {};
  const parsed = JSON.parse(value) as unknown;
  if (!parsed || Array.isArray(parsed) || typeof parsed !== "object") {
    throw new Error("Headers 必须是 JSON 对象");
  }
  return Object.fromEntries(Object.entries(parsed as Record<string, unknown>).map(([name, item]) => {
    if (!name.trim()) throw new Error("Header 名称不能为空");
    if (item === null || typeof item === "object") {
      throw new Error(`Header ${name} 的值必须是字符串、数字或布尔值`);
    }
    return [name, String(item)];
  }));
}

export function ProtocolDialog(props: { onClose: () => void; onToast: (message: string) => void; onWorkspaceChanged?: (apiId?: string) => void }) {
  const [tab, setTab] = useState<ProtocolTab>("websocket");
  const [loading, setLoading] = useState(false);
  const [result, setResult] = useState<ProtocolResult | null>(null);
  const [schema, setSchema] = useState<GrpcSchema | null>(null);
  const [headers, setHeaders] = useState("{}");
  const [webSocketUrl, setWebSocketUrl] = useState("ws://127.0.0.1:8080/ws");
  const [sseUrl, setSseUrl] = useState("http://127.0.0.1:8080/events");
  const [messages, setMessages] = useState("");
  const [socketIo, setSocketIo] = useState(false);
  const [grpcEndpoint, setGrpcEndpoint] = useState("http://127.0.0.1:50051");
  const [grpcMethod, setGrpcMethod] = useState("");
  const [grpcBody, setGrpcBody] = useState("");
  const [mqttHost, setMqttHost] = useState("127.0.0.1");
  const [mqttPort, setMqttPort] = useState(1883);
  const [mqttTopic, setMqttTopic] = useState("pulsecap/demo");
  const [mqttPayload, setMqttPayload] = useState("");
  const [mqttClientId, setMqttClientId] = useState("");
  const [mqttUsername, setMqttUsername] = useState("");
  const [mqttPassword, setMqttPassword] = useState("");
  const [mqttTls, setMqttTls] = useState(false);
  const [mqttQos, setMqttQos] = useState(0);
  const [mqttSubscribe, setMqttSubscribe] = useState(true);
  const protoInput = useRef<HTMLInputElement>(null);

  const execute = async () => {
    try {
      validateProtocolInput({
        tab,
        webSocketUrl,
        sseUrl,
        grpcEndpoint,
        grpcMethod,
        grpcBody,
        hasGrpcSchema: Boolean(schema?.descriptor_b64),
        mqttHost,
        mqttPort,
        mqttTopic,
      });
      const commonHeaders = parseHeaders(headers);
      setLoading(true);
      setResult(null);
      const next =
        tab === "websocket"
          ? await api.wsProtocolWebSocket({
              url: webSocketUrl.trim(),
              headers: commonHeaders,
              messages: messages.split("\n").filter(Boolean),
              socket_io: socketIo,
              max_messages: 100,
              timeout_ms: 10_000,
            })
          : tab === "sse"
            ? await api.wsProtocolSse({
                url: sseUrl.trim(),
                headers: commonHeaders,
                max_events: 100,
                timeout_ms: 10_000,
              })
            : tab === "grpc"
              ? await api.wsProtocolGrpc({
                  endpoint: grpcEndpoint.trim(),
                  method: grpcMethod.trim(),
                  request_json: grpcBody,
                  descriptor_b64: schema?.descriptor_b64 ?? "",
                  metadata: commonHeaders,
                  timeout_ms: 10_000,
                })
              : await api.wsProtocolMqtt({
                  host: mqttHost.trim(),
                  port: mqttPort,
                  client_id: mqttClientId,
                  username: mqttUsername,
                  password: mqttPassword,
                  tls: mqttTls,
                  topic: mqttTopic.trim(),
                  payload: mqttPayload,
                  qos: mqttQos,
                  subscribe: mqttSubscribe,
                  timeout_ms: 10_000,
                });
      setResult(next);
    } catch (error) {
      props.onToast(String(error));
    } finally {
      setLoading(false);
    }
  };

  const importProto = async (files: FileList | null) => {
    if (!files?.length) return;
    setLoading(true);
    try {
      const sources = await Promise.all(
        Array.from(files).map(async (file) => ({ name: file.webkitRelativePath || file.name, content: await file.text() })),
      );
      const next = await api.wsGrpcImportProto(sources);
      setSchema(next);
      const first = next.services.flatMap((service) => service.methods)[0];
      if (first) setGrpcMethod(first.path);
      props.onToast(`已导入 ${next.services.length} 个 gRPC 服务`);
    } catch (error) {
      props.onToast(String(error));
    } finally {
      setLoading(false);
      if (protoInput.current) protoInput.current.value = "";
    }
  };

  const reflect = async () => {
    try {
      validateUrl(grpcEndpoint, ["http:", "https:"], "gRPC Endpoint");
      setLoading(true);
      const next = await api.wsGrpcReflect(grpcEndpoint.trim());
      setSchema(next);
      props.onToast(`反射发现 ${next.services.length} 个 gRPC 服务`);
    } catch (error) {
      props.onToast(String(error));
    } finally {
      setLoading(false);
    }
  };

  const importToWorkspace = async () => {
    if (!schema) {
      props.onToast("请先导入 proto 或执行服务反射");
      return;
    }
    try {
      setLoading(true);
      const imported = await api.wsImportGrpcSchema(schema, grpcEndpoint.trim());
      props.onWorkspaceChanged?.(imported.api_ids[0]);
      props.onToast(`已将 ${imported.api_ids.length} 个 Protobuf RPC 方法写入工作区`);
    } catch (error) {
      props.onToast(String(error));
    } finally {
      setLoading(false);
    }
  };

  const title = useMemo(
    () => ({ websocket: "WebSocket", sse: "SSE", grpc: "gRPC", mqtt: "MQTT" })[tab],
    [tab],
  );
  const selectedGrpcMethod = useMemo(
    () => schema?.services.flatMap((service) => service.methods).find((method) => method.path === grpcMethod) ?? null,
    [grpcMethod, schema],
  );

  return (
    <div className="fixed inset-0 z-[120] flex items-center justify-center bg-black/55" onMouseDown={() => {
      if (!loading) props.onClose();
    }}>
      <div
        className="flex h-[min(720px,88vh)] w-[min(920px,92vw)] flex-col border border-line-strong bg-surface-1 shadow-2xl"
        onMouseDown={(event) => event.stopPropagation()}
      >
        <div className="flex h-10 shrink-0 items-center border-b border-line-soft px-3">
          <RadioTower size={15} className="mr-2 text-accent" />
          <span className="text-[12px] font-semibold">高级协议</span>
          <button className="ml-auto p-1 text-ink-faint hover:text-ink-primary disabled:opacity-50" disabled={loading} onClick={props.onClose} title="关闭">
            <X size={15} />
          </button>
        </div>

        <div className="flex h-9 shrink-0 items-end border-b border-line-soft px-3">
          {(["websocket", "sse", "grpc", "mqtt"] as ProtocolTab[]).map((item) => (
            <button
              key={item}
              className={`h-9 border-b-2 px-3 text-[11px] ${tab === item ? "border-accent text-ink-primary" : "border-transparent text-ink-faint hover:text-ink-secondary"}`}
              onClick={() => {
                setTab(item);
                setResult(null);
              }}
              disabled={loading}
            >
              {item === "websocket" ? "WebSocket" : item.toUpperCase()}
            </button>
          ))}
        </div>

        <div className="grid min-h-0 flex-1 grid-cols-[minmax(320px,0.9fr)_minmax(360px,1.1fr)]">
          <div className="min-h-0 overflow-y-auto border-r border-line-soft p-3">
            <div className="mb-3 text-[10px] font-semibold uppercase text-ink-faint">{title} 请求</div>
            {(tab === "websocket" || tab === "sse") && (
              <>
                <Field label="URL">
                  <input
                    className={inputClass}
                    disabled={loading}
                    value={tab === "websocket" ? webSocketUrl : sseUrl}
                    onChange={(event) => {
                      if (tab === "websocket") setWebSocketUrl(event.target.value);
                      else setSseUrl(event.target.value);
                    }}
                  />
                </Field>
                <Field label="Headers JSON">
                  <textarea className={`${textareaClass} h-20`} disabled={loading} value={headers} onChange={(event) => setHeaders(event.target.value)} />
                </Field>
              </>
            )}
            {tab === "websocket" && (
              <>
                <Field label="发送消息（每行一条）">
                  <textarea className={`${textareaClass} h-36`} disabled={loading} value={messages} onChange={(event) => setMessages(event.target.value)} />
                </Field>
                <Check label="Socket.IO framing" checked={socketIo} disabled={loading} onChange={setSocketIo} />
              </>
            )}
            {tab === "grpc" && (
              <>
                <Field label="Endpoint">
                  <input className={inputClass} disabled={loading} value={grpcEndpoint} onChange={(event) => setGrpcEndpoint(event.target.value)} />
                </Field>
                <div className="mb-3 flex gap-2">
                  <input ref={protoInput} type="file" accept=".proto" multiple className="hidden" onChange={(event) => void importProto(event.target.files)} />
                  <ToolButton disabled={loading} icon={<FileCode2 size={13} />} label="导入 proto" onClick={() => protoInput.current?.click()} />
                  <ToolButton disabled={loading} icon={<RefreshCw size={13} />} label="服务反射" onClick={() => void reflect()} />
                  <ToolButton disabled={loading || !schema} icon={<FolderInput size={13} />} label="导入工作区" onClick={() => void importToWorkspace()} />
                </div>
                {schema ? (
                  <div className="mb-3 max-h-36 overflow-y-auto border border-line-soft bg-surface-0 p-1.5">
                    {schema.services.map((service) => (
                      <div key={service.name} className="mb-1 text-[10px]">
                        <div className="text-ink-secondary">{service.name}</div>
                        {service.methods.map((method) => (
                          <button key={method.path} className="block w-full truncate px-2 py-0.5 text-left font-mono text-accent hover:bg-white/[0.04]" onClick={() => {
                            setGrpcMethod(method.path);
                            if (!grpcBody.trim()) setGrpcBody(method.client_streaming ? "[\n  {}\n]" : "{}");
                          }}>
                            {method.path}{method.client_streaming || method.server_streaming ? " · stream" : ""}
                          </button>
                        ))}
                      </div>
                    ))}
                  </div>
                ) : null}
                <Field label="Method path">
                  <input className={inputClass} disabled={loading} placeholder="/package.Service/Method" value={grpcMethod} onChange={(event) => setGrpcMethod(event.target.value)} />
                </Field>
                <Field label={selectedGrpcMethod?.client_streaming ? "Request JSON Array" : "Request JSON"}>
                  <textarea className={`${textareaClass} h-28`} disabled={loading} value={grpcBody} onChange={(event) => setGrpcBody(event.target.value)} placeholder={selectedGrpcMethod?.client_streaming ? "[{}]" : "{}"} />
                </Field>
                <Field label="Metadata JSON">
                  <textarea className={`${textareaClass} h-16`} disabled={loading} value={headers} onChange={(event) => setHeaders(event.target.value)} />
                </Field>
              </>
            )}
            {tab === "mqtt" && (
              <>
                <div className="grid grid-cols-[1fr_90px] gap-2">
                  <Field label="Broker">
                    <input className={inputClass} disabled={loading} value={mqttHost} onChange={(event) => setMqttHost(event.target.value)} />
                  </Field>
                  <Field label="Port">
                    <input className={inputClass} disabled={loading} type="number" min={1} max={65535} value={mqttPort} onChange={(event) => setMqttPort(Number(event.target.value))} />
                  </Field>
                </div>
                <Field label="Topic">
                  <input className={inputClass} disabled={loading} value={mqttTopic} onChange={(event) => setMqttTopic(event.target.value)} />
                </Field>
                <Field label="Client ID（留空自动生成）">
                  <input className={inputClass} disabled={loading} value={mqttClientId} onChange={(event) => setMqttClientId(event.target.value)} />
                </Field>
                <div className="grid grid-cols-2 gap-2">
                  <Field label="Username">
                    <input className={inputClass} disabled={loading} value={mqttUsername} onChange={(event) => setMqttUsername(event.target.value)} />
                  </Field>
                  <Field label="Password">
                    <input className={inputClass} disabled={loading} type="password" value={mqttPassword} onChange={(event) => setMqttPassword(event.target.value)} />
                  </Field>
                </div>
                <Field label="QoS">
                  <select className={inputClass} disabled={loading} value={mqttQos} onChange={(event) => setMqttQos(Number(event.target.value))}>
                    <option value={0}>0 · At most once</option>
                    <option value={1}>1 · At least once</option>
                    <option value={2}>2 · Exactly once</option>
                  </select>
                </Field>
                <Field label="Payload">
                  <textarea className={`${textareaClass} h-32`} disabled={loading} value={mqttPayload} onChange={(event) => setMqttPayload(event.target.value)} />
                </Field>
                <div className="space-y-2">
                  <Check label="TLS" checked={mqttTls} disabled={loading} onChange={setMqttTls} />
                  <Check label="订阅并接收消息" checked={mqttSubscribe} disabled={loading} onChange={setMqttSubscribe} />
                </div>
              </>
            )}
            <button
              className="mt-4 flex h-8 w-full items-center justify-center gap-1.5 bg-accent px-3 text-[11px] font-semibold text-white hover:brightness-110 disabled:opacity-50"
              disabled={loading}
              onClick={() => void execute()}
            >
              {loading ? <RefreshCw size={13} className="animate-spin" /> : <Play size={13} />}
              {loading ? "执行中" : "连接并执行"}
            </button>
          </div>

          <div className="flex min-h-0 flex-col">
            <div className="flex h-9 shrink-0 items-center border-b border-line-soft px-3 text-[10px] text-ink-faint">
              消息日志
              {result ? <span className="ml-auto">{result.messages.length} 条 · {result.elapsed_ms} ms</span> : null}
            </div>
            <div className="min-h-0 flex-1 overflow-auto p-2 font-mono text-[10px]">
              {!result ? (
                <div className="pc-empty h-full">暂无协议消息</div>
              ) : (
                <>
                  {Object.keys(result.metadata).length > 0 ? (
                    <pre className="border-b border-line-soft px-2 py-1.5 whitespace-pre-wrap break-all text-ink-faint">{JSON.stringify(result.metadata, null, 2)}</pre>
                  ) : null}
                  {result.messages.map((message, index) => (
                    <div key={`${message.timestamp_ms}-${index}`} className="grid grid-cols-[44px_90px_1fr] gap-2 border-b border-line-soft px-1.5 py-1.5">
                      <span className={message.direction === "in" ? "text-green-400" : message.direction === "out" ? "text-accent" : "text-ink-faint"}>
                        {message.direction.toUpperCase()}
                      </span>
                      <span className="truncate text-ink-faint">{message.kind}</span>
                      <pre className="whitespace-pre-wrap break-all text-ink-secondary">{message.data}</pre>
                    </div>
                  ))}
                </>
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

function Field(props: { label: string; children: React.ReactNode }) {
  return (
    <label className="mb-3 block">
      <span className="mb-1 block text-[10px] text-ink-faint">{props.label}</span>
      {props.children}
    </label>
  );
}

function Check(props: { label: string; checked: boolean; disabled?: boolean; onChange: (checked: boolean) => void }) {
  return (
    <label className="flex items-center gap-2 text-[10px] text-ink-secondary">
      <input type="checkbox" checked={props.checked} disabled={props.disabled} onChange={(event) => props.onChange(event.target.checked)} />
      {props.label}
    </label>
  );
}

function ToolButton(props: { icon: React.ReactNode; label: string; disabled?: boolean; onClick: () => void }) {
  return (
    <button className="flex h-7 items-center gap-1.5 border border-line-soft bg-surface-0 px-2 text-[10px] text-ink-secondary hover:text-ink-primary disabled:opacity-50" disabled={props.disabled} onClick={props.onClick}>
      {props.icon}
      {props.label}
    </button>
  );
}

function validateProtocolInput(input: {
  tab: ProtocolTab;
  webSocketUrl: string;
  sseUrl: string;
  grpcEndpoint: string;
  grpcMethod: string;
  grpcBody: string;
  hasGrpcSchema: boolean;
  mqttHost: string;
  mqttPort: number;
  mqttTopic: string;
}) {
  if (input.tab === "websocket") {
    validateUrl(input.webSocketUrl, ["ws:", "wss:"], "WebSocket URL");
    return;
  }
  if (input.tab === "sse") {
    validateUrl(input.sseUrl, ["http:", "https:"], "SSE URL");
    return;
  }
  if (input.tab === "grpc") {
    validateUrl(input.grpcEndpoint, ["http:", "https:"], "gRPC Endpoint");
    if (!input.hasGrpcSchema) throw new Error("请先导入 proto 或执行服务反射");
    if (!input.grpcMethod.trim()) throw new Error("请选择或输入 gRPC Method path");
    if (input.grpcBody.trim()) {
      try {
        JSON.parse(input.grpcBody);
      } catch {
        throw new Error("gRPC Request 必须是有效 JSON");
      }
    }
    return;
  }
  if (!input.mqttHost.trim()) throw new Error("MQTT Broker 不能为空");
  if (!Number.isInteger(input.mqttPort) || input.mqttPort < 1 || input.mqttPort > 65535) {
    throw new Error("MQTT 端口必须在 1 到 65535 之间");
  }
  if (!input.mqttTopic.trim()) throw new Error("MQTT Topic 不能为空");
}

function validateUrl(value: string, protocols: string[], label: string) {
  const raw = value.trim();
  if (!raw) throw new Error(`${label} 不能为空`);
  let parsed: URL;
  try {
    parsed = new URL(raw);
  } catch {
    throw new Error(`${label} 格式无效`);
  }
  if (!protocols.includes(parsed.protocol)) {
    throw new Error(`${label} 仅支持 ${protocols.map((item) => item.slice(0, -1)).join(" / ")} 协议`);
  }
}
