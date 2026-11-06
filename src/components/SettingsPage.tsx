import { useEffect, useState } from "react";
import {
  AlertTriangle,
  ClipboardCopy,
  Cloud,
  Bot,
  DownloadCloud,
  LoaderCircle,
  LogIn,
  LogOut,
  Save,
  Trash2,
  UploadCloud,
} from "lucide-react";
import type { AppSettings, CloudSyncSettings } from "../types";
import type { DeepSeekSettings, PcasServerConfig } from "../workspaceTypes";
import {
  cloudGetSettings,
  cloudLogin,
  cloudLogout,
  cloudPull,
  cloudPush,
  cloudSaveSettings,
  deepSeekGetSettings,
  deepSeekSaveApiKey,
  deepSeekSaveModel,
  DEFAULT_CLOUD_SERVER_URL,
  wsGetPcasConfig,
} from "../lib/tauri";
import { applyCloudPreferences, collectCloudPreferences } from "../lib/cloudPreferences";

const defaultCloudSettings: CloudSyncSettings = {
  server_url: DEFAULT_CLOUD_SERVER_URL,
  project_name: "pulsecap.workspace",
  require_https: false,
  username: "",
  logged_in: false,
  last_sync_at: null,
};

type CloudAction = "save" | "login" | "logout" | "push" | "pull";

export function SettingsPage(props: {
  settings: AppSettings;
  onChange: (s: AppSettings) => void;
  onSave: () => void;
  onCloudPulled: () => Promise<void>;
  onToast: (message: string) => void;
}) {
  const s = props.settings;
  const [pcas, setPcas] = useState<PcasServerConfig | null>(null);
  const [deepSeek, setDeepSeek] = useState<DeepSeekSettings>({
    configured: false,
    model: "deepseek-chat",
  });
  const [deepSeekModel, setDeepSeekModel] = useState("deepseek-chat");
  const [deepSeekApiKey, setDeepSeekApiKey] = useState("");
  const [deepSeekBusy, setDeepSeekBusy] = useState(false);
  const [deepSeekStatus, setDeepSeekStatus] = useState("");
  const [cloud, setCloud] = useState<CloudSyncSettings>(defaultCloudSettings);
  const [serverUrl, setServerUrl] = useState(defaultCloudSettings.server_url);
  const [projectName, setProjectName] = useState(defaultCloudSettings.project_name);
  const [requireHttps, setRequireHttps] = useState(false);
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [cloudStatus, setCloudStatus] = useState("");
  const [busy, setBusy] = useState<CloudAction | null>(null);
  const [confirmPull, setConfirmPull] = useState(false);

  useEffect(() => {
    void wsGetPcasConfig().then(setPcas).catch(() => setPcas(null));
    void deepSeekGetSettings()
      .then((value) => {
        setDeepSeek(value);
        setDeepSeekModel(value.model);
      })
      .catch(() => undefined);
    void cloudGetSettings()
      .then((value) => {
        setCloud(value);
        setServerUrl(value.server_url);
        setProjectName(value.project_name);
        setRequireHttps(value.require_https);
        setUsername(value.username);
      })
      .catch(() => setCloud(defaultCloudSettings));
  }, []);

  const runCloudAction = async (action: CloudAction, task: () => Promise<void>) => {
    if (busy) return;
    setBusy(action);
    setCloudStatus("");
    try {
      await task();
    } catch (error) {
      const message = String(error).replace(/^Error:\s*/, "");
      setCloudStatus(message);
      props.onToast(message);
    } finally {
      setBusy(null);
    }
  };

  const saveCloudConnection = async () => {
    const saved = await cloudSaveSettings(serverUrl, projectName, requireHttps);
    setCloud(saved);
    setServerUrl(saved.server_url);
    setProjectName(saved.project_name);
    setCloudStatus(saved.logged_in ? "连接配置已保存" : "连接配置已保存，请登录");
    props.onToast("云同步连接已保存");
  };

  const persistConnectionForSync = async () => {
    const saved = await cloudSaveSettings(serverUrl, projectName, requireHttps);
    setCloud(saved);
    if (!saved.logged_in) throw new Error("请先登录云端账号");
  };

  const doPull = () =>
    runCloudAction("pull", async () => {
      await persistConnectionForSync();
      const result = await cloudPull();
      applyCloudPreferences(result.preferences);
      await props.onCloudPulled();
      const next = await cloudGetSettings();
      setCloud(next);
      setCloudStatus(result.message);
      setConfirmPull(false);
      props.onToast(result.message);
    });

  return (
    <div className="flex-1 min-h-0 overflow-auto p-5 max-w-4xl space-y-4">
      <div>
        <h2 className="pc-section-title">设置</h2>
        <p className="pc-muted mt-1">本机运行参数与远程工作区同步。</p>
      </div>

      <div className="grid grid-cols-1 xl:grid-cols-2 gap-4 items-start">
        <section className="pc-card p-4 space-y-3">
          <div className="flex items-center justify-between gap-3">
            <div className="text-[13px] font-semibold text-ink-primary">抓包设置</div>
            <button onClick={props.onSave} className="pc-btn-primary" title="保存抓包设置">
              <Save size={14} />
              保存
            </button>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <Field label="监听地址">
              <input
                className="pc-input"
                value={s.listen_addr}
                onChange={(event) => props.onChange({ ...s, listen_addr: event.target.value })}
              />
            </Field>
            <Field label="端口">
              <input
                type="number"
                className="pc-input"
                value={s.port}
                onChange={(event) => props.onChange({ ...s, port: Number(event.target.value) || 9080 })}
              />
            </Field>
            <Field label="最大会话数">
              <input
                type="number"
                className="pc-input"
                value={s.max_sessions}
                onChange={(event) =>
                  props.onChange({ ...s, max_sessions: Number(event.target.value) || 5000 })
                }
              />
            </Field>
            <Field label="Body 截断阈值">
              <input
                type="number"
                className="pc-input"
                value={s.body_limit_bytes}
                onChange={(event) =>
                  props.onChange({
                    ...s,
                    body_limit_bytes: Number(event.target.value) || 2 * 1024 * 1024,
                  })
                }
              />
            </Field>
          </div>
          <div className="flex flex-wrap gap-x-5 gap-y-2">
            <CheckField
              checked={s.auto_scroll}
              label="自动滚动"
              onChange={(checked) => props.onChange({ ...s, auto_scroll: checked })}
            />
            <CheckField
              checked={s.ssl_enabled}
              label="解密 HTTPS"
              onChange={(checked) => props.onChange({ ...s, ssl_enabled: checked })}
            />
            <CheckField
              checked={s.http2_enabled}
              label="启用 HTTP/2（关闭后只用 HTTP/1.1）"
              onChange={(checked) => props.onChange({ ...s, http2_enabled: checked })}
            />
          </div>
          <Field label="HTTPS 透明转发域名（每行一个）">
            <textarea
              className="pc-input min-h-20 resize-y font-mono"
              value={s.ssl_bypass_hosts.join("\n")}
              placeholder="pinned.example.com"
              onChange={(event) =>
                props.onChange({
                  ...s,
                  ssl_bypass_hosts: Array.from(
                    new Set(
                      event.target.value
                        .split(/\r?\n/)
                        .map((item) => item.trim().toLowerCase())
                        .filter(Boolean),
                    ),
                  ),
                })
              }
            />
          </Field>
        </section>

        <section className="pc-card p-4 space-y-3">
          <div className="flex items-center justify-between gap-3">
            <div className="flex items-center gap-2 text-[13px] font-semibold text-ink-primary">
              <Cloud size={15} />
              远程同步
            </div>
            <span className={`pc-sync-state ${cloud.logged_in ? "is-online" : ""}`}>
              {cloud.logged_in ? `已登录 ${cloud.username}` : "未登录"}
            </span>
          </div>

          <Field label="服务端地址">
            <input
              className="pc-input font-mono"
              value={serverUrl}
              onChange={(event) => setServerUrl(event.target.value)}
              disabled={busy != null}
            />
          </Field>
          <Field label="远端项目名称">
            <input
              className="pc-input font-mono"
              value={projectName}
              onChange={(event) => setProjectName(event.target.value)}
              disabled={busy != null}
            />
          </Field>

          <CheckField
            checked={requireHttps}
            label="使用 HTTPS（自建服务无有效证书时请勿开启）"
            onChange={(checked) => setRequireHttps(checked)}
          />
          {requireHttps && (
            <div className="pc-sync-note">
              <AlertTriangle size={14} />
              <span>
                已开启 HTTPS：http:// 明文地址将被拒绝。自建同步服务若无有效 TLS
                证书，请关闭此开关或先为服务配置证书。
              </span>
            </div>
          )}

          {!cloud.logged_in && (
            <div className="grid grid-cols-2 gap-3">
              <Field label="账号">
                <input
                  className="pc-input"
                  value={username}
                  onChange={(event) => setUsername(event.target.value)}
                  disabled={busy != null}
                />
              </Field>
              <Field label="密码">
                <input
                  type="password"
                  className="pc-input"
                  value={password}
                  onChange={(event) => setPassword(event.target.value)}
                  disabled={busy != null}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      void runCloudAction("login", async () => {
                        const loggedIn = await cloudLogin(
                          serverUrl,
                          projectName,
                          username,
                          password,
                          requireHttps,
                        );
                        setCloud(loggedIn);
                        setPassword("");
                        setCloudStatus(`已登录：${loggedIn.username}`);
                      });
                    }
                  }}
                />
              </Field>
            </div>
          )}

          <div className="flex flex-wrap gap-2">
            <button
              className="pc-btn-secondary"
              disabled={busy != null}
              onClick={() => void runCloudAction("save", saveCloudConnection)}
            >
              <Save size={14} />
              保存连接
            </button>
            {cloud.logged_in ? (
              <button
                className="pc-btn-secondary"
                disabled={busy != null}
                onClick={() =>
                  void runCloudAction("logout", async () => {
                    const loggedOut = await cloudLogout();
                    setCloud(loggedOut);
                    setPassword("");
                    setCloudStatus("已退出登录");
                  })
                }
              >
                <LogOut size={14} />
                退出
              </button>
            ) : (
              <button
                className="pc-btn-primary"
                disabled={busy != null || !username.trim() || !password}
                onClick={() =>
                  void runCloudAction("login", async () => {
                    const loggedIn = await cloudLogin(
                      serverUrl,
                      projectName,
                      username,
                      password,
                      requireHttps,
                    );
                    setCloud(loggedIn);
                    setPassword("");
                    setCloudStatus(`已登录：${loggedIn.username}`);
                    props.onToast("云端登录成功");
                  })
                }
              >
                <LogIn size={14} />
                登录
              </button>
            )}
            <button
              className="pc-btn-primary"
              disabled={busy != null || !cloud.logged_in}
              onClick={() =>
                void runCloudAction("push", async () => {
                  await persistConnectionForSync();
                  const result = await cloudPush(collectCloudPreferences());
                  setCloud(await cloudGetSettings());
                  setCloudStatus(result.message);
                  props.onToast(result.message);
                })
              }
            >
              {busy === "push" ? <LoaderCircle className="animate-spin" size={14} /> : <UploadCloud size={14} />}
              推送
            </button>
            <button
              className="pc-btn-secondary"
              disabled={busy != null || !cloud.logged_in}
              onClick={() => setConfirmPull(true)}
            >
              {busy === "pull" ? <LoaderCircle className="animate-spin" size={14} /> : <DownloadCloud size={14} />}
              拉取
            </button>
          </div>

          <div className="pc-sync-note">
            <AlertTriangle size={14} />
            <span>同步包含 API 认证、环境密钥、签名脚本和 Cookie。设备文件路径及本地变量值不会上传。</span>
          </div>
          {(cloudStatus || cloud.last_sync_at) && (
            <div className="text-[11px] leading-5 text-ink-muted">
              {cloudStatus || "最近同步完成"}
              {cloud.last_sync_at ? ` · ${formatSyncTime(cloud.last_sync_at)}` : ""}
            </div>
          )}
        </section>
      </div>

      <section className="pc-card p-4 space-y-3">
        <div className="flex items-center justify-between gap-3">
          <div className="flex items-center gap-2 text-[13px] font-semibold text-ink-primary">
            <Bot size={15} />
            DeepSeek AI Mock
          </div>
          <span className={`pc-sync-state ${deepSeek.configured ? "is-online" : ""}`}>
            {deepSeek.configured ? "API Key 已配置" : "未配置"}
          </span>
        </div>
        <div className="grid grid-cols-1 md:grid-cols-[1fr_220px] gap-3">
          <Field label="DeepSeek API Key">
            <input
              type="password"
              className="pc-input font-mono"
              value={deepSeekApiKey}
              placeholder={deepSeek.configured ? "输入新 Key 可替换当前配置" : "sk-..."}
              disabled={deepSeekBusy}
              onChange={(event) => setDeepSeekApiKey(event.target.value)}
            />
          </Field>
          <Field label="模型（如 deepseek-chat / deepseek-reasoner）">
            <div className="flex items-center gap-2">
              <input
                className="pc-input font-mono flex-1 min-w-0"
                value={deepSeekModel}
                disabled={deepSeekBusy}
                onChange={(event) => setDeepSeekModel(event.target.value)}
              />
              <button
                className="pc-btn-secondary shrink-0"
                disabled={deepSeekBusy || !deepSeekModel.trim() || deepSeekModel.trim() === deepSeek.model}
                onClick={() => {
                  setDeepSeekBusy(true);
                  setDeepSeekStatus("");
                  void deepSeekSaveModel(deepSeekModel)
                    .then((value) => {
                      setDeepSeek(value);
                      setDeepSeekModel(value.model);
                      setDeepSeekStatus(`模型已保存：${value.model}`);
                    })
                    .catch((error) => setDeepSeekStatus(String(error)))
                    .finally(() => setDeepSeekBusy(false));
                }}
              >
                <Save size={14} /> 保存模型
              </button>
            </div>
          </Field>
        </div>
        <div className="flex items-center gap-2">
          <button
            className="pc-btn-primary"
            disabled={deepSeekBusy || !deepSeekApiKey.trim()}
            onClick={() => {
              setDeepSeekBusy(true);
              setDeepSeekStatus("");
              void deepSeekSaveApiKey(deepSeekApiKey)
                .then((value) => {
                  setDeepSeek(value);
                  setDeepSeekApiKey("");
                  setDeepSeekStatus("API Key 已保存到本机");
                  props.onToast("DeepSeek API Key 已保存");
                })
                .catch((error) => setDeepSeekStatus(String(error)))
                .finally(() => setDeepSeekBusy(false));
            }}
          >
            <Save size={14} /> 保存 Key
          </button>
          {deepSeek.configured ? (
            <button
              className="pc-btn-secondary"
              disabled={deepSeekBusy}
              onClick={() => {
                setDeepSeekBusy(true);
                void deepSeekSaveApiKey("")
                  .then((value) => {
                    setDeepSeek(value);
                    setDeepSeekApiKey("");
                    setDeepSeekStatus("API Key 已移除");
                  })
                  .catch((error) => setDeepSeekStatus(String(error)))
                  .finally(() => setDeepSeekBusy(false));
              }}
            >
              <Trash2 size={14} /> 移除
            </button>
          ) : null}
          {deepSeekStatus ? <span className="text-[11px] text-ink-muted">{deepSeekStatus}</span> : null}
        </div>
      </section>

      {pcas && (
        <section className="pc-card p-4 space-y-3">
          <div className="text-[13px] font-semibold text-ink-primary">IDEA 插件配对</div>
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            <Field label="导入地址">
              <input className="pc-input font-mono" value={pcas.address} readOnly />
            </Field>
            <Field label="配对 token">
              <div className="flex items-center gap-2">
                <input className="pc-input font-mono flex-1 min-w-0" type="password" value={pcas.token} readOnly />
                <button
                  className="pc-icon-btn shrink-0"
                  title="复制配对 token"
                  aria-label="复制配对 token"
                  onClick={() => {
                    void navigator.clipboard.writeText(pcas.token).then(() => props.onToast("配对 token 已复制"));
                  }}
                >
                  <ClipboardCopy size={14} />
                </button>
              </div>
            </Field>
          </div>
        </section>
      )}

      {confirmPull && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/25 p-5" role="presentation">
          <div className="pc-card pc-sync-confirm w-full max-w-md p-4" role="dialog" aria-modal="true" aria-labelledby="cloud-pull-title">
            <div className="flex items-start gap-3">
              <div className="pc-sync-warning-icon"><AlertTriangle size={18} /></div>
              <div className="min-w-0">
                <div id="cloud-pull-title" className="text-[14px] font-semibold text-ink-primary">从云端覆盖本机配置？</div>
                <p className="mt-1.5 text-[12px] leading-5 text-ink-muted">
                  将使用「{projectName}」中的项目、接口、脚本、环境、规则、Cookie 和界面偏好替换本机数据。
                </p>
              </div>
            </div>
            <div className="mt-4 flex justify-end gap-2">
              <button className="pc-btn-secondary" disabled={busy != null} onClick={() => setConfirmPull(false)}>取消</button>
              <button className="pc-btn-danger" disabled={busy != null} onClick={() => void doPull()}>
                {busy === "pull" ? <LoaderCircle className="animate-spin" size={14} /> : <DownloadCloud size={14} />}
                确认拉取
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

function Field(props: { label: string; children: React.ReactNode }) {
  return (
    <label className="block space-y-1.5">
      <div className="text-2xs uppercase tracking-wide text-ink-faint">{props.label}</div>
      {props.children}
    </label>
  );
}

function CheckField(props: { checked: boolean; label: string; onChange: (checked: boolean) => void }) {
  return (
    <label className="flex items-center gap-2 text-[12px] text-ink-secondary cursor-pointer select-none">
      <input
        type="checkbox"
        className="rounded border-line accent-accent"
        checked={props.checked}
        onChange={(event) => props.onChange(event.target.checked)}
      />
      {props.label}
    </label>
  );
}

function formatSyncTime(timestamp: number) {
  return new Date(timestamp).toLocaleString("zh-CN", { hour12: false });
}
