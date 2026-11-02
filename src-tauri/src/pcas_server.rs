//! IntelliJ 插件导入通道。仅监听 loopback，并对每个请求校验配对 token。

use crate::state::AppState;
use crate::workspace::model::WorkspaceProject;
use crate::workspace::pcas::{
    json_depth, PcasApplyRequest, PcasDocument, MAX_DOCUMENT_BYTES, MAX_JSON_DEPTH, PCAS_VERSION,
};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde::Serialize;
use std::convert::Infallible;
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};
use tokio::net::TcpListener;
use tokio::sync::watch;

pub const PCAS_PORT: u16 = 9081;

#[derive(Debug, Clone, Serialize)]
pub struct PcasProjectSummary {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PcasServerConfig {
    pub address: String,
    pub token: String,
    pub protocol_version: &'static str,
}

pub fn load_or_create_token(app_dir: &Path) -> anyhow::Result<String> {
    let path = app_dir.join("pcas-token");
    if let Ok(token) = std::fs::read_to_string(&path) {
        let token = token.trim();
        if token.len() == 64 && token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Ok(token.to_string());
        }
    }
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    // 先写后改权限存在窗口期，直接用 OpenOptions 带 mode 创建（仅 unix）
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)?
            .write_all(token.as_bytes())?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&path, &token)?;
    }
    Ok(token)
}

pub async fn run(
    state: Arc<AppState>,
    app: AppHandle,
    mut shutdown: watch::Receiver<bool>,
) -> anyhow::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", PCAS_PORT)).await?;
    loop {
        tokio::select! {
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    return Ok(());
                }
            }
            accepted = listener.accept() => {
                let (stream, peer) = accepted?;
                if !peer.ip().is_loopback() {
                    continue;
                }
                let state = state.clone();
                let app = app.clone();
                tokio::spawn(async move {
                    let io = TokioIo::new(stream);
                    if let Err(error) = http1::Builder::new()
                        .serve_connection(io, service_fn(move |request| {
                            handle(request, state.clone(), app.clone())
                        }))
                        .await
                    {
                        tracing::debug!("PCAS 连接已关闭: {error}");
                    }
                });
            }
        }
    }
}

async fn handle(
    request: Request<Incoming>,
    state: Arc<AppState>,
    app: AppHandle,
) -> Result<Response<Full<Bytes>>, Infallible> {
    let response = match handle_inner(request, &state, &app).await {
        Ok(response) => response,
        Err((status, message)) => error_response(status, &message),
    };
    Ok(response)
}

async fn handle_inner(
    request: Request<Incoming>,
    state: &AppState,
    app: &AppHandle,
) -> Result<Response<Full<Bytes>>, (StatusCode, String)> {
    if !authorized(&request, &state.pcas_token) {
        return Err((StatusCode::UNAUTHORIZED, "配对 token 无效".to_string()));
    }
    match (request.method(), request.uri().path()) {
        (&Method::GET, "/v1/pcas/status") => json_response(
            StatusCode::OK,
            &serde_json::json!({
                "name": "PulseCap",
                "pcas_version": PCAS_VERSION,
                "address": format!("127.0.0.1:{PCAS_PORT}")
            }),
        ),
        (&Method::GET, "/v1/pcas/projects") => {
            let projects: Vec<PcasProjectSummary> = state
                .workspace
                .snapshot()
                .projects
                .into_iter()
                .map(|project: WorkspaceProject| PcasProjectSummary {
                    id: project.id,
                    name: project.name,
                })
                .collect();
            json_response(StatusCode::OK, &projects)
        }
        (&Method::POST, "/v1/pcas/preview") => {
            let document: PcasDocument = read_json(request).await?;
            let preview = state
                .workspace
                .preview_pcas_import(&document)
                .map_err(bad_request)?;
            json_response(StatusCode::OK, &preview)
        }
        (&Method::POST, "/v1/pcas/apply") => {
            let input: PcasApplyRequest = read_json(request).await?;
            let result = state
                .workspace
                .apply_pcas_import(&input.document, input.selected_java_refs.as_deref())
                .map_err(bad_request)?;
            let _ = app.emit("pcas://imported", &result);
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
            }
            json_response(StatusCode::OK, &result)
        }
        _ => Err((StatusCode::NOT_FOUND, "PCAS 接口不存在".to_string())),
    }
}

async fn read_json<T: serde::de::DeserializeOwned>(
    request: Request<Incoming>,
) -> Result<T, (StatusCode, String)> {
    if request
        .headers()
        .get(hyper::header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok())
        .is_some_and(|length| length > MAX_DOCUMENT_BYTES)
    {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            "PCAS 请求体超过 8 MiB".to_string(),
        ));
    }
    // Content-Length 预检可被 chunked 绕过，改为流式累计并在超限时中断
    let mut body = Vec::new();
    let mut incoming = request.into_body();
    loop {
        match incoming.frame().await {
            Some(Ok(frame)) => {
                if let Some(data) = frame.data_ref() {
                    if body.len() + data.len() > MAX_DOCUMENT_BYTES {
                        return Err((
                            StatusCode::PAYLOAD_TOO_LARGE,
                            "PCAS 请求体超过 8 MiB".to_string(),
                        ));
                    }
                    body.extend_from_slice(data);
                }
            }
            Some(Err(error)) => {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!("读取请求体失败：{error}"),
                ));
            }
            None => break,
        }
    }
    let value: serde_json::Value = serde_json::from_slice(&body)
        .map_err(|error| (StatusCode::BAD_REQUEST, format!("JSON 格式错误：{error}")))?;
    if json_depth(&value) > MAX_JSON_DEPTH {
        return Err((
            StatusCode::BAD_REQUEST,
            "PCAS JSON 嵌套超过 64 层".to_string(),
        ));
    }
    serde_json::from_value(value)
        .map_err(|error| (StatusCode::BAD_REQUEST, format!("PCAS 结构错误：{error}")))
}

fn authorized(request: &Request<Incoming>, expected: &str) -> bool {
    let bearer = request
        .headers()
        .get(hyper::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let legacy = request
        .headers()
        .get("x-pulsecap-token")
        .and_then(|value| value.to_str().ok());
    bearer
        .or(legacy)
        .is_some_and(|actual| constant_time_eq(actual.as_bytes(), expected.as_bytes()))
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0_u8, |diff, (left, right)| diff | (left ^ right))
        == 0
}

fn json_response<T: Serialize>(
    status: StatusCode,
    value: &T,
) -> Result<Response<Full<Bytes>>, (StatusCode, String)> {
    let body = serde_json::to_vec(value).map_err(|error| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("序列化响应失败：{error}"),
        )
    })?;
    Ok(Response::builder()
        .status(status)
        .header(
            hyper::header::CONTENT_TYPE,
            "application/json; charset=utf-8",
        )
        .body(Full::new(Bytes::from(body)))
        .expect("固定 HTTP 响应必须有效"))
}

fn error_response(status: StatusCode, message: &str) -> Response<Full<Bytes>> {
    json_response(status, &serde_json::json!({ "error": message })).unwrap_or_else(|_| {
        Response::new(Full::new(Bytes::from_static(
            b"{\"error\":\"internal error\"}",
        )))
    })
}

fn bad_request(error: anyhow::Error) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, format!("{error:#}"))
}
