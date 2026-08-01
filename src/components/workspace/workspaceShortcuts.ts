export type WorkspaceShortcutId =
  | "palette"
  | "send"
  | "save"
  | "close_tab"
  | "next_tab"
  | "previous_tab"
  | "cancel"
  | "new_collection"
  | "search_replace"
  | "protocols"
  | "mock_server"
  | "show_collections"
  | "show_environments"
  | "show_history"
  | "show_cookies"
  | "shortcut_settings";

export type WorkspaceShortcuts = Record<WorkspaceShortcutId, string>;

export const defaultWorkspaceShortcuts: WorkspaceShortcuts = {
  palette: "mod+k",
  send: "mod+enter",
  save: "mod+s",
  close_tab: "mod+w",
  next_tab: "ctrl+tab",
  previous_tab: "ctrl+shift+tab",
  cancel: "mod+.",
  new_collection: "mod+shift+n",
  search_replace: "mod+shift+f",
  protocols: "mod+shift+p",
  mock_server: "",
  show_collections: "",
  show_environments: "",
  show_history: "mod+shift+h",
  show_cookies: "",
  shortcut_settings: "",
};

const storageKey = "pulsecap.workspace.shortcuts.v1";

export function loadWorkspaceShortcuts(): WorkspaceShortcuts {
  try {
    const saved = JSON.parse(localStorage.getItem(storageKey) ?? "{}") as Partial<WorkspaceShortcuts>;
    return { ...defaultWorkspaceShortcuts, ...saved };
  } catch {
    return { ...defaultWorkspaceShortcuts };
  }
}

export function saveWorkspaceShortcuts(value: WorkspaceShortcuts) {
  localStorage.setItem(storageKey, JSON.stringify(value));
}

export function shortcutFromEvent(event: KeyboardEvent | React.KeyboardEvent): string {
  const parts: string[] = [];
  if (event.metaKey || event.ctrlKey) parts.push(event.metaKey ? "mod" : "ctrl");
  if (event.altKey) parts.push("alt");
  if (event.shiftKey) parts.push("shift");
  const key = event.key.toLowerCase();
  if (!["meta", "control", "alt", "shift"].includes(key)) parts.push(key === " " ? "space" : key);
  return parts.join("+");
}

export function matchesShortcut(event: KeyboardEvent, shortcut: string): boolean {
  if (!shortcut) return false;
  return shortcutFromEvent(event) === shortcut;
}

export function shortcutLabel(shortcut: string): string {
  const isMac = typeof navigator !== "undefined" && /mac/i.test(navigator.platform);
  return shortcut
    .split("+")
    .map((part) => {
      if (part === "mod") return isMac ? "Cmd" : "Ctrl";
      if (part === "ctrl") return "Ctrl";
      if (part === "alt") return isMac ? "Option" : "Alt";
      if (part === "shift") return "Shift";
      if (part === "enter") return "Enter";
      if (part === "tab") return "Tab";
      if (part === "space") return "Space";
      return part.toUpperCase();
    })
    .join(" + ");
}
