use crate::store::{SessionDetail, SessionStore};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn export_har(store: &SessionStore, ids: Option<Vec<String>>) -> Value {
    let details: Vec<SessionDetail> = match ids {
        Some(list) if !list.is_empty() => list.iter().filter_map(|id| store.get(id)).collect(),
        _ => store
            .list()
            .into_iter()
            .filter_map(|s| store.get(&s.id))
            .collect(),
    };

    let entries: Vec<Value> = details.iter().map(session_to_entry).collect();
    json!({
        "log": {
            "version": "1.2",
            "creator": {
                "name": "PulseCap",
                "version": "0.2.1"
            },
            "pages": [],
            "entries": entries
        }
    })
}

fn session_to_entry(s: &SessionDetail) -> Value {
    let started = ms_to_iso(s.started_at);
    let time = s.timings.total_ms.unwrap_or(0.0);
    // hyper Debug 格式是 HTTP/2.0 / HTTP/3.0，HAR 规范要 HTTP/2 / HTTP/3
    let http_version = match s.http_version.as_deref() {
        Some("HTTP/2.0") => "HTTP/2",
        Some("HTTP/3.0") => "HTTP/3",
        Some(other) if !other.is_empty() => other,
        _ => "HTTP/1.1",
    };
    let req_headers: Vec<Value> = s
        .req_headers
        .iter()
        .map(|h| json!({"name": h.name, "value": h.value}))
        .collect();
    let res_headers: Vec<Value> = s
        .res_headers
        .iter()
        .map(|h| json!({"name": h.name, "value": h.value}))
        .collect();
    let query: Vec<Value> = url_query_items(&s.url);
    let mime = content_type_of(&s.res_headers).unwrap_or_else(|| "application/octet-stream".into());
    let req_mime = content_type_of(&s.req_headers).unwrap_or_else(|| "text/plain".into());
    let status = s.status.unwrap_or(0);
    let status_text = if s.error.is_some() {
        "Error"
    } else if status > 0 {
        "OK"
    } else {
        ""
    };

    json!({
        "startedDateTime": started,
        "time": time,
        "request": {
            "method": s.method,
            "url": s.url,
            "httpVersion": http_version,
            "cookies": [],
            "headers": req_headers,
            "queryString": query,
            "headersSize": -1,
            "bodySize": s.req_size as i64,
            "postData": {
                "mimeType": req_mime,
                "text": s.req_body_text.clone().unwrap_or_default()
            }
        },
        "response": {
            "status": status,
            "statusText": status_text,
            "httpVersion": http_version,
            "cookies": [],
            "headers": res_headers,
            "content": {
                "size": s.res_size as i64,
                "mimeType": mime,
                "text": s.res_body_text.clone().unwrap_or_default()
            },
            "redirectURL": "",
            "headersSize": -1,
            "bodySize": s.res_size as i64
        },
        "cache": {},
        "timings": {
            "blocked": -1,
            "dns": s.timings.dns_ms.unwrap_or(-1.0),
            "connect": s.timings.connect_ms.unwrap_or(-1.0),
            "send": 0,
            "wait": s.timings.ttfb_ms.unwrap_or(time),
            "receive": s.timings.download_ms.unwrap_or(0.0),
            "ssl": s.timings.tls_ms.unwrap_or(-1.0)
        },
        "serverIPAddress": s.remote_ip.clone().unwrap_or_default(),
        "comment": s.error.clone().unwrap_or_default()
    })
}

fn content_type_of(headers: &[crate::store::HeaderPair]) -> Option<String> {
    headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case("content-type"))
        .map(|h| h.value.clone())
}

fn url_query_items(url: &str) -> Vec<Value> {
    let Some(q) = url.split_once('?').map(|(_, q)| q) else {
        return vec![];
    };
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (n, v) = p.split_once('=').unwrap_or((p, ""));
            json!({"name": n, "value": v})
        })
        .collect()
}

fn ms_to_iso(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let nanos = ((ms % 1000) * 1_000_000) as u32;
    // fallback simple UTC format without chrono dependency issues
    let _ = SystemTime::now().duration_since(UNIX_EPOCH);
    // Use manual formatting via time crate if available - simple:
    format_unix_ms(secs, nanos)
}

fn format_unix_ms(secs: i64, nanos: u32) -> String {
    use time::OffsetDateTime;
    OffsetDateTime::from_unix_timestamp(secs)
        .ok()
        .and_then(|t| t.replace_nanosecond(nanos).ok())
        .and_then(|t| {
            t.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_else(|| "1970-01-01T00:00:00Z".into())
}
