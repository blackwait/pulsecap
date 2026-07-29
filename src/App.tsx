import { useCallback, useEffect, useMemo, useState } from "react";
import { Sidebar } from "./components/Sidebar";
import { Toolbar } from "./components/Toolbar";
import { SessionList } from "./components/SessionList";
import { SplitPane } from "./components/SplitPane";
import { SessionDetailView } from "./components/SessionDetail";
import { CertPage } from "./components/CertPage";
import { DevicePage } from "./components/DevicePage";
import { SettingsPage } from "./components/SettingsPage";
import { RulesPage } from "./components/RulesPage";
import * as api from "./lib/tauri";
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
  const [status, setStatus] = useState<ProxyStatus>(emptyStatus);
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [checkedIds, setCheckedIds] = useState<Set<string>>(new Set());
  const [detail, setDetail] = useState<SessionDetail | null>(null);
  const [filter, setFilter] = useState("");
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
    if (!q) return sessions;
    return sessions.filter((s) => {
      return (
        s.method.toLowerCase().includes(q) ||
        s.host.toLowerCase().includes(q) ||
        s.path.toLowerCase().includes(q) ||
        s.url.toLowerCase().includes(q) ||
        String(s.status ?? "").includes(q) ||
        s.source.toLowerCase().includes(q) ||
        (s.process_name || "").toLowerCase().includes(q)
      );
    });
  }, [sessions, filter]);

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
      await navigator.clipboard.writeText(curl);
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

  const copyText = async (text: string) => {
    if (!text) return;
    await navigator.clipboard.writeText(text);
    showToast("已复制");
  };

  return (
    <div className="pc-shell">
      <Sidebar active={nav} onChange={setNav} running={status.running} />

      <div className="pc-main">
        {nav === "capture" && (
          <div className="pc-main-body">
            <Toolbar
              status={status}
              filter={filter}
              onFilter={setFilter}
              onStart={onStart}
              onStop={onStop}
              onToggleSystemProxy={onToggleSystemProxy}
              onClear={onClear}
              onToggleCapture={onToggleCapture}
              onExportHar={async () => {
                try {
                  // 无选中时导出全部；有选中仅导出选中（更符合调试习惯可再加菜单，这里：按住更简单导出全部）
                  const path = await api.exportHar();
                  showToast(`HAR 已导出: ${path}`);
                } catch (e) {
                  showToast(`HAR 导出失败: ${e}`);
                }
              }}
              onDiagnose={onDiagnose}
              onRestoreNetwork={onRestoreNetwork}
              checkedCount={checkedIds.size}
              onExportChecked={async () => {
                if (checkedIds.size === 0) return;
                try {
                  const path = await api.exportHar([...checkedIds]);
                  showToast(`已导出 ${checkedIds.size} 条: ${path}`);
                } catch (e) {
                  showToast(String(e));
                }
              }}
              onCopyCheckedCurl={async () => {
                if (checkedIds.size === 0) return;
                try {
                  const ids = [...checkedIds];
                  const parts: string[] = [];
                  for (const id of ids.slice(0, 20)) {
                    parts.push(await api.copyAsCurl(id));
                  }
                  const extra =
                    ids.length > 20
                      ? `\n# ... 另有 ${ids.length - 20} 条未复制`
                      : "";
                  await navigator.clipboard.writeText(parts.join("\n\n") + extra);
                  showToast(`已复制 ${Math.min(ids.length, 20)} 条 cURL`);
                } catch (e) {
                  showToast(String(e));
                }
              }}
              onClearChecked={() => setCheckedIds(new Set())}
            />
            <SplitPane
              left={
                <SessionList
                  sessions={filtered}
                  selectedId={selectedId}
                  checkedIds={checkedIds}
                  onSelect={setSelectedId}
                  onCheckedChange={setCheckedIds}
                  autoScroll={settings.auto_scroll}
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
        )}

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
              ? `Listening ${status.listen_addr}:${status.port}`
              : "Idle"}
          </span>
          <span className="text-ink-dim">·</span>
          <span>{status.system_proxy ? "System Proxy ON" : "System Proxy OFF"}</span>
          <span className="text-ink-dim">·</span>
          <span className="tabular-nums">{status.session_count} sessions</span>
          {status.lan_ips?.[0] ? (
            <>
              <span className="text-ink-dim">·</span>
              <span className="font-mono">{status.lan_ips[0]}</span>
            </>
          ) : null}
          <span className="ml-auto text-ink-dim">PulseCap · MITM</span>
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
