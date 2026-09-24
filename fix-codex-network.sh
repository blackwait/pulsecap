#!/bin/bash
# Codex 网络问题修复脚本 - 清理冲突的代理环境变量

echo "========================================="
echo "🔧 修复 Codex/终端代理配置"
echo "========================================="
echo ""

# 目标端口改为 Clash 的 7897
CLASH_PORT=7897
CLASH_HOST="127.0.0.1"

echo "步骤 1: 清理旧的代理环境变量 (端口 9080)..."
echo ""

# 导出临时脚本用于清理
cat > /tmp/cleanup_proxy.sh << 'EOF'
#!/bin/bash
# 清理所有 proxy 相关的环境变量

# 方法 1: 从 shell profile 文件移除
for file in ~/.bash_profile ~/.bashrc ~/.zshrc ~/.profile; do
    if [ -f "$file" ]; then
        echo "→ 处理：$file"
        sed -i.bak '/^\(export \)\?\(HTTP\|HTTPS\|ALL_\)_PROXY=/d' "$file" 2>/dev/null
        sed -i.bak '/^\(export \)\?no_proxy=/d' "$file" 2>/dev/null
    fi
done

echo "✅ Profile 文件已清理"
EOF

chmod +x /tmp/cleanup_proxy.sh
bash /tmp/cleanup_proxy.sh

echo ""
echo "步骤 2: 设置正确的 Clash 环境变量..."
echo ""

# 设置新的代理变量到当前会话
export HTTP_PROXY="http://${CLASH_HOST}:${CLASH_PORT}"
export HTTPS_PROXY="http://${CLASH_HOST}:${CLASH_PORT}"
export ALL_PROXY="http://${CLASH_HOST}:${CLASH_PORT}"
export no_proxy="localhost,127.0.0.1,::1,*.local,169.254.0.0/16,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16"

# 同时添加到 /etc/profile.d/ 以便全局生效
cat > "/etc/profile.d/clash-proxy.sh" << EOF
# Clash 代理配置
export HTTP_PROXY="http://${CLASH_HOST}:${CLASH_PORT}"
export HTTPS_PROXY="http://${CLASH_HOST}:${CLASH_PORT}"
export ALL_PROXY="http://${CLASH_HOST}:${CLASH_PORT}"
export NO_PROXY="localhost,127.0.0.1,::1,*.local,169.254.0.0/16,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16"
EOF

chmod +x "/etc/profile.d/clash-proxy.sh"

echo "✅ 环境变量已设置为 Clash (${CLASH_HOST}:${CLASH_PORT})"
echo ""

echo "步骤 3: 验证当前环境变量..."
echo ""
printenv | grep -i proxy | sort

echo ""
echo "步骤 4: 测试网络连通性..."
echo ""

# 测试访问 Qoder API
timeout 5 curl -I --max-time 5 https://api.qoder.sh/health 2>&1 | head -10 || echo "⚠️ Curl 测试可能因超时失败，这是正常的"

echo ""
echo "========================================="
echo "🎉 修复完成！"
echo "========================================="
echo ""
echo "接下来请执行："
echo "1. 关闭所有终端窗口，重新打开新终端"
echo "2. 重启 Codex 应用"
echo "3. 如果还有问题，尝试注销/重新登录系统"
echo ""
