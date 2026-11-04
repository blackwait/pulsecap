use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use brotli::Decompressor;
use flate2::read::{DeflateDecoder, GzDecoder, ZlibDecoder};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::io::Read;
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

/// 解开响应的内容编码，供抓包检查器展示解压后的正文。
/// 代理转发仍使用原始字节；解码失败或遇到未知编码时保留原始正文，避免丢失证据。
fn decode_content_encoding(headers: &[HeaderPair], body: &[u8]) -> Vec<u8> {
    let encodings = headers
        .iter()
        .filter(|header| header.name.eq_ignore_ascii_case("content-encoding"))
        .flat_map(|header| header.value.split(','))
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty() && value != "identity")
        .collect::<Vec<_>>();

    let mut decoded = body.to_vec();
    if !encodings.is_empty() {
        for encoding in encodings.iter().rev() {
            let result = match encoding.as_str() {
                "gzip" | "x-gzip" => read_all_limited(GzDecoder::new(decoded.as_slice())),
                "br" => read_all_limited(Decompressor::new(decoded.as_slice(), 4096)),
                "deflate" => decode_deflate(&decoded),
                "zstd" | "zst" => zstd::stream::read::Decoder::new(decoded.as_slice())
                    .ok()
                    .and_then(read_all_limited),
                _ => None,
            };
            match result {
                Some(value) => decoded = value,
                // 任一层解码失败时保留原始正文，避免把不完整结果交给预览。
                None => {
                    decoded = body.to_vec();
                    break;
                }
            }
        }
    }

    decoded
}

/// 按文件头剥离 gzip / zlib / zstd（最多 3 层，避免死循环）
#[cfg(test)]
fn peel_compression_layers(mut body: Vec<u8>) -> Vec<u8> {
    for _ in 0..3 {
        if body.len() < 3 {
            break;
        }
        let next = if body.starts_with(&[0x1f, 0x8b]) {
            read_all_limited(GzDecoder::new(body.as_slice()))
        } else if body.len() >= 4 && body.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
            zstd::stream::read::Decoder::new(body.as_slice())
                .ok()
                .and_then(read_all_limited)
        } else if body[0] == 0x78 && matches!(body[1], 0x01 | 0x5e | 0x9c | 0xda) {
            read_all_limited(ZlibDecoder::new(body.as_slice()))
        } else {
            None
        };
        match next {
            Some(value) if !value.is_empty() && value.len() != body.len() => body = value,
            _ => break,
        }
    }
    body
}

fn decode_deflate(body: &[u8]) -> Option<Vec<u8>> {
    read_all_limited(ZlibDecoder::new(body)).or_else(|| read_all_limited(DeflateDecoder::new(body)))
}

/// 解压输出硬上限：压缩炸弹（几 KB 膨胀到 GB 级）最多解压到该值即截断。
const MAX_DECODED_BYTES: u64 = 64 * 1024 * 1024;

/// 限量读取解压流：最多读出 MAX_DECODED_BYTES，超出部分直接丢弃。
///
/// @author duanwei
fn read_all_limited(reader: impl Read) -> Option<Vec<u8>> {
    let mut limited = reader.take(MAX_DECODED_BYTES + 1);
    let mut output = Vec::new();
    limited.read_to_end(&mut output).ok()?;
    if output.is_empty() {
        return None;
    }
    output.truncate(MAX_DECODED_BYTES as usize);
    Some(output)
}

fn looks_like_json(body: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(body) else {
        return false;
    };
    let text = text.trim_start_matches('\u{feff}').trim();
    !text.is_empty() && serde_json::from_str::<serde_json::Value>(text).is_ok()
}

fn looks_like_image(body: &[u8]) -> bool {
    sniff_image_mime(body).is_some()
}

fn looks_like_svg(body: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(body) else {
        return false;
    };
    let prefix = text
        .trim_start_matches('\u{feff}')
        .trim_start()
        .chars()
        .take(512)
        .collect::<String>()
        .to_ascii_lowercase();
    prefix.starts_with("<svg") || (prefix.starts_with("<?xml") && prefix.contains("<svg"))
}

fn looks_like_html(body: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(body) else {
        return false;
    };
    let prefix = text
        .trim_start_matches('\u{feff}')
        .trim_start()
        .chars()
        .take(512)
        .collect::<String>()
        .to_ascii_lowercase();
    prefix.starts_with("<!doctype html")
        || prefix.starts_with("<html")
        || prefix.starts_with("<head")
        || prefix.starts_with("<body")
}

fn looks_like_media(body: &[u8]) -> bool {
    if body.starts_with(b"ID3")
        || body.starts_with(b"fLaC")
        || body.starts_with(b"OggS")
        || body.starts_with(&[0x1a, 0x45, 0xdf, 0xa3])
    {
        return true;
    }
    if body.len() >= 12 && body.starts_with(b"RIFF") {
        return matches!(&body[8..12], b"WAVE" | b"AVI ");
    }
    if body.len() >= 12 && &body[4..8] == b"ftyp" {
        let brand = &body[8..12];
        return !matches!(
            brand,
            b"avif" | b"avis" | b"heic" | b"heix" | b"hevc" | b"hevx" | b"mif1" | b"msf1"
        );
    }
    if body.len() >= 2 && body[0] == 0xff && body[1] & 0xe0 == 0xe0 {
        return true;
    }
    std::str::from_utf8(body)
        .map(|text| {
            text.trim_start_matches('\u{feff}')
                .trim_start()
                .starts_with("#EXTM3U")
        })
        .unwrap_or(false)
}

/// 根据文件头识别常见图片类型（用于 Content-Type 缺失/不准时仍能预览）
pub fn sniff_image_mime(body: &[u8]) -> Option<&'static str> {
    if body.len() >= 3 && body[0] == 0xff && body[1] == 0xd8 && body[2] == 0xff {
        return Some("image/jpeg");
    }
    if body.len() >= 8
        && body[0] == 0x89
        && body[1] == b'P'
        && body[2] == b'N'
        && body[3] == b'G'
        && body[4] == b'\r'
        && body[5] == b'\n'
        && body[6] == 0x1a
        && body[7] == b'\n'
    {
        return Some("image/png");
    }
    if body.len() >= 6 && (body.starts_with(b"GIF87a") || body.starts_with(b"GIF89a")) {
        return Some("image/gif");
    }
    if body.len() >= 12 && body.starts_with(b"RIFF") && &body[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if body.len() >= 2 && body.starts_with(b"BM") {
        return Some("image/bmp");
    }
    if body.len() >= 4 && (body.starts_with(b"II*\0") || body.starts_with(b"MM\0*")) {
        return Some("image/tiff");
    }
    if body.len() >= 4 && body.starts_with(&[0x00, 0x00, 0x01, 0x00]) {
        return Some("image/x-icon");
    }
    if body.len() >= 12 && &body[4..8] == b"ftyp" {
        let brand = &body[8..12];
        if matches!(brand, b"avif" | b"avis") {
            return Some("image/avif");
        }
        if matches!(
            brand,
            b"heic" | b"heix" | b"hevc" | b"hevx" | b"mif1" | b"msf1"
        ) {
            return Some("image/heif");
        }
    }
    if looks_like_svg(body) {
        return Some("image/svg+xml");
    }
    None
}

fn content_type(headers: &[HeaderPair]) -> Option<String> {
    headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case("content-type"))
        .map(|header| {
            header
                .value
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        })
        .filter(|value| !value.is_empty())
}

fn classify_response_body(headers: &[HeaderPair], body: &[u8]) -> Option<ResponseBodyKind> {
    if looks_like_image(body) {
        return Some(ResponseBodyKind::Image);
    }
    if looks_like_media(body) {
        return Some(ResponseBodyKind::Media);
    }
    if looks_like_html(body) {
        return Some(ResponseBodyKind::Html);
    }
    if looks_like_json(body) {
        return Some(ResponseBodyKind::Json);
    }

    let content_type = content_type(headers);
    if let Some(value) = content_type.as_deref() {
        if value.starts_with("image/") {
            return Some(ResponseBodyKind::Image);
        }
        if value.starts_with("audio/")
            || value.starts_with("video/")
            || matches!(
                value,
                "application/ogg"
                    | "application/mp4"
                    | "application/vnd.apple.mpegurl"
                    | "application/x-mpegurl"
                    | "application/dash+xml"
                    | "application/vnd.ms-sstr+xml"
            )
        {
            return Some(ResponseBodyKind::Media);
        }
        if value == "text/html" || value == "application/xhtml+xml" {
            return Some(ResponseBodyKind::Html);
        }
        if value.contains("json") {
            return Some(ResponseBodyKind::Json);
        }
        if is_binary_content_type(headers) {
            return Some(ResponseBodyKind::Binary);
        }
    }

    if body.is_empty() {
        return content_type.map(|_| ResponseBodyKind::Text);
    }
    if looks_like_compressed(body) || std::str::from_utf8(body).is_err() {
        Some(ResponseBodyKind::Binary)
    } else {
        Some(ResponseBodyKind::Text)
    }
}

fn looks_like_compressed(body: &[u8]) -> bool {
    if body.len() >= 2 && body[0] == 0x1f && body[1] == 0x8b {
        return true; // gzip
    }
    if body.len() >= 4 && body.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        return true; // zstd
    }
    if body.len() >= 2 && body[0] == 0x78 && matches!(body[1], 0x01 | 0x5e | 0x9c | 0xda) {
        return true; // zlib
    }
    // brotli 无稳定全局 magic，这里不靠 magic 判断
    false
}

fn capture_body(headers: &[HeaderPair], body: &[u8]) -> (Option<String>, Option<String>) {
    // 1) 图片 / 明确二进制 Content-Type → 只存 base64，供预览
    // 2) 非法 UTF-8 或仍是压缩流 → 也走 base64，避免 lossy 文本毁掉字节
    // 3) 其余按文本
    let non_utf8 = std::str::from_utf8(body).is_err();
    let binary = looks_like_image(body)
        || looks_like_compressed(body)
        || non_utf8
        || (is_binary_content_type(headers) && !looks_like_json(body));
    if binary {
        (None, Some(BASE64.encode(body)))
    } else {
        (Some(String::from_utf8_lossy(body).to_string()), None)
    }
}

/// 解压 Content-Encoding 后按类型产出 text / base64，供抓包检查器与工作台共用。
pub fn prepare_captured_body(
    headers: &[HeaderPair],
    body: &[u8],
) -> (Option<String>, Option<String>) {
    let decoded = decode_content_encoding(headers, body);
    capture_body(headers, &decoded)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum TrafficSource {
    Local,
    Android,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ResponseBodyKind {
    Json,
    Text,
    Html,
    Image,
    Media,
    Binary,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HeaderPair {
    pub name: String,
    pub value: String,
    /// 文档/说明用类型，例如 string、number；发送请求时不使用。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value_type: String,
    /// Header 说明/备注；发送请求时不使用。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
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
    pub http_version: Option<String>,
    pub is_websocket: bool,
    pub source: TrafficSource,
    pub remote_ip: Option<String>,
    pub process_name: Option<String>,
    pub req_size: u64,
    pub res_size: u64,
    pub res_content_type: Option<String>,
    pub res_body_kind: Option<ResponseBodyKind>,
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
    pub http_version: Option<String>,
    pub is_websocket: bool,
    pub source: TrafficSource,
    pub remote_ip: Option<String>,
    pub process_name: Option<String>,
    pub req_size: u64,
    pub res_size: u64,
    pub res_content_type: Option<String>,
    pub res_body_kind: Option<ResponseBodyKind>,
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
            http_version: self.http_version.clone(),
            is_websocket: self.is_websocket,
            source: self.source.clone(),
            remote_ip: self.remote_ip.clone(),
            process_name: self.process_name.clone(),
            req_size: self.req_size,
            res_size: self.res_size,
            res_content_type: self.res_content_type.clone(),
            res_body_kind: self.res_body_kind.clone(),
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

/// 新建抓包会话的入参集合（避免 begin 的超长参数列表）。
///
/// @author duanwei
#[derive(Debug, Clone)]
pub struct NewSession {
    pub id: String,
    pub method: String,
    pub url: String,
    pub host: String,
    pub path: String,
    pub protocol: String,
    pub http_version: String,
    pub is_websocket: bool,
    pub source: TrafficSource,
    pub remote_ip: Option<String>,
    pub req_headers: Vec<HeaderPair>,
}

pub struct SessionStore {
    inner: RwLock<Inner>,
}

/// WebSocket 中继过程中旁路解析出的单帧元数据（只读记录，不落盘）。
#[derive(Debug, Clone, Serialize)]
pub struct WsFrame {
    /// send = 客户端 → 上游；recv = 上游 → 客户端
    pub direction: String,
    pub opcode: u8,
    pub payload_len: u64,
    /// 文本帧的截断预览；二进制/控制帧为 None
    pub preview: Option<String>,
    pub timestamp_ms: u64,
}

/// 每个 WebSocket 会话保留的最大帧数，超出后丢弃最旧的帧。
const MAX_WS_FRAMES_PER_SESSION: usize = 500;

struct Inner {
    order: VecDeque<String>,
    map: HashMap<String, SessionRecord>,
    next_index: u64,
    max_sessions: usize,
    body_limit: usize,
    /// WebSocket 会话的帧列表，仅内存保存，随会话淘汰/清理一并释放。
    ws_frames: HashMap<String, VecDeque<WsFrame>>,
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
                ws_frames: HashMap::new(),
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
                g.ws_frames.remove(&id);
            }
        }
    }

    pub fn clear(&self) {
        let mut g = self.inner.write();
        g.order.clear();
        g.map.clear();
        g.ws_frames.clear();
        g.next_index = 1;
    }

    pub fn remove(&self, ids: &[String]) -> usize {
        let mut g = self.inner.write();
        let mut n = 0usize;
        for id in ids {
            if g.map.remove(id).is_some() {
                n += 1;
                g.ws_frames.remove(id);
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

    /// 展示层正文缓存上限（解压后字节数），供代理捕获 tee 使用。
    pub fn body_limit(&self) -> usize {
        self.inner.read().body_limit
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

    pub fn begin(&self, session: NewSession) -> SessionSummary {
        let NewSession {
            id,
            method,
            url,
            host,
            path,
            protocol,
            http_version,
            is_websocket,
            source,
            remote_ip,
            req_headers,
        } = session;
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
            http_version: Some(http_version),
            is_websocket,
            source,
            remote_ip,
            process_name: None,
            req_size: 0,
            res_size: 0,
            res_content_type: None,
            res_body_kind: None,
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
                g.ws_frames.remove(&old);
            }
        }
        summary
    }

    /// 旁路记录一条 WebSocket 帧；会话不存在（已淘汰）时直接丢弃。
    pub fn add_ws_frame(&self, id: &str, frame: WsFrame) {
        let mut g = self.inner.write();
        if !g.map.contains_key(id) {
            return;
        }
        let frames = g.ws_frames.entry(id.to_string()).or_default();
        while frames.len() >= MAX_WS_FRAMES_PER_SESSION {
            frames.pop_front();
        }
        frames.push_back(frame);
    }

    /// 读取会话已解析的 WebSocket 帧列表（按时间先后排序）。
    pub fn get_ws_frames(&self, id: &str) -> Vec<WsFrame> {
        let g = self.inner.read();
        g.ws_frames
            .get(id)
            .map(|frames| frames.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn set_process_name(&self, id: &str, name: String) -> Option<SessionSummary> {
        let mut g = self.inner.write();
        let rec = g.map.get_mut(id)?;
        rec.detail.process_name = Some(name);
        Some(rec.detail.summary())
    }

    pub fn set_request_body(&self, id: &str, body: bytes::Bytes) -> Option<SessionSummary> {
        // 解压/编码属 CPU 密集操作，先在读锁里取出头部与上限，锁外完成后再写回，
        // 避免抓包高峰期长持写锁卡死列表与详情查询。
        let (headers, limit) = {
            let g = self.inner.read();
            let rec = g.map.get(id)?;
            (rec.detail.req_headers.clone(), g.body_limit)
        };
        let decoded = decode_content_encoding(&headers, &body);
        let truncated = decoded.len() > limit;
        let slice = &decoded[..decoded.len().min(limit)];
        let (text, b64) = capture_body(&headers, slice);

        let mut g = self.inner.write();
        let rec = g.map.get_mut(id)?;
        rec.detail.req_body_truncated = truncated;
        rec.detail.req_size = body.len() as u64;
        (rec.detail.req_body_text, rec.detail.req_body_b64) = (text, b64);
        Some(rec.detail.summary())
    }

    pub fn mark_response_start(&self, id: &str, ttfb_ms: f64) {
        let mut g = self.inner.write();
        let Some(rec) = g.map.get_mut(id) else {
            return;
        };
        if rec.detail.timings.ttfb_ms.is_none() {
            rec.detail.timings.ttfb_ms = Some(ttfb_ms);
        }
    }

    pub fn finish_ok(
        &self,
        id: &str,
        status: u16,
        res_headers: Vec<HeaderPair>,
        body: bytes::Bytes,
        total_ms: f64,
    ) -> Option<SessionSummary> {
        let limit = self.inner.read().body_limit;
        self.finish_streaming_ok(
            id,
            status,
            res_headers,
            body.clone(),
            body.len() as u64,
            total_ms,
            limit,
        )
    }

    /// 流式响应落库：captured 是捕获 tee 截到的前缀（最多 limit 字节），
    /// res_size 为上游真实总字节数；captured 小于 res_size 即标记截断。
    ///
    /// @author duanwei
    #[allow(clippy::too_many_arguments)]
    pub fn finish_streaming_ok(
        &self,
        id: &str,
        status: u16,
        res_headers: Vec<HeaderPair>,
        captured: bytes::Bytes,
        res_size: u64,
        total_ms: f64,
        limit: usize,
    ) -> Option<SessionSummary> {
        // 解码与类型识别在锁外完成
        let decoded = decode_content_encoding(&res_headers, &captured);
        let decoded_truncated = decoded.len() > limit || (res_size as usize) > captured.len();
        let slice = &decoded[..decoded.len().min(limit)];
        let res_content_type = content_type(&res_headers);
        let res_body_kind = classify_response_body(&res_headers, slice);
        let (text, b64) = capture_body(&res_headers, slice);

        let mut g = self.inner.write();
        let rec = g.map.get_mut(id)?;
        rec.detail.status = Some(status);
        rec.detail.res_size = res_size;
        rec.detail.res_content_type = res_content_type;
        rec.detail.res_body_kind = res_body_kind;
        rec.detail.ended_at = Some(now_ms());
        rec.detail.timings.total_ms = Some(total_ms);
        rec.detail.res_headers = res_headers;
        rec.detail.res_body_truncated = decoded_truncated;
        (rec.detail.res_body_text, rec.detail.res_body_b64) = (text, b64);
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

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peel_gzip_jpeg() {
        let jpeg = {
            let mut v = vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10];
            v.extend_from_slice(b"JFIF");
            v.extend_from_slice(&[0xff, 0xd9]);
            v
        };
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        use std::io::Write;
        enc.write_all(&jpeg).unwrap();
        let gz = enc.finish().unwrap();
        assert!(looks_like_compressed(&gz));
        let peeled = peel_compression_layers(gz);
        assert_eq!(sniff_image_mime(&peeled), Some("image/jpeg"));
        let headers = vec![];
        let (text, b64) = capture_body(&headers, &peeled);
        assert!(text.is_none());
        assert!(b64.is_some());
    }

    #[test]
    fn streaming_finish_does_not_fake_first_byte_time() {
        let store = SessionStore::new(100, 16 * 1024);
        store.begin(NewSession {
            id: "id".into(),
            method: "GET".into(),
            url: "http://example.com".into(),
            host: "example.com".into(),
            path: "/".into(),
            protocol: "HTTP".into(),
            http_version: "HTTP/1.1".into(),
            is_websocket: false,
            source: TrafficSource::Local,
            remote_ip: None,
            req_headers: Vec::new(),
        });

        store.finish_streaming_ok(
            "id",
            200,
            Vec::new(),
            bytes::Bytes::new(),
            0,
            200.0,
            16 * 1024,
        );

        assert_eq!(
            store.get("id").and_then(|detail| detail.timings.ttfb_ms),
            None
        );

        store.mark_response_start("id", 42.0);
        store.finish_streaming_ok(
            "id",
            200,
            Vec::new(),
            bytes::Bytes::new(),
            0,
            240.0,
            16 * 1024,
        );
        assert_eq!(
            store.get("id").and_then(|detail| detail.timings.ttfb_ms),
            Some(42.0)
        );
    }

    #[test]
    fn capture_image_content_type_even_without_magic_after_fail() {
        // random bytes with image content-type
        let headers = vec![HeaderPair {
            name: "content-type".into(),
            value: "image/png".into(),
            ..Default::default()
        }];
        let body = vec![1, 2, 3, 4, 5, 6];
        let (text, b64) = capture_body(&headers, &body);
        assert!(text.is_none());
        assert!(b64.is_some());
    }
}
