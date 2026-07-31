import { writeText as tauriWriteText } from "@tauri-apps/plugin-clipboard-manager";

const isTauri = () =>
  typeof window !== "undefined" &&
  // @ts-expect-error tauri 注入的全局标记
  (window.__TAURI_INTERNALS__ != null || window.__TAURI__ != null);

/**
 * 复制文本到剪贴板。
 * Tauri 桌面端优先走原生剪贴板插件，绕过 WKWebView 对 navigator.clipboard
 * 的权限限制（NotAllowedError）；浏览器环境回退到 Clipboard API 与
 * 隐藏 textarea + execCommand("copy")。
 */
export async function writeClipboard(text: string): Promise<void> {
  if (!text) return;

  // Tauri 桌面端：原生剪贴板，最稳妥
  if (isTauri()) {
    try {
      await tauriWriteText(text);
      return;
    } catch {
      /* 退回浏览器方案 */
    }
  }

  // 首选异步 Clipboard API
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      return;
    }
  } catch {
    /* 继续走回退方案 */
  }

  // 回退：临时 textarea + execCommand
  // WKWebView（Tauri macOS）对 off-screen / opacity:0 / readonly 的元素常拒绝复制，
  // 因此保持元素处于视口内、可编辑、几乎不可见（1px），提升 execCommand 成功率。
  try {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.contentEditable = "true";
    ta.style.position = "fixed";
    ta.style.left = "0";
    ta.style.top = "0";
    ta.style.width = "1px";
    ta.style.height = "1px";
    ta.style.padding = "0";
    ta.style.margin = "0";
    ta.style.border = "none";
    ta.style.outline = "none";
    ta.style.boxShadow = "none";
    ta.style.background = "transparent";
    document.body.appendChild(ta);

    const selection = window.getSelection();
    const savedRange =
      selection && selection.rangeCount > 0 ? selection.getRangeAt(0) : null;

    ta.focus();
    ta.select();
    // iOS/WKWebView 兼容：用 Range 明确选区
    try {
      const range = document.createRange();
      range.selectNodeContents(ta);
      selection?.removeAllRanges();
      selection?.addRange(range);
      ta.setSelectionRange(0, text.length);
    } catch {
      /* 部分环境不支持，忽略 */
    }

    const ok = document.execCommand("copy");
    document.body.removeChild(ta);

    // 还原用户原有选区
    if (savedRange && selection) {
      selection.removeAllRanges();
      selection.addRange(savedRange);
    }
    if (ok) return;
  } catch {
    /* fallthrough */
  }

  // 最后再尝试一次 Clipboard API（某些环境二次调用可成功）
  try {
    await navigator.clipboard.writeText(text);
    return;
  } catch {
    throw new Error("复制失败：当前环境不允许写入剪贴板");
  }
}
