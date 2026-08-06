#!/bin/bash

# PulseCap Icon 全自动生成脚本
# 使用 Chrome 无头模式截图 + 转换为 .icns

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

GREEN='\033[0;32m'
BLUE='\033[0;34m'
YELLOW='\033[1;33m'
NC='\033[0m'

echo -e "${BLUE}🎨 PulseCap Icon 全自动生成${NC}"
echo ""

# 检查依赖
if ! command -v node &> /dev/null; then
    echo -e "${YELLOW}⚠️  需要安装 Node.js${NC}"
    exit 1
fi

# 创建 Node.js 截图脚本
cat > capture-icon.js << 'EOF'
const puppeteer = require('puppeteer');
const path = require('path');

(async () => {
    const browser = await puppeteer.launch({
        headless: 'new',
        args: ['--no-sandbox', '--disable-setuid-sandbox']
    });
    
    const page = await browser.newPage();
    
    // 设置视口
    await page.setViewport({ width: 1200, height: 1400 });
    
    // 加载 HTML
    const htmlPath = 'file://' + path.resolve('pulsecap-icon.html');
    await page.goto(htmlPath, { waitUntil: 'networkidle0' });
    
    // 等待 Canvas 渲染完成
    await page.waitForSelector('#icon1024');
    await page.waitForTimeout(1000);
    
    // 截取 1024px Canvas
    const canvas = await page.$('#icon1024');
    await canvas.screenshot({ path: 'pulsecap-icon-1024.png' });
    
    console.log('✓ 已生成 pulsecap-icon-1024.png');
    
    await browser.close();
})();
EOF

echo "📸 使用 Puppeteer 截图..."

# 检查 puppeteer 是否安装
if [ ! -d "node_modules/puppeteer" ]; then
    echo "📦 安装 puppeteer..."
    npm install --silent puppeteer
fi

# 执行截图
node capture-icon.js

if [ ! -f "pulsecap-icon-1024.png" ]; then
    echo -e "${YELLOW}⚠️  截图失败，尝试备用方案...${NC}"
    echo ""
    echo "请手动操作："
    echo "1. 在浏览器打开 pulsecap-icon.html"
    echo "2. 点击「下载 1024px」按钮"
    echo "3. 将下载的文件移到当前目录"
    echo "4. 运行: ./generate-icns.sh"
    exit 1
fi

echo ""
echo "🔨 转换为 .icns..."
./generate-icns.sh

# 清理
rm -f capture-icon.js

echo ""
echo -e "${GREEN}🎉 全部完成！${NC}"
echo ""
echo "生成的文件："
echo "  • pulsecap-icon-1024.png"
echo "  • pulsecap.icns"
echo "  • ../src-tauri/icons/icon.icns (已更新)"
