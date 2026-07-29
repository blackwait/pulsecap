# PulseCap 抓包工具设计

**日期:** 2026-07-29  
**状态:** 已批准  
**产品名:** PulseCap  

## 1. 目标

独立实现一款对标 Reqable 主路径的桌面抓包工具：macOS 系统代理 + HTTPS MITM + Android Wi‑Fi 入站代理 + 三栏调试 UI。  
**禁止**逆向 Reqable 二进制/私有协议；仅公开 UI 与行业通用能力对标。

## 2. 范围（第一期 / B）

### 必做
- 本地 HTTP/HTTPS 代理（默认 `0.0.0.0:9080`）
- macOS 一键系统代理开/关与退出恢复
- 本地根 CA 生成、导出、`/cert` 下载
- Android 设备连接引导（IP/端口/步骤）
- 实时会话列表 + 详情（Overview/Headers/Text/Hex/Cookie/Timing）
- 过滤、清空、暂停、复制 cURL
- 来源标记：本机 / Android

### 明确不做
- 逆向 Reqable
- iOS 完整引导（可占位）
- Rewrite / Script / Hosts / Gateway
- 证书钉扎绕过
- 完整 HAR 工程系统

## 3. 架构

```
React UI  ←commands/events→  Tauri/Rust Core
                              ├ proxy-engine (hudsucker/hyper)
                              ├ mitm-ca (rcgen)
                              ├ sys-proxy (macOS networksetup)
                              ├ session-store (ring buffer)
                              └ device/cert HTTP 辅助路由
```

## 4. UI

深色三栏：左导航（抓包/证书/设备/规则占位/设置）+ 中列表 + 右详情 Tab。  
顶栏：启停、系统代理、清空、过滤、状态。

## 5. 数据

- 会话内存 ring，默认 5000
- body 超过阈值截断或外置
- 设置与 CA 存 `~/Library/Application Support/pulsecap/`

## 6. 验收

1. 本机 HTTPS 可解密展示  
2. Android 同 Wi‑Fi 代理可入站  
3. 系统代理可恢复  
4. 证书可导出/下载  
5. 基础分析 Tab 可用  

## 7. 技术栈

Tauri 2 + React 18 + TypeScript + Tailwind + Rust + tokio + hudsucker/rcgen
