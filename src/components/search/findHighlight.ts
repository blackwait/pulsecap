import { StateEffect, StateField } from "@codemirror/state";
import { Decoration, EditorView, type DecorationSet } from "@codemirror/view";

export interface FindHighlight {
  from: number;
  to: number;
  active: boolean;
}

export const setFindHighlights = StateEffect.define<FindHighlight[]>();

const matchMark = Decoration.mark({ class: "cm-smart-find-match" });
const activeMark = Decoration.mark({ class: "cm-smart-find-active" });

export const findHighlightField = StateField.define<DecorationSet>({
  create() {
    return Decoration.none;
  },
  update(value, tr) {
    let next = value.map(tr.changes);
    for (const effect of tr.effects) {
      if (!effect.is(setFindHighlights)) continue;
      const incoming = effect.value
        .filter((item) => item.to > item.from)
        .sort((a, b) => a.from - b.from || Number(b.active) - Number(a.active) || a.to - b.to);
      // 输入已按 from 升序，只与最后一个保留项比较即可判重叠，避免 O(n²) 全量扫描
      const unique: FindHighlight[] = [];
      for (const item of incoming) {
        const last = unique[unique.length - 1];
        if (last && item.from < last.to) continue;
        unique.push(item);
      }
      const marks = unique.map((item) => (item.active ? activeMark : matchMark).range(item.from, item.to));
      next = Decoration.set(marks, true);
    }
    return next;
  },
  provide: (field) => EditorView.decorations.from(field),
});

export const findHighlightTheme = EditorView.baseTheme({
  ".cm-smart-find-match": {
    backgroundColor: "rgba(245, 158, 11, 0.28)",
    borderRadius: "2px",
  },
  ".cm-smart-find-active": {
    backgroundColor: "rgba(234, 88, 12, 0.42)",
    outline: "1px solid #c2410c",
    borderRadius: "2px",
  },
});

export const findHighlightExtension = [findHighlightField, findHighlightTheme];
