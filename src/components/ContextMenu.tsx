import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { ChevronRight } from "lucide-react";

export type CtxItem =
  | { type: "sep"; key?: string }
  | {
      type: "item";
      key: string;
      label: string;
      shortcut?: string;
      disabled?: boolean;
      danger?: boolean;
      onClick?: () => void;
      children?: CtxItem[];
    };

export function ContextMenu(props: {
  x: number;
  y: number;
  items: CtxItem[];
  onClose: () => void;
}) {
  const layerRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const subRef = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: props.x, top: props.y });
  const [sub, setSub] = useState<{
    key: string;
    left: number;
    top: number;
    items: CtxItem[];
  } | null>(null);

  useLayoutEffect(() => {
    const el = menuRef.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    const pad = 8;
    let left = props.x;
    let top = props.y;
    // 右/下溢出时以光标为锚点向左/上翻转（对齐系统右键菜单行为）
    if (left + r.width > window.innerWidth - pad) {
      left = Math.max(pad, props.x - r.width);
    }
    if (top + r.height > window.innerHeight - pad) {
      top = Math.max(pad, window.innerHeight - r.height - pad);
    }
    setPos({ left, top });
  }, [props.x, props.y, props.items]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") props.onClose();
    };
    const onDown = (e: MouseEvent) => {
      const t = e.target as Node;
      const inMenu = menuRef.current?.contains(t);
      const inSub = subRef.current?.contains(t);
      if (!inMenu && !inSub) props.onClose();
    };
    const onScroll = () => props.onClose();
    window.addEventListener("keydown", onKey);
    window.addEventListener("mousedown", onDown, true);
    window.addEventListener("wheel", onScroll, true);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("wheel", onScroll, true);
    };
  }, [props]);

  const renderItems = (
    items: CtxItem[],
    opts?: { submenu?: boolean },
  ) =>
    items.map((it, idx) => {
      if (it.type === "sep") {
        return <div key={it.key ?? `sep-${idx}`} className="pc-ctx-sep" />;
      }
      const hasKids = !!(it.children && it.children.length);
      return (
        <button
          key={it.key}
          type="button"
          disabled={it.disabled}
          className={`pc-ctx-item ${it.danger ? "pc-ctx-item-danger" : ""} ${
            sub?.key === it.key ? "pc-ctx-item-open" : ""
          }`}
          onMouseEnter={(e) => {
            if (!hasKids) {
              setSub(null);
              return;
            }
            const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
            let left = rect.right - 2;
            let top = rect.top - 4;
            // rough flip if near right edge
            if (left + 180 > window.innerWidth) left = rect.left - 180;
            if (top + 240 > window.innerHeight) top = Math.max(6, window.innerHeight - 240);
            setSub({ key: it.key, left, top, items: it.children! });
          }}
          onClick={(e) => {
            e.stopPropagation();
            if (hasKids) return;
            if (it.disabled) return;
            it.onClick?.();
            props.onClose();
          }}
        >
          <span className="truncate">{it.label}</span>
          {it.shortcut ? <span className="pc-ctx-shortcut">{it.shortcut}</span> : null}
          {hasKids ? <ChevronRight size={12} className="pc-ctx-caret" /> : null}
        </button>
      );
    });

  return (
    <div className="pc-ctx-layer" ref={layerRef}>
      <div className="pc-ctx-menu" ref={menuRef} style={{ left: pos.left, top: pos.top }}>
        {renderItems(props.items)}
      </div>
      {sub ? (
        <div
          className="pc-ctx-menu pc-ctx-submenu"
          ref={subRef}
          style={{ left: sub.left, top: sub.top }}
        >
          {renderItems(sub.items, { submenu: true })}
        </div>
      ) : null}
    </div>
  );
}
