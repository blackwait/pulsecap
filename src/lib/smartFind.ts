/** PulseCap 正文智能搜索：全文 / JSON 键值 / 路径，供工作台返回和抓包详情共用。 */

export const MAX_FIND_MATCHES = 2000;
export const MAX_FIND_SCAN = 1_500_000;

export type FindScope = "all" | "key" | "value" | "path";

export interface FindOptions {
  query: string;
  caseSensitive: boolean;
  regex: boolean;
  wholeWord: boolean;
  scope: FindScope;
}

export interface FindMatch {
  from: number;
  to: number;
  path: string;
  kind: "key" | "value" | "text";
  preview: string;
}

export interface JsonSpan {
  path: string;
  kind: "key" | "value";
  from: number;
  to: number;
  text: string;
}

export interface JsonIndex {
  ok: boolean;
  spans: JsonSpan[];
}

export interface FindResult {
  matches: FindMatch[];
  error: string | null;
  truncated: boolean;
}

export const defaultFindOptions: FindOptions = {
  query: "",
  caseSensitive: false,
  regex: false,
  wholeWord: false,
  scope: "all",
};

const IDENT = /^[A-Za-z_][\w$]*$/;
const PATH_QUERY = /^\$?\.?[A-Za-z_][\w$]*(\.[A-Za-z_][\w$]*|\[\d+\])+$/;

export function looksLikePathQuery(query: string): boolean {
  const trimmed = query.trim();
  if (!trimmed || trimmed.length > 180) return false;
  if (trimmed.startsWith("$.")) return true;
  return PATH_QUERY.test(trimmed);
}

export function normalizePath(path: string): string {
  return path
    .trim()
    .replace(/^\$\.?/, "")
    .replace(/\[(\d+)\]/g, ".$1")
    .replace(/^\./, "");
}

export function joinJsonPath(parent: string, key: string): string {
  const piece = IDENT.test(key) ? key : JSON.stringify(key);
  if (!parent || parent === "$") return piece;
  return IDENT.test(key) ? `${parent}.${piece}` : `${parent}[${piece}]`;
}

export function pathMatches(path: string, query: string, caseSensitive: boolean): boolean {
  const p = normalizePath(path);
  const q = normalizePath(query);
  if (!q) return false;
  const left = caseSensitive ? p : p.toLowerCase();
  const right = caseSensitive ? q : q.toLowerCase();
  return left === right || left.startsWith(`${right}.`) || left.endsWith(`.${right}`) || left.includes(`.${right}.`);
}

export function compileNeedle(options: FindOptions): { test: (value: string) => boolean; error: string | null } {
  const raw = options.query;
  if (!raw) return { test: () => false, error: null };

  if (options.regex) {
    try {
      const flags = options.caseSensitive ? "u" : "iu";
      const source = options.wholeWord ? `(^|[^\\p{L}\\p{N}_])(?:${raw})(?=$|[^\\p{L}\\p{N}_])` : raw;
      const re = new RegExp(source, flags);
      return { test: (value) => re.test(value), error: null };
    } catch {
      return { test: () => false, error: "正则无效" };
    }
  }

  const needle = options.caseSensitive ? raw : raw.toLowerCase();
  return {
    test: (value) => {
      const hay = options.caseSensitive ? value : value.toLowerCase();
      if (!options.wholeWord) return hay.includes(needle);
      return hasWholeWord(hay, needle);
    },
    error: null,
  };
}

export function findMatches(text: string, options: FindOptions, jsonIndex: JsonIndex | null): FindResult {
  const query = options.query;
  if (!query) return { matches: [], error: null, truncated: false };

  const compiled = compileNeedle(options);
  if (compiled.error) return { matches: [], error: compiled.error, truncated: false };

  const scan = text.length > MAX_FIND_SCAN ? text.slice(0, MAX_FIND_SCAN) : text;
  const truncatedDoc = text.length > MAX_FIND_SCAN;
  const smartPath = options.scope === "all" && !!jsonIndex?.ok && looksLikePathQuery(query);
  const scope: FindScope = smartPath ? "path" : options.scope;

  const matches: FindMatch[] = [];
  let truncated = truncatedDoc;

  if (jsonIndex?.ok && (scope === "key" || scope === "value" || scope === "path" || smartPath)) {
    collectJsonMatches(matches, jsonIndex.spans, query, options, compiled.test, scope);
  }

  if (scope === "all") {
    collectTextMatches(matches, scan, query, options);
  }

  matches.sort((a, b) => a.from - b.from || a.to - b.to);
  const deduped = dedupeMatches(matches);
  if (jsonIndex?.ok) annotateWithJsonPath(deduped, jsonIndex.spans);
  if (deduped.length > MAX_FIND_MATCHES) {
    return { matches: deduped.slice(0, MAX_FIND_MATCHES), error: null, truncated: true };
  }
  return { matches: deduped, error: null, truncated };
}

export function indexJson(text: string): JsonIndex {
  const trimmed = text.trim();
  if (!trimmed || (trimmed[0] !== "{" && trimmed[0] !== "[")) {
    return { ok: false, spans: [] };
  }
  const spans: JsonSpan[] = [];
  const walker = new JsonWalker(text, spans);
  try {
    walker.skipWs();
    if (!walker.parseValue("$")) return { ok: false, spans: [] };
    walker.skipWs();
    if (walker.i !== text.length && walker.i < text.length) {
      /* trailing whitespace already skipped; leftover non-ws means invalid */
      walker.skipWs();
      if (walker.i < text.length) return { ok: false, spans: [] };
    }
    return { ok: true, spans };
  } catch {
    return { ok: false, spans: [] };
  }
}

export function filterJsonText(text: string, options: FindOptions): string | null {
  const query = options.query.trim();
  if (!query) return null;
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return null;
  }
  const compiled = compileNeedle(options);
  if (compiled.error) return null;
  const smartPath = options.scope === "all" && looksLikePathQuery(query);
  const scope: FindScope = smartPath ? "path" : options.scope;
  const filtered = filterNode(value, "$", query, options, compiled.test, scope);
  if (filtered === undefined) return null;
  return JSON.stringify(filtered, null, 2);
}

function filterNode(
  value: unknown,
  path: string,
  query: string,
  options: FindOptions,
  test: (value: string) => boolean,
  scope: FindScope,
): unknown | undefined {
  if (Array.isArray(value)) {
    const next = value
      .map((item, index) => filterNode(item, `${path}[${index}]`, query, options, test, scope))
      .filter((item) => item !== undefined);
    if (next.length > 0) return next;
    return primitiveHit(path, undefined, value, query, options, test, scope) ? value : undefined;
  }
  if (value && typeof value === "object") {
    const out: Record<string, unknown> = {};
    for (const [key, child] of Object.entries(value as Record<string, unknown>)) {
      const childPath = joinJsonPath(path, key);
      if (scope === "key" && test(key)) {
        out[key] = child;
        continue;
      }
      const kept = filterNode(child, childPath, query, options, test, scope);
      if (kept !== undefined) out[key] = kept;
    }
    if (Object.keys(out).length > 0) return out;
    return primitiveHit(path, undefined, value, query, options, test, scope) ? value : undefined;
  }
  return primitiveHit(path, lastPathKey(path), value, query, options, test, scope) ? value : undefined;
}

function primitiveHit(
  path: string,
  key: string | undefined,
  value: unknown,
  query: string,
  options: FindOptions,
  test: (value: string) => boolean,
  scope: FindScope,
): boolean {
  const valueText = stringifyLeaf(value);
  if (scope === "path") return pathMatches(path, query, options.caseSensitive);
  if (scope === "key") return key ? test(key) : false;
  if (scope === "value") return test(valueText);
  return test(valueText) || (key ? test(key) : false) || pathMatches(path, query, options.caseSensitive);
}

function stringifyLeaf(value: unknown): string {
  if (typeof value === "string") return value;
  if (value === null) return "null";
  return JSON.stringify(value);
}

function lastPathKey(path: string): string | undefined {
  const normalized = normalizePath(path);
  if (!normalized) return undefined;
  const parts = normalized.split(".");
  return parts[parts.length - 1];
}

function annotateWithJsonPath(matches: FindMatch[], spans: JsonSpan[]) {
  if (!spans.length) return;
  // spans 与 matches 都按文档位置升序且互不重叠，双指针推进即可，
  // 避免对每个 match 全量扫描 spans 的 O(matches × spans) 复杂度
  let spanIndex = 0;
  for (const match of matches) {
    while (spanIndex + 1 < spans.length && spans[spanIndex + 1].from <= match.from) {
      spanIndex += 1;
    }
    const hit = spans[spanIndex];
    if (hit.from > match.from) continue;
    const covering = match.to <= hit.to ? hit : undefined;
    const target = covering ?? hit;
    if (!match.path) match.path = target.path;
    if (match.kind === "text") match.kind = target.kind;
    if (covering) match.preview = clipPreview(covering.text);
  }
}

function collectJsonMatches(
  matches: FindMatch[],
  spans: JsonSpan[],
  query: string,
  options: FindOptions,
  test: (value: string) => boolean,
  scope: FindScope,
) {
  for (const span of spans) {
    if (matches.length >= MAX_FIND_MATCHES) break;
    let hit = false;
    if (scope === "path") {
      hit = span.kind === "value" && pathMatches(span.path, query, options.caseSensitive);
    } else if (scope === "key") {
      hit = span.kind === "key" && test(span.text);
    } else if (scope === "value") {
      hit = span.kind === "value" && test(span.text);
    }
    if (!hit) continue;
    matches.push({
      from: span.from,
      to: span.to,
      path: span.path,
      kind: span.kind,
      preview: clipPreview(span.text),
    });
  }
}

function collectTextMatches(matches: FindMatch[], text: string, query: string, options: FindOptions) {
  if (options.regex) {
    let re: RegExp;
    try {
      const flags = `${options.caseSensitive ? "" : "i"}gu`;
      const source = options.wholeWord ? `(^|[^\\p{L}\\p{N}_])(${query})(?=$|[^\\p{L}\\p{N}_])` : query;
      re = new RegExp(source, flags);
    } catch {
      return;
    }
    let captured: RegExpExecArray | null;
    while ((captured = re.exec(text)) !== null) {
      const full = captured[0];
      const inner = captured[2];
      const offset = inner != null ? full.indexOf(inner) : 0;
      const from = captured.index + offset;
      const to = from + (inner != null ? inner.length : full.length);
      if (to <= from) {
        if (re.lastIndex === captured.index) re.lastIndex += 1;
        continue;
      }
      matches.push({
        from,
        to,
        path: "",
        kind: "text",
        preview: clipPreview(text.slice(Math.max(0, from - 24), Math.min(text.length, to + 24))),
      });
      if (matches.length >= MAX_FIND_MATCHES) break;
      if (re.lastIndex === captured.index) re.lastIndex += 1;
    }
    return;
  }

  const needle = options.caseSensitive ? query : query.toLowerCase();
  if (!needle) return;
  const hay = options.caseSensitive ? text : text.toLowerCase();
  let from = 0;
  while (from < hay.length) {
    const index = hay.indexOf(needle, from);
    if (index < 0) break;
    const to = index + needle.length;
    if (!options.wholeWord || hasWholeWordAt(hay, index, to)) {
      matches.push({
        from: index,
        to,
        path: "",
        kind: "text",
        preview: clipPreview(text.slice(Math.max(0, index - 24), Math.min(text.length, to + 24))),
      });
      if (matches.length >= MAX_FIND_MATCHES) break;
    }
    from = index + Math.max(1, needle.length);
  }
}

function dedupeMatches(matches: FindMatch[]): FindMatch[] {
  const seen = new Set<string>();
  const out: FindMatch[] = [];
  for (const match of matches) {
    const key = `${match.from}:${match.to}`;
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(match);
  }
  return out;
}

function hasWholeWord(hay: string, needle: string): boolean {
  let from = 0;
  while (from < hay.length) {
    const index = hay.indexOf(needle, from);
    if (index < 0) return false;
    if (hasWholeWordAt(hay, index, index + needle.length)) return true;
    from = index + 1;
  }
  return false;
}

function hasWholeWordAt(hay: string, from: number, to: number): boolean {
  const left = from === 0 ? "" : hay[from - 1];
  const right = to >= hay.length ? "" : hay[to];
  return !isWordChar(left) && !isWordChar(right);
}

function isWordChar(char: string): boolean {
  if (!char) return false;
  return /[\p{L}\p{N}_]/u.test(char);
}

function clipPreview(value: string): string {
  const flat = value.replace(/\s+/g, " ").trim();
  return flat.length > 80 ? `${flat.slice(0, 79)}…` : flat;
}

class JsonWalker {
  i = 0;
  constructor(
    private readonly text: string,
    private readonly spans: JsonSpan[],
  ) {}

  skipWs() {
    const { text } = this;
    while (this.i < text.length) {
      const c = text.charCodeAt(this.i);
      if (c === 32 || c === 9 || c === 10 || c === 13) this.i += 1;
      else break;
    }
  }

  parseValue(path: string): boolean {
    this.skipWs();
    const c = this.text[this.i];
    if (c === '"') {
      const parsed = this.parseString();
      if (!parsed) return false;
      this.spans.push({ path, kind: "value", from: parsed.from, to: parsed.to, text: parsed.value });
      return true;
    }
    if (c === "{") return this.parseObject(path);
    if (c === "[") return this.parseArray(path);
    if (c === "t" || c === "f" || c === "n" || c === "-" || (c >= "0" && c <= "9")) {
      const from = this.i;
      if (!this.consumeLiteral()) return false;
      this.spans.push({
        path,
        kind: "value",
        from,
        to: this.i,
        text: this.text.slice(from, this.i),
      });
      return true;
    }
    return false;
  }

  parseObject(path: string): boolean {
    this.i += 1;
    this.skipWs();
    if (this.text[this.i] === "}") {
      this.i += 1;
      return true;
    }
    while (this.i < this.text.length) {
      this.skipWs();
      if (this.text[this.i] !== '"') return false;
      const key = this.parseString();
      if (!key) return false;
      const childPath = joinJsonPath(path, key.value);
      this.spans.push({ path: childPath, kind: "key", from: key.from, to: key.to, text: key.value });
      this.skipWs();
      if (this.text[this.i] !== ":") return false;
      this.i += 1;
      if (!this.parseValue(childPath)) return false;
      this.skipWs();
      const next = this.text[this.i];
      if (next === ",") {
        this.i += 1;
        continue;
      }
      if (next === "}") {
        this.i += 1;
        return true;
      }
      return false;
    }
    return false;
  }

  parseArray(path: string): boolean {
    this.i += 1;
    this.skipWs();
    if (this.text[this.i] === "]") {
      this.i += 1;
      return true;
    }
    let index = 0;
    while (this.i < this.text.length) {
      if (!this.parseValue(`${path}[${index}]`)) return false;
      this.skipWs();
      const next = this.text[this.i];
      if (next === ",") {
        this.i += 1;
        index += 1;
        continue;
      }
      if (next === "]") {
        this.i += 1;
        return true;
      }
      return false;
    }
    return false;
  }

  parseString(): { from: number; to: number; value: string } | null {
    const from = this.i;
    this.i += 1;
    let value = "";
    const { text } = this;
    while (this.i < text.length) {
      const c = text[this.i];
      if (c === '"') {
        this.i += 1;
        return { from, to: this.i, value };
      }
      if (c === "\\") {
        const next = text[this.i + 1];
        if (next === "u" && this.i + 5 < text.length) {
          const hex = text.slice(this.i + 2, this.i + 6);
          const code = Number.parseInt(hex, 16);
          if (Number.isNaN(code)) return null;
          value += String.fromCharCode(code);
          this.i += 6;
          continue;
        }
        const map: Record<string, string> = {
          '"': '"',
          "\\": "\\",
          "/": "/",
          b: "\b",
          f: "\f",
          n: "\n",
          r: "\r",
          t: "\t",
        };
        if (next == null) return null;
        value += map[next] ?? next;
        this.i += 2;
        continue;
      }
      if (c === "\n") return null;
      value += c;
      this.i += 1;
    }
    return null;
  }

  consumeLiteral(): boolean {
    const { text } = this;
    if (text.startsWith("true", this.i)) {
      this.i += 4;
      return true;
    }
    if (text.startsWith("false", this.i)) {
      this.i += 5;
      return true;
    }
    if (text.startsWith("null", this.i)) {
      this.i += 4;
      return true;
    }
    const slice = text.slice(this.i);
    const matched = slice.match(/^-?(0|[1-9]\d*)(\.\d+)?([eE][+-]?\d+)?/);
    if (!matched) return false;
    this.i += matched[0].length;
    return true;
  }
}
