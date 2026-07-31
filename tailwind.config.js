/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{js,ts,jsx,tsx}"],
  theme: {
    extend: {
      colors: {
        // Reqable-aligned neutral gray dark theme
        surface: {
          0: "#2b2b2b",
          1: "#323232",
          2: "#3a3a3a",
          3: "#424242",
          4: "#4a4a4a",
          5: "#555555",
        },
        line: {
          DEFAULT: "#4a4a4a",
          soft: "#3d3d3d",
          strong: "#5a5a5a",
        },
        accent: {
          DEFAULT: "#4ea1d3",
          soft: "#3d8ab8",
          dim: "rgba(78,161,211,0.16)",
          glow: "rgba(78,161,211,0.35)",
        },
        run: {
          DEFAULT: "#3dd68c",
          dim: "rgba(61,214,140,0.14)",
        },
        ink: {
          primary: "#e8e8e8",
          secondary: "#c8c8c8",
          muted: "#a0a0a0",
          faint: "#8a8a8a",
          dim: "#6e6e6e",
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
        panel: "0 0 0 1px rgba(0,0,0,0.35), 0 8px 24px rgba(0,0,0,0.28)",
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
