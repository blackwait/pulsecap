/** Best-effort JSON pretty printer. Returns null when input is empty or not JSON. */
export function tryFormatJson(text: string | null | undefined): string | null {
  if (text == null) return null;
  const trimmed = text.trim();
  if (!trimmed) return null;
  try {
    return JSON.stringify(JSON.parse(trimmed), null, 2);
  } catch {
    return null;
  }
}

export function isJsonContentType(contentType: string | null | undefined): boolean {
  if (!contentType) return false;
  const ct = contentType.toLowerCase();
  return ct.includes("json") || ct.includes("+json");
}

/** True when body looks like a JSON value (object/array/string/number/bool/null). */
export function looksLikeJson(text: string | null | undefined): boolean {
  if (text == null) return false;
  const trimmed = text.trim();
  if (!trimmed) return false;
  const first = trimmed[0];
  if (first !== "{" && first !== "[" && first !== '"' && first !== "t" && first !== "f" && first !== "n" && first !== "-" && !(first >= "0" && first <= "9")) {
    return false;
  }
  return tryFormatJson(trimmed) != null;
}

export function formatJsonBodyText(
  text: string | null | undefined,
  contentType?: string | null,
): string | null {
  if (!text?.trim()) return null;
  if (contentType && !isJsonContentType(contentType) && !looksLikeJson(text)) return null;
  if (!contentType && !looksLikeJson(text)) return null;
  return tryFormatJson(text);
}
