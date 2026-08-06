# PulseCap Dubbo Bridge

这是 PulseCap 的可选 Dubbo2 执行器，使用 Apache Dubbo 泛化调用承载 Hessian2、Fastjson2、Java、Kryo、FST 等服务端序列化。

```bash
/Users/black/Downloads/apache-maven-3.9.9/bin/mvn -DskipTests package
export PULSECAP_DUBBO_BRIDGE="$PWD/target/pulsecap-dubbo-bridge-0.1.0.jar"
```

Bridge 使用 stdin/stdout JSON Lines，PulseCap 检测到 `.jar` 路径时会自动执行 `java -jar`。直连地址可使用 `dubbo://host:20880`，注册中心写入 `registry` 字段。
