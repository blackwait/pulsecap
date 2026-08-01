# PulseCap 工作台 · 完整功能清单

对标 Postman 的本地 API 客户端能力，外加与 Java 项目深度联动（IDEA 插件）。
抓包（MITM）能力见 `README.md`，本文只覆盖「工作台」。

图例：`[x]` 已完成 · `[ ]` 待做 · `[-]` 明确不做

---

## 0. 范围边界

明确**不做**的 Postman 功能，避免摊大饼：

- `[-]` 云端同步 / 账号体系
- `[-]` 团队 Workspace、评论、角色权限
- `[-]` Monitors（云端定时巡检）
- `[-]` API Network 公共市场
- `[-]` Postbot AI 助手
- `[-]` Flows 可视化编排

理由：均依赖 SaaS 后端或账号体系，与「本地桌面工具」定位冲突。
其余本地能力对标到 95%。

---

## P0 请求内核 ✅ 已完成

### 菜单与骨架
- `[x]` rail 新增独立入口「工作台」（NavKey `workspace`），抓包能力零改动
- `[x]` 三栏布局：左侧栏（集合/环境/历史）+ 中间编辑器 + 右侧响应面板
- `[x]` 多标签页请求编辑器，脏标记、关闭确认
- `[x]` 快捷键 `Cmd+Enter` 发送 / `Cmd+S` 保存

### 请求能力
- `[x]` 方法：GET / POST / PUT / PATCH / DELETE / HEAD / OPTIONS
- `[x]` URL + Query 参数表（可单条启用禁用）
- `[x]` 请求头表
- `[x]` Body：`none`
- `[x]` Body：`raw`（JSON / XML / Text / HTML / JavaScript）+ JSON 格式化
- `[x]` Body：`x-www-form-urlencoded`
- `[x]` Body：`form-data`（文本与文件字段混合）
- `[x]` Body：`binary`（单文件上传）
- `[x]` Body：`GraphQL`（query + variables）
- `[x]` 认证：No Auth / Basic / Bearer / API Key（header 或 query）
- `[x]` 请求可取消（exec_id 登记表 + oneshot 信号）
- `[x]` 超时、重定向跟随与次数上限、SSL 校验开关
- `[x]` 按请求指定代理（填自己的 9080 即可在抓包页看到完整时序）
- `[x]` Cookie 罐子跨请求共享，保持登录态

### 响应展示
- `[x]` 状态码、reason、HTTP 版本、总耗时、TTFB、体积、对端 IP
- `[x]` Body：JSON 美化 / 原始切换
- `[x]` Body：图片预览
- `[x]` Body：二进制 hex 预览
- `[x]` 响应头列表
- `[x]` Cookies 解析（domain / path / expires / HttpOnly / Secure）
- `[x]` 「实际发送」页：最终 URL、重定向链、真实请求头、正文预览
- `[x]` 错误信息人话化（超时 / 连接失败 / 解析失败分别提示）

### 变量
- `[x]` `{{var}}` 插值，支持内部空格
- `[x]` 三级作用域：全局 < 集合 < 环境
- `[x]` 环境增删改、激活切换
- `[x]` 敏感变量标记（界面打码）
- `[x]` 未定义变量原样保留 + URL 框下方黄字提示（不静默变空串）

### 数据层
- `[x]` 单文件 JSON 持久化（临时文件 + rename，防写坏丢数据）
- `[x]` 集合 / 文件夹（可嵌套）/ 接口 的增删改
- `[x]` 为插件联动预留的模型：`java_ref`、`FieldDoc`、`SourceRef`、`SyncState`、`source_hash`

### 验证
- `[x]` 7 个插值单元测试（中文多字节、未闭合括号、内部空格等边界）
- `[x]` 22 项端到端冒烟（真实本地服务，覆盖 9 类场景）

---

## P1 数据层升级 ✅ 已完成

- `[x]` 迁移到 SQLite（rusqlite），按 `java_ref` 建索引
- `[x]` JSON → SQLite 自动迁移，保留旧文件备份
- `[x]` 集合树拖拽排序、跨文件夹拖动
- `[x]` 复制 / 粘贴 / 副本（duplicate）
- `[x]` 请求历史（时间线 + 搜索 + 一键重发）
- `[x]` 右键菜单组件化（替换 P0 的 prompt/confirm 朴素实现）
- `[x]` Cookie Jar 可视化编辑
- `[x]` 集合级 Auth 继承（接口未配置时向上取）

---

## P2 IDEA 插件（Java 项目联动）✅ 已完成

这是相比 Postman 的核心差异化能力。

### PCAS 协议（PulseCap API Spec）
- `[x]` 格式定义，两端共享一份说明
- `[x]` `java_ref` 作为稳定标识：`全限定类名#方法名(参数类型)`
- `[x]` `hash` 字段用于判断源码是否变化

### 插件侧解析（Kotlin + PSI）
- `[x]` 路由拼接：类级 `@RequestMapping` + 方法级 `@GetMapping/@PostMapping/...`
- `[x]` 兼容路径尾斜杠混用（`/jobManage/intranet/job/` 与 `add`）
- `[x]` 接口名：Javadoc 首行优先，缺失时退回方法名
- `[x]` 文件夹名：Controller 类 Javadoc 首行，缺失时退回类名
- `[x]` `@RequestBody` DTO 递归展开成 JSON 示例
  - `[x]` 类型默认值（Integer→0、String→""、List→[...]、LocalDateTime→格式化串）
  - `[x]` 嵌套 DTO 递归，限深 5 层 + 循环引用检测
  - `[x]` 字段真实默认值优先（`timeType = 1` 带出 1）
  - `[x]` 继承链字段合并（`extends BaseReq`）
  - `[x]` 跳过 `serialVersionUID` / `static` / `transient`
  - `[x]` Jackson 注解：`@JsonProperty` 改名、`@JsonIgnore` 排除
- `[x]` 字段说明抽取（本工具独有）
  - `[x]` Javadoc 正文
  - `[x]` 校验注解 → 可读约束（`@NotNull/@NotBlank/@Size/@Range/@Min/@Max/@Pattern`）
  - `[x]` 校验 message 中文直接复用
  - `[x]` `@see XxxEnum` 解析枚举 code 与含义
  - `[x]` `@Deprecated` 标记
- `[x]` `@RequestParam`（含 `required` / `defaultValue`）→ Query 表
- `[x]` `@PathVariable` → URL 占位 + 变量
- `[x]` `@RequestPart` / `MultipartFile` → form-data
- `[x]` 响应类型递归展开，泛型解包（`PageResult<T>` / `List<T>` / `ResponseEntity<T>`）
- `[x]` 全局响应包装模板（应对 `ResponseBodyAdvice`）
- `[x]` 环境自动发现：扫 `application*.yml` 读 `server.port` / `context-path` / profiles

### 插件侧交互
- `[x]` 项目视图目录右键「导出 API 到 PulseCap」
- `[x]` Controller 文件右键
- `[x]` 方法级 gutter 图标
- `[x]` `Alt+Enter` 意图动作
- `[x]` 「导出并打开」——PulseCap 自动选中该接口
- `[x]` 配对 token 设置页

### 传输通道
- `[x]` PulseCap 侧导入服务：仅绑 `127.0.0.1:9081` + token 校验
- `[x]` 降级通道：写 `.pcap-api.json` 文件供拖入
- `[x]` 降级通道：写剪贴板

### 增量同步（硬规则：用户填的值绝不被覆盖）
- `[x]` 按 `java_ref` 匹配，`hash` 判断变化
- `[x]` 新接口 → 直接加入
- `[x]` 接口变更 → 更新 URL / schema / 说明，保留用户填的参数值、Header、脚本、Auth
- `[x]` 新增字段高亮插入，删除字段标灰
- `[x]` 源码已删除 → 标 `orphaned`，不自动删
- `[x]` 手写接口（无 `java_ref`）→ 永不触碰
- `[x]` 导入前 diff 预览（新增 N / 变更 N / 移除 N），勾选后落库

### 双向跳转
- `[x]` PulseCap →「跳到源码」，插件侧回跳端口定位文件行号
- `[x]` IDEA 未启动时退回复制全限定名

---

## P3 字段说明面板 ✅ 已完成

- `[x]` 响应面板「字段说明」Tab，渲染字段表（P0 已实现渲染层）
- `[x]` 集合树同步状态标记（橙点=已更新、红点=源码已删、J=插件同步）
- `[x]` 请求 Body 编辑器内联字段提示（悬浮显示 Javadoc 与约束）
- `[x]` 字段搜索与过滤
- `[x]` 必填字段未填时发送前告警

---

## P4 脚本与测试 ✅ 已完成

- `[x]` JS 引擎接入（boa_engine，纯 Rust，不引 C 工具链）
- `[x]` Pre-request Script 执行
- `[x]` Post-response Tests 执行
- `[x]` `pm.*` API 垫片
  - `[x]` `pm.test` / `pm.expect`
  - `[x]` `pm.response`（code / body / json() / headers / responseTime）
  - `[x]` `pm.environment` / `pm.globals` / `pm.variables` 读写
  - `[x]` `pm.request` 读写
  - `[x]` `pm.sendRequest`（脚本内发请求）
- `[x]` chai `expect` 断言子集
- `[x]` 测试结果面板（逐条通过/失败 + 错误详情）
- `[x]` 动态变量：`$randomInt` / `$guid` / `$timestamp` / `$randomEmail` 等

---

## P5 Runner 与完整认证 ✅ 已完成

### Collection Runner ✅ 已完成
- `[x]` 选集合/文件夹批量执行
- `[x]` 迭代次数、请求间延迟
- `[x]` CSV / JSON 数据驱动
- `[x]` 失败继续 / 失败中止
- `[x]` 断言汇总报告
- `[x]` 报告导出（JSON / HTML）
- `[x]` Newman 风格 CLI 命令导出

### 认证全家桶
- `[x]` Digest
- `[x]` OAuth 1.0
- `[x]` OAuth 2.0：授权码 / PKCE / 客户端凭证 / 密码模式（内置回调服务器）
- `[x]` AWS SigV4
- `[x]` NTLM
- `[x]` Hawk

---

## P6 导入导出与抓包联动 ✅ 已完成

### 导入
- `[x]` Postman Collection v2.1
- `[x]` Postman Environment
- `[x]` OpenAPI 3 / Swagger 2
- `[x]` cURL
- `[x]` HAR
- `[x]` Insomnia

### 导出
- `[x]` Postman Collection v2.1（保证生态互通）
- `[x]` OpenAPI 3
- `[x]` cURL
- `[x]` 代码片段生成器（20+ 语言模板）

### 抓包联动（Postman 做不到的部分）
- `[x]` 抓包会话右键「转为请求 / 加入集合」
- `[x]` 多选会话批量生成集合
- `[x]` 会话右键「匹配到接口」：按 path 反查 `java_ref`，回填真实 Header/Body 当示例
- `[x]` 字段对账：实际响应 vs Java 返回 DTO，列出「后端有但没返回」「返回了但 DTO 未定义」

---

## P7 Mock、文档与高级协议 ✅ 已完成

### Mock
- `[x]` 本地 Mock Server（独立端口）
- `[x]` Example 响应绑定
- `[x]` 按 name / status 匹配
- `[x]` 动态变量支持
- `[x]` Mock 请求日志

### 文档
- `[x]` 集合自动生成 Markdown / HTML 文档
- `[x]` 含字段说明表与示例代码
- `[x]` 导出

### 高级协议
- `[x]` WebSocket（含 Socket.IO）
- `[x]` SSE
- `[x]` gRPC（proto 导入 + 服务反射 + JSON/Protobuf 动态编解码 + unary/流式调用）
- `[x]` MQTT（账号、TLS、QoS、发布与订阅）

---

## P8 打磨 ✅ 已完成

- `[x]` 请求历史全文搜索
- `[x]` 命令面板（`Cmd+K`）
- `[x]` 快捷键全量配置
- `[x]` 响应差异对比（Myers 行级 diff）
- `[x]` 批量搜索替换（跨集合）
- `[x]` 按请求覆盖代理与证书
- `[x]` 标签页拖拽重排、固定标签
- `[x]` 集合导入导出为单文件（备份迁移）

---

## 技术决策记录

| 决策 | 选择 | 理由 |
|---|---|---|
| HTTP 客户端 | reqwest（rustls） | 与项目既有 TLS 栈一致，避免混用 OpenSSL |
| 存储 | JSON → SQLite（P1） | 上千接口时 JSON 全量读写会卡；增量同步需按 `java_ref` 索引 |
| JS 引擎 | boa_engine | 纯 Rust，不引 C 工具链，利于 Windows 自托管交叉编译；脚本场景对性能不敏感 |
| 插件语言 | Kotlin + IntelliJ Platform 2.x | 官方主推，PSI API 完整 |
| 插件仓库位置 | `ide-plugins/intellij/`（同仓） | PCAS 协议两端共享，改协议不会走偏 |
| 传输通道 | loopback HTTP + token | 避免局域网内任意主机可投递数据 |

---

## 安全约定

- 导入服务只绑 `127.0.0.1`，绝不监听 `0.0.0.0`
- 配对 token 首次生成后存 IDEA 设置，每次请求校验
- 敏感变量本地存储时标记 secret，界面打码
- 关闭 SSL 校验时界面明确告警，不静默放行
- 插件推送的数据视为不可信输入，落库前做结构校验与深度限制
