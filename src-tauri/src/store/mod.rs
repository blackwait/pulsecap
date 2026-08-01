use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};

/// 依据 Content-Type 判断正文是否为二进制（图片/音视频/字体/压缩包等）。
/// 二进制正文不再回填 lossy 文本，改为仅提供 base64 字节，降低 IPC 体积。
pub fn is_binary_content_type(headers: &[HeaderPair]) -> bool {
    let ct = headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case("content-type"))
        .map(|h| {
            h.value
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();
    if ct.is_empty() {
        return false;
    }
    if ct.starts_with("image/")
        || ct.starts_with("audio/")
        || ct.starts_with("video/")
        || ct.starts_with("font/")
    {
        return true;
    }
    if ct.starts_with("application/") {
        // 常见文本型 application/*：按文本处理
        if ct.contains("json")
            || ct.contains("xml")
            || ct.contains("javascript")
            || ct.contains("ecmascript")
            || ct.contains("x-www-form-urlencoded")
            || ct.contains("graphql")
            || ct.contains("yaml")
            || ct.contains("csv")
        {
            return false;
        }
        // 其余 application/*（octet-stream/pdf/zip/wasm/protobuf 等）视为二进制
        return true;
    }
    false
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TrafficSource {
    Local,
    Android,
    Unknown,
}

impl Default for TrafficSource {
    fn default() -> Self {
        Self::Unknown
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HeaderPair {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SessionTimings {
    pub dns_ms: Option<f64>,
    pub connect_ms: Option<f64>,
    pub tls_ms: Option<f64>,
    pub ttfb_ms: Option<f64>,
    pub download_ms: Option<f64>,
    pub total_ms: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSummary {
    pub id: String,
    pub index: u64,
    pub method: String,
    pub url: String,
    pub host: String,
    pub path: String,
    pub status: Option<u16>,
    pub protocol: String,
    pub source: TrafficSource,
    pub remote_ip: Option<String>,
    pub process_name: Option<String>,
    pub req_size: u64,
    pub res_size: u64,
    pub started_at: u64,
    pub ended_at: Option<u64>,
    pub error: Option<String>,
    pub timings: SessionTimings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionDetail {
    pub id: String,
    pub index: u64,
    pub method: String,
    pub url: String,
    pub host: String,
    pub path: String,
    pub status: Option<u16>,
    pub protocol: String,
    pub source: TrafficSource,
    pub remote_ip: Option<String>,
    pub process_name: Option<String>,
    pub req_size: u64,
    pub res_size: u64,
    pub started_at: u64,
    pub ended_at: Option<u64>,
    pub error: Option<String>,
    pub timings: SessionTimings,
    pub req_headers: Vec<HeaderPair>,
    pub res_headers: Vec<HeaderPair>,
    pub req_body_text: Option<String>,
    pub res_body_text: Option<String>,
    pub req_body_truncated: bool,
    pub res_body_truncated: bool,
    /// 二进制正文的 base64（文本正文时为 None），供前端图片预览 / Hex 使用
    pub req_body_b64: Option<String>,
    pub res_body_b64: Option<String>,
}

impl SessionDetail {
    pub fn summary(&self) -> SessionSummary {
        SessionSummary {
            id: self.id.clone(),
            index: self.index,
            method: self.method.clone(),
            url: self.url.clone(),
            host: self.host.clone(),
            path: self.path.clone(),
            status: self.status,
            protocol: self.protocol.clone(),
            source: self.source.clone(),
            remote_ip: self.remote_ip.clone(),
            process_name: self.process_name.clone(),
            req_size: self.req_size,
            res_size: self.res_size,
            started_at: self.started_at,
            ended_at: self.ended_at,
            error: self.error.clone(),
            timings: self.timings.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SessionRecord {
    pub detail: SessionDetail,
}

pub struct SessionStore {
    inner: RwLock<Inner>,
}

struct Inner {
    order: VecDeque<String>,
    map: HashMap<String, SessionRecord>,
    next_index: u64,
    max_sessions: usize,
    body_limit: usize,
}

impl SessionStore {
    pub fn new(max_sessions: usize, body_limit: usize) -> Self {
        Self {
            inner: RwLock::new(Inner {
                order: VecDeque::new(),
                map: HashMap::new(),
                next_index: 1,
                max_sessions: max_sessions.max(100),
                body_limit: body_limit.max(16 * 1024),
            }),
        }
    }

    pub fn set_limits(&self, max_sessions: usize, body_limit: usize) {
        let mut g = self.inner.write();
        g.max_sessions = max_sessions.max(100);
        g.body_limit = body_limit.max(16 * 1024);
        while g.order.len() > g.max_sessions {
            if let Some(id) = g.order.pop_front() {
                g.map.remove(&id);
            }
        }
    }

    pub fn clear(&self) {
        let mut g = self.inner.write();
        g.order.clear();
        g.map.clear();
        g.next_index = 1;
    }

    pub fn remove(&self, ids: &[String]) -> usize {
        let mut g = self.inner.write();
        let mut n = 0usize;
        for id in ids {
            if g.map.remove(id).is_some() {
                n += 1;
            }
        }
        if n > 0 {
            let alive = g
                .map
                .keys()
                .cloned()
                .collect::<std::collections::HashSet<_>>();
            g.order.retain(|id| alive.contains(id));
        }
        n
    }

    pub fn len(&self) -> usize {
        self.inner.read().order.len()
    }

    pub fn list(&self) -> Vec<SessionSummary> {
        let g = self.inner.read();
        g.order
            .iter()
            .filter_map(|id| g.map.get(id).map(|r| r.detail.summary()))
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<SessionDetail> {
        self.inner.read().map.get(id).map(|r| r.detail.clone())
    }

    pub fn begin(
        &self,
        id: String,
        method: String,
        url: String,
        host: String,
        path: String,
        protocol: String,
        source: TrafficSource,
        remote_ip: Option<String>,
        req_headers: Vec<HeaderPair>,
    ) -> SessionSummary {
        let mut g = self.inner.write();
        let index = g.next_index;
        g.next_index += 1;
        let started_at = now_ms();
        let detail = SessionDetail {
            id: id.clone(),
            index,
            method,
            url,
            host,
            path,
            status: None,
            protocol,
            source,
            remote_ip,
            process_name: None,
            req_size: 0,
            res_size: 0,
            started_at,
            ended_at: None,
            error: None,
            timings: SessionTimings::default(),
            req_headers,
            res_headers: vec![],
            req_body_text: None,
            res_body_text: None,
            req_body_truncated: false,
            res_body_truncated: false,
            req_body_b64: None,
            res_body_b64: None,
        };
        let summary = detail.summary();
        g.order.push_back(id.clone());
        g.map.insert(id, SessionRecord { detail });
        while g.order.len() > g.max_sessions {
            if let Some(old) = g.order.pop_front() {
                g.map.remove(&old);
            }
        }
        summary
    }

    pub fn set_process_name(&self, id: &str, name: String) -> Option<SessionSummary> {
        let mut g = self.inner.write();
        let rec = g.map.get_mut(id)?;
        rec.detail.process_name = Some(name);
        Some(rec.detail.summary())
    }

    pub fn set_request_body(&self, id: &str, body: bytes::Bytes) -> Option<SessionSummary> {
        let mut g = self.inner.write();
        let limit = g.body_limit;
        let rec = g.map.get_mut(id)?;
        let truncated = body.len() > limit;
        let slice = if truncated { &body[..limit] } else { &body };
        rec.detail.req_body_truncated = truncated;
        rec.detail.req_size = body.len() as u64;
        if is_binary_content_type(&rec.detail.req_headers) {
            rec.detail.req_body_b64 = Some(BASE64.encode(slice));
            rec.detail.req_body_text = None;
        } else {
            rec.detail.req_body_b64 = None;
            rec.detail.req_body_text = Some(String::from_utf8_lossy(slice).to_string());
        }
        Some(rec.detail.summary())
    }

    pub fn finish_ok(
        &self,
        id: &str,
        status: u16,
        res_headers: Vec<HeaderPair>,
        body: bytes::Bytes,
        total_ms: f64,
    ) -> Option<SessionSummary> {
        let mut g = self.inner.write();
        let limit = g.body_limit;
        let rec = g.map.get_mut(id)?;
        let truncated = body.len() > limit;
        let slice = if truncated { &body[..limit] } else { &body };
        rec.detail.status = Some(status);
        rec.detail.res_size = body.len() as u64;
        rec.detail.ended_at = Some(now_ms());
        rec.detail.timings.total_ms = Some(total_ms);
        rec.detail.timings.ttfb_ms = Some(total_ms);
        rec.detail.res_headers = res_headers;
        rec.detail.res_body_truncated = truncated;
        if is_binary_content_type(&rec.detail.res_headers) {
            rec.detail.res_body_b64 = Some(BASE64.encode(slice));
            rec.detail.res_body_text = None;
        } else {
            rec.detail.res_body_b64 = None;
            rec.detail.res_body_text = Some(String::from_utf8_lossy(slice).to_string());
        }
        Some(rec.detail.summary())
    }

    pub fn finish_err(&self, id: &str, error: String, total_ms: f64) -> Option<SessionSummary> {
        let mut g = self.inner.write();
        let rec = g.map.get_mut(id)?;
        rec.detail.error = Some(error);
        rec.detail.ended_at = Some(now_ms());
        rec.detail.timings.total_ms = Some(total_ms);
        Some(rec.detail.summary())
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
