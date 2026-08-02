import { useEffect, useRef, useState } from "react";
import { Replace, Search, X } from "lucide-react";
import * as api from "../../lib/tauri";
import type { WorkspaceSearchMatch, WorkspaceTree } from "../../workspaceTypes";

export function SearchReplaceDialog(props: {
  tree: WorkspaceTree;
  onClose: () => void;
  onChanged: () => Promise<void>;
  onOpenApi: (id: string) => Promise<void>;
  onReveal: (kind: string, id: string) => void;
  onToast: (message: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [replacement, setReplacement] = useState("");
  const [collectionId, setCollectionId] = useState("");
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [results, setResults] = useState<WorkspaceSearchMatch[]>([]);
  const [searching, setSearching] = useState(false);
  const [replacing, setReplacing] = useState(false);
  const searchVersion = useRef(0);

  useEffect(() => {
    const version = ++searchVersion.current;
    if (!query.trim()) {
      setResults([]);
      setSearching(false);
      return;
    }
    const timer = window.setTimeout(() => {
      setSearching(true);
      void api
        .wsSearchWorkspace(query, collectionId || null, caseSensitive)
        .then((next) => {
          if (searchVersion.current === version) setResults(next);
        })
        .catch((error) => {
          if (searchVersion.current === version) props.onToast(String(error));
        })
        .finally(() => {
          if (searchVersion.current === version) setSearching(false);
        });
    }, 180);
    return () => window.clearTimeout(timer);
  }, [caseSensitive, collectionId, props.onToast, query]);

  const replaceAll = async () => {
    if (!query || results.length === 0) return;
    if (!window.confirm(`将在 ${results.length} 个字段中执行替换。该操作不可撤销，确认继续？`)) return;
    setReplacing(true);
    try {
      const result = await api.wsReplaceWorkspace(query, replacement, collectionId || null, caseSensitive);
      await props.onChanged();
      const next = await api.wsSearchWorkspace(query, collectionId || null, caseSensitive);
      setResults(next);
      props.onToast(`已替换 ${result.changed} 处内容`);
    } catch (error) {
      props.onToast(String(error));
    } finally {
      setReplacing(false);
    }
  };

  const openResult = async (item: WorkspaceSearchMatch) => {
    try {
      if (item.kind === "api") await props.onOpenApi(item.id);
      else props.onReveal(item.kind, item.id);
    } catch (error) {
      props.onToast(`打开搜索结果失败：${String(error)}`);
    }
  };

  return (
    <div className="fixed inset-0 z-[120] flex items-center justify-center bg-black/55" onMouseDown={props.onClose}>
      <div className="flex h-[min(620px,82vh)] w-[min(760px,90vw)] flex-col border border-line-strong bg-surface-1 shadow-2xl" onMouseDown={(event) => event.stopPropagation()}>
        <div className="flex h-10 items-center border-b border-line-soft px-3">
          <Replace size={14} className="mr-2 text-accent" />
          <span className="text-[12px] font-semibold">跨集合搜索替换</span>
          <button className="ml-auto p-1 text-ink-faint hover:text-ink-primary" onClick={props.onClose} title="关闭">
            <X size={15} />
          </button>
        </div>
        <div className="grid shrink-0 grid-cols-[1fr_1fr_160px] gap-2 border-b border-line-soft p-3">
          <label>
            <span className="mb-1 block text-[10px] text-ink-faint">搜索</span>
            <div className="relative">
              <Search size={12} className="absolute left-2 top-2 text-ink-faint" />
              <input autoFocus className="pc-input !h-7 !pl-7 !text-[11px]" disabled={replacing} value={query} onChange={(event) => setQuery(event.target.value)} />
            </div>
          </label>
          <label>
            <span className="mb-1 block text-[10px] text-ink-faint">替换为</span>
            <input className="pc-input !h-7 !text-[11px]" disabled={replacing} value={replacement} onChange={(event) => setReplacement(event.target.value)} />
          </label>
          <label>
            <span className="mb-1 block text-[10px] text-ink-faint">范围</span>
            <select className="pc-input !h-7 !text-[11px]" disabled={replacing} value={collectionId} onChange={(event) => setCollectionId(event.target.value)}>
              <option value="">全部集合</option>
              {props.tree.collections.map((collection) => <option key={collection.id} value={collection.id}>{collection.name}</option>)}
            </select>
          </label>
          <label className="col-span-2 flex items-center gap-2 text-[10px] text-ink-secondary">
            <input type="checkbox" checked={caseSensitive} disabled={replacing} onChange={(event) => setCaseSensitive(event.target.checked)} />
            区分大小写
          </label>
          <button className="pc-btn-primary !h-7 justify-center" disabled={!query.trim() || !results.length || searching || replacing} onClick={() => void replaceAll()}>
            <Replace size={12} /> {replacing ? "替换中" : "全部替换"}
          </button>
        </div>
        <div className="flex h-8 shrink-0 items-center border-b border-line-soft px-3 text-[10px] text-ink-faint">
          {searching ? "正在搜索" : `${results.length} 个匹配字段`}
        </div>
        <div className="min-h-0 flex-1 overflow-auto">
          {results.map((item, index) => (
            <button
              key={`${item.kind}-${item.id}-${item.field}-${index}`}
              className="grid w-full grid-cols-[72px_150px_110px_1fr] gap-2 border-b border-line-soft px-3 py-2 text-left text-[10px] hover:bg-white/[0.03]"
              disabled={replacing}
              onClick={() => void openResult(item)}
            >
              <span className="uppercase text-ink-faint">{item.kind}</span>
              <span className="truncate text-ink-secondary">{item.name}</span>
              <span className="truncate font-mono text-accent/80">{item.field}</span>
              <span className="truncate font-mono text-ink-faint">{item.preview}</span>
            </button>
          ))}
          {!searching && query.trim() && results.length === 0 ? <div className="pc-empty h-full text-[11px]">没有匹配内容</div> : null}
        </div>
      </div>
    </div>
  );
}
