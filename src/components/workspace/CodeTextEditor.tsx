import { forwardRef, useEffect, useImperativeHandle, useMemo, useRef, useState } from "react";
import CodeMirror from "@uiw/react-codemirror";
import { json } from "@codemirror/lang-json";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { tags } from "@lezer/highlight";
import { Search } from "lucide-react";
import { looksLikeJson } from "../../lib/jsonFormat";
import { findHighlightExtension, setFindHighlights } from "../search/findHighlight";
import { SmartFindBar } from "../search/SmartFindBar";
import type { SmartFindHandle } from "../search/SearchableTextarea";
import { isFindHotkey, isFindNextHotkey, useSmartFind } from "../search/useSmartFind";

export type { SmartFindHandle };

const editorTheme = EditorView.theme({
  "&": {
    height: "100%",
    backgroundColor: "#fffdf8",
    color: "#24211d",
  },
  "&.cm-focused": {
    outline: "none",
  },
  ".cm-scroller": {
    overflow: "auto",
    fontFamily: '"JetBrains Mono", "SFMono-Regular", Consolas, monospace',
    fontSize: "12px",
    lineHeight: "1.7",
  },
  ".cm-content": {
    minHeight: "100%",
    padding: "8px 0",
    caretColor: "#0f766e",
  },
  ".cm-line": {
    padding: "0 12px",
  },
  ".cm-gutters": {
    minWidth: "42px",
    borderRight: "1px solid #ebe6dc",
    backgroundColor: "#faf8f2",
    color: "#9a9388",
  },
  ".cm-lineNumbers .cm-gutterElement": {
    minWidth: "40px",
    padding: "0 9px 0 6px",
  },
  ".cm-activeLine, .cm-activeLineGutter": {
    backgroundColor: "#f2f7f4",
  },
  ".cm-selectionBackground, &.cm-focused .cm-selectionBackground": {
    backgroundColor: "#cfe6de !important",
  },
  ".cm-cursor, .cm-dropCursor": {
    borderLeftColor: "#0f766e",
  },
  ".cm-matchingBracket": {
    backgroundColor: "#dcece6",
    color: "#0f5f52 !important",
    outline: "1px solid #9dc9ba",
  },
});

const jsonHighlight = HighlightStyle.define([
  { tag: tags.propertyName, color: "#1d4ed8" },
  { tag: tags.string, color: "#047857" },
  { tag: tags.number, color: "#b45309" },
  { tag: tags.bool, color: "#7c3aed", fontWeight: "600" },
  { tag: tags.null, color: "#b91c1c", fontWeight: "600" },
  { tag: [tags.punctuation, tags.bracket], color: "#625d55" },
  { tag: tags.invalid, color: "#dc2626", textDecoration: "underline wavy" },
]);

const baseExtensions = [editorTheme, ...findHighlightExtension];
const jsonExtensions = [editorTheme, json(), syntaxHighlighting(jsonHighlight), ...findHighlightExtension];
const readOnlyBaseExtensions = [
  ...baseExtensions,
  EditorState.readOnly.of(true),
];
const readOnlyJsonExtensions = [
  ...jsonExtensions,
  EditorState.readOnly.of(true),
];

export const CodeTextEditor = forwardRef<
  SmartFindHandle,
  {
    value: string;
    onChange: (value: string) => void;
    language?: "json" | "text";
    placeholder?: string;
    ariaLabel: string;
    onBlur?: () => void;
    readOnly?: boolean;
    lineNumbers?: boolean;
    enableFind?: boolean;
  }
>(function CodeTextEditor(props, ref) {
  const enableFind = props.enableFind !== false;
  const viewRef = useRef<EditorView | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const [viewTick, setViewTick] = useState(0);
  // looksLikeJson 会全量 JSON.parse，缓存结果避免每次渲染重复解析大文本
  const jsonLike = useMemo(
    () => props.language === "json" || looksLikeJson(props.value),
    [props.language, props.value],
  );
  const find = useSmartFind({
    text: props.value,
    json: jsonLike,
    readOnly: !!props.readOnly,
  });

  const extensions = props.language === "json"
    ? props.readOnly
      ? readOnlyJsonExtensions
      : jsonExtensions
    : props.readOnly
      ? readOnlyBaseExtensions
      : baseExtensions;

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const docLen = view.state.doc.length;
    const highlights = find.open
      ? find.matches
          .map((match, index) => ({
            from: Math.max(0, Math.min(match.from, docLen)),
            to: Math.max(0, Math.min(match.to, docLen)),
            active: index === find.activeIndex,
          }))
          .filter((item) => item.to > item.from)
      : [];
    const active = find.open ? find.activeMatch : null;
    const from = active ? Math.max(0, Math.min(active.from, docLen)) : 0;
    const to = active ? Math.max(0, Math.min(active.to, docLen)) : 0;
    const effects = [
      setFindHighlights.of(highlights),
      ...(active && to > from ? [EditorView.scrollIntoView(from, { y: "center" as const })] : []),
    ];
    if (active && to > from) {
      view.dispatch({ selection: { anchor: from, head: to }, effects });
    } else {
      view.dispatch({ effects });
    }
  }, [find.activeIndex, find.activeMatch, find.matches, find.open, find.displayText, viewTick]);

  useEffect(() => {
    if (!find.open) return;
    const timer = window.setTimeout(() => {
      inputRef.current?.focus();
      inputRef.current?.select();
    }, 20);
    return () => window.clearTimeout(timer);
  }, [find.open]);

  const seedFromEditor = () => {
    const view = viewRef.current;
    if (!view || view.state.selection.main.empty) return "";
    return view.state.doc.sliceString(view.state.selection.main.from, view.state.selection.main.to);
  };

  useImperativeHandle(
    ref,
    () => ({
      openFind: (seed?: string) => find.openFind(seed || seedFromEditor()),
      closeFind: find.closeFind,
    }),
    [find.closeFind, find.openFind],
  );

  const editor = (
    <CodeMirror
      className="h-full min-h-0 min-w-0 flex-1 overflow-hidden"
      height="100%"
      value={props.readOnly ? find.displayText : props.value}
      extensions={extensions}
      placeholder={props.placeholder}
      aria-label={props.ariaLabel}
      spellCheck={false}
      basicSetup={{
        lineNumbers: props.lineNumbers ?? true,
        foldGutter: false,
        autocompletion: false,
        rectangularSelection: false,
        crosshairCursor: false,
        searchKeymap: false,
        highlightSelectionMatches: !props.readOnly && !find.open,
      }}
      onCreateEditor={(view) => {
        viewRef.current = view;
        setViewTick((value) => value + 1);
      }}
      onChange={(value) => {
        if (!props.readOnly) props.onChange(value);
      }}
      onBlur={props.onBlur}
    />
  );

  if (!enableFind) return editor;

  return (
    <div
      className="pc-smart-find-host h-full min-h-0 min-w-0 flex-1 overflow-hidden"
      onKeyDownCapture={(event) => {
        if (isFindHotkey(event)) {
          event.preventDefault();
          event.stopPropagation();
          find.openFind(seedFromEditor());
          return;
        }
        if (!find.open) return;
        if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          find.closeFind();
          return;
        }
        if (isFindNextHotkey(event)) {
          event.preventDefault();
          event.stopPropagation();
          find.go(event.shiftKey ? -1 : 1);
        }
      }}
    >
      {editor}
      {find.open ? (
        <SmartFindBar
          query={find.query}
          scope={find.options.scope}
          caseSensitive={find.options.caseSensitive}
          regex={find.options.regex}
          wholeWord={find.options.wholeWord}
          filterOn={find.filterOn}
          hitsOpen={find.hitsOpen}
          jsonReady={find.jsonReady}
          canFilter={!!props.readOnly && find.jsonReady && !!find.query.trim()}
          matches={find.matches}
          activeIndex={find.activeIndex}
          error={find.error}
          truncated={find.truncated}
          inputRef={inputRef}
          onQuery={find.setQuery}
          onScope={find.setScope}
          onToggle={find.toggle}
          onPrev={() => find.go(-1)}
          onNext={() => find.go(1)}
          onJump={find.jumpTo}
          onClose={find.closeFind}
        />
      ) : (
        <button
          type="button"
          className="pc-smart-find-fab"
          title="搜索（Ctrl/Cmd+F）"
          onClick={() => find.openFind(seedFromEditor())}
        >
          <Search size={13} />
        </button>
      )}
    </div>
  );
});
