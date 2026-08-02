const CLOUD_PREFERENCE_KEYS = [
  "pulsecap.columns.v3.visible",
  "pulsecap.columns.v3.widths",
  "pulsecap.host.pins.v1",
  "pulsecap.workspace.shortcuts.v1",
  "pulsecap.studio.sidebar.width.v1",
  "pulsecap.split.rightPx.v2",
  "pulsecap.panel.width.ivory.v1",
] as const;

export function collectCloudPreferences(): Record<string, string> {
  const preferences: Record<string, string> = {};
  for (const key of CLOUD_PREFERENCE_KEYS) {
    const value = localStorage.getItem(key);
    if (value != null) preferences[key] = value;
  }
  return preferences;
}

export function applyCloudPreferences(preferences: Record<string, string>) {
  for (const key of CLOUD_PREFERENCE_KEYS) {
    const value = preferences[key];
    if (typeof value === "string") {
      localStorage.setItem(key, value);
    } else {
      localStorage.removeItem(key);
    }
  }
  window.dispatchEvent(new CustomEvent("pulsecap:cloud-preferences"));
  window.dispatchEvent(new CustomEvent("pulsecap:host-pins"));
}
