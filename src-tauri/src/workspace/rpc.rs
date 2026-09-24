//! Dubbo/Triple 统一调用入口。
//!
//! Triple/Protobuf 复用 protocols.rs 的动态 descriptor 执行器；Dubbo2 通过
//! 可选的 Apache Dubbo Java Bridge 执行泛化调用，Bridge 使用 JSON Lines 通信。

use crate::process_utils::tokio_command;
use crate::workspace::model::{RpcProtocol, RpcSerialization, RpcSpec};
use crate::workspace::protocols::{self, GrpcSpec};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

const DUBBO_BRIDGE_STARTUP_GRACE_MS: u64 = 15_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcResponseResult {
    pub success: bool,
    pub protocol: RpcProtocol,
    pub serialization: RpcSerialization,
    pub endpoint: String,
    pub service: String,
    pub method: String,
    pub elapsed_ms: u64,
    #[serde(default)]
    pub result_json: Option<String>,
    #[serde(default)]
    pub result_b64: Option<String>,
    #[serde(default)]
    pub attachments: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub error_stage: Option<String>,
}

pub async fn invoke(spec: RpcSpec, timeout_ms: u64) -> Result<RpcResponseResult> {
    let started = std::time::Instant::now();
    match spec.protocol {
        RpcProtocol::Triple | RpcProtocol::Grpc => invoke_triple(spec, timeout_ms).await,
        RpcProtocol::Dubbo2 => invoke_bridge(spec, timeout_ms, started).await,
    }
}

async fn invoke_triple(spec: RpcSpec, timeout_ms: u64) -> Result<RpcResponseResult> {
    anyhow::ensure!(!spec.endpoint.trim().is_empty(), "RPC Endpoint 不能为空");
    anyhow::ensure!(
        spec.descriptor_b64
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty()),
        "Triple/Protobuf 调用需要 proto descriptor，请先导入 proto 或执行服务反射"
    );
    let method = format!(
        "/{}/{}",
        spec.interface_name.trim().trim_start_matches('/'),
        spec.method_name.trim()
    );
    let endpoint = spec
        .endpoint
        .strip_prefix("tri://")
        .or_else(|| spec.endpoint.strip_prefix("triple://"))
        .map(|value| format!("http://{value}"))
        .unwrap_or_else(|| spec.endpoint.clone());
    let result = protocols::grpc_unary(GrpcSpec {
        endpoint: endpoint.clone(),
        method,
        request_json: spec.request_json.clone(),
        descriptor_b64: spec.descriptor_b64.unwrap_or_default(),
        metadata: spec.metadata.clone(),
        timeout_ms,
    })
    .await
    .context("Triple/Protobuf 调用失败")?;
    let result_json = result.messages.last().map(|item| item.data.clone());
    Ok(RpcResponseResult {
        success: result.connected,
        protocol: spec.protocol,
        serialization: spec.serialization,
        endpoint,
        service: spec.interface_name,
        method: spec.method_name,
        elapsed_ms: result.elapsed_ms,
        result_json,
        result_b64: None,
        attachments: result.metadata,
        error: None,
        error_stage: None,
    })
}

async fn invoke_bridge(
    spec: RpcSpec,
    timeout_ms: u64,
    started: std::time::Instant,
) -> Result<RpcResponseResult> {
    let bridge = resolve_bridge();
    let request = serde_json::json!({
        "op": "invoke",
        "timeout_ms": timeout_ms.clamp(100, 300_000),
        "spec": spec,
    });
    let mut command = if bridge
        .extension()
        .is_some_and(|extension| extension == "jar")
    {
        let mut command =
            tokio_command(std::env::var("JAVA_BIN").unwrap_or_else(|_| "java".into()));
        command
            .args([
                "-Djava.net.useSystemProxies=false",
                "-Dhttp.proxyHost=",
                "-Dhttps.proxyHost=",
                "-DsocksProxyHost=",
                "--add-opens=java.base/java.lang=ALL-UNNAMED",
                "--add-opens=java.base/java.math=ALL-UNNAMED",
            ])
            .arg("-jar")
            .arg(&bridge);
        command
    } else {
        tokio_command(&bridge)
    };
    // Nacos gRPC 不能走 PulseCap 系统代理，否则 9848 握手失败。
    for key in [
        "http_proxy",
        "https_proxy",
        "ftp_proxy",
        "all_proxy",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "FTP_PROXY",
        "ALL_PROXY",
        "JAVA_TOOL_OPTIONS",
    ] {
        command.env_remove(key);
    }
    let mut child = command
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| {
            format!(
                "无法启动 Dubbo Bridge：{}。请构建 dubbo-bridge 或设置 PULSECAP_DUBBO_BRIDGE",
                bridge.display()
            )
        })?;
    let mut stdin = child.stdin.take().context("Dubbo Bridge stdin 不可用")?;
    stdin
        .write_all(serde_json::to_string(&request)?.as_bytes())
        .await?;
    stdin.write_all(b"\n").await?;
    drop(stdin);
    let invocation_timeout_ms = timeout_ms.clamp(100, 300_000);
    let bridge_timeout_ms = invocation_timeout_ms.saturating_add(DUBBO_BRIDGE_STARTUP_GRACE_MS);
    let output = tokio::time::timeout(
        Duration::from_millis(bridge_timeout_ms),
        child.wait_with_output(),
    )
    .await
    .map_err(|_| {
        anyhow::anyhow!(
            "Dubbo Bridge 总超时：业务调用超时 {} ms，Bridge 启动宽限 {} ms",
            invocation_timeout_ms,
            DUBBO_BRIDGE_STARTUP_GRACE_MS
        )
    })??;
    if !output.status.success() {
        anyhow::bail!(
            "Dubbo Bridge 退出码 {:?}: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let stdout = String::from_utf8(output.stdout).context("Dubbo Bridge 输出不是 UTF-8")?;
    // Bridge 协议是 JSON Lines，但 Dubbo 日志框架可能往 stdout 混入日志行，
    // 取首个能解析为结果的行，而不是机械地取第一行/最后一行。
    let mut response: Option<RpcResponseResult> = None;
    for line in stdout.lines().filter(|line| !line.trim().is_empty()) {
        if let Ok(parsed) = serde_json::from_str::<RpcResponseResult>(line) {
            response = Some(parsed);
            break;
        }
    }
    let mut response = response.context("Dubbo Bridge 没有返回有效结果")?;
    if response.elapsed_ms == 0 {
        response.elapsed_ms = started.elapsed().as_millis() as u64;
    }
    Ok(response)
}

fn resolve_bridge() -> PathBuf {
    if let Some(path) = std::env::var_os("PULSECAP_DUBBO_BRIDGE") {
        return PathBuf::from(path);
    }
    let mut candidates = vec![PathBuf::from(
        "dubbo-bridge/target/pulsecap-dubbo-bridge-0.1.0.jar",
    )];
    if let Ok(executable) = std::env::current_exe() {
        if let Some(directory) = executable.parent() {
            candidates.push(directory.join("dubbo-bridge/pulsecap-dubbo-bridge.jar"));
            candidates.push(directory.join("resources/dubbo-bridge/pulsecap-dubbo-bridge.jar"));
            if let Some(bundle) = directory.parent() {
                candidates.push(bundle.join("Resources/dubbo-bridge/pulsecap-dubbo-bridge.jar"));
            }
        }
    }
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("dubbo-bridge"))
}
