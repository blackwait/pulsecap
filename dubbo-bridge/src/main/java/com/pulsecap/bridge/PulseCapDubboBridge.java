package com.pulsecap.bridge;

import com.google.gson.Gson;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import org.apache.dubbo.config.ApplicationConfig;
import org.apache.dubbo.config.ReferenceConfig;
import org.apache.dubbo.config.RegistryConfig;
import org.apache.dubbo.rpc.RpcContext;
import org.apache.dubbo.rpc.service.GenericService;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import java.io.PrintWriter;
import java.net.Proxy;
import java.net.ProxySelector;
import java.net.SocketAddress;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * PulseCap 与 Apache Dubbo 的最小 JSON Lines Bridge。
 * 每行一个请求，每行一个结果，避免把 Java 序列化对象泄漏到 Rust/前端。
 */
public final class PulseCapDubboBridge {
    private static final Gson GSON = new Gson();

    public static void main(String[] args) throws Exception {
        disableHttpProxies();
        try (BufferedReader reader = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
             PrintWriter writer = new PrintWriter(new OutputStreamWriter(System.out, StandardCharsets.UTF_8), true)) {
            String line;
            while ((line = reader.readLine()) != null) {
                if (line.isBlank()) continue;
                writer.println(handle(JsonParser.parseString(line).getAsJsonObject()));
            }
        }
    }

    /**
     * PulseCap 开启系统代理时，Nacos gRPC(9848) 会被 HTTP 代理截走并握手失败。
     * Bridge 进程主动直连，不继承 macOS/JVM 系统代理。
     */
    private static void disableHttpProxies() {
        System.setProperty("java.net.useSystemProxies", "false");
        for (String key : new String[]{
            "http.proxyHost", "http.proxyPort", "http.nonProxyHosts",
            "https.proxyHost", "https.proxyPort",
            "ftp.proxyHost", "ftp.proxyPort",
            "socksProxyHost", "socksProxyPort", "socksNonProxyHosts",
            "http.proxyUser", "http.proxyPassword",
            "https.proxyUser", "https.proxyPassword",
        }) {
            System.clearProperty(key);
        }
        ProxySelector.setDefault(new ProxySelector() {
            @Override
            public List<Proxy> select(URI uri) {
                return List.of(Proxy.NO_PROXY);
            }

            @Override
            public void connectFailed(URI uri, SocketAddress sa, IOException ioe) {
                // ignore — Bridge 始终直连
            }
        });
    }

    private static String handle(JsonObject request) {
        long started = System.currentTimeMillis();
        JsonObject spec = request.has("spec") ? request.getAsJsonObject("spec") : request;
        String protocol = text(spec, "protocol", "dubbo2");
        String serialization = text(spec, "serialization", "hessian2");
        String endpoint = text(spec, "endpoint", "");
        String service = text(spec, "interface_name", "");
        String method = text(spec, "method_name", "");
        int timeoutMs = integer(request, "timeout_ms", 30_000, 100, 300_000);
        try {
            if (service.isBlank() || method.isBlank()) throw new IllegalArgumentException("interface_name 和 method_name 不能为空");
            ReferenceConfig<GenericService> reference = new ReferenceConfig<>();
            reference.setInterface(service);
            reference.setGeneric("true");
            reference.setProtocol(protocol.equalsIgnoreCase("triple") ? "tri" : "dubbo");
            if (!endpoint.isBlank()) reference.setUrl(endpoint);
            if (spec.has("group") && !spec.get("group").isJsonNull()) reference.setGroup(text(spec, "group", null));
            if (spec.has("version") && !spec.get("version").isJsonNull()) reference.setVersion(text(spec, "version", null));
            String application = text(spec, "application", "pulsecap-rpc-client");
            ApplicationConfig applicationConfig = new ApplicationConfig(application.isBlank() ? "pulsecap-rpc-client" : application);
            applicationConfig.setQosEnable(false);
            reference.setApplication(applicationConfig);
            if (spec.has("registry") && !spec.get("registry").isJsonNull()) reference.setRegistry(new RegistryConfig(text(spec, "registry", null)));
            if (!serialization.isBlank()) reference.setParameters(Map.of("serialization", serialization));
            reference.setTimeout(timeoutMs);
            reference.setRetries(0);
            reference.setCheck(false);
            GenericService client = reference.get();
            List<String> parameterTypes = strings(spec.getAsJsonArray("parameter_types"));
            Object[] arguments = arguments(spec, parameterTypes.size());
            RpcContext.getClientAttachment().setAttachments(stringMap(spec.getAsJsonObject("metadata")));
            Object value;
            Map<String, String> responseAttachments;
            try {
                value = client.$invoke(method, parameterTypes.toArray(String[]::new), arguments);
                responseAttachments = new LinkedHashMap<>(RpcContext.getClientResponseContext().getAttachments());
            } finally {
                RpcContext.removeClientAttachment();
                RpcContext.removeClientResponseContext();
                reference.destroy();
            }
            Map<String, Object> result = new LinkedHashMap<>();
            result.put("success", true);
            result.put("protocol", protocol.toLowerCase());
            result.put("serialization", serialization.toLowerCase());
            result.put("endpoint", endpoint);
            result.put("service", service);
            result.put("method", method);
            result.put("elapsed_ms", System.currentTimeMillis() - started);
            result.put("result_json", GSON.toJson(value));
            result.put("attachments", responseAttachments);
            return GSON.toJson(result);
        } catch (Throwable error) {
            Map<String, Object> result = new LinkedHashMap<>();
            result.put("success", false);
            result.put("protocol", protocol.toLowerCase());
            result.put("serialization", serialization.toLowerCase());
            result.put("endpoint", endpoint);
            result.put("service", service);
            result.put("method", method);
            result.put("elapsed_ms", System.currentTimeMillis() - started);
            result.put("attachments", Map.of());
            result.put("error", formatError(error));
            result.put("error_stage", "dubbo-bridge-invoke");
            return GSON.toJson(result);
        }
    }

    private static String formatError(Throwable error) {
        StringBuilder message = new StringBuilder();
        Throwable current = error;
        int depth = 0;
        while (current != null && depth < 8) {
            String part = current.getMessage();
            if (part == null || part.isBlank()) part = current.getClass().getSimpleName();
            if (message.indexOf(part) < 0) {
                if (message.length() > 0) message.append(" | ");
                message.append(part);
            }
            current = current.getCause();
            depth++;
        }
        return message.length() == 0 ? error.getClass().getName() : message.toString();
    }

    private static Object[] arguments(JsonObject spec, int parameterCount) {
        String raw = text(spec, "request_json", "{}");
        if (parameterCount == 0) return new Object[0];
        JsonElement value = JsonParser.parseString(raw);
        if (parameterCount == 1) return new Object[]{GSON.fromJson(value, Object.class)};
        if (!value.isJsonArray()) throw new IllegalArgumentException("多参数 Dubbo 调用的 request_json 必须是 JSON 数组");
        JsonArray array = value.getAsJsonArray();
        if (array.size() != parameterCount) {
            throw new IllegalArgumentException("多参数 Dubbo 调用的参数数量不匹配，期望 " + parameterCount + "，实际 " + array.size());
        }
        Object[] result = new Object[array.size()];
        for (int index = 0; index < array.size(); index++) result[index] = GSON.fromJson(array.get(index), Object.class);
        return result;
    }

    private static List<String> strings(JsonArray array) {
        if (array == null) return List.of();
        List<String> values = new ArrayList<>();
        for (JsonElement item : array) values.add(item.getAsString());
        return values;
    }

    private static Map<String, String> stringMap(JsonObject object) {
        if (object == null) return Map.of();
        Map<String, String> values = new LinkedHashMap<>();
        for (Map.Entry<String, JsonElement> entry : object.entrySet()) {
            if (!entry.getValue().isJsonNull()) values.put(entry.getKey(), entry.getValue().getAsString());
        }
        return values;
    }

    private static String text(JsonObject object, String name, String fallback) {
        JsonElement value = object.get(name);
        return value == null || value.isJsonNull() ? fallback : value.getAsString();
    }

    private static int integer(JsonObject object, String name, int fallback, int min, int max) {
        JsonElement value = object.get(name);
        if (value == null || value.isJsonNull()) return fallback;
        return Math.max(min, Math.min(max, value.getAsInt()));
    }
}
