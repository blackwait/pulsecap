import { ChevronDown, ChevronUp, Filter, Search, X } from "lucide-react";
import type { Ref } from "react";
import type { FindMatch, FindScope } from "../../lib/smartFind";

export function SmartFindBar(props: {
  query: string;
  scope: FindScope;
  caseSensitive: boolean;
  regex: boolean;
  wholeWord: boolean;
  filterOn: boolean;
  hitsOpen: boolean;
  jsonReady: boolean;
  canFilter: boolean;
  matches: FindMatch[];
  activeIndex: number;
  error: string | null;
  truncated: boolean;
  inputRef?: Ref<HTMLInputElement>;
  onQuery: (query: string) => void;
  onScope: (scope: FindScope) => void;
  onToggle: (key: "caseSensitive" | "regex" | "wholeWord" | "filterOn" | "hitsOpen") => void;
  onPrev: () => void;
  onNext: () => void;
  onJump: (index: number) => void;
  onClose: () => void;
}) {
  const total = props.matches.length;
  const current = total === 0 ? 0 : props.activeIndex + 1;
  const visibleHits = props.matches.slice(0, 40);

  return (
    <div className="pc-smart-find" role="search" onMouseDown={(event) => event.stopPropagation()}>
      <div className="pc-smart-find-row">
        <Search size={13} className="pc-smart-find-icon" />
        <input
          ref={props.inputRef}
          className="pc-smart-find-input"
          value={props.query}
          placeholder={props.jsonReady ? "搜索键、值或路径，如 data.userId" : "搜索正文"}
          spellCheck={false}
          autoComplete="off"
          aria-label="搜索正文"
          onChange={(event) => props.onQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              event.stopPropagation();
              if (event.shiftKey) props.onPrev();
              else props.onNext();
            } else if (event.key === "Escape") {
              event.preventDefault();
              event.stopPropagation();
              props.onClose();
            } else if (event.key === "ArrowDown" && props.hitsOpen && total > 0) {
              event.preventDefault();
              props.onNext();
            } else if (event.key === "ArrowUp" && props.hitsOpen && total > 0) {
              event.preventDefault();
              props.onPrev();
            }
          }}
        />
        <button
          type="button"
          className="pc-smart-find-count"
          title="匹配列表"
          onClick={() => props.onToggle("hitsOpen")}
        >
          {props.error ? props.error : total ? `${current}/${total}` : "无匹配"}
        </button>
        <button type="button" className="pc-smart-find-icon-btn" title="上一个（Shift+Enter）" onClick={props.onPrev}>
          <ChevronUp size={13} />
        </button>
        <button type="button" className="pc-smart-find-icon-btn" title="下一个（Enter）" onClick={props.onNext}>
          <ChevronDown size={13} />
        </button>
        <button
          type="button"
          className={`pc-smart-find-chip ${props.caseSensitive ? "is-on" : ""}`}
          title="区分大小写"
          onClick={() => props.onToggle("caseSensitive")}
        >
          Aa
        </button>
        <button
          type="button"
          className={`pc-smart-find-chip ${props.regex ? "is-on" : ""}`}
          title="正则"
          onClick={() => props.onToggle("regex")}
        >
          .*
        </button>
        <button
          type="button"
          className={`pc-smart-find-chip ${props.wholeWord ? "is-on" : ""}`}
          title="全词匹配"
          onClick={() => props.onToggle("wholeWord")}
        >
          W
        </button>
        {props.jsonReady ? (
          <select
            className="pc-smart-find-scope"
            value={props.scope}
            title="搜索范围"
            onChange={(event) => props.onScope(event.target.value as FindScope)}
          >
            <option value="all">智能</option>
            <option value="key">仅键</option>
            <option value="value">仅值</option>
            <option value="path">路径</option>
          </select>
        ) : null}
        {props.canFilter ? (
          <button
            type="button"
            className={`pc-smart-find-chip ${props.filterOn ? "is-on" : ""}`}
            title="只保留命中的 JSON 节点"
            onClick={() => props.onToggle("filterOn")}
          >
            <Filter size={11} />
            过滤
          </button>
        ) : null}
        <button type="button" className="pc-smart-find-icon-btn" title="关闭（Esc）" onClick={props.onClose}>
          <X size={13} />
        </button>
      </div>
      {props.truncated ? (
        <div className="pc-smart-find-hint">匹配过多，仅显示前 {props.matches.length} 条</div>
      ) : props.filterOn ? (
        <div className="pc-smart-find-hint">已按命中路径折叠 JSON，关闭过滤可恢复全文</div>
      ) : null}
      {props.hitsOpen && visibleHits.length > 0 ? (
        <div className="pc-smart-find-hits" role="listbox" aria-label="匹配列表">
          {visibleHits.map((match, index) => (
            <button
              key={`${match.from}-${match.to}-${index}`}
              type="button"
              role="option"
              aria-selected={index === props.activeIndex}
              className={`pc-smart-find-hit ${index === props.activeIndex ? "is-active" : ""}`}
              onClick={() => props.onJump(index)}
            >
              <span className="pc-smart-find-hit-kind">{kindLabel(match)}</span>
              <span className="pc-smart-find-hit-path">{match.path || "正文"}</span>
              <span className="pc-smart-find-hit-preview">{match.preview}</span>
            </button>
          ))}
          {total > visibleHits.length ? (
            <div className="pc-smart-find-hint">还有 {total - visibleHits.length} 条，用 Enter 继续跳转</div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}

function kindLabel(match: FindMatch): string {
  if (match.kind === "key") return "键";
  if (match.kind === "value") return "值";
  return "文";
}
