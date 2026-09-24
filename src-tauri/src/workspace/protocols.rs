//! WebSocket、SSE、gRPC 与 MQTT 的独立执行器。

use anyhow::{Context, Result};
use base64::Engine;
use bytes::{Buf, BufMut};
use futures_util::{SinkExt, StreamExt};
use http::uri::PathAndQuery;
use prost::Message as _;
use prost_reflect::{DescriptorPool, DynamicMessage, MethodDescriptor};
use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, QoS, Transport};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use tonic::codec::{Codec, DecodeBuf, Decoder, EncodeBuf, Encoder};
use tonic::transport::{Channel, ClientTlsConfig, Endpoint};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtocolMessage {
    pub direction: String,
    pub kind: String,
    pub data: String,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtocolResult {
    pub connected: bool,
    pub elapsed_ms: u64,
    pub messages: Vec<ProtocolMessage>,
    #[serde(default)]
    pub metadata: HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WebSocketSpec {
    pub url: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub messages: Vec<String>,
    #[serde(default)]
    pub socket_io: bool,
    #[serde(default = "default_max_messages")]
    pub max_messages: usize,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SseSpec {
    pub url: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default = "default_max_messages")]
    pub max_events: usize,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MqttSpec {
    pub host: String,
    #[serde(default = "default_mqtt_port")]
    pub port: u16,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub tls: bool,
    pub topic: String,
    #[serde(default)]
    pub payload: String,
    #[serde(default)]
    pub qos: u8,
    #[serde(default = "default_true")]
    pub subscribe: bool,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GrpcSpec {
    pub endpoint: String,
    pub method: String,
    #[serde(default)]
    pub request_json: String,
    pub descriptor_b64: String,
    #[serde(default)]
    pub metadata: HashMap<String, String>,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProtoSource {
    pub name: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrpcSchema {
    pub source: String,
    pub services: Vec<GrpcService>,
    pub descriptor_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrpcService {
    pub name: String,
    pub methods: Vec<GrpcMethod>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrpcMethod {
    pub name: String,
    pub path: String,
    pub input_type: String,
    pub output_type: String,
    pub client_streaming: bool,
    pub server_streaming: bool,
}

fn default_max_messages() -> usize {
    100
}

fn default_timeout_ms() -> u64 {
    10_000
}

fn default_mqtt_port() -> u16 {
    1883
}

fn default_true() -> bool {
    true
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or(0)
}

/// 单条协议消息的保存上限，防止超大帧占满内存并撑爆 IPC。
const MAX_MESSAGE_DATA_BYTES: usize = 1024 * 1024;

fn record(direction: &str, kind: &str, data: impl Into<String>) -> ProtocolMessage {
    let data = data.into();
    let data = if data.len() > MAX_MESSAGE_DATA_BYTES {
        let mut end = MAX_MESSAGE_DATA_BYTES;
        while end > 0 && !data.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…（已截断，共 {} 字节）", &data[..end], data.len())
    } else {
        data
    };
    ProtocolMessage {
        direction: direction.into(),
        kind: kind.into(),
        data,
        timestamp_ms: now_ms(),
    }
}

pub async fn websocket(spec: WebSocketSpec) -> Result<ProtocolResult> {
    let started = Instant::now();
    let connect_url = if spec.socket_io {
        let mut url = url::Url::parse(&spec.url)?;
        if !url.query_pairs().any(|(name, _)| name == "EIO") {
            url.query_pairs_mut()
                .append_pair("EIO", "4")
                .append_pair("transport", "websocket");
        }
        url.to_string()
    } else {
        spec.url.clone()
    };
    let mut request = connect_url.as_str().into_client_request()?;
    for (name, value) in &spec.headers {
        request.headers_mut().insert(
            http::header::HeaderName::from_bytes(name.as_bytes())?,
            http::header::HeaderValue::from_str(value)?,
        );
    }
    let timeout = Duration::from_millis(spec.timeout_ms.clamp(100, 300_000));
    let (stream, response) =
        tokio::time::timeout(timeout, tokio_tungstenite::connect_async(request))
            .await
            .context("WebSocket 连接超时")??;
    let (mut writer, mut reader) = stream.split();
    let mut messages = vec![record(
        "system",
        "connected",
        format!("HTTP {}", response.status()),
    )];

    if spec.socket_io {
        let handshake = tokio::time::timeout(Duration::from_secs(5), reader.next())
            .await
            .context("Socket.IO 等待 Engine.IO 握手超时")?
            .ok_or_else(|| anyhow::anyhow!("Socket.IO 服务在握手前关闭连接"))??;
        match handshake {
            Message::Text(text) if text.starts_with('0') => {
                messages.push(record("in", "engine.io-open", text.to_string()))
            }
            Message::Text(text) => anyhow::bail!("Socket.IO Engine.IO 握手无效: {text}"),
            other => anyhow::bail!("Socket.IO 握手帧类型无效: {other:?}"),
        }
        writer.send(Message::Text("40".into())).await?;
        messages.push(record("out", "socket.io-connect", "40"));
        let namespace_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let frame = tokio::time::timeout_at(namespace_deadline, reader.next())
                .await
                .context("Socket.IO 等待 namespace 连接确认超时")?
                .ok_or_else(|| anyhow::anyhow!("Socket.IO 服务在 namespace 确认前关闭连接"))??;
            match frame {
                Message::Text(text) if text == "2" => {
                    writer.send(Message::Text("3".into())).await?;
                    messages.push(record("in", "engine.io-ping", "2"));
                    messages.push(record("out", "engine.io-pong", "3"));
                }
                Message::Text(text) if text.starts_with("40") => {
                    messages.push(record("in", "socket.io-connected", text.to_string()));
                    break;
                }
                Message::Text(text) if text.starts_with("44") => {
                    anyhow::bail!("Socket.IO namespace 连接失败: {text}")
                }
                Message::Text(text) => {
                    messages.push(record("in", "socket.io-handshake", text.to_string()))
                }
                Message::Ping(bytes) => writer.send(Message::Pong(bytes)).await?,
                Message::Close(frame) => anyhow::bail!(
                    "Socket.IO 服务在 namespace 确认前关闭连接: {}",
                    frame.map(|value| value.to_string()).unwrap_or_default()
                ),
                _ => {}
            }
        }
    }
    for text in &spec.messages {
        let data = if spec.socket_io && !text.starts_with('4') {
            format!("42{text}")
        } else {
            text.clone()
        };
        writer.send(Message::Text(data.clone().into())).await?;
        messages.push(record("out", "text", data));
    }

    let deadline = tokio::time::Instant::now() + timeout;
    let limit = spec.max_messages.clamp(1, 1000);
    while messages
        .iter()
        .filter(|item| item.direction == "in")
        .count()
        < limit
    {
        let next = tokio::time::timeout_at(deadline, reader.next()).await;
        let Ok(Some(frame)) = next else { break };
        match frame? {
            Message::Text(text) => {
                let text = text.to_string();
                if spec.socket_io && text == "2" {
                    writer.send(Message::Text("3".into())).await?;
                    messages.push(record("in", "engine.io-ping", "2"));
                    messages.push(record("out", "engine.io-pong", "3"));
                } else {
                    messages.push(record("in", "text", text));
                }
            }
            Message::Binary(bytes) => messages.push(record(
                "in",
                "binary",
                base64::engine::general_purpose::STANDARD.encode(bytes),
            )),
            Message::Ping(bytes) => {
                writer.send(Message::Pong(bytes.clone())).await?;
                messages.push(record("in", "ping", hex::encode(bytes)));
            }
            Message::Pong(bytes) => messages.push(record("in", "pong", hex::encode(bytes))),
            Message::Close(frame) => {
                messages.push(record(
                    "system",
                    "closed",
                    frame.map(|value| value.to_string()).unwrap_or_default(),
                ));
                break;
            }
            Message::Frame(_) => {}
        }
    }
    let _ = writer.close().await;
    Ok(ProtocolResult {
        connected: true,
        elapsed_ms: started.elapsed().as_millis() as u64,
        messages,
        metadata: HashMap::new(),
    })
}

pub async fn sse(spec: SseSpec) -> Result<ProtocolResult> {
    let started = Instant::now();
    let timeout = Duration::from_millis(spec.timeout_ms.clamp(100, 300_000));
    let client = reqwest::Client::builder()
        .connect_timeout(timeout)
        // 不继承进程环境变量中的代理，避免开着系统代理时自我回环或走失效代理
        .no_proxy()
        .build()?;
    let mut request = client.get(&spec.url).header("Accept", "text/event-stream");
    for (name, value) in &spec.headers {
        request = request.header(name, value);
    }
    let response = request.send().await?.error_for_status()?;
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let mut stream = response.bytes_stream();
    let mut buffer = String::new();
    let mut messages = Vec::new();
    let limit = spec.max_events.clamp(1, 1000);
    let deadline = tokio::time::Instant::now() + timeout;
    while messages.len() < limit {
        let Ok(next) = tokio::time::timeout_at(deadline, stream.next()).await else {
            break;
        };
        let Some(chunk) = next.transpose()? else {
            break;
        };
        buffer.push_str(&String::from_utf8_lossy(&chunk));
        anyhow::ensure!(
            buffer.len() <= 10 * 1024 * 1024,
            "SSE 事件流缓冲超过 10 MB（服务端未发送事件分隔符）"
        );
        while let Some(index) = buffer.find("\n\n").or_else(|| buffer.find("\r\n\r\n")) {
            let separator_len = if buffer[index..].starts_with("\r\n\r\n") {
                4
            } else {
                2
            };
            let block = buffer[..index].to_string();
            buffer.drain(..index + separator_len);
            let mut event = "message".to_string();
            let mut id = String::new();
            let mut data = Vec::new();
            for line in block.lines() {
                if let Some(value) = line.strip_prefix("event:") {
                    event = value.trim().to_string();
                } else if let Some(value) = line.strip_prefix("id:") {
                    id = value.trim().to_string();
                } else if let Some(value) = line.strip_prefix("data:") {
                    data.push(value.trim_start().to_string());
                }
            }
            if !data.is_empty() || !id.is_empty() {
                messages.push(record("in", &event, data.join("\n")));
            }
            if messages.len() >= limit {
                break;
            }
        }
    }
    Ok(ProtocolResult {
        connected: true,
        elapsed_ms: started.elapsed().as_millis() as u64,
        messages,
        metadata: HashMap::from([("content-type".into(), content_type)]),
    })
}

pub async fn mqtt(spec: MqttSpec) -> Result<ProtocolResult> {
    let started = Instant::now();
    let timeout = Duration::from_millis(spec.timeout_ms.clamp(100, 300_000));
    let client_id = if spec.client_id.trim().is_empty() {
        format!("pulsecap-{}", uuid::Uuid::new_v4())
    } else {
        spec.client_id.clone()
    };
    let mut options = MqttOptions::new(client_id, &spec.host, spec.port);
    options.set_keep_alive(Duration::from_secs(15));
    if !spec.username.is_empty() {
        options.set_credentials(&spec.username, &spec.password);
    }
    if spec.tls {
        options.set_transport(Transport::tls_with_default_config());
    }
    let (client, mut event_loop) = AsyncClient::new(options, 20);
    let qos = match spec.qos {
        0 => QoS::AtMostOnce,
        1 => QoS::AtLeastOnce,
        _ => QoS::ExactlyOnce,
    };
    if spec.subscribe {
        client.subscribe(&spec.topic, qos).await?;
    }
    if !spec.payload.is_empty() {
        client
            .publish(&spec.topic, qos, false, spec.payload.as_bytes())
            .await?;
    }
    let mut messages = Vec::new();
    let deadline = tokio::time::Instant::now() + timeout;
    while messages.len() < 100 {
        let Ok(event) = tokio::time::timeout_at(deadline, event_loop.poll()).await else {
            break;
        };
        match event? {
            Event::Incoming(Incoming::ConnAck(_)) => {
                messages.push(record("system", "connected", "MQTT connected"));
            }
            Event::Incoming(Incoming::Publish(publish)) => messages.push(record(
                "in",
                &publish.topic,
                String::from_utf8_lossy(&publish.payload).to_string(),
            )),
            Event::Outgoing(outgoing) => {
                messages.push(record("out", "packet", format!("{outgoing:?}")))
            }
            incoming => messages.push(record("system", "packet", format!("{incoming:?}"))),
        }
        if !spec.subscribe && messages.iter().any(|item| item.kind == "packet") {
            break;
        }
    }
    let _ = client.disconnect().await;
    Ok(ProtocolResult {
        connected: messages.iter().any(|item| item.kind == "connected"),
        elapsed_ms: started.elapsed().as_millis() as u64,
        messages,
        metadata: HashMap::new(),
    })
}

pub fn import_proto(sources: Vec<ProtoSource>) -> Result<GrpcSchema> {
    anyhow::ensure!(
        !sources.is_empty() && sources.len() <= 100,
        "请选择 1 到 100 个 proto 文件"
    );
    let total_size = sources
        .iter()
        .map(|source| source.content.len())
        .sum::<usize>();
    anyhow::ensure!(
        total_size <= 10 * 1024 * 1024,
        "proto 文件总大小不能超过 10 MB"
    );
    let temp_dir = std::env::temp_dir().join(format!("pulsecap-proto-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir)?;
    let compiled = (|| -> Result<GrpcSchema> {
        let mut files = Vec::with_capacity(sources.len());
        for source in sources {
            let relative = source.name.replace('\\', "/");
            anyhow::ensure!(
                !relative.starts_with('/')
                    && !relative
                        .split('/')
                        .any(|part| part == ".." || part.is_empty())
                    && relative.ends_with(".proto"),
                "非法 proto 文件名：{}",
                source.name
            );
            let path = temp_dir.join(relative);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, source.content)?;
            files.push(path);
        }
        let descriptor = protox::compile(files, [&temp_dir])?;
        Ok(schema_from_descriptors("proto", &descriptor.file))
    })();
    let _ = std::fs::remove_dir_all(temp_dir);
    compiled
}

pub async fn reflect_grpc(endpoint: String, timeout_ms: u64) -> Result<GrpcSchema> {
    let channel = grpc_channel(&endpoint, timeout_ms).await?;
    let mut client =
        tonic_reflection::pb::v1alpha::server_reflection_client::ServerReflectionClient::new(
            channel,
        );
    let request = tonic_reflection::pb::v1alpha::ServerReflectionRequest {
        host: String::new(),
        message_request: Some(
            tonic_reflection::pb::v1alpha::server_reflection_request::MessageRequest::ListServices(
                String::new(),
            ),
        ),
    };
    let timeout = Duration::from_millis(timeout_ms.clamp(100, 300_000));
    let outbound = futures_util::stream::iter([request]);
    let response = tokio::time::timeout(timeout, client.server_reflection_info(outbound))
        .await
        .context("gRPC 反射请求超时")??;
    let mut stream = response.into_inner();
    let mut services = Vec::new();
    let deadline = tokio::time::Instant::now() + timeout;
    while let Some(item) = tokio::time::timeout_at(deadline, stream.message())
        .await
        .context("gRPC 反射流读取超时")??
    {
        if let Some(tonic_reflection::pb::v1alpha::server_reflection_response::MessageResponse::ListServicesResponse(list)) = item.message_response {
            services.extend(list.service.into_iter().map(|service| GrpcService {
                name: service.name,
                methods: Vec::new(),
            }));
        }
    }
    services.sort_by(|left, right| left.name.cmp(&right.name));
    let descriptor_requests = services
        .iter()
        .map(|service| tonic_reflection::pb::v1alpha::ServerReflectionRequest {
            host: String::new(),
            message_request: Some(
                tonic_reflection::pb::v1alpha::server_reflection_request::MessageRequest::FileContainingSymbol(
                    service.name.clone(),
                ),
            ),
        })
        .collect::<Vec<_>>();
    if descriptor_requests.is_empty() {
        return Ok(GrpcSchema {
            source: "reflection".into(),
            services,
            descriptor_b64: String::new(),
        });
    }
    let response = tokio::time::timeout(
        timeout,
        client.server_reflection_info(futures_util::stream::iter(descriptor_requests)),
    )
    .await
    .context("gRPC 描述符反射超时")??;
    let mut stream = response.into_inner();
    let mut descriptors = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let deadline = tokio::time::Instant::now() + timeout;
    while let Some(item) = tokio::time::timeout_at(deadline, stream.message())
        .await
        .context("gRPC 描述符反射流读取超时")??
    {
        if let Some(
            tonic_reflection::pb::v1alpha::server_reflection_response::MessageResponse::FileDescriptorResponse(files),
        ) = item.message_response
        {
            for bytes in files.file_descriptor_proto {
                let descriptor = prost_types::FileDescriptorProto::decode(bytes.as_slice())?;
                let key = descriptor.name.clone().unwrap_or_default();
                if seen.insert(key) {
                    descriptors.push(descriptor);
                }
            }
        }
    }
    let reflected = schema_from_descriptors("reflection", &descriptors);
    Ok(if reflected.services.is_empty() {
        GrpcSchema {
            source: "reflection".into(),
            services,
            descriptor_b64: String::new(),
        }
    } else {
        reflected
    })
}

pub async fn grpc_unary(spec: GrpcSpec) -> Result<ProtocolResult> {
    let started = Instant::now();
    let descriptor_bytes = base64::engine::general_purpose::STANDARD
        .decode(spec.descriptor_b64.trim())
        .context("请先导入 proto 或执行服务反射")?;
    let pool =
        DescriptorPool::decode(descriptor_bytes.as_slice()).context("gRPC 描述符无法解析")?;
    let method_descriptor = find_grpc_method(&pool, &spec.method)?;
    let request_messages = encode_grpc_requests(
        &method_descriptor,
        &spec.request_json,
        method_descriptor.is_client_streaming(),
    )?;
    let channel = grpc_channel(&spec.endpoint, spec.timeout_ms).await?;
    let path = if spec.method.starts_with('/') {
        spec.method.clone()
    } else {
        format!("/{}", spec.method)
    };
    let mut client = tonic::client::Grpc::new(channel);
    client.ready().await?;
    let timeout = Duration::from_millis(spec.timeout_ms.clamp(100, 300_000));
    let path = PathAndQuery::from_maybe_shared(path)?;
    let output = method_descriptor.output();
    let (messages, metadata) = match (
        method_descriptor.is_client_streaming(),
        method_descriptor.is_server_streaming(),
    ) {
        (false, false) => {
            let mut request =
                tonic::Request::new(request_messages.into_iter().next().unwrap_or_default());
            apply_grpc_metadata(&mut request, &spec.metadata)?;
            let response =
                tokio::time::timeout(timeout, client.unary(request, path, RawCodec::default()))
                    .await
                    .context("gRPC 请求超时")??;
            let metadata = collect_grpc_metadata(response.metadata());
            let message = decode_grpc_message(output, response.into_inner(), 1)?;
            (vec![message], metadata)
        }
        (true, false) => {
            let mut request = tonic::Request::new(futures_util::stream::iter(request_messages));
            apply_grpc_metadata(&mut request, &spec.metadata)?;
            let response = tokio::time::timeout(
                timeout,
                client.client_streaming(request, path, RawCodec::default()),
            )
            .await
            .context("gRPC client streaming 请求超时")??;
            let metadata = collect_grpc_metadata(response.metadata());
            let message = decode_grpc_message(output, response.into_inner(), 1)?;
            (vec![message], metadata)
        }
        (false, true) => {
            let mut request =
                tonic::Request::new(request_messages.into_iter().next().unwrap_or_default());
            apply_grpc_metadata(&mut request, &spec.metadata)?;
            let response = tokio::time::timeout(
                timeout,
                client.server_streaming(request, path, RawCodec::default()),
            )
            .await
            .context("gRPC server streaming 连接超时")??;
            collect_grpc_stream(response, output, timeout).await?
        }
        (true, true) => {
            let mut request = tonic::Request::new(futures_util::stream::iter(request_messages));
            apply_grpc_metadata(&mut request, &spec.metadata)?;
            let response = tokio::time::timeout(
                timeout,
                client.streaming(request, path, RawCodec::default()),
            )
            .await
            .context("gRPC 双向流连接超时")??;
            collect_grpc_stream(response, output, timeout).await?
        }
    };
    Ok(ProtocolResult {
        connected: true,
        elapsed_ms: started.elapsed().as_millis() as u64,
        messages,
        metadata,
    })
}

fn encode_grpc_requests(
    method: &MethodDescriptor,
    request_json: &str,
    streaming: bool,
) -> Result<Vec<Vec<u8>>> {
    let raw = if request_json.trim().is_empty() {
        "{}"
    } else {
        request_json.trim()
    };
    let value: serde_json::Value = serde_json::from_str(raw).context("gRPC 请求不是有效 JSON")?;
    let values = if streaming {
        match value {
            serde_json::Value::Array(values) => values,
            value => vec![value],
        }
    } else {
        vec![value]
    };
    anyhow::ensure!(!values.is_empty(), "gRPC 流式请求至少需要一条消息");
    anyhow::ensure!(values.len() <= 1000, "gRPC 流式请求最多 1000 条消息");
    values
        .into_iter()
        .enumerate()
        .map(|(index, value)| {
            let json = serde_json::to_string(&value)?;
            let mut deserializer = serde_json::Deserializer::from_str(&json);
            let message = DynamicMessage::deserialize(method.input(), &mut deserializer)
                .with_context(|| format!("第 {} 条 gRPC 请求与输入消息类型不匹配", index + 1))?;
            deserializer.end()?;
            Ok(message.encode_to_vec())
        })
        .collect()
}

fn apply_grpc_metadata<T>(
    request: &mut tonic::Request<T>,
    metadata: &HashMap<String, String>,
) -> Result<()> {
    for (name, value) in metadata {
        if name.ends_with("-bin") {
            let key = name.parse::<tonic::metadata::MetadataKey<tonic::metadata::Binary>>()?;
            let value = base64::engine::general_purpose::STANDARD
                .decode(value.trim())
                .context("gRPC binary metadata 不是有效 Base64")?;
            request
                .metadata_mut()
                .insert_bin(key, tonic::metadata::MetadataValue::from_bytes(&value));
        } else {
            request.metadata_mut().insert(
                name.parse::<tonic::metadata::MetadataKey<tonic::metadata::Ascii>>()?,
                value.parse()?,
            );
        }
    }
    Ok(())
}

fn collect_grpc_metadata(metadata: &tonic::metadata::MetadataMap) -> HashMap<String, String> {
    metadata
        .iter()
        .filter_map(|entry| match entry {
            tonic::metadata::KeyAndValueRef::Ascii(key, value) => value
                .to_str()
                .ok()
                .map(|value| (key.to_string(), value.to_string())),
            tonic::metadata::KeyAndValueRef::Binary(key, value) => Some((
                key.to_string(),
                base64::engine::general_purpose::STANDARD.encode(value.as_encoded_bytes()),
            )),
        })
        .collect()
}

fn decode_grpc_message(
    descriptor: prost_reflect::MessageDescriptor,
    bytes: Vec<u8>,
    index: usize,
) -> Result<ProtocolMessage> {
    let message = DynamicMessage::decode(descriptor, bytes.as_slice())
        .context("gRPC 响应无法按输出消息类型解码")?;
    let json = serde_json::to_string_pretty(&message).context("gRPC 响应无法转换为 JSON")?;
    Ok(record("in", &format!("grpc-message #{index}"), json))
}

async fn collect_grpc_stream(
    response: tonic::Response<tonic::Streaming<Vec<u8>>>,
    descriptor: prost_reflect::MessageDescriptor,
    timeout: Duration,
) -> Result<(Vec<ProtocolMessage>, HashMap<String, String>)> {
    let metadata = collect_grpc_metadata(response.metadata());
    let mut stream = response.into_inner();
    let deadline = tokio::time::Instant::now() + timeout;
    let mut messages = Vec::new();
    while messages.len() < 100 {
        match tokio::time::timeout_at(deadline, stream.message()).await {
            Ok(Ok(Some(bytes))) => messages.push(decode_grpc_message(
                descriptor.clone(),
                bytes,
                messages.len() + 1,
            )?),
            Ok(Ok(None)) => break,
            Ok(Err(error)) => return Err(error.into()),
            Err(_) => break,
        }
    }
    Ok((messages, metadata))
}

async fn grpc_channel(endpoint: &str, timeout_ms: u64) -> Result<Channel> {
    let mut builder = Endpoint::from_shared(endpoint.to_string())?
        .connect_timeout(Duration::from_millis(timeout_ms.clamp(100, 300_000)));
    if endpoint.starts_with("https://") {
        builder = builder.tls_config(ClientTlsConfig::new().with_native_roots())?;
    }
    Ok(builder.connect().await?)
}

fn schema_from_descriptors(source: &str, files: &[prost_types::FileDescriptorProto]) -> GrpcSchema {
    let mut services = Vec::new();
    for file in files {
        let package = file.package.as_deref().unwrap_or_default();
        for service in &file.service {
            let short_name = service.name.as_deref().unwrap_or("Service");
            let full_name = if package.is_empty() {
                short_name.to_string()
            } else {
                format!("{package}.{short_name}")
            };
            services.push(GrpcService {
                name: full_name.clone(),
                methods: service
                    .method
                    .iter()
                    .map(|method| {
                        let name = method.name.clone().unwrap_or_default();
                        GrpcMethod {
                            path: format!("/{full_name}/{name}"),
                            name,
                            input_type: method.input_type.clone().unwrap_or_default(),
                            output_type: method.output_type.clone().unwrap_or_default(),
                            client_streaming: method.client_streaming.unwrap_or(false),
                            server_streaming: method.server_streaming.unwrap_or(false),
                        }
                    })
                    .collect(),
            });
        }
    }
    GrpcSchema {
        source: source.into(),
        services,
        descriptor_b64: base64::engine::general_purpose::STANDARD.encode(
            prost_types::FileDescriptorSet {
                file: files.to_vec(),
            }
            .encode_to_vec(),
        ),
    }
}

fn find_grpc_method(pool: &DescriptorPool, path: &str) -> Result<MethodDescriptor> {
    let path = path.trim().trim_start_matches('/');
    let (service_name, method_name) = path
        .split_once('/')
        .ok_or_else(|| anyhow::anyhow!("gRPC 方法路径应为 /package.Service/Method"))?;
    let service = pool
        .get_service_by_name(service_name)
        .ok_or_else(|| anyhow::anyhow!("描述符中找不到 gRPC 服务: {service_name}"))?;
    let method = service
        .methods()
        .find(|method| method.name() == method_name)
        .ok_or_else(|| anyhow::anyhow!("描述符中找不到 gRPC 方法: {path}"))?;
    Ok(method)
}

#[derive(Default, Clone)]
struct RawCodec;

#[derive(Default, Clone)]
struct RawEncoder;

#[derive(Default, Clone)]
struct RawDecoder;

impl Codec for RawCodec {
    type Encode = Vec<u8>;
    type Decode = Vec<u8>;
    type Encoder = RawEncoder;
    type Decoder = RawDecoder;

    fn encoder(&mut self) -> Self::Encoder {
        RawEncoder
    }

    fn decoder(&mut self) -> Self::Decoder {
        RawDecoder
    }
}

impl Encoder for RawEncoder {
    type Item = Vec<u8>;
    type Error = tonic::Status;

    fn encode(
        &mut self,
        item: Self::Item,
        destination: &mut EncodeBuf<'_>,
    ) -> Result<(), Self::Error> {
        destination.put_slice(&item);
        Ok(())
    }
}

impl Decoder for RawDecoder {
    type Item = Vec<u8>;
    type Error = tonic::Status;

    fn decode(&mut self, source: &mut DecodeBuf<'_>) -> Result<Option<Self::Item>, Self::Error> {
        Ok(Some(source.copy_to_bytes(source.remaining()).to_vec()))
    }
}
