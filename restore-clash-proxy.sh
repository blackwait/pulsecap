#!/bin/bash
# 恢复 Clash 代理配置脚本

echo "========================================="
echo "🔧 恢复 Clash 代理配置"
echo "========================================="
echo ""

# Clash 的默认端口是 7897
CLASH_PORT=7897
CLASH_HTTP_PROXY="127.0.0.1"
CLASH_HTTPS_PROXY="127.0.0.1"

echo "步骤 1: 获取所有网络接口..."
echo ""

# 获取所有网络接口
INTERFACES=$(networksetup -listallnetworkservices | tail -n +2 | sed 's/^[[:space:]]*//')

for interface in $INTERFACES; do
    echo "→ 处理：$interface"
    
    # 设置 HTTP 代理为 Clash
    networksetup -setwebproxy "$interface" "$CLASH_HTTP_PROXY" "$CLASH_PORT"
    networksetup -setwebproxystate "$interface" on
    
    # 设置 HTTPS 代理为 Clash  
    networksetup -setsecurewebproxy "$interface" "$CLASH_HTTPS_PROXY" "$CLASH_PORT"
    networksetup -setsecurewebproxystate "$interface" on
    
    # 清除其他代理设置
    networksetup -setftpproxy "$interface" off
    networksetup -setsocksfirewallproxy "$interface" off
done

echo ""
echo "✅ 所有接口的代理已设置为 Clash (127.0.0.1:$CLASH_PORT)"
echo ""

# 验证状态
echo "=== 当前代理状态 ==="
scutil --proxy | grep -E "(HTTPProxy|HTTPPort|HTTPSEnable)"
echo ""

echo "========================================="
echo "🎉 代理恢复完成！"
echo "========================================="
echo ""
echo "请确保 Clash 正在运行："
echo "1. 打开 ClashX / Clash Verge / 等客户端"
echo "2. 查看是否显示正常连接"
echo "3. 重启 Codex 测试网络"
echo ""
