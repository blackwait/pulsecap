import type { ReactNode } from "react";
import {
  Cable,
  Radar,
  Settings2,
  ShieldCheck,
  Workflow,
} from "lucide-react";
import type { NavKey } from "../types";

const primary: { key: NavKey; label: string; icon: ReactNode }[] = [
  { key: "capture", label: "抓包", icon: <Radar size={18} strokeWidth={1.75} /> },
  { key: "cert", label: "证书", icon: <ShieldCheck size={18} strokeWidth={1.75} /> },
  { key: "device", label: "设备", icon: <Cable size={18} strokeWidth={1.75} /> },
  { key: "rules", label: "规则", icon: <Workflow size={18} strokeWidth={1.75} /> },
];

export function Sidebar(props: {
  active: NavKey;
  onChange: (key: NavKey) => void;
  running: boolean;
}) {
  return (
    <aside className="pc-rail">
      <div className="mt-2 mb-3 flex flex-col items-center gap-1 shrink-0">
        <div
          className="w-9 h-9 rounded-xl bg-gradient-to-br from-accent to-sky-400 text-white flex items-center justify-center font-bold text-sm shadow-[0_0_20px_rgba(59,130,246,0.35)]"
          title="PulseCap"
        >
          P
        </div>
        <div className="text-[9px] font-semibold tracking-[0.14em] text-ink-faint uppercase">
          Cap
        </div>
      </div>

      <nav className="flex-1 w-full px-1.5 space-y-1 overflow-y-auto min-h-0">
        {primary.map((item) => {
          const active = props.active === item.key;
          return (
            <button
              key={item.key}
              title={item.label}
              aria-label={item.label}
              aria-current={active ? "page" : undefined}
              onClick={() => props.onChange(item.key)}
              className={`pc-icon-btn w-full flex flex-col gap-0.5 h-auto py-2 ${
                active ? "pc-icon-btn-active" : ""
              }`}
            >
              {item.icon}
              <span className="text-[9px] leading-none font-medium tracking-wide">
                {item.label}
              </span>
            </button>
          );
        })}
      </nav>

      <div className="w-full px-1.5 space-y-1 pb-2 shrink-0">
        <div className="mx-2 my-1 h-px bg-line-soft" />
        <button
          title="设置"
          aria-label="设置"
          aria-current={props.active === "settings" ? "page" : undefined}
          onClick={() => props.onChange("settings")}
          className={`pc-icon-btn w-full flex flex-col gap-0.5 h-auto py-2 ${
            props.active === "settings" ? "pc-icon-btn-active" : ""
          }`}
        >
          <Settings2 size={18} strokeWidth={1.75} />
          <span className="text-[9px] leading-none font-medium tracking-wide">设置</span>
        </button>
        <div
          className="pt-1 pb-1 flex flex-col items-center gap-1"
          title={props.running ? "代理运行中" : "代理未启动"}
        >
          <span
            className={`w-2 h-2 rounded-full ${
              props.running
                ? "bg-run shadow-[0_0_8px_rgba(34,197,94,0.8)] animate-pulse-dot"
                : "bg-ink-dim"
            }`}
          />
          <span className="text-[9px] text-ink-faint">{props.running ? "ON" : "OFF"}</span>
        </div>
      </div>
    </aside>
  );
}
