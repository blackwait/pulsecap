import { useCallback, useEffect, useMemo, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import {
  filterJsonText,
  findMatches,
  indexJson,
  type FindMatch,
  type FindOptions,
  type FindResult,
  type FindScope,
} from "../../lib/smartFind";

const OPTIONS_KEY = "pulsecap.smart-find.options.v1";

export interface SmartFindState {
  open: boolean;
  query: string;
  options: FindOptions;
  filterOn: boolean;
  hitsOpen: boolean;
  activeIndex: number;
  matches: FindMatch[];
  error: string | null;
  truncated: boolean;
  displayText: string;
  jsonReady: boolean;
  activeMatch: FindMatch | null;
  openFind: (seed?: string) => void;
  closeFind: () => void;
  setQuery: (query: string) => void;
  setScope: (scope: FindScope) => void;
  toggle: (key: "caseSensitive" | "regex" | "wholeWord" | "filterOn" | "hitsOpen") => void;
  go: (delta: number) => void;
  jumpTo: (index: number) => void;
}

function loadSavedOptions(): Pick<FindOptions, "caseSensitive" | "regex" | "wholeWord" | "scope"> {
  try {
    const saved = JSON.parse(localStorage.getItem(OPTIONS_KEY) ?? "{}") as Partial<FindOptions>;
    return {
      caseSensitive: !!saved.caseSensitive,
      regex: !!saved.regex,
      wholeWord: !!saved.wholeWord,
      scope: saved.scope === "key" || saved.scope === "value" || saved.scope === "path" ? saved.scope : "all",
    };
  } catch {
    return {
      caseSensitive: false,
      regex: false,
      wholeWord: false,
      scope: "all",
    };
  }
}

export function useSmartFind(args: { text: string; json: boolean; readOnly?: boolean }): SmartFindState {
  const saved = useMemo(loadSavedOptions, []);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [caseSensitive, setCaseSensitive] = useState(saved.caseSensitive);
  const [regex, setRegex] = useState(saved.regex);
  const [wholeWord, setWholeWord] = useState(saved.wholeWord);
  const [scope, setScope] = useState<FindScope>(saved.scope);
  const [filterOn, setFilterOn] = useState(false);
  const [hitsOpen, setHitsOpen] = useState(false);
  const [activeIndex, setActiveIndex] = useState(0);

  const options = useMemo<FindOptions>(
    () => ({ query, caseSensitive, regex, wholeWord, scope }),
    [query, caseSensitive, regex, wholeWord, scope],
  );

  useEffect(() => {
    localStorage.setItem(
      OPTIONS_KEY,
      JSON.stringify({ caseSensitive, regex, wholeWord, scope }),
    );
  }, [caseSensitive, regex, wholeWord, scope]);

  // JSON 索引与匹配扫描都只在搜索条打开时执行，
  // 避免大响应体在每次渲染时被全量解析
  const sourceIndex = useMemo(
    () => (open && args.json ? indexJson(args.text) : null),
    [open, args.json, args.text],
  );
  const jsonReady = !!sourceIndex?.ok;
  const canFilter = !!args.readOnly && jsonReady && !!query.trim();
  const filteredText = useMemo(() => {
    if (!filterOn || !canFilter) return null;
    return filterJsonText(args.text, options);
  }, [args.text, canFilter, filterOn, options]);

  const displayText = filteredText ?? args.text;
  const displayIndex = useMemo(() => {
    if (!jsonReady) return null;
    if (filteredText) return indexJson(filteredText);
    return sourceIndex;
  }, [filteredText, jsonReady, sourceIndex]);

  const result = useMemo<FindResult>(
    () =>
      open
        ? findMatches(displayText, options, displayIndex)
        : { matches: [], error: null, truncated: false },
    [open, displayIndex, displayText, options],
  );

  useEffect(() => {
    setActiveIndex((current) => {
      if (result.matches.length === 0) return 0;
      return Math.min(current, result.matches.length - 1);
    });
  }, [result.matches.length, displayText, query, scope, caseSensitive, regex, wholeWord, filterOn]);

  const activeMatch = result.matches[activeIndex] ?? null;

  const openFind = useCallback((seed?: string) => {
    setOpen(true);
    if (seed && seed.trim()) setQuery(seed.trim().slice(0, 300));
  }, []);

  const closeFind = useCallback(() => {
    setOpen(false);
    setHitsOpen(false);
    setFilterOn(false);
  }, []);

  const go = useCallback(
    (delta: number) => {
      setOpen(true);
      setActiveIndex((current) => {
        const total = result.matches.length;
        if (total === 0) return 0;
        return (current + delta + total) % total;
      });
    },
    [result.matches.length],
  );

  const jumpTo = useCallback((index: number) => {
    setOpen(true);
    setHitsOpen(true);
    setActiveIndex(index);
  }, []);

  const toggle = useCallback((key: "caseSensitive" | "regex" | "wholeWord" | "filterOn" | "hitsOpen") => {
    if (key === "caseSensitive") setCaseSensitive((value) => !value);
    if (key === "regex") setRegex((value) => !value);
    if (key === "wholeWord") setWholeWord((value) => !value);
    if (key === "filterOn") setFilterOn((value) => !value);
    if (key === "hitsOpen") setHitsOpen((value) => !value);
  }, []);

  return {
    open,
    query,
    options,
    filterOn: filterOn && canFilter,
    hitsOpen,
    activeIndex,
    matches: result.matches,
    error: result.error,
    truncated: result.truncated,
    displayText,
    jsonReady,
    activeMatch,
    openFind,
    closeFind,
    setQuery,
    setScope,
    toggle,
    go,
    jumpTo,
  };
}

export function isFindHotkey(event: KeyboardEvent | ReactKeyboardEvent): boolean {
  if (isComposingEvent(event)) return false;
  const key = event.key.toLowerCase();
  return key === "f" && (event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey;
}

export function isFindNextHotkey(event: KeyboardEvent | ReactKeyboardEvent): boolean {
  if (isComposingEvent(event)) return false;
  if (event.key === "F3") return true;
  const key = event.key.toLowerCase();
  return key === "g" && (event.metaKey || event.ctrlKey) && !event.altKey;
}

function isComposingEvent(event: KeyboardEvent | ReactKeyboardEvent): boolean {
  if ("nativeEvent" in event) return event.nativeEvent.isComposing;
  return event.isComposing;
}
