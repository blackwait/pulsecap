import { useCallback, useEffect, useMemo, useState, useTransition } from "react";
import { Sidebar } from "./components/Sidebar";
import { Toolbar } from "./components/Toolbar";
import { SessionList } from "./components/SessionList";
import { SplitPane } from "./components/SplitPane";
import { SessionDetailView } from "./components/SessionDetail";
import {
  DebugSidePanel,
  DebugToolbar,
  DebugSubBar,
} from "./components/DebugView";
import { CertPage } from "./components/CertPage";
import { DevicePage } from "./components/DevicePage";
import { SettingsPage } from "./components/SettingsPage";
import { RulesPage } from "./components/RulesPage";
import { WorkspacePage } from "./components/workspace/WorkspacePage";
import { HostTree } from "./components/HostTree";
import * as api from "./lib/tauri";
import { pinHost } from "./lib/hostPins";
import { writeClipboard } from "./lib/clipboard";
import { defaultRequestOptions, type RequestSpec } from "./workspaceTypes";
import {
  defaultSettings,
  emptyRules,
  type AppSettings,
  type CertInstallStatus,
  type LanInfo,
  type NavKey,
  type ProxyStatus,
  type RuleSet,
  type SessionDetail,
  type SessionSummary,
} from "./types";

const emptyStatus: ProxyStatus = {
  running: false,
  port: 9080,
  listen_addr: "0.0.0.0",
  system_proxy: false,
  system_proxy_pending: false,
  enhanced_capture: false,
  enhanced_capture_pending: false,
  enhanced_capture_supported: false,
  enhanced_capture_message: null,
  session_count: 0,
  capturing: true,
  cert_ready: false,
  lan_ips: [],
  host_rule_count: 0,
  rewrite_rule_count: 0,
  ssl_enabled: true,
};

const emptyLan: LanInfo = {
  ips: [],
  port: 9080,
  cert_url: "",
  setup_url: "",
  ios_url: "",
  android_url: "",
};

function uid() {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) return crypto.randomUUID();
  return `id-${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

function capturedRequestSpec(detail: SessionDetail): RequestSpec {
  const contentType = detail.req_headers.find((header) => header.name.toLowerCase() === "content-type")?.value
    ?? "text/plain";
  return {
    exec_id: uid(),
    method: detail.method,
    url: detail.url,
    headers: detail.req_headers.filter((header) => !["host", "content-length"].includes(header.name.toLowerCase())),
    query: [],
    body: detail.req_body_text
      ? { mode: "raw", content_type: contentType, text: detail.req_body_text }
      : { mode: "none" },
    auth: { type: "none" },
    options: { ...defaultRequestOptions },
    vars: {},
  };
}

function formatRequest(detail: SessionDetail) {
  return `${detail.method} ${detail.url}\n${detail.req_headers.map((header) => `${header.name}: ${header.value}`).join("\n")}${detail.req_body_text ? `\n\n${detail.req_body_text}` : ""}`;
}

function formatResponse(detail: SessionDetail) {
  return `HTTP ${detail.status ?? 0}\n${detail.res_headers.map((header) => `${header.name}: ${header.value}`).join("\n")}${detail.res_body_text ? `\n\n${detail.res_body_text}` : ""}`;
}

function compareText(leftLabel: string, left: string, rightLabel: string, right: string) {
  const leftLines = left.split("\n");
  const rightLines = right.split("\n");
  const rows = Math.max(leftLines.length, rightLines.length);
  const output = [`--- ${leftLabel}`, `+++ ${rightLabel}`];
  for (let index = 0; index < rows; index += 1) {
    const before = leftLines[index];
    const after = rightLines[index];
    if (before === after) {
      if (before !== undefined) output.push(`  ${before}`);
      continue;
    }
    if (before !== undefined) output.push(`- ${before}`);
    if (after !== undefined) output.push(`+ ${after}`);
  }
  return output.join("\n");
}

export default function App() {
  const [nav, setNav] = useState<NavKey>("capture");
  const [status, setStatus] = useState<ProxyStatus>(emptyStatus);
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [checkedIds, setCheckedIds] = useState<Set<string>>(new Set());
  const [highlightedIds, setHighlightedIds] = useState<Set<string>>(new Set());
  const [notes, setNotes] = useState<Record<string, string>>(() => {
    try {
      return JSON.parse(localStorage.getItem("pulsecap.session.notes.v1") ?? "{}") as Record<string, string>;
    } catch {
      return {};
    }
  });
  const [detail, setDetail] = useState<SessionDetail | null>(null);
  const [filter, setFilter] = useState("");
  const [hostFilter, setHostFilter] = useState<string | null>(null);
  const [hostQuery, setHostQuery] = useState("");
  const [protoFilter, setProtoFilter] = useState("全部");
  const [settings, setSettingsState] = useState<AppSettings>(defaultSettings);
  const [rules, setRules] = useState<RuleSet>(emptyRules);
  const [fingerprint, setFingerprint] = useState("");
  const [certPath, setCertPath] = useState("");
  const [certInstall, setCertInstall] = useState<CertInstallStatus | null>(null);
  const [certBusy, setCertBusy] = useState(false);
  const [lan, setLan] = useState<LanInfo>(emptyLan);
  const [toast, setToast] = useState<string | null>(null);
  const [diagText, setDiagText] = useState<string | null>(null);
  const [bookmarkedIds, setBookmarkedIds] = useState<Set<string>>(() => {
    try {
      return new Set(JSON.parse(localStorage.getItem("pulsecap.session.bookmarks.v1") ?? "[]") as string[]);
    } catch {
      return new Set();
    }
  });
  const [debugTabs, setDebugTabs] = useState<Array<{ id: string; name: string; proto: string; filter: string; host: string | null }>>([
    { id: "default", name: "调试", proto: "全部", filter: "", host: null },
  ]);
  const [activeDebugTabId, setActiveDebugTabId] = useState("default");

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    window.setTimeout(() => setToast(null), 2400);
  }, []);

  const refreshStatus = useCallback(async () => {
    try {
      setStatus(await api.getProxyStatus());
    } catch {
      /* preview */
    }
  }, []);

  const refreshLan = useCallback(async () => {
    try {
      const info = await api.getLanInfo();
      setLan(info);
      setStatus((prev) => ({ ...prev, lan_ips: info.ips, port: info.port }));
    } catch {
      /* ignore */
    }
  }, []);

  const refreshCertInstall = useCallback(async () => {
    try {
      const st = await api.getCertInstallStatus();
      setCertInstall(st);
    } catch {
      /* preview */
    }
  }, []);

  useEffect(() => {
    (async () => {
      try {
        const [st, list, stg, fp, path, rs] = await Promise.all([
          api.getProxyStatus(),
          api.listSessions(),
          api.getSettings(),
          api.getCertFingerprint().catch(() => ""),
          api.exportRootCert().catch(() => ""),
          api.getRules().catch(() => emptyRules),
        ]);
        setStatus(st);
        setSessions(list);
        setSettingsState(stg);
        setFingerprint(fp);
        setCertPath(path);
        setRules(rs);
        await refreshLan();
        await refreshCertInstall();
      } catch {
        /* vite only */
      }
    })();
  }, [refreshLan, refreshCertInstall]);

  // 事件用于即时更新，定时回读用于覆盖事件注册竞态、窗口重载和丢事件场景。
  useEffect(() => {
    if (!api.isTauri()) return;

    let disposed = false;
    let syncing = false;
    const syncCaptureState = async () => {
      if (disposed || syncing) return;
      syncing = true;
      try {
        const [st, list] = await Promise.all([
          api.getProxyStatus(),
          api.listSessions(),
        ]);
        if (disposed) return;
        setStatus(st);
        setSessions(list);
      } catch {
        /* 应用关闭或 Rust 重启期间忽略一次回读失败 */
      } finally {
        syncing = false;
      }
    };

    void syncCaptureState();
    const timer = window.setInterval(() => void syncCaptureState(), 1000);
    return () => {
      disposed = true;
      window.clearInterval(timer);
    };
  }, []);

  useEffect(() => {
    let disposed = false;

    const unsubs: Array<() => void> = [];
    api
      .onSessionUpsert((s) => {
        setSessions((prev) => {
          const idx = prev.findIndex((x) => x.id === s.id);
          if (idx >= 0) {
            const next = prev.slice();
            next[idx] = s;
            return next;
          }
          // cap UI-side growth for safety
          const next = prev.length > 8000 ? prev.slice(prev.length - 7000) : prev.slice();
          next.push(s);
          return next;
        });
      })
      .then((u) => {
        if (disposed) u();
        else unsubs.push(u);
      });
    api.onProxyStatus((s) => setStatus(s)).then((u) => {
      if (disposed) u();
      else unsubs.push(u);
    });
    api.onProxyError((msg) => showToast(msg)).then((u) => {
      if (disposed) u();
      else unsubs.push(u);
    });
    return () => {
      disposed = true;
      unsubs.forEach((u) => u());
    };
  }, [showToast]);

  // 仅在选中会话本身变化时拉详情，避免抓包列表高频 upsert/轮询导致整表详情反复 IPC + 重渲染卡顿
  const selectedFingerprint = useMemo(() => {
    if (!selectedId) return null;
    const s = sessions.find((item) => item.id === selectedId);
    if (!s) return selectedId;
    return [
      s.id,
      s.status ?? "",
      s.ended_at ?? "",
      s.res_size,
      s.req_size,
      s.error ?? "",
      s.timings.total_ms ?? "",
      s.timings.ttfb_ms ?? "",
    ].join("|");
  }, [selectedId, sessions]);

  const [, startDetailTransition] = useTransition();

  useEffect(() => {
    if (!selectedId) {
      setDetail(null);
      return;
    }
    let cancelled = false;
    api
      .getSession(selectedId)
      .then((next) => {
        if (cancelled) return;
        startDetailTransition(() => setDetail(next));
      })
      .catch(() => {
        if (!cancelled) setDetail(null);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedId, selectedFingerprint, startDetailTransition]);

  const filtered = useMemo(() => {
    const q = filter.trim().toLowerCase();
    const hq = hostQuery.trim().toLowerCase();
    return sessions.filter((s) => {
      if (hostFilter && s.host !== hostFilter) return false;
      if (!hostFilter && hq && !(s.host || "").toLowerCase().includes(hq)) return false;
      if (protoFilter && protoFilter !== "全部") {
        const p = (s.protocol || "").toLowerCase();
        const path = (s.path || "").toLowerCase();
        const url = (s.url || "").toLowerCase();
        const ct = (s.res_content_type || "").toLowerCase();
        const bodyKind = s.res_body_kind;
        const httpVersion = (s.http_version || "").toLowerCase();
        switch (protoFilter) {
          case "HTTP":
            if (!(p.includes("http") || url.startsWith("http"))) return false;
            break;
          case "WebSocket":
            if (!(s.is_websocket || (!s.http_version && (p.includes("ws") || url.startsWith("ws"))))) return false;
            break;
          case "SSE":
            if (!(ct === "text/event-stream" || (!ct && (path.includes("sse") || url.includes("event-stream") || p.includes("sse"))))) return false;
            break;
          case "HTTP1":
            if (!(httpVersion.startsWith("http/1") || (!httpVersion && p.includes("http/1")))) return false;
            break;
          case "HTTP2":
            if (!(httpVersion === "http/2" || (!httpVersion && (p.includes("http/2") || p.includes("h2"))))) return false;
            break;
          case "JSON":
            if (!(bodyKind === "json" || (!bodyKind && (url.includes(".json") || path.endsWith(".json") || path.includes("json"))))) return false;
            break;
          case "文本":
            if (!(bodyKind === "text" || (!bodyKind && (path.endsWith(".txt") || path.endsWith(".csv") || path.endsWith(".log"))))) return false;
            break;
          case "HTML":
            if (!(bodyKind === "html" || (!bodyKind && (path.endsWith(".html") || path.endsWith(".htm") || url.includes("text/html"))))) return false;
            break;
          case "图片":
            if (!(bodyKind === "image" || (!bodyKind && (/\.(png|jpe?g|gif|webp|avif|heic|svg|ico|bmp|tiff?)(\?|$)/i.test(path) || /\.(png|jpe?g|gif|webp|avif|heic|svg|ico|bmp|tiff?)(\?|$)/i.test(url))))) return false;
            break;
          case "媒体":
            if (!(bodyKind === "media" || (!bodyKind && (/\.(mp4|webm|mkv|mp3|m4a|aac|flac|ogg|oga|wav|mov|m3u8|mpd)(\?|$)/i.test(path) || /\.(mp4|webm|mkv|mp3|m4a|aac|flac|ogg|oga|wav|mov|m3u8|mpd)(\?|$)/i.test(url))))) return false;
            break;
          case "二进制":
            if (!(bodyKind === "binary" || (!bodyKind && /\.(bin|dat|wasm|exe|dmg|zip|gz|7z|rar|apk|pdf|woff2?|ttf|otf)(\?|$)/i.test(path)))) return false;
            break;
          default:
            if (p !== protoFilter.toLowerCase()) return false;
            break;
        }
      }
      if (!q) return true;
      return (
        s.method.toLowerCase().includes(q) ||
        s.host.toLowerCase().includes(q) ||
        s.path.toLowerCase().includes(q) ||
        s.url.toLowerCase().includes(q) ||
        String(s.status ?? "").includes(q) ||
        s.source.toLowerCase().includes(q) ||
        (s.process_name || "").toLowerCase().includes(q) ||
        (s.remote_ip || "").toLowerCase().includes(q)
      );
    });
  }, [sessions, filter, hostFilter, hostQuery, protoFilter]);
  useEffect(() => {
    if (nav !== "capture") return;
    const onKey = (e: KeyboardEvent) => {
      const meta = e.metaKey || e.ctrlKey;
      const tag = (e.target as HTMLElement)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || (e.target as HTMLElement)?.isContentEditable) return;
      if (meta && e.key.toLowerCase() === "a") {
        e.preventDefault();
        setCheckedIds(new Set(filtered.map((s) => s.id)));
      } else if ((e.key === "Backspace" || e.key === "Delete") && checkedIds.size > 0) {
        e.preventDefault();
        void (async () => {
          const ids = [...checkedIds];
          try {
            const n = await api.removeSessions(ids);
            setSessions((prev) => prev.filter((s) => !ids.includes(s.id)));
            setCheckedIds(new Set());
            if (selectedId && ids.includes(selectedId)) {
              setSelectedId(null);
              setDetail(null);
            }
            showToast(`已删除 ${n} 条`);
          } catch (err) {
            showToast(String(err));
          }
        })();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [nav, filtered, checkedIds, selectedId, showToast]);

  const onStart = async () => {
    try {
      const s = await api.startProxy();
      setStatus(s);
      await refreshLan();
      showToast(s.system_proxy ? "已开始抓包，系统代理现在生效" : "代理已启动；系统代理未开启");
    } catch (e) {
      try {
        const current = await api.getProxyStatus();
        setStatus(current);
        showToast(current.running ? `抓包代理已启动，但${e}` : `启动失败: ${e}`);
      } catch {
        showToast(`启动失败: ${e}`);
      }
    }
  };

  const onStop = async () => {
    try {
      const s = await api.stopProxy();
      setStatus(s);
      showToast("代理已停止");
    } catch (e) {
      showToast(`停止失败: ${e}`);
    }
  };

  const onToggleSystemProxy = async () => {
    try {
      const s = status.system_proxy || status.system_proxy_pending
        ? await api.disableSystemProxy()
        : await api.enableSystemProxy();
      setStatus(s);
      showToast(
        s.system_proxy || s.system_proxy_pending
          ? s.running
            ? "系统代理已开启"
            : "已等待开启系统代理，请点击开始抓包"
          : "系统代理已关闭",
      );
    } catch (e) {
      showToast(`系统代理失败: ${e}`);
    }
  };

  const onToggleEnhancedCapture = async () => {
    if (!status.enhanced_capture_supported) {
      showToast(status.enhanced_capture_message || "当前平台不支持增强抓包");
      return;
    }
    try {
      const s = status.enhanced_capture || status.enhanced_capture_pending
        ? await api.disableEnhancedCapture()
        : await api.enableEnhancedCapture();
      setStatus(s);
      showToast(
        s.enhanced_capture_message
          || (s.enhanced_capture || s.enhanced_capture_pending
            ? s.running
              ? "增强抓包已开启"
              : "增强抓包将在代理启动后生效"
            : "增强抓包已关闭"),
      );
    } catch (e) {
      try {
        setStatus(await api.getProxyStatus());
      } catch {
        // 保留当前状态，错误信息仍会展示给用户。
      }
      showToast(`增强抓包失败: ${e}`);
    }
  };

  const onRestoreEnhancedCapture = async () => {
    try {
      const s = await api.restoreEnhancedCaptureSafe();
      setStatus(s);
      showToast(s.enhanced_capture_message || "已安全恢复增强抓包网络配置");
    } catch (e) {
      showToast(`恢复增强抓包失败: ${e}`);
    }
  };

  const onToggleSsl = async () => {
    const next = { ...settings, ssl_enabled: !status.ssl_enabled };
    try {
      const saved = await api.setSettings(next);
      setSettingsState(saved);
      setStatus((current) => ({ ...current, ssl_enabled: saved.ssl_enabled }));
      showToast(saved.ssl_enabled ? "已开启 HTTPS 解密" : "已关闭 HTTPS 解密，HTTPS 将透明转发");
    } catch (error) {
      showToast(`SSL 设置失败: ${String(error)}`);
    }
  };

  const onClear = async () => {
    try {
      await api.clearSessions();
      setSessions([]);
      setSelectedId(null);
      setCheckedIds(new Set());
      setDetail(null);
      setHostFilter(null);
      await refreshStatus();
    } catch (e) {
      showToast(`清空失败: ${e}`);
    }
  };

  const onToggleCapture = async () => {
    try {
      setStatus(await api.setCapturing(!status.capturing));
    } catch (e) {
      showToast(String(e));
    }
  };

  const onCopyCurl = async () => {
    if (!selectedId) return;
    try {
      const curl = await api.copyAsCurl(selectedId);
      await writeClipboard(curl);
      showToast("cURL 已复制");
    } catch (e) {
      showToast(String(e));
    }
  };

  const onExportHar = async () => {
    try {
      const path = await api.exportHar(selectedId ? [selectedId] : undefined);
      // if single selected, still export that one; if want all when none selected:
      showToast(`HAR 已导出: ${path}`);
    } catch (e) {
      // fallback: export all when selected export path odd
      try {
        const path = await api.exportHar();
        showToast(`HAR 已导出: ${path}`);
      } catch (e2) {
        showToast(`HAR 导出失败: ${e2}`);
      }
    }
  };

  const onRestoreNetwork = async () => {
    try {
      const s = await api.restoreSystemProxySafe();
      setStatus(s);
      showToast("已尝试恢复系统网络代理");
    } catch (e) {
      showToast(`恢复网络失败: ${e}`);
    }
  };

  const onDiagnose = async () => {
    try {
      const d = await api.diagnoseCapture();
      setDiagText(JSON.stringify(d, null, 2));
    } catch (e) {
      showToast(String(e));
    }
  };


  const onListContextAction = async (
    action: string,
    session: SessionSummary,
    ids: string[],
  ) => {
    const copy = async (text: string, ok = "已复制") => {
      if (!text) {
        showToast("无内容可复制");
        return;
      }
      await writeClipboard(text);
      showToast(ok);
    };

    try {
      switch (action) {
        case "to_workspace": {
          const result = await api.wsSessionsToRequests(ids);
          setNav("workspace");
          showToast(`已生成 ${result.api_ids.length} 个工作台请求`);
          break;
        }
        case "add_to_collection":
        case "addto_collection": {
          const tree = await api.wsGetTree();
          if (tree.collections.length === 0) {
            showToast("工作台还没有集合，请先生成新集合");
            break;
          }
          const choices = tree.collections.map((item, index) => `${index + 1}. ${item.name}`).join("\n");
          const selected = window.prompt(`输入目标集合序号：\n${choices}`, "1");
          if (selected == null) break;
          const collection = tree.collections[Number(selected) - 1];
          if (!collection) {
            showToast("集合序号无效");
            break;
          }
          const result = await api.wsSessionsToRequests(ids, collection.id);
          setNav("workspace");
          showToast(`已加入「${collection.name}」：${result.api_ids.length} 个请求`);
          break;
        }
        case "match_api": {
          const result = await api.wsMatchSessionToApi(session.id);
          const missing = result.missing_in_response.length
            ? result.missing_in_response.join("\n")
            : "无";
          const undefined = result.undefined_in_dto.length
            ? result.undefined_in_dto.join("\n")
            : "无";
          window.alert(
            `已匹配 ${result.java_ref}\n\n后端 DTO 有但实际未返回：\n${missing}\n\n实际返回但 DTO 未定义：\n${undefined}`,
          );
          showToast("已回填真实请求与响应示例");
          break;
        }
        case "copy_curl": {
          const parts: string[] = [];
          for (const id of ids.slice(0, 20)) {
            parts.push(await api.copyAsCurl(id));
          }
          await copy(parts.join("\n\n"), `已复制 ${Math.min(ids.length, 20)} 条 cURL`);
          break;
        }
        case "copy_url":
          await copy(session.url, "已复制 URL");
          break;
        case "copy_host":
          await copy(session.host, "已复制域名");
          break;
        case "copy_path":
          await copy(session.path || "/", "已复制路径");
          break;
        case "copy_remote":
          await copy(session.remote_ip || "", "已复制来源 IP");
          break;
        case "copy_client_ip":
        case "copy_client_addr":
          await copy(session.remote_ip || "", action === "copy_client_ip" ? "已复制客户端 IP" : "已复制客户端地址");
          break;
        case "copy_server_addr": {
          const parsed = new URL(session.url);
          await copy(`${parsed.hostname}:${parsed.port || (parsed.protocol === "https:" ? "443" : "80")}`, "已复制服务器地址");
          break;
        }
        case "copy_note":
          await copy(notes[session.id] || "", "已复制备注");
          break;
        case "copy_method":
          await copy(session.method, "已复制方法");
          break;
        case "copy_line":
          await copy(
            `${session.index}\t${session.method}\t${session.status ?? ""}\t${session.url}`,
            "已复制行",
          );
          break;
        case "copy_status":
          await copy(String(session.status ?? ""), "已复制状态码");
          break;
        case "copy_req_headers":
        case "copy_req_body":
        case "copy_res_headers":
        case "copy_res_body": {
          const d = await api.getSession(session.id);
          if (action === "copy_req_headers") {
            await copy(
              (d.req_headers || []).map((h) => `${h.name}: ${h.value}`).join("\n"),
              "已复制请求头",
            );
          } else if (action === "copy_req_body") {
            await copy(d.req_body_text || "", "已复制请求体");
          } else if (action === "copy_res_headers") {
            await copy(
              (d.res_headers || []).map((h) => `${h.name}: ${h.value}`).join("\n"),
              "已复制响应头",
            );
          } else {
            await copy(d.res_body_text || "", "已复制响应体");
          }
          break;
        }
        case "select_all": {
          setCheckedIds(new Set(filtered.map((s) => s.id)));
          break;
        }
        case "select_invert": {
          const next = new Set<string>();
          for (const s of filtered) {
            if (!checkedIds.has(s.id)) next.add(s.id);
          }
          setCheckedIds(next);
          break;
        }
        case "select_same_host": {
          const next = new Set(
            filtered.filter((s) => s.host === session.host).map((s) => s.id),
          );
          setCheckedIds(next);
          showToast(`已选相同域名 ${next.size} 条`);
          break;
        }
        case "select_same_path": {
          const next = new Set(
            filtered.filter((s) => s.path === session.path).map((s) => s.id),
          );
          setCheckedIds(next);
          showToast(`已选相同路径 ${next.size} 条`);
          break;
        }
        case "select_same_url": {
          const next = new Set(
            filtered.filter((s) => s.url === session.url).map((s) => s.id),
          );
          setCheckedIds(next);
          showToast(`已选相同 URL ${next.size} 条`);
          break;
        }
        case "select_reuse": {
          const next = new Set(
            filtered
              .filter((item) => item.host === session.host && item.protocol === session.protocol)
              .map((item) => item.id),
          );
          setCheckedIds(next);
          showToast(`已选相同域名与协议 ${next.size} 条`);
          break;
        }
        case "select_partial": {
          const matched = filtered
            .filter((item) => item.req_size > 0 || item.res_size > 0)
            .map((item) => item.id);
          setCheckedIds(new Set(matched));
          showToast(`已选包含正文 ${matched.length} 条`);
          break;
        }
        case "view_open_url": {
          window.open(session.url, "_blank", "noopener,noreferrer");
          break;
        }
        case "view_new_window": {
          window.open(session.url, "_blank", "noopener,noreferrer");
          break;
        }
        case "view_gen_code": {
          const current = await api.getSession(session.id);
          const headers = current.req_headers
            .filter((header) => !["host", "content-length"].includes(header.name.toLowerCase()))
            .reduce<Record<string, string>>((result, header) => ({ ...result, [header.name]: header.value }), {});
          const code = `const response = await fetch(${JSON.stringify(current.url)}, {\n  method: ${JSON.stringify(current.method)},\n  headers: ${JSON.stringify(headers, null, 2).replace(/\n/g, "\n  ")}${current.req_body_text ? `,\n  body: ${JSON.stringify(current.req_body_text)}` : ""}\n});\n\nconsole.log(await response.text());`;
          await copy(code, "JavaScript Fetch 代码已复制");
          break;
        }
        case "view_qr":
          await copy(session.url, "分享链接已复制");
          break;
        case "view_app_dir": {
          const path = await api.revealAppDir();
          showToast(`已打开应用目录: ${path}`);
          break;
        }
        case "view_focus_host":
          setHostFilter(session.host);
          setHostQuery("");
          showToast(`仅看 ${session.host}`);
          break;
        case "view_filter_host":
          setHostFilter(null);
          setHostQuery(session.host);
          showToast(`过滤 ${session.host}`);
          break;
        case "diff_req":
        case "diff_res": {
          if (ids.length < 2) {
            showToast("请先选择两条会话再进行对比");
            break;
          }
          const [left, right] = await Promise.all(ids.slice(0, 2).map((id) => api.getSession(id)));
          setDiagText(compareText(
            `#${left.index}`,
            action === "diff_req" ? formatRequest(left) : formatResponse(left),
            `#${right.index}`,
            action === "diff_req" ? formatRequest(right) : formatResponse(right),
          ));
          break;
        }
        case "export_har": {
          const path = await api.exportHar(ids);
          showToast(`HAR 已导出: ${path}`);
          break;
        }
        case "export_curl": {
          const parts: string[] = [];
          for (const id of ids.slice(0, 50)) parts.push(await api.copyAsCurl(id));
          await copy(parts.join("\n\n"), `已复制 ${Math.min(ids.length, 50)} 条 cURL`);
          break;
        }
        case "export_req":
        case "export_res":
        case "export_csv": {
          const kind = action === "export_req" ? "request" : action === "export_res" ? "response" : "csv";
          const path = await api.exportSessionContent(ids, kind);
          showToast(`已导出: ${path}`);
          break;
        }
        case "share": {
          const curls: string[] = [];
          for (const id of ids.slice(0, 20)) curls.push(await api.copyAsCurl(id));
          await copy(curls.join("\n\n"), `已复制 ${curls.length} 条分享内容`);
          break;
        }
        case "edit":
        case "resend_edit": {
          const result = await api.wsSessionsToRequests([session.id]);
          setNav("workspace");
          showToast(`已生成可编辑接口：${result.api_ids.length} 个`);
          break;
        }
        case "resend_as_is": {
          const current = await api.getSession(session.id);
          const response = await api.wsSendRequest(capturedRequestSpec(current), null, null, false);
          showToast(`重发完成：${response.status} ${response.status_text}`);
          break;
        }
        case "ssl_enable_host":
        case "ssl_disable_host": {
          const bypass = new Set(settings.ssl_bypass_hosts.map((host) => host.toLowerCase()));
          if (action === "ssl_enable_host") bypass.delete(session.host.toLowerCase());
          else bypass.add(session.host.toLowerCase());
          const saved = await api.setSettings({ ...settings, ssl_bypass_hosts: [...bypass] });
          setSettingsState(saved);
          showToast(action === "ssl_enable_host" ? `已对 ${session.host} 启用 SSL 解密` : `已对 ${session.host} 使用透明转发`);
          break;
        }
        case "mirror": {
          const current = await api.getSession(session.id);
          const contentType = current.res_headers.find((header) => header.name.toLowerCase() === "content-type")?.value ?? "text/plain";
          const nextRules: RuleSet = {
            ...rules,
            rewrites: [...rules.rewrites, {
              id: uid(),
              enabled: true,
              name: `镜像 #${current.index}`,
              match_url: current.url,
              actions: [{ mock_response: { status: current.status ?? 200, content_type: contentType, body: current.res_body_text ?? "" } }],
            }],
          };
          const saved = await api.saveRules(nextRules);
          setRules(saved);
          showToast("已创建镜像响应规则");
          break;
        }
        case "gateway_host": {
          const target = window.prompt(`将 ${session.host} 解析到`, "127.0.0.1")?.trim();
          if (!target) break;
          const nextRules: RuleSet = {
            ...rules,
            hosts: [...rules.hosts, { id: uid(), enabled: true, host: session.host, target, comment: "由会话菜单创建" }],
          };
          const saved = await api.saveRules(nextRules);
          setRules(saved);
          setNav("rules");
          showToast("Hosts 改写规则已创建");
          break;
        }
        case "gateway_map":
        case "rewrite_add": {
          const target = window.prompt("替换为完整 URL", session.url)?.trim();
          if (!target) break;
          try {
            new URL(target);
          } catch {
            showToast("请输入有效的完整 URL");
            break;
          }
          const nextRules: RuleSet = {
            ...rules,
            rewrites: [...rules.rewrites, {
              id: uid(),
              enabled: true,
              name: action === "gateway_map" ? `本地映射 ${session.host}` : `重写 #${session.index}`,
              match_url: session.url,
              actions: [{ replace_url: { value: target } }],
            }],
          };
          const saved = await api.saveRules(nextRules);
          setRules(saved);
          setNav("rules");
          showToast("URL 重写规则已创建");
          break;
        }
        case "script": {
          const result = await api.wsSessionsToRequests([session.id]);
          const apiId = result.api_ids[0];
          if (apiId) {
            const item = await api.wsGetApi(apiId);
            await api.wsSaveApi({
              ...item,
              pre_request_script: item.pre_request_script || `console.log("captured request", pm.request.url);`,
            });
          }
          setNav("workspace");
          showToast("已生成带前置脚本的工作台接口");
          break;
        }
        case "breakpoint": {
          const next = await api.setCapturing(false);
          setStatus(next);
          showToast("已暂停后续会话写入，点击继续可恢复");
          break;
        }
        case "pin_host": {
          pinHost(session.host);
          showToast(`已置顶 ${session.host}`);
          break;
        }
        case "bookmark_add": {
          setBookmarkedIds((current) => {
            const next = new Set(current);
            ids.forEach((id) => next.add(id));
            localStorage.setItem("pulsecap.session.bookmarks.v1", JSON.stringify([...next]));
            return next;
          });
          showToast(`已收藏 ${ids.length} 条会话`);
          break;
        }
        case "highlight": {
          setHighlightedIds((prev) => {
            const next = new Set(prev);
            for (const id of ids) {
              if (next.has(id)) next.delete(id);
              else next.add(id);
            }
            return next;
          });
          showToast("已切换高亮");
          break;
        }
        case "note": {
          const cur = notes[session.id] || "";
          const v = window.prompt("添加备注", cur);
          if (v == null) break;
          setNotes((prev) => {
            const next = { ...prev, [session.id]: v };
            localStorage.setItem("pulsecap.session.notes.v1", JSON.stringify(next));
            return next;
          });
          showToast(v.trim() ? "备注已保存" : "备注已清空");
          break;
        }
        case "copy_req_res": {
          const d = await api.getSession(session.id);
          const req =
            `${d.method} ${d.url}\n` +
            (d.req_headers || []).map((h) => `${h.name}: ${h.value}`).join("\n") +
            (d.req_body_text ? `\n\n${d.req_body_text}` : "");
          const res =
            `${d.status ?? ""}\n` +
            (d.res_headers || []).map((h) => `${h.name}: ${h.value}`).join("\n") +
            (d.res_body_text ? `\n\n${d.res_body_text}` : "");
          await copy(`${req}\n\n---\n\n${res}`, "已复制请求+响应");
          break;
        }
        case "delete": {
          const n = await api.removeSessions(ids);
          setSessions((prev) => prev.filter((s) => !ids.includes(s.id)));
          setCheckedIds((prev) => {
            const next = new Set(prev);
            ids.forEach((id) => next.delete(id));
            return next;
          });
          if (selectedId && ids.includes(selectedId)) {
            setSelectedId(null);
            setDetail(null);
          }
          showToast(`已删除 ${n} 条`);
          break;
        }
        default:
          showToast(`未知会话操作: ${action}`);
      }
    } catch (e) {
      showToast(String(e));
    }
  };

  const copyText = async (text: string) => {
    if (!text) return;
    await writeClipboard(text);
    showToast("已复制");
  };

  return (
    <div className="pc-shell">
      <Sidebar active={nav} onChange={setNav} running={status.running} />
      {nav === "capture" && (
        <DebugSidePanel
          sessions={sessions}
          activeHost={hostFilter}
          onSelectHost={setHostFilter}
          filter={filter}
          onFilter={setFilter}
          bookmarkedIds={bookmarkedIds}
          onSelectSession={setSelectedId}
          proto={protoFilter}
          onProto={setProtoFilter}
        />
      )}

      <div className="pc-main">
        {nav === "capture" && (
          <div className="pc-main-body">
            <DebugToolbar
              status={status}
              onToggleSsl={() => void onToggleSsl()}
              onToggleSystemProxy={onToggleSystemProxy}
              onToggleEnhancedCapture={onToggleEnhancedCapture}
              onRestoreEnhancedCapture={onRestoreEnhancedCapture}
              onStart={onStart}
              onStop={onStop}
              onToggleCapture={onToggleCapture}
              onClear={onClear}
              onEdit={() => setNav("settings")}
            />
            <DebugSubBar
              count={filtered.length}
              proto={protoFilter}
              onProto={setProtoFilter}
              tabs={debugTabs}
              activeTabId={activeDebugTabId}
              onSelectTab={(id) => {
                const target = debugTabs.find((tab) => tab.id === id);
                if (!target || id === activeDebugTabId) return;
                setDebugTabs((current) => current.map((tab) => tab.id === activeDebugTabId ? { ...tab, proto: protoFilter, filter, host: hostFilter } : tab));
                setActiveDebugTabId(id);
                setProtoFilter(target.proto);
                setFilter(target.filter);
                setHostFilter(target.host);
              }}
              onAdd={() => {
                const name = window.prompt("调试标签名称", `调试 ${debugTabs.length + 1}`)?.trim();
                if (!name) return;
                const id = `debug-${Date.now()}`;
                setDebugTabs((current) => [
                  ...current.map((tab) => tab.id === activeDebugTabId ? { ...tab, proto: protoFilter, filter, host: hostFilter } : tab),
                  { id, name, proto: "全部", filter: "", host: null },
                ]);
                setActiveDebugTabId(id);
                setProtoFilter("全部");
                setFilter("");
                setHostFilter(null);
              }}
            />
            <div className="pc-capture-list-pane">
              <SplitPane
                left={
                  <SessionList
                    sessions={filtered}
                    selectedId={selectedId}
                    checkedIds={checkedIds}
                    onSelect={setSelectedId}
                    onCheckedChange={setCheckedIds}
                    autoScroll={settings.auto_scroll}
                    highlightedIds={highlightedIds}
                    onContextAction={onListContextAction}
                  />
                }
                right={
                  <SessionDetailView
                    detail={detail}
                    onCopyCurl={onCopyCurl}
                    onExportOne={async () => {
                      if (!selectedId) return;
                      try {
                        const path = await api.exportHar([selectedId]);
                        showToast(`单条 HAR: ${path}`);
                      } catch (e) {
                        showToast(String(e));
                      }
                    }}
                  />
                }
              />
            </div>
          </div>
        )}

        {nav === "workspace" && <WorkspacePage onToast={showToast} />}

        {nav === "cert" && (
          <div className="pc-page">
          <CertPage
            fingerprint={fingerprint}
            certPath={certPath}
            certUrl={lan.cert_url}
            ready={status.cert_ready || !!fingerprint}
            installStatus={certInstall}
            busy={certBusy}
            onRefreshStatus={async () => {
              try {
                await refreshCertInstall();
                const p = await api.exportRootCert();
                setCertPath(p);
                showToast("状态已刷新");
              } catch (e) {
                showToast(String(e));
              }
            }}
            onInstall={async () => {
              setCertBusy(true);
              try {
                const st = await api.installRootCert();
                setCertInstall(st);
                showToast(st.message);
              } catch (e) {
                showToast(String(e));
                await refreshCertInstall();
              } finally {
                setCertBusy(false);
              }
            }}
            onUninstall={async () => {
              if (!window.confirm("确认从本机钥匙串卸载 PulseCap Root CA？")) return;
              setCertBusy(true);
              try {
                const st = await api.uninstallRootCert();
                setCertInstall(st);
                showToast(st.message);
              } catch (e) {
                showToast(String(e));
              } finally {
                setCertBusy(false);
              }
            }}
            onOpenKeychain={async () => {
              try {
                const msg = await api.openRootCertKeychain();
                showToast(msg);
              } catch (e) {
                showToast(String(e));
              }
            }}
            onExportFormat={async (format) => {
              setCertBusy(true);
              try {
                const path = await api.exportRootCertFile(format);
                setCertPath(path);
                showToast(`已导出 ${format.toUpperCase()}: ${path}`);
              } catch (e) {
                showToast(String(e));
              } finally {
                setCertBusy(false);
              }
            }}
            onRevealDir={async () => {
              try {
                const dir = await api.revealCertDir();
                showToast(`证书目录: ${dir}`);
              } catch (e) {
                showToast(String(e));
              }
            }}
            onCopyUrl={() => copyText(lan.cert_url)}
            onCopyFingerprint={() => copyText(fingerprint)}
          />
          </div>
        )}

        {nav === "device" && (
          <div className="pc-page">
          <DevicePage
            ips={status.lan_ips}
            port={status.port}
            certUrl={lan.cert_url}
            setupUrl={lan.setup_url}
            iosUrl={lan.ios_url}
            androidUrl={lan.android_url}
            running={status.running}
            onCopy={copyText}
            onDiagnose={onDiagnose}
          />
          </div>
        )}

        {nav === "rules" && (
          <div className="pc-page">
          <RulesPage
            rules={rules}
            onChange={setRules}
            onSave={async () => {
              try {
                const saved = await api.saveRules(rules);
                setRules(saved);
                await refreshStatus();
                showToast("规则已保存并生效");
              } catch (e) {
                showToast(String(e));
              }
            }}
          />
          </div>
        )}

        {nav === "settings" && (
          <div className="pc-page">
          <SettingsPage
            settings={settings}
            onChange={setSettingsState}
            onToast={showToast}
            onCloudPulled={async () => {
              const [nextSettings, nextRules] = await Promise.all([
                api.getSettings(),
                api.getRules(),
              ]);
              setSettingsState(nextSettings);
              setRules(nextRules);
              await refreshStatus();
            }}
            onSave={async () => {
              try {
                const s = await api.setSettings(settings);
                setSettingsState(s);
                showToast("设置已保存");
                await refreshStatus();
              } catch (e) {
                showToast(String(e));
              }
            }}
          />
          </div>
        )}
        <div className="pc-statusbar">
          <span className="inline-flex items-center gap-1.5">
            <span
              className={`w-1.5 h-1.5 rounded-full ${
                status.running ? "bg-run animate-pulse-dot" : "bg-ink-dim"
              }`}
            />
            {status.running
              ? `Proxying on ${status.lan_ips?.[0] || status.listen_addr}:${status.port}`
              : "Idle"}
          </span>
          <span className="text-ink-dim">·</span>
          <span>
            {status.system_proxy
              ? "系统代理 ON"
              : status.system_proxy_pending
                ? "系统代理待启动"
                : "系统代理 OFF"}
          </span>
          <span className="text-ink-dim">·</span>
          <span className="tabular-nums">
            共 {filtered.length}/{status.session_count} 项
            {checkedIds.size > 0 ? `（选择 ${checkedIds.size} 项）` : ""}
          </span>
          {hostFilter ? (
            <>
              <span className="text-ink-dim">·</span>
              <span className="font-mono truncate max-w-[220px]" title={hostFilter}>
                {hostFilter}
              </span>
            </>
          ) : null}
          <span className="ml-auto text-ink-dim">PulseCap</span>
        </div>
      </div>

      {toast && (
        <div className="fixed bottom-4 right-4 z-50 rounded-lg bg-surface-3/95 border border-line px-3.5 py-2.5 text-micro shadow-float backdrop-blur-md animate-toast-in">
          {toast}
        </div>
      )}

      {diagText && (
        <div className="fixed inset-0 z-50 bg-black/60 backdrop-blur-sm flex items-center justify-center p-8">
          <div className="w-full max-w-2xl max-h-[80vh] overflow-auto rounded-xl border border-line-soft bg-surface-1 shadow-float p-4">
            <div className="flex items-center mb-3">
              <div className="font-medium">抓包诊断</div>
              <button className="pc-btn-ghost ml-auto h-7" onClick={() => setDiagText(null)}>
                关闭
              </button>
            </div>
            <pre className="text-xs font-mono whitespace-pre-wrap text-ink-secondary leading-relaxed">{diagText}</pre>
          </div>
        </div>
      )}
    </div>
  );
}
