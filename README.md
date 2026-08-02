# PulseCap

对标 Reqable 主路径的独立 MITM 抓包工具（Tauri 2 + Rust + React）。

## 能力（v0.2.1）

- **Reqable 风格高密度 UI**（窄图标轨 / 工具栏 / 会话表 / 检查器 / 状态栏）

- macOS / Windows 本地 HTTP/HTTPS 代理（默认 `0.0.0.0:9080`）
- 一键系统代理、增强抓包与退出恢复
- 本地根 CA、`/cert` 多格式下载、证书页
- **macOS / Windows 证书一键安装、信任、卸载** + PEM/CER/DER/CRT 导出
- Android / iOS 设备引导（`/android` `/ios` `/setup`）
- 请求列表虚拟滚动、详情 Tab、过滤、cURL
- **HAR 1.2 导出**（全部 / 单条）
- **Hosts + Rewrite**（改 URL、请求头、响应头、Mock）
- 诊断面板（真机 HTTPS 联调检查项）

## 开发

```bash
cd pulsecap
npm install
npm run tauri:dev
```

> 若本机 9000 被 Reqable 占用，默认已使用 **9080**。

## 真机 HTTPS 联调

### 本机
1. 可先开启系统代理（此时只记录待启用状态）
2. 点击「开始抓包」，端口监听成功后系统代理才会生效
3. 证书页点「一键安装并信任」（或手动钥匙串信任 PulseCap Root CA）
4. 浏览器访问 https://example.com，列表应出现解密内容

### 增强抓包

Edge、微信小程序或其他不读取系统代理的应用，使用工具栏的「增强抓包」：

1. 先选择「增强抓包」，再点击「开始抓包」
2. 按系统提示完成管理员授权，PulseCap 会创建临时 TUN 虚拟网卡
3. 安装并信任 PulseCap Root CA 后，再访问 HTTPS 接口
4. 停止抓包或关闭增强模式时，PulseCap 会恢复临时路由和 DNS

增强抓包支持 macOS 与 Windows。它会保留 GlobalProtect、Clash Verge 等软件已有的路由，使用更具体的四条 `/2` 路由将公网流量先送入 PulseCap，再将上游连接绑定到增强抓包启动前的网络接口。局域网和企业内网的更具体路由不会被替换。

为让 Chromium、微信小程序等客户端从 QUIC/HTTP3 回退到可解密的 HTTPS/TCP，增强模式会丢弃 UDP `443` 和 `8443`；其他 UDP 流量仅透明转发，不生成 HTTP 会话。

如果程序被强制结束，下一次启动会尝试恢复残留网络配置。也可以点击增强抓包旁的「恢复」按钮手动执行安全恢复，此操作会再次请求管理员授权。

### Android
1. 同一 Wi‑Fi，代理 `电脑IP:9080`
2. 打开 `http://电脑IP:9080/android` 安装 CA
3. Android 7+ 调试包需 `networkSecurityConfig` 信任用户 CA
4. 浏览器先验证，再测 App

### iOS
1. Safari 打开 `http://电脑IP:9080/ios`
2. 安装描述文件/证书
3. **设置 → 通用 → 关于本机 → 证书信任设置 → 完全信任**
4. Wi‑Fi 代理手动指向电脑
5. Safari 访问 https 站点验证

## 规则

- **Hosts**：`api.foo.com → 10.0.0.2`（连接目标改写，SNI/Host 仍用逻辑主机）
- **Rewrite**：
  - Replace URL
  - Set/Remove Request Header
  - Set Response Header
  - Mock Response（短路上游）

## HAR

工具栏 **HAR** 导出全部会话；详情页可导出当前选中请求。文件写入 App 数据目录并在 Finder 中显示。

## 限制

- 不逆向 Reqable
- 证书钉扎无法解密
- HTTP/1.1 MITM（非完整 HTTP/2 帧分析）
- iOS/Android 系统差异以引导页说明为准

## 证书

### 自动安装

macOS：

- **一键安装并信任**：导入登录钥匙串，并尝试 `trustRoot`（可能弹系统密码）
- **卸载本机证书**：从钥匙串移除 PulseCap Root CA
- **打开钥匙串**：用系统 UI 手动确认信任

Windows：

- **一键安装并信任**：通过 `certutil -user` 安装到当前用户根证书存储
- **卸载本机证书**：按 PulseCap 根证书指纹从当前用户证书存储移除

### 导出
- 桌面导出：`pem` / `cer` / `der` / `crt`（默认下载目录，并在 Finder 显示）
- 代理下载：
  - `http://IP:9080/cert` → **CRT**（默认，Android/iOS 推荐）
  - `http://IP:9080/cert.pem` → PEM
  - `http://IP:9080/cert.cer` → DER

> 系统级信任无法完全静默，macOS 会要求用户授权，这是预期行为。
