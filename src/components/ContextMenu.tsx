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

type SubState = {
  key: string;
  left: number;
  top: number;
  items: CtxItem[];
  anchor: DOMRect;
  side: "left" | "right";
};

const PAD = 8;
const SUB_ESTIMATE_W = 200;
const SUB_OVERLAP = 4;
const CLOSE_DELAY_MS = 320;
const SWITCH_DELAY_MS = 280;

export function ContextMenu(props: {
  x: number;
  y: number;
  items: CtxItem[];
  onClose: () => void;
}) {
  const menuRef = useRef<HTMLDivElement>(null);
  const subRef = useRef<HTMLDivElement>(null);
  const closeTimer = useRef<number | null>(null);
  const switchTimer = useRef<number | null>(null);
  const [pos, setPos] = useState({ left: props.x, top: props.y });
  const [sub, setSub] = useState<SubState | null>(null);

  const clearCloseTimer = () => {
    if (closeTimer.current != null) {
      window.clearTimeout(closeTimer.current);
      closeTimer.current = null;
    }
  };

  const clearSwitchTimer = () => {
    if (switchTimer.current != null) {
      window.clearTimeout(switchTimer.current);
      switchTimer.current = null;
    }
  };

  const scheduleCloseSub = () => {
    clearCloseTimer();
    closeTimer.current = window.setTimeout(() => {
      setSub(null);
      closeTimer.current = null;
    }, CLOSE_DELAY_MS);
  };

  const openSubFor = (key: string, items: CtxItem[], anchorEl: HTMLElement) => {
    clearCloseTimer();
    clearSwitchTimer();
    const rect = anchorEl.getBoundingClientRect();
    const menuRect = menuRef.current?.getBoundingClientRect();
    const canOpenRight = (menuRect?.right ?? rect.right) + SUB_ESTIMATE_W <= window.innerWidth - PAD;
    const side = canOpenRight ? "right" : "left";
    const left = side === "right"
      ? (menuRect?.right ?? rect.right) - SUB_OVERLAP
      : Math.max(PAD, (menuRect?.left ?? rect.left) - SUB_ESTIMATE_W + SUB_OVERLAP);
    const top = Math.max(PAD, rect.top - SUB_OVERLAP);
    setSub({ key, left, top, items, anchor: rect, side });
  };

  const scheduleOpenSubFor = (key: string, items: CtxItem[], anchorEl: HTMLElement) => {
    clearCloseTimer();
    clearSwitchTimer();
    if (!sub || sub.key === key) {
      openSubFor(key, items, anchorEl);
      return;
    }
    // 斜向移入当前子菜单时会短暂经过其他一级项，延迟切换可避免菜单被抢走。
    switchTimer.current = window.setTimeout(() => {
      openSubFor(key, items, anchorEl);
    }, SWITCH_DELAY_MS);
  };

  useLayoutEffect(() => {
    const el = menuRef.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    let left = props.x;
    let top = props.y;
    if (left + r.width > window.innerWidth - PAD) {
      left = Math.max(PAD, props.x - r.width);
    }
    if (top + r.height > window.innerHeight - PAD) {
      top = Math.max(PAD, window.innerHeight - r.height - PAD);
    }
    setPos({ left, top });
  }, [props.x, props.y, props.items]);

  // 子菜单打开后按真实尺寸防溢出
  useLayoutEffect(() => {
    if (!sub || !subRef.current) return;
    const r = subRef.current.getBoundingClientRect();
    const menuRect = menuRef.current?.getBoundingClientRect();
    if (!menuRect) return;
    let side = sub.side;
    if (side === "right" && menuRect.right + r.width - SUB_OVERLAP > window.innerWidth - PAD) {
      side = "left";
    } else if (side === "left" && menuRect.left - r.width + SUB_OVERLAP < PAD) {
      side = "right";
    }
    let left = side === "right"
      ? menuRect.right - SUB_OVERLAP
      : menuRect.left - r.width + SUB_OVERLAP;
    let top = sub.top;
    left = Math.min(Math.max(PAD, left), window.innerWidth - r.width - PAD);
    if (top + r.height > window.innerHeight - PAD) {
      top = Math.max(PAD, window.innerHeight - r.height - PAD);
    }
    if (left !== sub.left || top !== sub.top || side !== sub.side) {
      setSub((current) => current?.key === sub.key ? { ...current, left, top, side } : current);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sub?.key, sub?.items]);

  // 全局监听只认 props.onClose；hover 子菜单的重渲染不应反复重注册 keydown/mousedown/wheel
  const onCloseRef = useRef(props.onClose);
  onCloseRef.current = props.onClose;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onCloseRef.current();
    };
    const onDown = (e: MouseEvent) => {
      const t = e.target as Node;
      const inMenu = menuRef.current?.contains(t);
      const inSub = subRef.current?.contains(t);
      // 桥接条也是菜单层子节点，通过 closest 判断
      const el = e.target as HTMLElement | null;
      const inBridge = !!el?.closest?.(".pc-ctx-bridge");
      if (!inMenu && !inSub && !inBridge) onCloseRef.current();
    };
    const onScroll = (e: WheelEvent) => {
      const target = e.target as Node;
      if (menuRef.current?.contains(target) || subRef.current?.contains(target)) return;
      onCloseRef.current();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("mousedown", onDown, true);
    window.addEventListener("wheel", onScroll, true);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("wheel", onScroll, true);
      clearCloseTimer();
      clearSwitchTimer();
    };
  }, []);

  const renderItems = (items: CtxItem[], isSubmenu = false) =>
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
              if (!isSubmenu) {
                clearSwitchTimer();
                scheduleCloseSub();
              }
              return;
            }
            scheduleOpenSubFor(it.key, it.children!, e.currentTarget);
          }}
          onMouseLeave={() => {
            // 离开项时不立刻关，给移动到子菜单的时间；由桥接/子菜单 hover 取消关闭
            if (hasKids || !isSubmenu) scheduleCloseSub();
          }}
          onClick={(e) => {
            e.stopPropagation();
            if (hasKids) {
              // 点击带下级的项：固定打开子菜单
              openSubFor(it.key, it.children!, e.currentTarget);
              return;
            }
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

  // 主菜单与子菜单之间的不可见桥接，防止鼠标移入空隙时点穿到列表
  const bridgeStyle = (() => {
    if (!sub || !menuRef.current) return null;
    const menuRect = menuRef.current.getBoundingClientRect();
    const subRect = subRef.current?.getBoundingClientRect();
    if (!subRect) return null;
    const menuRight = menuRect.right;
    const menuLeft = menuRect.left;
    if (sub.side === "right") {
      const left = Math.min(menuRight, subRect.left) - SUB_OVERLAP;
      const right = Math.max(menuRight, subRect.left) + SUB_OVERLAP;
      const top = Math.min(sub.anchor.top, subRect.top) - SUB_OVERLAP;
      const bottom = Math.max(sub.anchor.bottom, subRect.bottom) + SUB_OVERLAP;
      return {
        left,
        top,
        width: Math.max(8, right - left),
        height: Math.max(28, bottom - top),
      };
    }
    const left = Math.min(subRect.right, menuLeft) - SUB_OVERLAP;
    const right = Math.max(subRect.right, menuLeft) + SUB_OVERLAP;
    const top = Math.min(sub.anchor.top, subRect.top) - SUB_OVERLAP;
    const bottom = Math.max(sub.anchor.bottom, subRect.bottom) + SUB_OVERLAP;
    return {
      left,
      top,
      width: Math.max(8, right - left),
      height: Math.max(28, bottom - top),
    };
  })();

  return (
    <div className="pc-ctx-layer">
      <div
        className="pc-ctx-menu"
        ref={menuRef}
        style={{ left: pos.left, top: pos.top }}
        onMouseEnter={clearCloseTimer}
      >
        {renderItems(props.items, false)}
      </div>

      {sub && bridgeStyle ? (
        <div
          className="pc-ctx-bridge"
          style={{
            left: bridgeStyle.left,
            top: bridgeStyle.top,
            width: bridgeStyle.width,
            height: bridgeStyle.height,
          }}
          onMouseEnter={() => {
            clearCloseTimer();
            clearSwitchTimer();
          }}
          onMouseLeave={scheduleCloseSub}
        />
      ) : null}

      {sub ? (
        <div
          className="pc-ctx-menu pc-ctx-submenu"
          ref={subRef}
          style={{ left: sub.left, top: sub.top }}
          onMouseEnter={() => {
            clearCloseTimer();
            clearSwitchTimer();
          }}
          onMouseLeave={scheduleCloseSub}
        >
          {renderItems(sub.items, true)}
        </div>
      ) : null}
    </div>
  );
}
