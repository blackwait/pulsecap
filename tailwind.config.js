/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{js,ts,jsx,tsx}"],
  theme: {
    extend: {
      colors: {
        surface: {
          0: "#0b0f14",
          1: "#11161d",
          2: "#161c25",
          3: "#1c2430",
          4: "#243041",
          5: "#2c3a4f",
        },
        line: {
          DEFAULT: "#243041",
          soft: "#1a222e",
          strong: "#334155",
        },
        accent: {
          DEFAULT: "#3b82f6",
          soft: "#2563eb",
          dim: "rgba(59,130,246,0.14)",
          glow: "rgba(59,130,246,0.35)",
        },
        run: {
          DEFAULT: "#22c55e",
          dim: "rgba(34,197,94,0.14)",
        },
        // 避免 ink-1 这种数字后缀在部分 @apply 场景解析异常
        ink: {
          primary: "#f1f5f9",
          secondary: "#cbd5e1",
          muted: "#94a3b8",
          faint: "#64748b",
          dim: "#475569",
        },
      },
      fontFamily: {
        sans: [
          "Inter",
          "SF Pro Text",
          "PingFang SC",
          "Segoe UI",
          "system-ui",
          "sans-serif",
        ],
        mono: [
          "JetBrains Mono",
          "SF Mono",
          "Menlo",
          "Consolas",
          "ui-monospace",
          "monospace",
        ],
      },
      fontSize: {
        "2xs": ["10px", { lineHeight: "14px" }],
        micro: ["11px", { lineHeight: "15px" }],
      },
      boxShadow: {
        panel: "0 0 0 1px rgba(36,48,65,0.8), 0 8px 24px rgba(0,0,0,0.28)",
        float: "0 12px 40px rgba(0,0,0,0.45)",
        inset: "inset 0 1px 0 rgba(255,255,255,0.03)",
      },
      transitionTimingFunction: {
        soft: "cubic-bezier(0.16, 1, 0.3, 1)",
      },
      keyframes: {
        "pulse-dot": {
          "0%, 100%": { opacity: "1", transform: "scale(1)" },
          "50%": { opacity: "0.55", transform: "scale(0.85)" },
        },
        "toast-in": {
          "0%": { opacity: "0", transform: "translateY(8px) scale(0.98)" },
          "100%": { opacity: "1", transform: "translateY(0) scale(1)" },
        },
      },
      animation: {
        "pulse-dot": "pulse-dot 1.6s ease-in-out infinite",
        "toast-in": "toast-in 180ms cubic-bezier(0.16,1,0.3,1)",
      },
    },
  },
  plugins: [],
};
