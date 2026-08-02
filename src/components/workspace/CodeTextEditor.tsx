import CodeMirror from "@uiw/react-codemirror";
import { json } from "@codemirror/lang-json";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { EditorView } from "@codemirror/view";
import { tags } from "@lezer/highlight";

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

const baseExtensions = [editorTheme];
const jsonExtensions = [editorTheme, json(), syntaxHighlighting(jsonHighlight)];

export function CodeTextEditor(props: {
  value: string;
  onChange: (value: string) => void;
  language?: "json" | "text";
  placeholder?: string;
  ariaLabel: string;
}) {
  return (
    <CodeMirror
      className="h-full min-h-0 min-w-0 flex-1 overflow-hidden"
      height="100%"
      value={props.value}
      extensions={props.language === "json" ? jsonExtensions : baseExtensions}
      placeholder={props.placeholder}
      aria-label={props.ariaLabel}
      spellCheck={false}
      basicSetup={{
        foldGutter: false,
        autocompletion: false,
        rectangularSelection: false,
        crosshairCursor: false,
        highlightSelectionMatches: true,
      }}
      onChange={props.onChange}
    />
  );
}
