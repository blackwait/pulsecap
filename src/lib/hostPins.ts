const PIN_KEY = "pulsecap.host.pins.v1";
export const PINS_EVENT = "pulsecap:host-pins";

export function loadHostPins(): string[] {
  try {
    const raw = localStorage.getItem(PIN_KEY);
    if (!raw) return [];
    const arr = JSON.parse(raw) as string[];
    return Array.isArray(arr) ? arr.filter((x) => typeof x === "string") : [];
  } catch {
    return [];
  }
}

export function saveHostPins(pins: string[]) {
  localStorage.setItem(PIN_KEY, JSON.stringify(pins));
  window.dispatchEvent(new CustomEvent(PINS_EVENT, { detail: pins }));
}

export function toggleHostPin(host: string): string[] {
  const prev = loadHostPins();
  const next = prev.includes(host) ? prev.filter((h) => h !== host) : [...prev, host];
  saveHostPins(next);
  return next;
}

export function pinHost(host: string): string[] {
  const prev = loadHostPins();
  if (prev.includes(host)) return prev;
  const next = [...prev, host];
  saveHostPins(next);
  return next;
}
