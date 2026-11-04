import { useMemo, useState } from "react";
import { Check, Copy, Search, X } from "lucide-react";
import { writeClipboard } from "../../lib/clipboard";
import type { CodeSnippet } from "../../workspaceTypes";

export function CodeSnippetDialog(props: {
  snippets: CodeSnippet[];
  onClose: () => void;
}) {
  const [query, setQuery] = useState("");
  const [selectedId, setSelectedId] = useState(props.snippets[0]?.id ?? "");
  const [copied, setCopied] = useState(false);
  const [copyError, setCopyError] = useState<string | null>(null);
  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return needle
      ? props.snippets.filter((snippet) => snippet.name.toLowerCase().includes(needle))
      : props.snippets;
  }, [props.snippets, query]);
  const selected =
    props.snippets.find((snippet) => snippet.id === selectedId) ?? props.snippets[0];

  const copy = async () => {
    if (!selected) return;
    setCopied(false);
    setCopyError(null);
    try {
      await writeClipboard(selected.code);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1200);
    } catch (error) {
      setCopyError(`复制失败：${String(error)}`);
    }
  };

  return (
    <div className="fixed inset-0 z-[120] bg-black/55 flex items-center justify-center p-4">
      <div className="w-[min(920px,94vw)] h-[min(650px,88vh)] bg-surface-0 border border-line rounded shadow-2xl flex flex-col overflow-hidden">
        <div className="h-10 px-3 border-b border-line-soft flex items-center gap-2 shrink-0">
          <span className="text-[12px] font-medium">代码片段</span>
          <span className="text-[10px] text-ink-faint">{props.snippets.length} 种客户端</span>
          <button className="ml-auto pc-icon-btn" title="关闭" onClick={props.onClose}>
            <X size={14} />
          </button>
        </div>
        <div className="flex flex-1 min-h-0">
          <aside className="w-[220px] border-r border-line-soft flex flex-col min-h-0">
            <div className="p-2 border-b border-line-soft">
              <div className="relative">
                <Search size={12} className="absolute left-2 top-1/2 -translate-y-1/2 text-ink-faint" />
                <input
                  className="pc-input !h-7 !pl-7 !text-[11px]"
                  value={query}
                  onChange={(event) => setQuery(event.target.value)}
                  placeholder="搜索语言"
                  autoFocus
                />
              </div>
            </div>
            <div className="flex-1 overflow-auto py-1">
              {filtered.map((snippet) => (
                <button
                  key={snippet.id}
                  className={`w-full h-7 px-2.5 text-left text-[11px] ${
                    selected?.id === snippet.id
                      ? "bg-accent/15 text-accent"
                      : "text-ink-secondary hover:bg-white/[0.04]"
                  }`}
                  onClick={() => setSelectedId(snippet.id)}
                >
                  {snippet.name}
                </button>
              ))}
            </div>
          </aside>
          <section className="flex-1 min-w-0 flex flex-col">
            <div className="h-9 px-2.5 border-b border-line-soft flex items-center shrink-0">
              <span className="text-[11px] text-ink-muted">{selected?.name}</span>
              {copyError ? <span className="ml-2 truncate text-[10px] text-rose-500" title={copyError}>{copyError}</span> : null}
              <button disabled={!selected} className="ml-auto pc-btn-secondary !h-6 !px-2 !text-[10px]" onClick={() => void copy()}>
                {copied ? <Check size={11} /> : <Copy size={11} />}
                {copied ? "已复制" : "复制"}
              </button>
            </div>
            <pre className="flex-1 overflow-auto p-3 text-[11px] leading-relaxed font-mono text-ink-secondary whitespace-pre-wrap break-words">
              {selected?.code}
            </pre>
          </section>
        </div>
      </div>
    </div>
  );
}
