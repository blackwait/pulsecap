import type { ReactNode } from "react";
import {
  FolderTree,
  KeyRound,
  ListFilter,
  MonitorSmartphone,
  RadioTower,
  Settings,
  ShieldCheck,
} from "lucide-react";
import type { NavKey } from "../types";

type NavItem = {
  key: NavKey;
  label: string;
  desc: string;
  icon: ReactNode;
  tone: "signal" | "studio" | "tool";
};

const workspaces: NavItem[] = [
  {
    key: "capture",
    label: "Signal",
    desc: "抓包 / 流量 / 时序",
    icon: <RadioTower size={22} strokeWidth={1.9} />,
    tone: "signal",
  },
  {
    key: "workspace",
    label: "API Studio",
    desc: "集合 / 调试 / Mock",
    icon: <FolderTree size={22} strokeWidth={1.9} />,
    tone: "studio",
  },
];

const captureTools: NavItem[] = [
  {
    key: "cert",
    label: "证书",
    desc: "SSL 解密",
    icon: <ShieldCheck size={19} strokeWidth={1.8} />,
    tone: "tool",
  },
  {
    key: "device",
    label: "设备",
    desc: "移动端代理",
    icon: <MonitorSmartphone size={19} strokeWidth={1.8} />,
    tone: "tool",
  },
  {
    key: "token",
    label: "Token",
    desc: "UID / FAT",
    icon: <KeyRound size={19} strokeWidth={1.8} />,
    tone: "tool",
  },
  {
    key: "rules",
    label: "规则",
    desc: "Hosts / Rewrite",
    icon: <ListFilter size={19} strokeWidth={1.8} />,
    tone: "tool",
  },
  {
    key: "settings",
    label: "设置",
    desc: "端口 / 代理",
    icon: <Settings size={19} strokeWidth={1.8} />,
    tone: "tool",
  },
];

export function Sidebar(props: {
  active: NavKey;
  onChange: (key: NavKey) => void;
  running: boolean;
}) {
  return (
    <aside className="pc-rail pc-command-dock">
      <div className="pc-dock-brand" title="PulseCap">
        <div className="pc-brand-mark">P</div>
        <div className="min-w-0">
          <div className="pc-brand-name">PulseCap</div>
          <div className="pc-brand-state">
            <span className={`pc-live-dot ${props.running ? "is-live" : ""}`} />
            {props.running ? "Signal live" : "Standby"}
          </div>
        </div>
      </div>

      <nav className="pc-dock-scroll" aria-label="PulseCap 主导航">
        <NavGroup title="Decks">
          {workspaces.map((item) => (
            <NavButton key={item.key} item={item} active={props.active === item.key} onClick={() => props.onChange(item.key)} />
          ))}
        </NavGroup>

        <NavGroup title="Signal Tools">
          {captureTools.map((item) => (
            <NavButton key={item.key} item={item} active={props.active === item.key} onClick={() => props.onChange(item.key)} compact />
          ))}
        </NavGroup>
      </nav>
    </aside>
  );
}

function NavGroup(props: { title: string; children: ReactNode }) {
  return (
    <div className="pc-dock-group">
      <div className="pc-dock-group-title">{props.title}</div>
      <div className="pc-dock-group-items">{props.children}</div>
    </div>
  );
}

function NavButton(props: {
  item: NavItem;
  active: boolean;
  compact?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      title={`${props.item.label} · ${props.item.desc}`}
      aria-label={props.item.label}
      aria-current={props.active ? "page" : undefined}
      onClick={props.onClick}
      data-tone={props.item.tone}
      className={`pc-dock-button ${props.active ? "is-active" : ""} ${props.compact ? "is-compact" : ""}`}
    >
      <span className="pc-dock-icon">{props.item.icon}</span>
      <span className="pc-dock-copy">
        <span className="pc-dock-label">{props.item.label}</span>
        <span className="pc-dock-desc">{props.item.desc}</span>
      </span>
    </button>
  );
}
