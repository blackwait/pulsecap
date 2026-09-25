import React from "react";

interface ErrorBoundaryProps {
  children: React.ReactNode;
}

interface ErrorBoundaryState {
  error: Error | null;
}

/**
 * 全局错误边界：React 渲染期抛错时展示可操作的兜底界面，
 * 避免整个组件树卸载后窗口永久白屏（Tauri WebView 不会自动恢复）。
 */
export class ErrorBoundary extends React.Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error };
  }

  componentDidCatch(error: Error, info: React.ErrorInfo) {
    console.error("[PulseCap] render crashed:", error, info.componentStack);
  }

  private reloadPage = () => {
    window.location.reload();
  };

  private resetLocalState = () => {
    try {
      window.localStorage.clear();
    } catch {
      /* ignore */
    }
    window.location.reload();
  };

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;

    return (
      <div
        style={{
          position: "fixed",
          inset: 0,
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          gap: 12,
          padding: 24,
          background: "#f7f3ea",
          color: "#3b3325",
          fontFamily: "-apple-system, BlinkMacSystemFont, 'PingFang SC', sans-serif",
          textAlign: "center",
        }}
      >
        <div style={{ fontSize: 18, fontWeight: 600 }}>PulseCap 界面渲染异常</div>
        <div style={{ fontSize: 13, opacity: 0.75 }}>
          渲染进程发生错误。可以点击「重新加载」恢复，若反复出现请重启应用。
        </div>
        <pre
          style={{
            maxWidth: 720,
            maxHeight: 220,
            overflow: "auto",
            margin: 0,
            padding: 12,
            fontSize: 11,
            lineHeight: 1.5,
            textAlign: "left",
            whiteSpace: "pre-wrap",
            wordBreak: "break-all",
            background: "rgba(0,0,0,0.06)",
            borderRadius: 8,
          }}
        >
          {String(error.stack || error.message || error).slice(0, 2000)}
        </pre>
        <div style={{ display: "flex", gap: 10 }}>
          <button
            onClick={this.reloadPage}
            style={{
              padding: "8px 20px",
              fontSize: 13,
              fontWeight: 600,
              color: "#fff",
              background: "#b4552d",
              border: "none",
              borderRadius: 8,
              cursor: "pointer",
            }}
          >
            重新加载
          </button>
          <button
            onClick={this.resetLocalState}
            style={{
              padding: "8px 20px",
              fontSize: 13,
              color: "#3b3325",
              background: "transparent",
              border: "1px solid rgba(0,0,0,0.25)",
              borderRadius: 8,
              cursor: "pointer",
            }}
            title="清除 localStorage 中保存的界面状态后重新加载（不影响抓包数据与工作台数据）"
          >
            清空界面缓存并重载
          </button>
        </div>
      </div>
    );
  }
}
