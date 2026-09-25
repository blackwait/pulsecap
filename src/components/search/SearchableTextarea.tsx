import { forwardRef, useCallback, useEffect, useImperativeHandle, useRef, type KeyboardEvent } from "react";
import { Search } from "lucide-react";
import { SmartFindBar } from "./SmartFindBar";
import { isFindHotkey, isFindNextHotkey, useSmartFind } from "./useSmartFind";

export interface SmartFindHandle {
  openFind: (seed?: string) => void;
  closeFind: () => void;
}

export const SearchableTextarea = forwardRef<
  SmartFindHandle,
  {
    value: string;
    className?: string;
    ariaLabel?: string;
    onFocus?: () => void;
    onBlur?: () => void;
  }
>(function SearchableTextarea(props, ref) {
  const areaRef = useRef<HTMLTextAreaElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const find = useSmartFind({ text: props.value, json: false, readOnly: true });

  const focusMatch = useCallback(
    (from?: number, to?: number) => {
      const el = areaRef.current;
      if (!el) return;
      const start = from ?? find.activeMatch?.from ?? 0;
      const end = to ?? find.activeMatch?.to ?? start;
      el.focus({ preventScroll: true });
      el.setSelectionRange(start, end);
      const prefix = el.value.slice(0, start);
      const line = prefix.split("\n").length;
      const lineHeight = Number.parseFloat(getComputedStyle(el).lineHeight) || 18;
      el.scrollTop = Math.max(0, (line - 4) * lineHeight);
    },
    [find.activeMatch],
  );

  useEffect(() => {
    if (!find.open || !find.activeMatch) return;
    focusMatch(find.activeMatch.from, find.activeMatch.to);
  }, [find.activeMatch, find.open, focusMatch]);

  useEffect(() => {
    if (!find.open) return;
    const timer = window.setTimeout(() => {
      inputRef.current?.focus();
      inputRef.current?.select();
    }, 20);
    return () => window.clearTimeout(timer);
  }, [find.open]);

  useImperativeHandle(
    ref,
    () => ({
      openFind: (seed?: string) => {
        const selected = areaRef.current
          ? areaRef.current.value.slice(areaRef.current.selectionStart, areaRef.current.selectionEnd)
          : "";
        find.openFind(seed || selected);
      },
      closeFind: find.closeFind,
    }),
    [find.closeFind, find.openFind],
  );

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (isFindHotkey(event)) {
      event.preventDefault();
      event.stopPropagation();
      const selected = areaRef.current
        ? areaRef.current.value.slice(areaRef.current.selectionStart, areaRef.current.selectionEnd)
        : "";
      find.openFind(selected);
      return;
    }
    if (!find.open) return;
    if (event.key === "Escape") {
      event.preventDefault();
      find.closeFind();
      return;
    }
    if (isFindNextHotkey(event)) {
      event.preventDefault();
      find.go(event.shiftKey ? -1 : 1);
    }
  };

  return (
    <div className="pc-smart-find-host h-full min-h-0 flex-1 overflow-hidden" onKeyDownCapture={onKeyDown}>
      <textarea
        ref={areaRef}
        className={props.className}
        spellCheck={false}
        readOnly
        aria-label={props.ariaLabel ?? "响应正文"}
        value={props.value}
        onFocus={props.onFocus}
        onBlur={props.onBlur}
        onChange={() => {
          /* readOnly */
        }}
      />
      {find.open ? (
        <SmartFindBar
          query={find.query}
          scope={find.options.scope}
          caseSensitive={find.options.caseSensitive}
          regex={find.options.regex}
          wholeWord={find.options.wholeWord}
          filterOn={false}
          hitsOpen={find.hitsOpen}
          jsonReady={false}
          canFilter={false}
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
          onClick={() => find.openFind()}
        >
          <Search size={13} />
        </button>
      )}
    </div>
  );
});
