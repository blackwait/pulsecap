# PCAS v1

PCAS（PulseCap API Spec）是 IntelliJ 插件与 PulseCap 桌面端之间的本地交换协议。
协议数据必须是 UTF-8 JSON，并通过 `pcas/pcas-v1.schema.json` 校验。

## 版本与传输

- `pcas_version` 固定为 `1.0`。
- 在线通道固定为 `http://127.0.0.1:9081/v1/pcas/*`，不得绑定其他地址。
- 每个请求使用 `Authorization: Bearer <token>`；token 由 PulseCap 首次启动生成。
- 请求体上限 8 MiB；协议输入视为不可信数据，接收端必须校验数量、长度和递归深度。
- 降级文件扩展名为 `.pcap-api.json`，内容与在线通道的 `document` 相同。

## java_ref

接口稳定标识格式：

```text
全限定类名#方法名(逗号分隔的全限定参数类型)
```

示例：

```text
com.example.job.JobController#add(com.example.job.AddJobReq,java.lang.Long)
```

规范化规则：

1. 类、参数使用 JVM 源码层全限定名；内部类使用 `$`。
2. primitive 保留 Java 关键字，数组追加 `[]`，varargs 统一为数组。
3. 泛型参数擦除，只保留原始类型；参数间无空格。
4. 方法重载由参数列表区分；返回类型不参与标识。
5. Controller 文件夹的 `java_ref` 只使用类的全限定名。
6. Controller 独立集合的 `collection.java_ref` 使用类的全限定名；接收端按项目根目录与该字段联合匹配集合。

## hash

`hash` 格式为 `sha256:<64 位小写十六进制>`。它只描述源码推导的 API
结构，不包含文件路径、行号、用户填写值或生成时间。

插件按以下顺序构造 JSON 对象，递归按键名字典序排列对象键，数组保持 PSI
声明顺序，使用 UTF-8、无额外空白序列化，再计算 SHA-256：

```text
java_ref, name, description, deprecated, method, path, alternate_paths,
consumes, query, headers, cookies, form, path_variables, multipart, request_body, response,
request_fields, response_fields
```

字符串保持原值，不做平台换行或路径分隔符转换。两端不得使用运行时对象的默认
`toString()` 作为 hash 输入。

配置全局响应包装模板时，模板文本也参与 hash。模板使用字符串
`"{{data}}"` 标记业务响应对象插入位置。

## 增量同步

- 同一项目集合内按 `java_ref` 匹配；无 `java_ref` 的手写接口永不触碰。
- 新接口直接加入；hash 未变化的接口保持不变。
- hash 变化时更新源码结构字段，但保留用户 Header、Auth、脚本、请求选项和已有参数值。
- `scope.complete=true` 时，scope 中已有但本次缺失的接口标记为 `orphaned`，绝不自动删除。
- `scope.complete=false` 时不根据缺失项推断源码删除。
- `/preview` 只返回 diff；`/apply` 仅落库 `selected_java_refs` 指定项。未提供选择时应用全部新增/变更/移除项。

## HTTP API

## Dubbo / Triple API

`apis[].rpc` 存在时，接口为 RPC API，`method` 固定为 `DUBBO`，`url` 使用
`rpc://接口全限定名/方法名` 作为展示地址。`rpc.protocol` 支持 `dubbo2`、`triple`、`grpc`；
`rpc.serialization` 支持 `protobuf`、`hessian2`、`fastjson2`、`java`、`kryo`、`fst`。
Triple/Protobuf 使用 `descriptor_b64` 动态解码；Dubbo2 使用 PulseCap Java Bridge 泛化调用。

```json
{
  "method": "DUBBO",
  "url": "rpc://com.example.Greeter/SayHello",
  "rpc": {
    "protocol": "triple",
    "serialization": "protobuf",
    "interface_name": "com.example.Greeter",
    "method_name": "SayHello",
    "parameter_types": ["com.example.HelloRequest"],
    "metadata": {},
    "streaming": false,
    "request_json": "{\"name\":\"PulseCap\"}"
  }
}
```

```text
GET  /v1/pcas/status
POST /v1/pcas/preview   body: PcasDocument
POST /v1/pcas/apply     body: { document, selected_java_refs? }
```

所有响应均为 JSON。错误响应格式为：

```json
{ "error": "可读错误信息" }
```
