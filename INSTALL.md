# PulseCap 安装指南

## 快速安装

应用已安装到系统：
```
/Applications/PulseCap.app
```

可以通过以下方式启动：
- Launchpad 搜索 "PulseCap"
- Spotlight 搜索 "PulseCap"  
- 命令行：`open -a PulseCap`
- Finder → 应用程序 → PulseCap

## 版本信息

- **版本**: v0.2.1
- **构建日期**: 2026-08-06
- **架构**: x64 (Intel/Rosetta 2)
- **图标**: 全新 Big Sur 风格紫蓝渐变设计

## 功能特性

### 核心能力
- ✅ HTTP/HTTPS MITM 代理（默认 `0.0.0.0:9080`）
- ✅ 一键系统代理开关
- ✅ 增强抓包模式（TUN 虚拟网卡）
- ✅ 本地根 CA 证书管理
- ✅ 证书一键安装、信任、卸载
- ✅ HAR 1.2 格式导出
- ✅ Hosts + Rewrite 规则
- ✅ 真机 HTTPS 联调（Android/iOS）

### 界面
- Reqable 风格高密度 UI
- 请求列表虚拟滚动
- 详情检查器多 Tab
- 过滤与 cURL 生成
- 诊断面板

## 首次使用

### 1. 抓取本机 HTTPS 流量

```bash
# 1. 启动 PulseCap
open -a PulseCap

# 2. 点击「一键安装并信任」证书
#    会弹出系统密码提示，输入密码完成信任

# 3. 开启「系统代理」

# 4. 点击「开始抓包」

# 5. 浏览器访问任意 HTTPS 网站，如 https://example.com
#    应该能看到解密后的请求内容
```

### 2. 增强抓包（Edge/微信小程序等）

```bash
# 1. 先选择「增强抓包」
# 2. 点击「开始抓包」
# 3. 按系统提示完成管理员授权
# 4. 访问应用，即可捕获 HTTPS 流量
```

### 3. 真机抓包（iOS/Android）

#### iOS
```
1. 手机与电脑连同一 Wi-Fi
2. 手机 Safari 访问: http://电脑IP:9080/ios
3. 安装描述文件/证书
4. 设置 → 通用 → 关于本机 → 证书信任设置 → 完全信任
5. Wi-Fi 设置手动代理: 电脑IP:9080
6. Safari 访问 https 站点验证
```

#### Android
```
1. 手机与电脑连同一 Wi-Fi
2. Wi-Fi 设置手动代理: 电脑IP:9080
3. 浏览器打开: http://电脑IP:9080/android
4. 安装 CA 证书
5. Android 7+ 需配置 networkSecurityConfig 信任用户 CA
```

## 卸载

```bash
# 删除应用
rm -rf /Applications/PulseCap.app

# 卸载证书（可选）
# 在 PulseCap 中点击「卸载本机证书」
# 或手动打开「钥匙串访问」删除 "PulseCap Root CA"
```

## 构建说明

如需从源码构建：

```bash
cd /Users/black/IdeaProjects/pulsecap

# 安装依赖
npm install

# 开发模式
npm run tauri:dev

# 构建发布版
npm run tauri:build

# 产物位置
# - App Bundle: src-tauri/target/release/bundle/macos/PulseCap.app
# - DMG 安装包: src-tauri/target/release/bundle/dmg/PulseCap_0.2.1_x64.dmg
```

## DMG 安装包

如需分发，可使用：
```
/Users/black/IdeaProjects/pulsecap/src-tauri/target/release/bundle/dmg/PulseCap_0.2.1_x64.dmg
```

双击 DMG → 拖动 PulseCap 到 Applications 文件夹即可安装。

## 技术栈

- **前端**: React + TypeScript + Vite + TailwindCSS
- **后端**: Rust + Tauri 2
- **代理**: Tokio + hyper + rustls
- **Dubbo 桥接**: Java + Dubbo 3.2 + Nacos

## 相关文档

- [README.md](./README.md) - 项目介绍
- [ROADMAP.md](./ROADMAP.md) - 开发路线图
- [icon-design/](./icon-design/) - 图标设计文件

---

**PulseCap** - 专业的 macOS MITM 抓包工具  
© 2024 | MIT License
