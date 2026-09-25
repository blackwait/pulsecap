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

    /// 只取启用计数，避免 status() 每次全量克隆 RuleSet
    pub fn counts(&self) -> (usize, usize) {
        let g = self.inner.read();
        (
            g.hosts.iter().filter(|h| h.enabled).count(),
            g.rewrites.iter().filter(|r| r.enabled).count(),
        )
    }

    pub fn save(&self, set: RuleSet) -> anyhow::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(&set)?;
        fs::write(&self.path, text)?;
        *self.inner.write() = set;
        Ok(())
    }

    pub fn resolve_host(&self, host: &str) -> String {
        let g = self.inner.read();
        for r in g.hosts.iter().filter(|h| h.enabled) {
            if r.host.eq_ignore_ascii_case(host) {
                return r.target.clone();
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
