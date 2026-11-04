import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";

/** 水平可拖拽分栏（左主列表 + 右检查器），PulseCap 调试台分栏 */
export function SplitPane(props: {
  left: ReactNode;
  right: ReactNode;
  /** 右侧初始宽度占比 0-1 */
  initialRightRatio?: number;
  minLeft?: number;
  minRight?: number;
  storageKey?: string;
}) {
  const containerRef = useRef<HTMLDivElement>(null);
  const dragging = useRef(false);
  const [rightPx, setRightPx] = useState<number | null>(null);

  const minLeft = props.minLeft ?? 320;
  const minRight = props.minRight ?? 300;
  const key = props.storageKey ?? "pulsecap.split.rightPx.v3";

  useEffect(() => {
    const el = containerRef.current;
    const apply = (px: number) => {
      if (!el) {
        setRightPx(px);
        return;
      }
      const total = el.clientWidth || 1200;
      const clamped = Math.max(minRight, Math.min(Math.max(total - minLeft, minRight), px));
      setRightPx(clamped);
    };

    const saved = Number(localStorage.getItem(key) || 0);
    if (saved > 200) {
      apply(saved);
      return;
    }
    const ratio = props.initialRightRatio ?? 0.32;
    const total = el?.clientWidth || 1200;
    apply(Math.round(total * ratio));
  }, [key, minLeft, minRight, props.initialRightRatio]);

  useEffect(() => {
    const onMove = (e: MouseEvent) => {
      if (!dragging.current || !containerRef.current) return;
      const rect = containerRef.current.getBoundingClientRect();
      const total = rect.width;
      let next = rect.right - e.clientX;
      const maxRight = Math.max(minRight, total - minLeft);
      next = Math.max(minRight, Math.min(maxRight, next));
      setRightPx(next);
    };
    const onUp = () => {
      if (!dragging.current) return;
      dragging.current = false;
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      setRightPx((v) => {
        if (v != null) localStorage.setItem(key, String(Math.round(v)));
        return v;
      });
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, [key, minLeft, minRight]);

  const onResize = useCallback(() => {
    const el = containerRef.current;
    if (!el || rightPx == null) return;
    const total = el.clientWidth;
    const maxRight = Math.max(minRight, total - minLeft);
    const clamped = Math.max(minRight, Math.min(maxRight, rightPx));
    if (clamped !== rightPx) setRightPx(clamped);
  }, [minLeft, minRight, rightPx]);

  useEffect(() => {
    window.addEventListener("resize", onResize);
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(onResize);
    if (containerRef.current) observer?.observe(containerRef.current);
    return () => {
      window.removeEventListener("resize", onResize);
      observer?.disconnect();
    };
  }, [onResize]);

  const width = rightPx ?? Math.round((typeof window !== "undefined" ? window.innerWidth : 1200) * 0.32);

  return (
    <div ref={containerRef} className="pc-split-root">
      <div className="pc-split-left border-r border-line-soft">
        {props.left}
      </div>

      <div
        role="separator"
        aria-orientation="vertical"
        aria-label="拖拽调整分栏"
        title="拖拽调整左右分栏"
        onMouseDown={(e) => {
          e.preventDefault();
          dragging.current = true;
          document.body.style.cursor = "col-resize";
          document.body.style.userSelect = "none";
        }}
        className="pc-split-handle"
      />

      <div className="pc-split-right" style={{ width, flexBasis: width }}>
        {props.right}
      </div>
    </div>
  );
}
