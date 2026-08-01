/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{js,ts,jsx,tsx}"],
  theme: {
    extend: {
      colors: {
        // Ivory Workbench theme
        surface: {
          0: "#fffdf8",
          1: "#fffaf2",
          2: "#fff7ec",
          3: "#f4eadc",
          4: "#ead9c0",
          5: "#dfcdb5",
        },
        line: {
          DEFAULT: "#e3d4be",
          soft: "#eee2d2",
          strong: "#d8c3a6",
        },
        accent: {
          DEFAULT: "#9a6a22",
          soft: "#caa66d",
          dim: "rgba(154,106,34,0.14)",
          glow: "rgba(154,106,34,0.24)",
        },
        run: {
          DEFAULT: "#2f8f5b",
          dim: "rgba(47,143,91,0.12)",
        },
        ink: {
          primary: "#16120d",
          secondary: "#2c251d",
          muted: "#655848",
          faint: "#817262",
          dim: "#a39482",
        },
      },
      fontFamily: {
        sans: [
          "IBM Plex Sans",
          "PingFang SC",
          "Microsoft YaHei",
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
        panel: "0 0 0 1px rgba(87,64,35,0.08), 0 10px 28px rgba(87,64,35,0.08)",
        float: "0 18px 45px rgba(87,64,35,0.16)",
        inset: "inset 0 1px 0 rgba(255,255,255,0.82)",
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
