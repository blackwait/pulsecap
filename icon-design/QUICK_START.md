# 快速开始

## 方案一：手动下载（推荐）

```bash
# 1. 打开设计器
open pulsecap-icon.html

# 2. 在浏览器中点击「下载 1024px」按钮

# 3. 转换为 .icns
./generate-icns.sh
```

## 方案二：全自动（需要 Node.js）

```bash
./auto-generate.sh
```

## 结果

生成的 `pulsecap.icns` 会自动复制到：
```
../src-tauri/icons/icon.icns
```

重新构建应用即可看到新图标：
```bash
cd ..
npm run tauri:dev
# 或
npm run tauri:build
```

## 预览

在浏览器中打开 `pulsecap-icon.html` 可以：
- 实时预览 3 种尺寸
- 下载 PNG 文件
- 一键下载全部尺寸

## 设计特点

- ✨ macOS Big Sur 风格圆角
- 🎨 紫蓝科技渐变
- 📊 白色脉搏波形（象征网络流量监控）
- 🔵 网络节点装饰
- 📦 数据包捕获暗示

符合 macOS 人机界面指南的专业应用图标。
