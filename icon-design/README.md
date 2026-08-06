# PulseCap Icon Design

精致的 macOS Big Sur 风格应用图标。

## 设计理念

- **紫蓝渐变背景**：科技感、专业性
- **白色脉搏波形**：象征 "Pulse"（脉搏）和网络流量的捕获与监控
- **网络节点装饰**：呼应 MITM 抓包的网络特性
- **数据包图标**：右下角暗示数据包捕获功能

## 使用步骤

### 1. 生成图标

```bash
# 在浏览器中打开设计文件
open pulsecap-icon.html

# 点击页面上的下载按钮，下载以下尺寸：
# - pulsecap-icon-1024.png (必需)
# - pulsecap-icon-512.png (可选)
# - pulsecap-icon-256.png (可选)
```

### 2. 转换为 macOS .icns

```bash
# 确保已下载 pulsecap-icon-1024.png 到当前目录
./generate-icns.sh
```

脚本会自动：
- 生成所有需要的尺寸 (16×16 到 1024×1024)
- 创建 `pulsecap.icns` 文件
- 复制到 `src-tauri/icons/icon.icns`

### 3. 应用到 Tauri 项目

图标会自动更新到 Tauri 项目，如需手动操作：

```bash
# 复制到 Tauri 图标目录
cp pulsecap.icns ../src-tauri/icons/icon.icns

# 重新构建应用
cd ..
npm run tauri:build
```

## 文件说明

- `pulsecap-icon.html` - 交互式图标设计器（HTML5 Canvas）
- `generate-icns.sh` - macOS .icns 转换脚本
- `pulsecap.icns` - 最终生成的 macOS 图标文件

## 设计规格

- **圆角半径**: 220px (21.5% of 1024px)
- **主色调**: #667eea → #764ba2 → #5a4fcf (紫蓝渐变)
- **线条**: 44px 粗白色描边，圆角连接
- **分辨率**: 1024×1024 (App Store 标准)

## 技术细节

符合 macOS Big Sur 图标设计规范：
- 超椭圆圆角 (squircle)
- 渐变与光晕效果
- 高对比度白色主体
- 支持深色和浅色模式

## 预览

在浏览器中打开 `pulsecap-icon.html` 可实时预览：
- 1024×1024 (App Store)
- 512×512 (@2x Retina)
- 256×256 (@1x)

## 许可

PulseCap Icon © 2024
