import { Braces, Check, CircleHelp, FileInput, Loader2, Play, RotateCcw, Save, Sparkles, Square, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { loadDubboPreferences, saveDubboPreferences, saveDubboPropertiesText } from "../../lib/dubboPreferences";
import { deepSeekGenerateJsonMock } from "../../lib/tauri";
import { defaultRequestOptions, type ApiItem, type ApiSchema, type FieldDoc, type RpcSpec } from "../../workspaceTypes";

const inputClass = "h-8 w-full border border-line-soft bg-surface-0 px-2 font-mono text-[11px] text-ink-primary outline-none placeholder:text-ink-faint focus:border-accent";
const areaClass = "w-full resize-none border border-line-soft bg-surface-0 px-2 py-1.5 font-mono text-[11px] text-ink-primary outline-none placeholder:text-ink-faint focus:border-accent";
const invalidClass = "!border-rose-300 !bg-rose-50/40 focus:!border-rose-400";

type ConnectionMode = "registry" | "direct";

type PropertyImport = {
  registry?: string;
  group?: string;
  timeoutMs?: number;
  importedLabels: string[];
  ignoredKeys: string[];
};

type ImportFeedback = {
  kind: "success" | "error";
  message: string;
  ignoredKeys: string[];
};

const DUBBO_PROPERTIES_EXAMPLE = `dubbo.registry.protocol=nacos
dubbo.registry.address=nacos://127.0.0.1:8848
dubbo.consumer.group=FAT
dubbo.consumer.timeout=2000`;

export function RpcRequestEditor(props: {
  draft: ApiItem;
  dirty: boolean;
  loading: boolean;
  onChange: (patch: Partial<ApiItem>) => void;
  onSend: () => void;
  onCancel: () => void;
  onSave: () => void;
  onSaveAs: () => void;
  onNotify?: (message: string) => void;
}) {
  const rpc: RpcSpec = props.draft.rpc ?? {
    protocol: "triple",
    serialization: "protobuf",
    endpoint: "https://127.0.0.1:50051",
    interface_name: "",
    method_name: "",
    parameter_types: [],
    group: null,
    version: null,
    application: "pulsecap-rpc-client",
    registry: null,
    metadata: {},
    descriptor_b64: null,
    streaming: false,
    request_json: "{}",
  };

  const [showImporter, setShowImporter] = useState(false);
  const [propertiesText, setPropertiesText] = useState(
    () => loadDubboPreferences().propertiesText,
  );
  const [importFeedback, setImportFeedback] = useState<ImportFeedback | null>(null);
  const [parameterTypesText, setParameterTypesText] = useState(
    () => rpc.parameter_types.join("\n"),
  );
  const [metadataText, setMetadataText] = useState(
    () => JSON.stringify(rpc.metadata ?? {}, null, 2),
  );
  const [metadataError, setMetadataError] = useState("");
  const [aiBusy, setAiBusy] = useState(false);
  const skipPreferenceSaveRef = useRef(false);

  const update = (patch: Partial<RpcSpec>) => props.onChange({ rpc: { ...rpc, ...patch } });
  const connectionMode: ConnectionMode =
    rpc.protocol === "dubbo2" && rpc.registry !== null && rpc.registry !== undefined
      ? "registry"
      : "direct";

  useEffect(() => {
    setParameterTypesText(rpc.parameter_types.join("\n"));
  }, [props.draft.id]);

  useEffect(() => {
    setMetadataText(JSON.stringify(rpc.metadata ?? {}, null, 2));
    setMetadataError("");
  }, [props.draft.id]);

  useEffect(() => {
    if (rpc.protocol !== "dubbo2") return;
    const preferences = loadDubboPreferences();
    setPropertiesText(preferences.propertiesText);

    const rpcPatch: Partial<RpcSpec> = {};
    const hasConnection = Boolean(rpc.registry?.trim() || rpc.endpoint.trim());
    if (!hasConnection) {
      if (preferences.connectionMode === "registry" && preferences.registry) {
        rpcPatch.registry = preferences.registry;
        rpcPatch.endpoint = "";
      } else if (preferences.endpoint) {
        rpcPatch.registry = null;
        rpcPatch.endpoint = preferences.endpoint;
      }
    }
    if (!rpc.group?.trim() && preferences.group) rpcPatch.group = preferences.group;
    if (!rpc.version?.trim() && preferences.version) rpcPatch.version = preferences.version;
    if (!rpc.application?.trim() && preferences.application) rpcPatch.application = preferences.application;

    const shouldApplyTimeout = !props.draft.options && preferences.timeoutMs;
    if (Object.keys(rpcPatch).length === 0 && !shouldApplyTimeout) return;
    skipPreferenceSaveRef.current = true;
    props.onChange({
      ...(Object.keys(rpcPatch).length > 0 ? { rpc: { ...rpc, ...rpcPatch } } : {}),
      ...(shouldApplyTimeout
        ? { options: { ...defaultRequestOptions, timeout_ms: preferences.timeoutMs } }
        : {}),
    });
    // Preferences are loaded once for each opened API / protocol switch into dubbo2.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [props.draft.id, rpc.protocol]);

  useEffect(() => {
    if (rpc.protocol !== "dubbo2") return;
    if (skipPreferenceSaveRef.current) {
      skipPreferenceSaveRef.current = false;
      return;
    }
    saveDubboPreferences(rpc, props.draft.options?.timeout_ms ?? 30_000, propertiesText);
  }, [
    props.draft.options?.timeout_ms,
    propertiesText,
    rpc.application,
    rpc.endpoint,
    rpc.group,
    rpc.protocol,
    rpc.registry,
    rpc.serialization,
    rpc.version,
  ]);

  const validationErrors = useMemo(
    () => validateRpc(rpc, connectionMode, metadataError),
    [connectionMode, metadataError, rpc],
  );
  const firstError = validationErrors[0] ?? "";
  const requestFields = (props.draft.schema?.request_fields ?? []).filter(
    (field) => field.sync_state !== "removed",
  );
  const argumentsExample = useMemo(
    () => buildRpcArgumentsExample(rpc, props.draft.schema),
    [props.draft.schema, rpc.parameter_types],
  );

  useEffect(() => {
    if (!isArgumentsPlaceholder(rpc.request_json) || rpc.request_json === argumentsExample) return;
    update({ request_json: argumentsExample });
    // Only replace scanner placeholders; user-entered argument values are preserved.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [props.draft.id, props.draft.schema?.request_example]);

  const setProtocol = (protocol: RpcSpec["protocol"]) => {
    update({
      protocol,
      serialization: protocol === "dubbo2" ? "hessian2" : "protobuf",
      ...(protocol === "dubbo2" ? {} : { registry: null }),
    });
  };

  const setConnectionMode = (mode: ConnectionMode) => {
    if (mode === "registry") {
      update({ endpoint: "", registry: rpc.registry ?? "" });
    } else {
      update({ registry: null });
    }
  };

  const importProperties = () => {
    const parsed = parseDubboProperties(propertiesText);
    if (parsed.importedLabels.length === 0) {
      setImportFeedback({
        kind: "error",
        message: "没有识别到 Registry、Group 或 Timeout 配置",
        ignoredKeys: parsed.ignoredKeys,
      });
      return;
    }

    const rpcPatch: Partial<RpcSpec> = {
      protocol: "dubbo2",
      serialization: "hessian2",
      application: rpc.application?.trim() || "pulsecap-rpc-client",
    };
    if (parsed.registry) {
      rpcPatch.registry = parsed.registry;
      rpcPatch.endpoint = "";
    }
    if (parsed.group) rpcPatch.group = parsed.group;

    props.onChange({
      rpc: { ...rpc, ...rpcPatch },
      ...(parsed.timeoutMs
        ? {
            options: {
              ...defaultRequestOptions,
              ...(props.draft.options ?? {}),
              timeout_ms: parsed.timeoutMs,
            },
          }
        : {}),
    });
    setImportFeedback({
      kind: "success",
      message: `已应用：${parsed.importedLabels.join("、")}`,
      ignoredKeys: parsed.ignoredKeys,
    });
    saveDubboPreferences(
      { ...rpc, ...rpcPatch },
      parsed.timeoutMs ?? props.draft.options?.timeout_ms ?? 30_000,
      propertiesText,
    );
  };

  return (
    <div className="flex h-full min-h-0 flex-col bg-white">
      <div className="flex shrink-0 items-center gap-2 border-b border-line-soft px-4 py-3">
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <span className="rounded-[4px] bg-orange-50 px-2 py-1 text-[10px] font-bold text-orange-700">
            {rpc.protocol === "dubbo2" ? "DUBBO2" : rpc.protocol.toUpperCase()}
          </span>
          <span className="truncate font-mono text-[12px] text-ink-secondary">
            {rpc.interface_name || "未配置服务接口"}
          </span>
          <span className="text-ink-faint">/</span>
          <span className="truncate font-mono text-[12px] text-ink-secondary">
            {rpc.method_name || "method"}
          </span>
        </div>
        {props.loading ? (
          <button className="pc-btn-danger" onClick={props.onCancel}>
            <Square size={13} />取消
          </button>
        ) : (
          <button
            className="pc-btn-run disabled:cursor-not-allowed disabled:opacity-45"
            onClick={props.onSend}
            disabled={validationErrors.length > 0}
            title={firstError || "调用 RPC 接口"}
          >
            <Play size={13} />调用
          </button>
        )}
        <button
          className="pc-btn"
          onClick={props.draft.id ? props.onSave : props.onSaveAs}
          disabled={!props.dirty}
        >
          <Save size={13} />保存
        </button>
      </div>

      {firstError ? (
        <div className="shrink-0 border-b border-rose-100 bg-rose-50 px-4 py-1.5 text-[10px] text-rose-700">
          {firstError}
          {validationErrors.length > 1 ? `，另有 ${validationErrors.length - 1} 项待完善` : ""}
        </div>
      ) : null}

      <div className="grid min-h-0 flex-1 grid-cols-[minmax(320px,0.95fr)_minmax(360px,1.05fr)]">
        <div className="min-h-0 overflow-y-auto border-r border-line-soft p-4">
          <div className="mb-3 flex h-7 items-center justify-between">
            <span className="text-[10px] font-semibold uppercase text-ink-faint">RPC Connection</span>
            {rpc.protocol === "dubbo2" ? (
              <button
                type="button"
                className={`inline-flex h-7 items-center gap-1 border px-2 text-[10px] font-semibold ${
                  showImporter
                    ? "border-orange-300 bg-orange-50 text-orange-700"
                    : "border-line-soft bg-white text-ink-secondary hover:border-orange-200 hover:text-orange-700"
                }`}
                onClick={() => {
                  setShowImporter((value) => {
                    const next = !value;
                    if (next) setPropertiesText(loadDubboPreferences().propertiesText);
                    return next;
                  });
                  setImportFeedback(null);
                }}
                title="粘贴 Spring/Dubbo properties 并自动填写连接配置"
              >
                <FileInput size={13} />导入 properties
              </button>
            ) : null}
          </div>

          {showImporter && rpc.protocol === "dubbo2" ? (
            <div className="mb-3 border border-orange-200 bg-orange-50/40 p-2.5">
              <div className="mb-2 flex items-center justify-between">
                <span className="text-[10px] font-semibold text-orange-800">Dubbo properties</span>
                <button
                  type="button"
                  className="inline-flex h-6 w-6 items-center justify-center text-orange-500 hover:bg-orange-100 hover:text-orange-700"
                  onClick={() => setShowImporter(false)}
                  title="关闭配置导入"
                >
                  <X size={13} />
                </button>
              </div>
              <textarea
                className={`${areaClass} h-28 bg-white`}
                value={propertiesText}
                placeholder={DUBBO_PROPERTIES_EXAMPLE}
                onChange={(event) => {
                  setPropertiesText(event.target.value);
                  saveDubboPropertiesText(event.target.value);
                  setImportFeedback(null);
                }}
                spellCheck={false}
              />
              <div className="mt-2 flex min-h-7 items-center gap-2">
                <span
                  className={`min-w-0 flex-1 truncate text-[10px] ${
                    importFeedback?.kind === "error" ? "text-rose-600" : "text-ink-faint"
                  }`}
                  title={importFeedback?.ignoredKeys.join("\n")}
                >
                  {importFeedback
                    ? `${importFeedback.message}${
                        importFeedback.ignoredKeys.length
                          ? `；忽略 ${importFeedback.ignoredKeys.length} 项`
                          : ""
                      }`
                    : "服务端 Application、Provider、QoS、Filter 配置不会导入"}
                </span>
                <button
                  type="button"
                  className="inline-flex h-7 shrink-0 items-center gap-1 bg-orange-600 px-2.5 text-[10px] font-semibold text-white hover:bg-orange-700 disabled:cursor-not-allowed disabled:opacity-40"
                  onClick={importProperties}
                  disabled={!propertiesText.trim()}
                >
                  <Check size={12} />应用配置
                </button>
              </div>
            </div>
          ) : null}

          <Field label="协议" hint="Dubbo 2 常用 Hessian2；Dubbo 3 Triple 与 gRPC 通常使用 Protobuf。">
            <select
              className={inputClass}
              value={rpc.protocol}
              onChange={(event) => setProtocol(event.target.value as RpcSpec["protocol"])}
            >
              <option value="triple">Dubbo 3 Triple</option>
              <option value="dubbo2">Dubbo 2 Binary</option>
              <option value="grpc">gRPC</option>
            </select>
          </Field>
          <Field label="序列化" hint="普通 Dubbo2 Java DTO 默认使用 Hessian2；仅 Triple/gRPC 或服务明确配置时使用 Protobuf。">
            <select
              className={inputClass}
              value={rpc.serialization}
              onChange={(event) => update({ serialization: event.target.value as RpcSpec["serialization"] })}
            >
              <option value="protobuf">Protobuf</option>
              <option value="hessian2">Hessian2</option>
              <option value="fastjson2">Fastjson2</option>
              <option value="java">Java</option>
              <option value="kryo">Kryo</option>
              <option value="fst">FST</option>
            </select>
          </Field>

          {rpc.protocol === "dubbo2" ? (
            <Field label="连接方式" hint="注册中心按接口、Group 和 Version 发现 Provider；直连绕过注册中心连接具体 Provider。">
              <div className="grid h-8 grid-cols-2 border border-line-soft bg-surface-0 p-0.5">
                {(["registry", "direct"] as const).map((mode) => (
                  <button
                    key={mode}
                    type="button"
                    className={`text-[11px] font-semibold ${
                      connectionMode === mode
                        ? mode === "registry"
                          ? "bg-orange-600 text-white"
                          : "bg-[#0f766e] text-white"
                        : "text-ink-faint hover:bg-white hover:text-ink-secondary"
                    }`}
                    onClick={() => setConnectionMode(mode)}
                  >
                    {mode === "registry" ? "注册中心" : "直连"}
                  </button>
                ))}
              </div>
            </Field>
          ) : null}

          {rpc.protocol === "dubbo2" && connectionMode === "registry" ? (
            <Field label="Registry" required hint="填写完整注册中心 URL。使用 Registry 时 Endpoint 会留空，避免直连覆盖服务发现。">
              <input
                className={`${inputClass} ${!rpc.registry?.trim() ? invalidClass : ""}`}
                value={rpc.registry ?? ""}
                placeholder="nacos://127.0.0.1:8848"
                onChange={(event) => update({ registry: event.target.value })}
              />
            </Field>
          ) : (
            <Field
              label="Endpoint / 直连地址"
              required
              hint={rpc.protocol === "dubbo2" ? "填写具体 Provider 地址，不是 Nacos 地址。" : "填写 Triple/gRPC 服务监听地址。"}
            >
              <input
                className={`${inputClass} ${!rpc.endpoint.trim() ? invalidClass : ""}`}
                value={rpc.endpoint}
                placeholder={rpc.protocol === "dubbo2" ? "dubbo://10.0.0.12:20880" : "http://127.0.0.1:50051"}
                onChange={(event) => update({ endpoint: event.target.value })}
              />
            </Field>
          )}

          <Field label="接口" required hint="Dubbo 服务接口的完整 Java 类名，必须包含 package。">
            <input
              className={`${inputClass} ${!rpc.interface_name.trim() ? invalidClass : ""}`}
              value={rpc.interface_name}
              placeholder="com.example.api.UserRpcService"
              onChange={(event) => update({ interface_name: event.target.value })}
            />
          </Field>
          <Field label="方法" required hint="填写接口方法名；重载方法由下方 Java 参数类型区分。">
            <input
              className={`${inputClass} ${!rpc.method_name.trim() ? invalidClass : ""}`}
              value={rpc.method_name}
              placeholder="getUser"
              onChange={(event) => update({ method_name: event.target.value })}
            />
          </Field>
          <Field label="Java 参数类型" hint="完整 Java 类型，多个参数使用逗号或换行分隔；无参数方法留空。">
            <textarea
              className={`${areaClass} h-16`}
              value={parameterTypesText}
              placeholder={"com.example.api.req.GetUserReq\njava.lang.String"}
              onChange={(event) => {
                const text = event.target.value;
                setParameterTypesText(text);
                update({ parameter_types: parseParameterTypes(text) });
              }}
              spellCheck={false}
            />
          </Field>

          {rpc.protocol === "dubbo2" ? (
            <>
              <div className="grid grid-cols-2 gap-2">
                <Field label="Group" hint="必须与 Provider 分组一致，例如 FAT；服务未配置 Group 时留空。">
                  <input
                    className={inputClass}
                    value={rpc.group ?? ""}
                    placeholder="FAT"
                    onChange={(event) => update({ group: event.target.value || null })}
                  />
                </Field>
                <Field label="Version" hint="必须与 Provider 版本一致；没有配置 dubbo.version 时留空。">
                  <input
                    className={inputClass}
                    value={rpc.version ?? ""}
                    placeholder="1.0.0"
                    onChange={(event) => update({ version: event.target.value || null })}
                  />
                </Field>
              </div>
              <Field label="Consumer Application" hint="标识 PulseCap 消费者。不要直接使用服务端 application.name，除非注册中心 ACL 明确要求。">
                <input
                  className={inputClass}
                  value={rpc.application ?? ""}
                  placeholder="pulsecap-rpc-client"
                  onChange={(event) => update({ application: event.target.value || null })}
                />
              </Field>
            </>
          ) : null}

          <Field label="超时（毫秒）" hint="对应 dubbo.consumer.timeout，仅限制业务调用；首次连接 Nacos 所需的 Bridge 启动时间不计入此值。">
            <input
              className={inputClass}
              type="number"
              min={100}
              max={300000}
              step={100}
              value={props.draft.options?.timeout_ms ?? 30000}
              onChange={(event) => props.onChange({
                options: {
                  ...defaultRequestOptions,
                  ...(props.draft.options ?? {}),
                  timeout_ms: Math.max(100, Math.min(300000, Number(event.target.value) || 30000)),
                },
              })}
            />
          </Field>
          <Field label="Attachments JSON" hint="透传到 Dubbo RpcContext 的字符串键值，例如 traceId、token 或业务身份信息。">
            <textarea
              className={`${areaClass} h-20 ${metadataError ? invalidClass : ""}`}
              value={metadataText}
              onChange={(event) => {
                const text = event.target.value;
                setMetadataText(text);
                try {
                  const value = JSON.parse(text);
                  if (!value || Array.isArray(value) || typeof value !== "object") {
                    setMetadataError("Attachments 必须是 JSON 对象");
                    return;
                  }
                  setMetadataError("");
                  update({
                    metadata: Object.fromEntries(
                      Object.entries(value).map(([key, item]) => [key, String(item)]),
                    ),
                  });
                } catch {
                  setMetadataError("Attachments JSON 格式无效");
                }
              }}
              spellCheck={false}
            />
          </Field>
        </div>

        <div className="min-h-0 overflow-y-auto p-4">
          <div className="mb-3 flex min-h-7 items-center gap-2 text-[10px] font-semibold uppercase text-ink-faint">
            <span className="mr-auto">Arguments JSON</span>
            <span className="font-normal normal-case">{rpc.serialization}</span>
            <button
              type="button"
              className="inline-flex h-7 w-7 items-center justify-center border border-line-soft bg-white text-ink-secondary hover:border-orange-200 hover:bg-orange-50 hover:text-orange-700"
              onClick={() => update({ request_json: argumentsExample })}
              title="按扫描到的 Java 入参结构重置 Arguments"
            >
              <RotateCcw size={13} />
            </button>
            <button
              type="button"
              className="inline-flex h-7 w-7 items-center justify-center border border-line-soft bg-white text-ink-secondary hover:border-orange-200 hover:bg-orange-50 hover:text-orange-700"
              onClick={() => {
                try {
                  update({ request_json: JSON.stringify(JSON.parse(rpc.request_json), null, 2) });
                } catch {
                  props.onNotify?.("Arguments JSON 格式错误，无法格式化");
                }
              }}
              title="格式化 Arguments JSON"
            >
              <Braces size={13} />
            </button>
            <button
              type="button"
              className="inline-flex h-7 items-center gap-1.5 border border-orange-200 bg-orange-50 px-2.5 text-[10px] font-semibold normal-case text-orange-700 hover:border-orange-300 hover:bg-orange-100 disabled:cursor-not-allowed disabled:opacity-45"
              disabled={aiBusy || rpc.parameter_types.length === 0}
              title={rpc.parameter_types.length === 0 ? "无参数方法不需要生成 Arguments" : "根据 Java 入参结构生成真实的 RPC Mock 参数"}
              onClick={() => {
                if (aiBusy || rpc.parameter_types.length === 0) return;
                setAiBusy(true);
                void deepSeekGenerateJsonMock({
                  api_name: `${rpc.interface_name}.${rpc.method_name}`,
                  request_fields: requestFields,
                  current_body: rpc.request_json,
                  target_shape: rpcArgumentsShape(rpc),
                  parameter_types: rpc.parameter_types,
                })
                  .then((result) => {
                    const error = validateGeneratedArguments(result.body, rpc);
                    if (error) throw new Error(error);
                    update({ request_json: JSON.stringify(JSON.parse(result.body), null, 2) });
                    props.onNotify?.("AI Mock 已填充 RPC Arguments");
                  })
                  .catch((error) => props.onNotify?.(String(error).replace(/^Error:\s*/, "")))
                  .finally(() => setAiBusy(false));
              }}
            >
              {aiBusy ? <Loader2 size={13} className="animate-spin" /> : <Sparkles size={13} />}
              AI Mock
            </button>
          </div>
          <textarea
            className={`${areaClass} min-h-[280px] ${
              validationErrors.some((error) => error.includes("Arguments")) ? invalidClass : ""
            }`}
            value={rpc.request_json}
            onChange={(event) => update({ request_json: event.target.value })}
            placeholder={rpc.parameter_types.length > 1 ? "[arg1, arg2]" : "{}"}
            spellCheck={false}
          />
          <div className="mt-3 border border-line-soft bg-surface-0 p-3 text-[10px] leading-relaxed text-ink-faint">
            <div className="mb-1 font-semibold text-ink-secondary">Schema</div>
            <div>输入参数：{rpc.parameter_types.length ? rpc.parameter_types.join(", ") : "无参数或未提供参数类型"}</div>
            <div>Protobuf descriptor：{rpc.descriptor_b64 ? "已加载" : "未加载"}</div>
            <div>流式调用：{rpc.streaming ? "是" : "否"}</div>
            {requestFields.length ? (
              <div className="mt-2 max-h-44 overflow-y-auto border-t border-line-soft pt-1">
                {requestFields.map((field) => (
                  <div
                    key={`${field.path}-${field.java_type}`}
                    className="grid min-h-6 grid-cols-[minmax(100px,1fr)_minmax(90px,0.8fr)] items-center gap-2 border-b border-line-soft/70 last:border-b-0"
                    title={[field.doc, ...field.constraints].filter(Boolean).join("；")}
                  >
                    <span className="truncate font-mono text-orange-700">
                      {field.path}{field.required ? " *" : ""}
                    </span>
                    <span className="truncate font-mono text-ink-faint">{field.java_type}</span>
                  </div>
                ))}
              </div>
            ) : null}
          </div>
        </div>
      </div>
    </div>
  );
}

function Field(props: {
  label: string;
  children: ReactNode;
  hint?: string;
  required?: boolean;
}) {
  return (
    <label className="mb-3 block">
      <span className="mb-1 flex h-4 items-center gap-1 text-[10px] text-ink-faint">
        <span>{props.label}</span>
        {props.required ? <span className="text-rose-500">*</span> : null}
        {props.hint ? (
          <span className="inline-flex text-ink-faint" title={props.hint}>
            <CircleHelp size={11} />
          </span>
        ) : null}
      </span>
      {props.children}
    </label>
  );
}

function parseParameterTypes(value: string) {
  return value
    .split(/[\n,]/)
    .map((item) => item.trim())
    .filter(Boolean);
}

function buildRpcArgumentsExample(rpc: RpcSpec, schema?: ApiSchema | null) {
  const sourceExample = schema?.request_example?.trim();
  if (sourceExample) {
    try {
      const value = JSON.parse(sourceExample);
      if (rpc.parameter_types.length <= 1 || (Array.isArray(value) && value.length === rpc.parameter_types.length)) {
        return JSON.stringify(value, null, 2);
      }
    } catch {
      // Fall back to rebuilding the example from field docs.
    }
  }
  if (rpc.parameter_types.length === 0) return "[]";
  if (rpc.parameter_types.length > 1) {
    return JSON.stringify(rpc.parameter_types.map(defaultJavaValue), null, 2);
  }
  const fields = (schema?.request_fields ?? []).filter((field) => field.sync_state !== "removed");
  const value = fields.length ? buildObjectFromFields(fields) : defaultJavaValue(rpc.parameter_types[0]);
  return JSON.stringify(value, null, 2);
}

function buildObjectFromFields(fields: FieldDoc[]) {
  const root: Record<string, unknown> = {};
  fields.forEach((field) => {
    const tokens = field.path.match(/[^.[\]]+|\[\]/g)?.map((token) => token === "[]" ? 0 : token) ?? [];
    if (!tokens.length) return;
    let current: JsonContainer = root;
    tokens.forEach((token, index) => {
      const last = index === tokens.length - 1;
      if (last) {
        setJsonItem(current, token, defaultJavaValue(field.java_type));
        return;
      }
      const nextToken = tokens[index + 1];
      let existing = getJsonItem(current, token);
      if (!existing || typeof existing !== "object") {
        existing = typeof nextToken === "number" ? [] : {};
        setJsonItem(current, token, existing);
      }
      current = existing as JsonContainer;
    });
  });
  return root;
}

type JsonContainer = Record<string, unknown> | unknown[];

function getJsonItem(container: JsonContainer, token: string | number) {
  return Array.isArray(container) ? container[Number(token)] : container[String(token)];
}

function setJsonItem(container: JsonContainer, token: string | number, value: unknown) {
  if (Array.isArray(container)) container[Number(token)] = value;
  else container[String(token)] = value;
}

function defaultJavaValue(javaType: string): unknown {
  const type = javaType.replace(/\s/g, "");
  if (type.endsWith("[]") || /(?:List|Set|Collection|Iterable|Stream)(?:<|$)/.test(type)) return [];
  if (/(?:Map)(?:<|$)/.test(type)) return {};
  if (/^(?:boolean|java\.lang\.Boolean)$/.test(type)) return false;
  if (/^(?:byte|short|int|long|float|double|java\.lang\.(?:Byte|Short|Integer|Long|Float|Double)|java\.math\.(?:BigInteger|BigDecimal))$/.test(type)) return 0;
  if (/^(?:char|java\.lang\.(?:Character|String|CharSequence))$/.test(type)) return "";
  if (/(?:LocalDate|LocalTime|Date|Instant|OffsetDateTime|ZonedDateTime)$/.test(type)) return "1970-01-01T00:00:00Z";
  return {};
}

function isArgumentsPlaceholder(value: string) {
  const compact = value.trim();
  return compact === "" || compact === "{}" || compact === "[]";
}

function rpcArgumentsShape(rpc: RpcSpec): "object" | "array" | "value" {
  if (rpc.parameter_types.length > 1) return "array";
  const defaultValue = defaultJavaValue(rpc.parameter_types[0] ?? "");
  return Array.isArray(defaultValue) || defaultValue === null || typeof defaultValue !== "object" ? "value" : "object";
}

function validateGeneratedArguments(body: string, rpc: RpcSpec) {
  let value: unknown;
  try {
    value = JSON.parse(body);
  } catch {
    return "DeepSeek 返回的 Arguments 不是合法 JSON";
  }
  if (rpc.parameter_types.length > 1) {
    if (!Array.isArray(value)) return "DeepSeek 返回的多参数 Arguments 不是数组";
    if (value.length !== rpc.parameter_types.length) {
      return `DeepSeek 返回 ${value.length} 个参数，接口需要 ${rpc.parameter_types.length} 个`;
    }
  }
  return "";
}

function validateRpc(
  rpc: RpcSpec,
  connectionMode: ConnectionMode,
  metadataError: string,
) {
  const errors: string[] = [];
  if (!rpc.interface_name.trim()) errors.push("请填写完整的 RPC 接口类名");
  if (!rpc.method_name.trim()) errors.push("请填写 RPC 方法名");

  if (rpc.protocol === "dubbo2") {
    if (connectionMode === "registry" && !rpc.registry?.trim()) {
      errors.push("注册中心模式必须填写 Registry 地址");
    }
    if (connectionMode === "direct" && !rpc.endpoint.trim()) {
      errors.push("直连模式必须填写 Provider Endpoint");
    }
  } else {
    if (!rpc.endpoint.trim()) errors.push("Triple/gRPC 调用必须填写 Endpoint");
    if (!rpc.descriptor_b64?.trim()) errors.push("Triple/gRPC 调用需要先导入 proto 或执行服务反射");
  }

  if (rpc.parameter_types.length > 0) {
    try {
      const argumentsValue = JSON.parse(rpc.request_json);
      if (rpc.parameter_types.length > 1) {
        if (!Array.isArray(argumentsValue)) {
          errors.push("多参数方法的 Arguments JSON 必须是数组");
        } else if (argumentsValue.length !== rpc.parameter_types.length) {
          errors.push(`Arguments 数量应为 ${rpc.parameter_types.length}，当前为 ${argumentsValue.length}`);
        }
      }
    } catch {
      errors.push("Arguments JSON 格式无效");
    }
  }
  if (metadataError) errors.push(metadataError);
  return errors;
}

function parseDubboProperties(value: string): PropertyImport {
  const entries = value
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line && !line.startsWith("#") && !line.startsWith("!"))
    .map((line) => {
      const match = line.match(/^([^:=\s]+)\s*(?:=|:)\s*(.*)$/);
      return match ? { key: match[1].trim(), normalized: match[1].trim().toLowerCase(), value: match[2].trim() } : null;
    })
    .filter((entry): entry is { key: string; normalized: string; value: string } => entry !== null);
  const used = new Set<string>();
  const exact = (...keys: string[]) => {
    const entry = entries.find((item) => keys.includes(item.normalized));
    if (entry) used.add(entry.normalized);
    return entry?.value;
  };
  const matching = (pattern: RegExp) => {
    const entry = entries.find((item) => pattern.test(item.normalized));
    if (entry) used.add(entry.normalized);
    return entry?.value;
  };

  const registryProtocol = exact(
    "dubbo.registry.protocol",
    "spring.dubbo.registry.protocol",
  );
  const registryAddress = exact(
    "dubbo.registry.address",
    "spring.dubbo.registry.address",
  ) ?? matching(/^dubbo\.registries\.[^.]+\.address$/);
  const group = exact("dubbo.consumer.group") ?? exact("dubbo.provider.group");
  const timeoutText = exact("dubbo.consumer.timeout") ?? exact("dubbo.provider.timeout");

  let registry = registryAddress;
  if (registry && !registry.includes("://") && registryProtocol) {
    registry = `${registryProtocol}://${registry.replace(/^\/+/, "")}`;
  }
  const timeout = timeoutText ? Number(timeoutText) : Number.NaN;
  const timeoutMs = Number.isFinite(timeout)
    ? Math.max(100, Math.min(300000, Math.round(timeout)))
    : undefined;
  const importedLabels = [
    registry ? "Registry" : null,
    group ? "Group" : null,
    timeoutMs ? "Timeout" : null,
    registry || group || timeoutMs ? "Consumer Application" : null,
  ].filter((item): item is string => item !== null);

  return {
    registry,
    group,
    timeoutMs,
    importedLabels,
    ignoredKeys: entries
      .filter((entry) => !used.has(entry.normalized))
      .map((entry) => entry.key),
  };
}
