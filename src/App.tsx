import { useCallback, useEffect, useMemo, useState } from "react";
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
  session_count: 0,
  capturing: true,
  cert_ready: false,
  lan_ips: [],
  host_rule_count: 0,
  rewrite_rule_count: 0,
};

const emptyLan: LanInfo = {
  ips: [],
  port: 9080,
  cert_url: "",
  setup_url: "",
  ios_url: "",
  android_url: "",
};

export default function App() {
  const [nav, setNav] = useState<NavKey>("capture");
  const [ssl, setSsl] = useState(true);
  const [status, setStatus] = useState<ProxyStatus>(emptyStatus);
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [checkedIds, setCheckedIds] = useState<Set<string>>(new Set());
  const [highlightedIds, setHighlightedIds] = useState<Set<string>>(new Set());
  const [notes, setNotes] = useState<Record<string, string>>({});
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
      .then((u) => unsubs.push(u));
    api.onProxyStatus((s) => setStatus(s)).then((u) => unsubs.push(u));
    api.onProxyError((msg) => showToast(msg)).then((u) => unsubs.push(u));
    return () => unsubs.forEach((u) => u());
  }, [refreshLan, refreshCertInstall, showToast]);

  useEffect(() => {
    if (!selectedId) {
      setDetail(null);
      return;
    }
    api
      .getSession(selectedId)
      .then(setDetail)
      .catch(() => setDetail(null));
  }, [selectedId, sessions]);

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
        const ct = ""; // summary 无 content-type，用 url/path/protocol 近似
        switch (protoFilter) {
          case "HTTP":
            if (!(p.includes("http") || url.startsWith("http"))) return false;
            break;
          case "WebSocket":
            if (!(p.includes("ws") || url.startsWith("ws"))) return false;
            break;
          case "SSE":
            if (!(path.includes("sse") || url.includes("event-stream") || p.includes("sse"))) return false;
            break;
          case "HTTP1":
            if (!(p.includes("http/1") || p === "http/1.1" || p === "http/1.0")) return false;
            break;
          case "HTTP2":
            if (!(p.includes("http/2") || p.includes("h2"))) return false;
            break;
          case "JSON":
            if (!(url.includes(".json") || path.endsWith(".json") || path.includes("json"))) return false;
            break;
          case "文本":
            if (!(path.endsWith(".txt") || path.endsWith(".csv") || path.endsWith(".log"))) return false;
            break;
          case "HTML":
            if (!(path.endsWith(".html") || path.endsWith(".htm") || url.includes("text/html"))) return false;
            break;
          case "图片":
            if (!(/\.(png|jpe?g|gif|webp|svg|ico|bmp)(\?|$)/i.test(path) || /\.(png|jpe?g|gif|webp|svg|ico|bmp)(\?|$)/i.test(url))) return false;
            break;
          case "媒体":
            if (!(/\.(mp4|webm|mp3|m4a|wav|mov|m3u8)(\?|$)/i.test(path) || /\.(mp4|webm|mp3|m4a|wav|mov|m3u8)(\?|$)/i.test(url))) return false;
            break;
          case "二进制":
            if (!(/\.(bin|dat|wasm|exe|dmg|zip|gz|apk)(\?|$)/i.test(path))) return false;
            break;
          default:
            break;
        }
        void ct;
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
      showToast("代理已启动");
    } catch (e) {
      showToast(`启动失败: ${e}`);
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
      const s = status.system_proxy
        ? await api.disableSystemProxy()
        : await api.enableSystemProxy();
      setStatus(s);
      showToast(s.system_proxy ? "系统代理已开启" : "系统代理已关闭");
    } catch (e) {
      showToast(`系统代理失败: ${e}`);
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
        case "add_to_collection": {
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
          await copy(session.remote_ip || "", "已复制服务器IP");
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
        case "view_open_url": {
          window.open(session.url, "_blank", "noopener,noreferrer");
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
        case "pin_host": {
          pinHost(session.host);
          showToast(`已置顶 ${session.host}`);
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
          setNotes((prev) => ({ ...prev, [session.id]: v }));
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
          showToast(`暂不支持: ${action}`);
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
        />
      )}

      <div className="pc-main">
        {nav === "capture" && (
          <div className="pc-main-body">
            <DebugToolbar
              status={status}
              ssl={ssl}
              onToggleSsl={() => {
                setSsl((v) => !v);
                showToast(ssl ? "已关闭 SSL 解密（仅界面开关）" : "已开启 SSL 解密");
              }}
              onToggleSystemProxy={onToggleSystemProxy}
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
              onAdd={() => showToast("暂不支持多标签")}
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
          <span>{status.system_proxy ? "系统代理 ON" : "系统代理 OFF"}</span>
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
