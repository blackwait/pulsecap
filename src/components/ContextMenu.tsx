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
  /** 主菜单项矩形，用于桥接条 */
  anchor: DOMRect;
};

const PAD = 8;
const SUB_ESTIMATE_W = 200;
const CLOSE_DELAY_MS = 180;

export function ContextMenu(props: {
  x: number;
  y: number;
  items: CtxItem[];
  onClose: () => void;
}) {
  const menuRef = useRef<HTMLDivElement>(null);
  const subRef = useRef<HTMLDivElement>(null);
  const closeTimer = useRef<number | null>(null);
  const [pos, setPos] = useState({ left: props.x, top: props.y });
  const [sub, setSub] = useState<SubState | null>(null);

  const clearCloseTimer = () => {
    if (closeTimer.current != null) {
      window.clearTimeout(closeTimer.current);
      closeTimer.current = null;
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
    const rect = anchorEl.getBoundingClientRect();
    const menuRect = menuRef.current?.getBoundingClientRect();
    // 先按估算宽度决定左右，真正尺寸在 layout 后再钳制
    let left = rect.right - 4; // 与主菜单重叠 4px，消灭缝隙
    if (left + SUB_ESTIMATE_W > window.innerWidth - PAD) {
      left = Math.max(PAD, rect.left - SUB_ESTIMATE_W + 4);
    }
    let top = rect.top - 4;
    if (top < PAD) top = PAD;
    setSub({ key, left, top, items, anchor: rect });
    // 若主菜单本身在右侧被翻转，优先贴着主菜单右/左边缘
    if (menuRect) {
      const preferRight = menuRect.right + SUB_ESTIMATE_W < window.innerWidth - PAD;
      left = preferRight ? menuRect.right - 4 : Math.max(PAD, menuRect.left - SUB_ESTIMATE_W + 4);
      setSub({ key, left, top, items, anchor: rect });
    }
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
    let left = sub.left;
    let top = sub.top;
    if (left + r.width > window.innerWidth - PAD) {
      // 翻到主菜单左侧
      const menuRect = menuRef.current?.getBoundingClientRect();
      left = Math.max(PAD, (menuRect?.left ?? sub.anchor.left) - r.width + 4);
    }
    if (top + r.height > window.innerHeight - PAD) {
      top = Math.max(PAD, window.innerHeight - r.height - PAD);
    }
    if (left !== sub.left || top !== sub.top) {
      setSub({ ...sub, left, top });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sub?.key, sub?.items]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") props.onClose();
    };
    const onDown = (e: MouseEvent) => {
      const t = e.target as Node;
      const inMenu = menuRef.current?.contains(t);
      const inSub = subRef.current?.contains(t);
      // 桥接条也是菜单层子节点，通过 closest 判断
      const el = e.target as HTMLElement | null;
      const inBridge = !!el?.closest?.(".pc-ctx-bridge");
      if (!inMenu && !inSub && !inBridge) props.onClose();
    };
    const onScroll = () => props.onClose();
    window.addEventListener("keydown", onKey);
    window.addEventListener("mousedown", onDown, true);
    window.addEventListener("wheel", onScroll, true);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("wheel", onScroll, true);
      clearCloseTimer();
    };
  }, [props]);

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
              if (!isSubmenu) scheduleCloseSub();
              return;
            }
            openSubFor(it.key, it.children!, e.currentTarget);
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
    const subLeft = sub.left;
    const menuRight = menuRect.right;
    const menuLeft = menuRect.left;
    const opensRight = subLeft >= menuRight - 8;
    if (opensRight) {
      const left = menuRight - 2;
      const width = Math.max(8, subLeft - menuRight + 10);
      const top = Math.min(sub.anchor.top, sub.top) - 4;
      const bottom = Math.max(sub.anchor.bottom, sub.top + 40) + 4;
      return {
        left,
        top,
        width,
        height: Math.max(28, bottom - top),
      };
    }
    // 左侧展开
    const right = menuLeft + 2;
    const left = Math.min(subLeft + SUB_ESTIMATE_W, right) - 10;
    const width = Math.max(8, right - left);
    const top = Math.min(sub.anchor.top, sub.top) - 4;
    const bottom = Math.max(sub.anchor.bottom, sub.top + 40) + 4;
    return {
      left,
      top,
      width,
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
          onMouseEnter={clearCloseTimer}
          onMouseLeave={scheduleCloseSub}
        />
      ) : null}

      {sub ? (
        <div
          className="pc-ctx-menu pc-ctx-submenu"
          ref={subRef}
          style={{ left: sub.left, top: sub.top }}
          onMouseEnter={clearCloseTimer}
          onMouseLeave={scheduleCloseSub}
        >
          {renderItems(sub.items, true)}
        </div>
      ) : null}
    </div>
  );
}
