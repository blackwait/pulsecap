# PulseCap - MITM 抓包工具

## 🎉 安装完成！

PulseCap 已成功安装在你的 macOS 系统上！

### 📍 应用位置
- **主应用**: `/Applications/PulseCap.app`
- **TUN 测试程序**: `/Applications/PulseCap.app/Contents/MacOS/test-tun-driver`

### 🚀 快速开始

#### 1. 启动主应用（图形界面）
```bash
open /Applications/PulseCap.app
```
或者在"访达"中找到 `PulseCap.app` 双击打开。

#### 2. 测试 TUN 模式（命令行）
**注意：TUN 模式需要管理员权限！**

```bash
# 方法 1: 使用 sudo
sudo /Applications/PulseCap.app/Contents/MacOS/test-tun-driver

# 方法 2: 从应用中启动（推荐）
cd "/Applications/PulseCap.app/Contents/Resources"
./test-tun-driver.sh
```

### 📖 功能说明

#### System Proxy 模式（默认）
- ✅ 自动配置 macOS 系统代理
- ✅ 仅捕获 HTTP/HTTPS 流量
- ⚠️ 某些直连网络的应用（如 Qoder）可能不走代理

#### TUN 模式（需要 sudo）
- ✅ 底层网络截获，所有应用的流量都能捕获
- ✅ 支持 IPv4/TCP/IP 协议栈解析
- ✅ HTTP 透明代理转发
- ⏳ HTTPS MITM 解密（待完善）

### 🔧 TUN 模式详细步骤

1. **提升权限**
   ```bash
   sudo /Applications/PulseCap.app/Contents/MacOS/pulsecap --tunnel-mode
   ```

2. **创建 TUN 设备**（自动）
   - IP 地址：`10.10.10.1/24`
   - MTU: `1500`

3. **捕获流量**
   - 会自动拦截发往 `api.qoder.sh` 等目标的请求
   - 可以在前端 UI 中查看实时会话列表

### 🛠️ 开发调试

#### 重新编译
```bash
cd /Users/black/IdeaProjects/vibeCoding/pulsecap
npm run tauri build
```

#### 运行测试程序（开发模式）
```bash
cd /Users/black/IdeaProjects/vibeCoding/pulsecap/src-tauri
cargo build --bin test-tun-driver
sudo ./target/debug/test-tun-driver
```

#### 查看日志
```bash
# Rust 后端日志
tail -f ~/Library/Logs/PulseCap/app.log

# 前端日志（需要在 Safari/Chrome 开发者工具中查看）
```

### 📝 已知问题

1. **HTTPS MITM 解密**尚未完全实现
   - 当前仅作为演示框架
   - 需结合现有 CertAuthority 进行 TLS 握手拦截

2. **TUN 设备权限**
   - macOS 需要 root/sudo 权限
   - 如果无法访问 `/dev/tun*`，请检查系统设置 → 隐私与安全性

### 💡 下一步建议

1. 先在普通模式下启动 PulseCap
2. 访问 http://example.com 测试基础抓包功能
3. 如需捕获 Qoder 的流量，尝试 TUN 模式（需要 sudo）
4. 查看源代码了解更多技术细节

---

**祝你好用！** 🎊

如有问题或需要帮助，请查看项目 README.md 或 ROADMAP.md
