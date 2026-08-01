import { useEffect, useMemo, useState } from "react";
import { Search, X } from "lucide-react";

export interface PaletteCommand {
  id: string;
  label: string;
  group: string;
  shortcut?: string;
  run: () => void;
}

export function CommandPalette(props: { commands: PaletteCommand[]; onClose: () => void }) {
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState(0);
  const filtered = useMemo(() => {
    const normalized = query.trim().toLowerCase();
    if (!normalized) return props.commands;
    return props.commands.filter((command) => `${command.group} ${command.label}`.toLowerCase().includes(normalized));
  }, [props.commands, query]);

  useEffect(() => setSelected(0), [query]);

  const execute = (index: number) => {
    const command = filtered[index];
    if (!command) return;
    props.onClose();
    command.run();
  };

  return (
    <div className="fixed inset-0 z-[130] flex justify-center bg-black/55 pt-[12vh]" onMouseDown={props.onClose}>
      <div className="h-fit max-h-[min(520px,72vh)] w-[min(620px,90vw)] border border-line-strong bg-surface-1 shadow-2xl" onMouseDown={(event) => event.stopPropagation()}>
        <div className="relative border-b border-line-soft">
          <Search size={15} className="absolute left-3 top-3 text-ink-faint" />
          <input
            autoFocus
            className="h-10 w-full bg-transparent pl-9 pr-10 text-[12px] text-ink-primary outline-none"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "ArrowDown") {
                event.preventDefault();
                setSelected((value) => Math.min(value + 1, filtered.length - 1));
              } else if (event.key === "ArrowUp") {
                event.preventDefault();
                setSelected((value) => Math.max(value - 1, 0));
              } else if (event.key === "Enter") {
                event.preventDefault();
                execute(selected);
              } else if (event.key === "Escape") props.onClose();
            }}
            placeholder="搜索命令或接口"
          />
          <button className="absolute right-2 top-2 p-1 text-ink-faint hover:text-ink-primary" onClick={props.onClose} title="关闭"><X size={14} /></button>
        </div>
        <div className="max-h-[460px] overflow-auto p-1">
          {filtered.map((command, index) => (
            <button
              key={command.id}
              className={`grid h-8 w-full grid-cols-[90px_1fr_auto] items-center gap-2 px-2 text-left text-[11px] ${selected === index ? "bg-accent/15 text-ink-primary" : "text-ink-secondary hover:bg-white/[0.03]"}`}
              onMouseEnter={() => setSelected(index)}
              onClick={() => execute(index)}
            >
              <span className="text-[9px] uppercase text-ink-faint">{command.group}</span>
              <span className="truncate">{command.label}</span>
              {command.shortcut ? <kbd className="text-[9px] text-ink-faint">{command.shortcut}</kbd> : null}
            </button>
          ))}
          {filtered.length === 0 ? <div className="pc-empty h-24 text-[11px]">没有匹配命令</div> : null}
        </div>
      </div>
    </div>
  );
}
