#!/bin/bash
# PulseCap 代理恢复脚本

echo "========================================="
echo "🔧 恢复 macOS 系统代理设置"
echo "========================================="
echo ""

# 1. 禁用所有代理
echo "步骤 1: 关闭所有网络接口的代理..."

# 获取所有网络接口
INTERFACES=$(networksetup -listallnetworkservices | tail -n +2 | sed 's/^[[:space:]]*//')

for interface in $INTERFACES; do
    echo "  → 处理：$interface"
    
    # 关闭 HTTP 代理
    networksetup -setwebproxy "$interface" off
    
    # 关闭 HTTPS 代理
    networksetup -setsecurewebproxy "$interface" off
    
    # 关闭 FTP 代理
    networksetup -setftpproxy "$interface" off
    
    # 关闭 SOCKS 代理
    networksetup -setsocksfirewallproxy "$interface" off
done

echo ""
echo "✅ 所有代理已关闭"
echo ""

# 2. 清理环境变量
echo "步骤 2: 清理 HTTP_PROXY 和 HTTPS_PROXY 环境变量..."
unset HTTP_PROXY
unset HTTPS_PROXY

echo "✅ 环境变量已清理"
echo ""

# 3. 验证状态
echo "步骤 3: 验证当前代理状态..."
echo ""
scutil --proxy | grep -E "(HTTPProxy|HTTPSEnable|HTTPPort)" | head -5
echo ""

# 4. 确认
echo "========================================="
echo "🎉 代理恢复完成！"
echo "========================================="
echo ""
echo "现在你的系统应该恢复正常网络："
echo "1. Codex 应该可以正常连接"
echo "2. Qoder 应该可以正常发送请求"
echo ""
echo "如果还有问题，建议重启相关应用程序"
echo ""
