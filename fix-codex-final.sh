#!/bin/bash
# Codex 网络问题终极修复 - 处理 launchctl 注入的环境变量

echo "========================================="
echo "🔧 彻底修复 Codex/终端网络问题"
echo "========================================="
echo ""

CLASH_PORT=7897
CLASH_HOST="127.0.0.1"

echo "步骤 1: 查看当前 launchctl 设置的环境变量..."
echo ""
launchctl getenv HTTP_PROXY 2>/dev/null || echo "HTTP_PROXY: (未设置)"
launchctl getenv HTTPS_PROXY 2>/dev/null || echo "HTTPS_PROXY: (未设置)"
launchctl getenv ALL_PROXY 2>/dev/null || echo "ALL_PROXY: (未设置)"
echo ""

echo "步骤 2: 清除旧的代理环境变量从 launchctl..."
echo ""

# 删除所有 proxy 相关的环境变量
launchctl unsetenv HTTP_PROXY
launchctl unsetenv HTTPS_PROXY  
launchctl unsetenv ALL_PROXY
launchctl unsetenv http_proxy
launchctl unsetenv https_proxy
launchctl unsetenv all_proxy
launchctl unsetenv NO_PROXY
launchctl unsetenv no_proxy

echo "✅ 已清除所有代理环境变量"
echo ""

echo "步骤 3: 在当前 shell 重新设置正确的 Clash 代理..."
echo ""

export HTTP_PROXY="http://${CLASH_HOST}:${CLASH_PORT}"
export HTTPS_PROXY="http://${CLASH_HOST}:${CLASH_PORT}"
export ALL_PROXY="http://${CLASH_HOST}:${CLASH_PORT}"
export NO_PROXY="localhost,127.0.0.1,::1,*.local,169.254.0.0/16,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16"

echo "✅ 当前 shell 环境变量已更新"
echo ""

echo "步骤 4: 验证最终状态..."
echo ""
printenv | grep -i proxy | sort -u
echo ""

echo "步骤 5: 测试 curl 连通性..."
echo ""

curl --max-time 5 -I https://api.qoder.sh/health 2>&1 | head -15 || echo "注意：curl 可能需要几秒钟"
echo ""

echo "========================================="
echo "🎉 修复完成！"
echo "========================================="
echo ""
echo "请按顺序执行以下操作："
echo ""
echo "1️⃣ 完全退出所有终端窗口"
echo "   - 关闭所有 iTerm2 / Terminal 窗口"
echo ""
echo "2️⃣ 重新打开一个新的终端窗口"
echo ""
echo "3️⃣ 验证环境变量是否正确"
echo "   printenv | grep proxy"
echo ""
echo "4️⃣ 重启 Codex 应用"
echo "   killall Codex && open -a Codex"
echo ""
echo "5️⃣ 如果还有问题，尝试注销并重新登录系统"
echo ""
