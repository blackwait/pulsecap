//! 基于集合 Example 的本地 Mock Server。

use crate::store::HeaderPair;
use crate::workspace::http_client::interpolate;
use crate::workspace::model::{ApiExample, ApiItem, WorkspaceData};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;
use tokio::net::TcpListener;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MockServerConfig {
    #[serde(default = "default_mock_port")]
    pub port: u16,
    #[serde(default)]
    pub collection_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MockServerStatus {
    pub running: bool,
    pub address: String,
    pub collection_id: Option<String>,
    pub log_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct MockRequestLog {
    pub id: String,
    pub timestamp_ms: u64,
    pub method: String,
    pub path: String,
    pub status: u16,
    pub api_id: Option<String>,
    pub api_name: Option<String>,
    pub example_name: Option<String>,
    pub elapsed_ms: u64,
}

struct RunningMock {
    config: MockServerConfig,
    shutdown: tokio::sync::watch::Sender<bool>,
    handle: tokio::task::JoinHandle<()>,
}

#[derive(Default)]
pub struct MockServerRegistry {
    running: Mutex<Option<RunningMock>>,
    logs: Arc<Mutex<VecDeque<MockRequestLog>>>,
}

impl MockServerRegistry {
    pub async fn start(
        &self,
        config: MockServerConfig,
        data: WorkspaceData,
        vars: HashMap<String, String>,
    ) -> anyhow::Result<MockServerStatus> {
        anyhow::ensure!(config.port > 0, "Mock Server 端口必须大于 0");
        if let Some(collection_id) = config.collection_id.as_deref() {
            anyhow::ensure!(
                data.collections.iter().any(|item| item.id == collection_id),
                "Mock 集合不存在"
            );
        }
        self.stop().await;
        let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), config.port);
        let listener = TcpListener::bind(address).await?;
        let apis = Arc::new(
            data.apis
                .into_iter()
                .filter(|api| {
                    config
                        .collection_id
                        .as_deref()
                        .is_none_or(|id| api.collection_id == id)
                })
                .collect::<Vec<_>>(),
        );
        let vars = Arc::new(vars);
        let logs = self.logs.clone();
        let (shutdown, mut shutdown_rx) = tokio::sync::watch::channel(false);
        let handle = tokio::spawn(async move {
            let mut connections = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    _ = shutdown_rx.changed() => {
                        connections.abort_all();
                        while connections.join_next().await.is_some() {}
                        break;
                    }
                    Some(_) = connections.join_next(), if !connections.is_empty() => {}
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { continue };
                        let apis = apis.clone();
                        let vars = vars.clone();
                        let logs = logs.clone();
                        connections.spawn(async move {
                            let service = service_fn(move |request| {
                                handle_request(request, apis.clone(), vars.clone(), logs.clone())
                            });
                            let _ = http1::Builder::new()
                                .keep_alive(true)
                                .serve_connection(TokioIo::new(stream), service)
                                .await;
                        });
                    }
                }
            }
        });
        *self.running.lock() = Some(RunningMock {
            config,
            shutdown,
            handle,
        });
        Ok(self.status())
    }

    pub async fn stop(&self) -> bool {
        let Some(running) = self.running.lock().take() else {
            return false;
        };
        let _ = running.shutdown.send(true);
        // 主任务退出前会 abort 并回收所有连接，等待它释放监听端口。
        let _ = running.handle.await;
        true
    }

    pub fn status(&self) -> MockServerStatus {
        let running = self.running.lock();
        MockServerStatus {
            running: running.is_some(),
            address: running
                .as_ref()
                .map(|item| format!("http://127.0.0.1:{}", item.config.port))
                .unwrap_or_default(),
            collection_id: running
                .as_ref()
                .and_then(|item| item.config.collection_id.clone()),
            log_count: self.logs.lock().len(),
        }
    }

    pub fn logs(&self) -> Vec<MockRequestLog> {
        self.logs.lock().iter().rev().cloned().collect()
    }

    pub fn clear_logs(&self) -> usize {
        let mut logs = self.logs.lock();
        let count = logs.len();
        logs.clear();
        count
    }
}

async fn handle_request(
    request: Request<Incoming>,
    apis: Arc<Vec<ApiItem>>,
    base_vars: Arc<HashMap<String, String>>,
    logs: Arc<Mutex<VecDeque<MockRequestLog>>>,
) -> Result<Response<Full<Bytes>>, Infallible> {
    let started = Instant::now();
    let method = request.method().as_str().to_string();
    let path = request.uri().path().to_string();
    let query = request
        .uri()
        .query()
        .map(|value| {
            url::form_urlencoded::parse(value.as_bytes())
                .into_owned()
                .collect::<HashMap<_, _>>()
        })
        .unwrap_or_default();
    let matched = apis
        .iter()
        .filter_map(|api| path_vars(&api.url, &path).map(|vars| (api, vars)))
        .filter(|(api, _)| api.method.eq_ignore_ascii_case(&method))
        .max_by_key(|(api, _)| path_specificity(&api.url));
    let requested_name = request
        .headers()
        .get("x-pulsecap-example")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
        .or_else(|| query.get("__example").cloned());
    let requested_status = request
        .headers()
        .get("x-pulsecap-status")
        .and_then(|value| value.to_str().ok())
        .or_else(|| query.get("__status").map(String::as_str))
        .and_then(|value| value.parse::<u16>().ok());

    if read_body_limited(request.into_body(), 10 * 1024 * 1024)
        .await
        .is_err()
    {
        let response = build_response(
            413,
            &[],
            r#"{"error":"mock_request_too_large","limit":10485760}"#,
        );
        record_log(&logs, started, method, path, 413, None, None, None);
        return Ok(response);
    }

    let (response, api_id, api_name, example_name, status) = match matched {
        Some((api, path_values)) => {
            let mut vars = (*base_vars).clone();
            vars.extend(path_values);
            // query 参数只填充空缺，不允许覆盖环境变量与路径参数（防 ?baseUrl=... 篡改）
            for (key, value) in &query {
                vars.entry(key.clone()).or_insert_with(|| value.clone());
            }
            let example = select_example(api, requested_name.as_deref(), requested_status);
            let status = example
                .map(|item| item.status)
                .filter(|status| (100..=599).contains(status))
                .unwrap_or(200);
            let body = example
                .map(|item| item.body.as_str())
                .or_else(|| api.schema.as_ref()?.response_example.as_deref())
                .unwrap_or("{}")
                .to_string();
            let headers = example
                .map(|item| {
                    item.headers
                        .iter()
                        .map(|header| HeaderPair {
                            name: interpolate(&header.name, &vars),
                            value: interpolate(&header.value, &vars),
                            ..Default::default()
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            (
                build_response(status, &headers, &interpolate(&body, &vars)),
                Some(api.id.clone()),
                Some(api.name.clone()),
                example.map(|item| item.name.clone()),
                status,
            )
        }
        None => {
            let body =
                serde_json::json!({ "error": "mock_not_found", "method": method, "path": path })
                    .to_string();
            (build_response(404, &[], &body), None, None, None, 404)
        }
    };
    record_log(
        &logs,
        started,
        method,
        path,
        status,
        api_id,
        api_name,
        example_name,
    );
    Ok(response)
}

#[allow(clippy::too_many_arguments)]
fn record_log(
    logs: &Mutex<VecDeque<MockRequestLog>>,
    started: Instant,
    method: String,
    path: String,
    status: u16,
    api_id: Option<String>,
    api_name: Option<String>,
    example_name: Option<String>,
) {
    let mut queue = logs.lock();
    queue.push_back(MockRequestLog {
        id: uuid::Uuid::new_v4().to_string(),
        timestamp_ms: now_ms(),
        method,
        path,
        status,
        api_id,
        api_name,
        example_name,
        elapsed_ms: started.elapsed().as_millis() as u64,
    });
    while queue.len() > 1000 {
        queue.pop_front();
    }
}

async fn read_body_limited(mut body: Incoming, limit: usize) -> anyhow::Result<()> {
    let mut size = 0usize;
    while let Some(frame) = body.frame().await {
        let frame = frame?;
        if let Some(data) = frame.data_ref() {
            size = size.saturating_add(data.len());
            anyhow::ensure!(size <= limit, "Mock 请求体超过 {} 字节", limit);
        }
    }
    Ok(())
}

fn select_example<'a>(
    api: &'a ApiItem,
    requested_name: Option<&str>,
    requested_status: Option<u16>,
) -> Option<&'a ApiExample> {
    let examples = &api.schema.as_ref()?.examples;
    requested_name
        .and_then(|name| {
            examples
                .iter()
                .find(|item| item.enabled && item.name == name)
        })
        .or_else(|| {
            requested_status.and_then(|status| {
                examples
                    .iter()
                    .find(|item| item.enabled && item.status == status)
            })
        })
        .or_else(|| examples.iter().find(|item| item.enabled))
}

fn build_response(status: u16, headers: &[HeaderPair], body: &str) -> Response<Full<Bytes>> {
    let mut builder =
        Response::builder().status(StatusCode::from_u16(status).unwrap_or(StatusCode::OK));
    let mut has_content_type = false;
    for header in headers {
        if header.name.eq_ignore_ascii_case("content-length")
            || header.name.eq_ignore_ascii_case("connection")
        {
            continue;
        }
        if header.name.eq_ignore_ascii_case("content-type") {
            has_content_type = true;
        }
        if let (Ok(name), Ok(value)) = (
            hyper::header::HeaderName::from_bytes(header.name.as_bytes()),
            hyper::header::HeaderValue::from_str(&header.value),
        ) {
            builder = builder.header(name, value);
        }
    }
    if !has_content_type {
        builder = builder.header("content-type", "application/json; charset=utf-8");
    }
    // 安全：Mock Server 仅绑 127.0.0.1，但浏览器任意网页可发起到回环的请求；
    // 不发通配 CORS，让同源策略默认拦截跨域读取（mock 数据常来自真实抓包响应）。
    builder
        .body(Full::new(Bytes::copy_from_slice(body.as_bytes())))
        .unwrap_or_else(|_| Response::new(Full::new(Bytes::new())))
}

fn path_vars(api_url: &str, actual_path: &str) -> Option<HashMap<String, String>> {
    let expected_path = mock_template_path(api_url);
    let expected = expected_path
        .split('?')
        .next()
        .unwrap_or(&expected_path)
        .trim_matches('/')
        .split('/')
        .collect::<Vec<_>>();
    let actual = actual_path.trim_matches('/').split('/').collect::<Vec<_>>();
    if expected.len() != actual.len() {
        return None;
    }
    let mut vars = HashMap::new();
    for (left, right) in expected.iter().zip(actual) {
        if left.starts_with('{') && left.ends_with('}') {
            vars.insert(left[1..left.len() - 1].to_string(), right.to_string());
        } else if let Some(name) = left.strip_prefix(':') {
            vars.insert(name.to_string(), right.to_string());
        } else if left != &right {
            return None;
        }
    }
    Some(vars)
}

fn mock_template_path(api_url: &str) -> String {
    if let Ok(url) = url::Url::parse(api_url) {
        return url.path().to_string();
    }
    if api_url.starts_with('/') {
        return api_url.to_string();
    }
    if let Some(scheme_end) = api_url.find("://") {
        let authority_end = scheme_end + 3;
        return api_url[authority_end..]
            .find('/')
            .map(|index| api_url[authority_end + index..].to_string())
            .unwrap_or_else(|| "/".into());
    }
    let mut brace_depth = 0usize;
    for (index, ch) in api_url.char_indices() {
        match ch {
            '{' => brace_depth += 1,
            '}' => brace_depth = brace_depth.saturating_sub(1),
            '/' if brace_depth == 0 => return api_url[index..].to_string(),
            _ => {}
        }
    }
    api_url.to_string()
}

fn path_specificity(api_url: &str) -> usize {
    api_url
        .split('/')
        .filter(|part| !part.is_empty() && !part.starts_with('{') && !part.starts_with(':'))
        .count()
}

fn default_mock_port() -> u16 {
    9090
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::model::ApiSchema;

    #[tokio::test]
    async fn serves_real_response_and_releases_port_on_stop() {
        let port = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .expect("bind temporary port")
            .local_addr()
            .expect("read temporary port")
            .port();
        let mut api = ApiItem::new_manual("collection".into(), None, "health".into());
        api.url = "/health".into();
        api.schema = Some(ApiSchema {
            response_example: Some(r#"{"ok":true}"#.into()),
            ..ApiSchema::default()
        });
        let registry = MockServerRegistry::default();
        registry
            .start(
                MockServerConfig {
                    port,
                    collection_id: None,
                },
                WorkspaceData {
                    apis: vec![api],
                    ..WorkspaceData::default()
                },
                HashMap::new(),
            )
            .await
            .expect("start mock server");

        let response = reqwest::get(format!("http://127.0.0.1:{port}/health"))
            .await
            .expect("request mock server");
        assert_eq!(response.status(), 200);
        assert_eq!(
            response.text().await.expect("read response"),
            r#"{"ok":true}"#
        );
        assert!(registry.stop().await);
        assert!(tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .is_err());
    }
}
