#!/bin/bash

# PulseCap Icon Generator for macOS
# 将 PNG 图标转换为 .icns 格式

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

# 颜色输出
GREEN='\033[0;32m'
BLUE='\033[0;34m'
NC='\033[0m'

echo -e "${BLUE}🎨 PulseCap Icon Generator${NC}"
echo ""

# 检查 1024px PNG 是否存在
if [ ! -f "pulsecap-icon-1024.png" ]; then
    echo "❌ 错误: 找不到 pulsecap-icon-1024.png"
    echo "请先在浏览器中打开 pulsecap-icon.html 并下载 1024px 图标"
    exit 1
fi

echo "✓ 找到源图标文件"

# 创建临时图标集目录
ICONSET="pulsecap.iconset"
rm -rf "$ICONSET"
mkdir -p "$ICONSET"

echo "📐 生成各种尺寸..."

# 使用 sips 生成所有需要的尺寸
sips -z 16 16     pulsecap-icon-1024.png --out "$ICONSET/icon_16x16.png" >/dev/null 2>&1
sips -z 32 32     pulsecap-icon-1024.png --out "$ICONSET/icon_16x16@2x.png" >/dev/null 2>&1
sips -z 32 32     pulsecap-icon-1024.png --out "$ICONSET/icon_32x32.png" >/dev/null 2>&1
sips -z 64 64     pulsecap-icon-1024.png --out "$ICONSET/icon_32x32@2x.png" >/dev/null 2>&1
sips -z 128 128   pulsecap-icon-1024.png --out "$ICONSET/icon_128x128.png" >/dev/null 2>&1
sips -z 256 256   pulsecap-icon-1024.png --out "$ICONSET/icon_128x128@2x.png" >/dev/null 2>&1
sips -z 256 256   pulsecap-icon-1024.png --out "$ICONSET/icon_256x256.png" >/dev/null 2>&1
sips -z 512 512   pulsecap-icon-1024.png --out "$ICONSET/icon_256x256@2x.png" >/dev/null 2>&1
sips -z 512 512   pulsecap-icon-1024.png --out "$ICONSET/icon_512x512.png" >/dev/null 2>&1
cp pulsecap-icon-1024.png "$ICONSET/icon_512x512@2x.png"

echo "✓ 生成了 10 种尺寸"

# 转换为 .icns
echo "🔨 创建 .icns 文件..."
iconutil -c icns "$ICONSET" -o pulsecap.icns

if [ -f "pulsecap.icns" ]; then
    echo -e "${GREEN}✓ 成功生成 pulsecap.icns${NC}"
    
    # 复制到 Tauri 应用图标目录
    TAURI_ICON_PATH="../src-tauri/icons/icon.icns"
    if [ -d "../src-tauri/icons" ]; then
        cp pulsecap.icns "$TAURI_ICON_PATH"
        echo -e "${GREEN}✓ 已更新到 Tauri 项目: $TAURI_ICON_PATH${NC}"
    fi
    
    echo ""
    echo "📦 输出文件:"
    echo "   • pulsecap.icns (macOS 应用图标)"
    ls -lh pulsecap.icns
    
    # 清理临时文件
    rm -rf "$ICONSET"
    echo ""
    echo -e "${GREEN}🎉 完成！${NC}"
else
    echo "❌ 创建 .icns 失败"
    exit 1
fi
