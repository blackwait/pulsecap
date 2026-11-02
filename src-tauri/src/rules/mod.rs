use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostRule {
    pub id: String,
    pub enabled: bool,
    pub host: String,
    pub target: String,
    pub comment: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RewriteAction {
    /// 将匹配到的 URL 替换为目标 URL（完整或仅改 host/path）
    ReplaceUrl { value: String },
    /// 追加/覆盖请求头
    SetRequestHeader { name: String, value: String },
    /// 删除请求头
    RemoveRequestHeader { name: String },
    /// 追加/覆盖响应头（在拿到上游响应后）
    SetResponseHeader { name: String, value: String },
    /// 直接 mock 响应，不再访问上游
    MockResponse {
        status: u16,
        content_type: String,
        body: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RewriteRule {
    pub id: String,
    pub enabled: bool,
    pub name: String,
    /// 简单包含匹配：url 中包含该字符串即命中（空=匹配全部，不推荐）
    pub match_url: String,
    pub actions: Vec<RewriteAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RuleSet {
    pub hosts: Vec<HostRule>,
    pub rewrites: Vec<RewriteRule>,
}

#[derive(Debug, Clone)]
pub struct AppliedRequestRewrite {
    pub url: Option<String>,
    pub mock: Option<MockPayload>,
    pub set_headers: Vec<(String, String)>,
    pub remove_headers: Vec<String>,
    pub matched_rule_names: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct MockPayload {
    pub status: u16,
    pub content_type: String,
    pub body: String,
}

impl RuleSet {
    /// 保存前硬校验：非法规则直接拒绝，避免写入后在转发路径上才暴雷。
    ///
    /// @author duanwei
    pub fn validate(&self) -> Result<(), String> {
        for rule in &self.hosts {
            if rule.host.trim().is_empty() {
                return Err(format!("Hosts 规则 {} 的源主机不能为空", rule.id));
            }
            let target = rule.target.trim();
            // target 必须是不带端口/协议/路径的纯主机名或 IP，否则转发时会拼出 host:port:port
            if target.is_empty()
                || target.len() > 253
                || target.contains(['/', ':', '@'])
                || target.contains(char::is_whitespace)
            {
                return Err(format!(
                    "Hosts 规则 {} 的目标 {target:?} 无效：应为纯主机名或 IP（不带端口与协议）",
                    rule.host
                ));
            }
        }
        for rule in &self.rewrites {
            if rule.match_url.len() > 2048 {
                return Err(format!("Rewrite 规则 {:?} 的匹配串过长（>2048）", rule.name));
            }
            for action in &rule.actions {
                match action {
                    RewriteAction::MockResponse { status, .. } if !(100..=599).contains(status) => {
                        return Err(format!(
                            "Rewrite 规则 {:?} 的 Mock 状态码 {status} 超出合法范围 100-599",
                            rule.name
                        ));
                    }
                    RewriteAction::SetRequestHeader { name, .. }
                    | RewriteAction::RemoveRequestHeader { name }
                    | RewriteAction::SetResponseHeader { name, .. }
                        if !is_valid_header_name(name) =>
                    {
                        return Err(format!(
                            "Rewrite 规则 {:?} 的头部名 {name:?} 含非法字符",
                            rule.name
                        ));
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

/// RFC 9110 token 字符集的头部名校验。
fn is_valid_header_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#' | b'$' | b'%' | b'&' | b'\'' | b'*' | b'+' | b'-' | b'.' | b'^'
                        | b'_' | b'`' | b'|' | b'~'
                )
        })
}

pub struct RuleEngine {
    inner: RwLock<RuleSet>,
    path: PathBuf,
}

impl RuleEngine {
    pub fn load_or_default(path: PathBuf) -> Self {
        let set = fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self {
            inner: RwLock::new(set),
            path,
        }
    }

    pub fn snapshot(&self) -> RuleSet {
        self.inner.read().clone()
    }

    pub fn save(&self, set: RuleSet) -> anyhow::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(&set)?;
        // 临时文件 + rename 原子替换，避免写入中途崩溃导致规则全丢
        let tmp_path = self.path.with_extension("json.tmp");
        fs::write(&tmp_path, text)?;
        fs::rename(&tmp_path, &self.path)?;
        *self.inner.write() = set;
        Ok(())
    }

    pub fn resolve_host(&self, host: &str) -> String {
        let g = self.inner.read();
        for r in g.hosts.iter().filter(|h| h.enabled) {
            if r.host.eq_ignore_ascii_case(host) {
                // 历史脏数据可能带端口（旧版本未校验），转发前剥离防止拼出 host:port:port
                let target = r.target.trim();
                return target
                    .split(':')
                    .next()
                    .filter(|value| !value.is_empty())
                    .unwrap_or(target)
                    .to_string();
            }
        }
        host.to_string()
    }

    pub fn apply_request(&self, url: &str) -> AppliedRequestRewrite {
        let g = self.inner.read();
        let mut out = AppliedRequestRewrite {
            url: None,
            mock: None,
            set_headers: vec![],
            remove_headers: vec![],
            matched_rule_names: vec![],
        };
        for rule in g.rewrites.iter().filter(|r| r.enabled) {
            if rule.match_url.is_empty() || url.contains(&rule.match_url) {
                out.matched_rule_names.push(rule.name.clone());
                for act in &rule.actions {
                    match act {
                        RewriteAction::ReplaceUrl { value } => {
                            out.url = Some(value.clone());
                        }
                        RewriteAction::SetRequestHeader { name, value } => {
                            out.set_headers.push((name.clone(), value.clone()));
                        }
                        RewriteAction::RemoveRequestHeader { name } => {
                            out.remove_headers.push(name.clone());
                        }
                        RewriteAction::MockResponse {
                            status,
                            content_type,
                            body,
                        } => {
                            out.mock = Some(MockPayload {
                                status: *status,
                                content_type: content_type.clone(),
                                body: body.clone(),
                            });
                        }
                        RewriteAction::SetResponseHeader { .. } => {}
                    }
                }
            }
        }
        out
    }

    pub fn apply_response_headers(&self, url: &str, headers: &mut Vec<crate::store::HeaderPair>) {
        let g = self.inner.read();
        for rule in g.rewrites.iter().filter(|r| r.enabled) {
            if rule.match_url.is_empty() || url.contains(&rule.match_url) {
                for act in &rule.actions {
                    if let RewriteAction::SetResponseHeader { name, value } = act {
                        if let Some(h) = headers
                            .iter_mut()
                            .find(|h| h.name.eq_ignore_ascii_case(name))
                        {
                            h.value = value.clone();
                        } else {
                            headers.push(crate::store::HeaderPair {
                                name: name.clone(),
                                value: value.clone(),
                                ..Default::default()
                            });
                        }
                    }
                }
            }
        }
    }
}
