# Dubbo Triple + Protobuf 本地样例

该样例由三个 Maven 模块组成：`demo-api` 生成 Protobuf/gRPC descriptor，`demo-provider` 暴露 Triple 兼容的 Protobuf 服务，`demo-consumer` 调用服务。Provider 代码同时标注了 `@DubboService(protocol = "tri")`，因此 IDEA 插件会把它识别为 RPC 接口。

说明：Provider 使用 gRPC Java 提供 Triple-compatible HTTP/2 Protobuf 端点，用于验证 PulseCap 的动态 Protobuf 调用；它不是完整的 Apache Dubbo Triple runtime Provider。Apache Dubbo2 泛化调用请使用 `dubbo-bridge` 连接真实 Dubbo2 服务。

```bash
cd examples/dubbo-protobuf-demo
/Users/black/Downloads/apache-maven-3.9.9/bin/mvn -DskipTests package
java -jar demo-provider/target/demo-provider-0.1.0.jar
java -jar demo-consumer/target/demo-consumer-0.1.0.jar
```

在 PulseCap 中打开「高级协议 → gRPC」，导入 `demo-api/src/main/proto/greeter.proto`，选择 `/pulsecap.demo.Greeter/SayHello`，Endpoint 使用 `http://127.0.0.1:50051`，请求体为 `{"name":"PulseCap"}`。IDEA 插件导出 Provider 后，也可以在工作区中按 RPC 方式保存和调用。
