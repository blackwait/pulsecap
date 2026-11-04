//! 工作台 SQLite 持久化与变量解析。

use crate::workspace::http_client::AuthSpec;
use crate::workspace::model::*;
use crate::workspace::pcas::{
    is_in_scope, PcasApi, PcasApplyResult, PcasChangeKind, PcasDiffItem, PcasDiffSummary,
    PcasDocument, PcasScopeKind,
};
use anyhow::Context;
use parking_lot::{Mutex, RwLock};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS workspace_collections (
    id TEXT PRIMARY KEY,
    payload TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS workspace_folders (
    id TEXT PRIMARY KEY,
    collection_id TEXT NOT NULL,
    parent_id TEXT,
    java_ref TEXT,
    sort INTEGER NOT NULL DEFAULT 0,
    payload TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_workspace_folders_collection
    ON workspace_folders(collection_id, parent_id, sort);
CREATE INDEX IF NOT EXISTS idx_workspace_folders_java_ref
    ON workspace_folders(java_ref) WHERE java_ref IS NOT NULL;
CREATE TABLE IF NOT EXISTS workspace_apis (
    id TEXT PRIMARY KEY,
    collection_id TEXT NOT NULL,
    folder_id TEXT,
    java_ref TEXT,
    sort INTEGER NOT NULL DEFAULT 0,
    payload TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_workspace_apis_collection
    ON workspace_apis(collection_id, folder_id, sort);
CREATE INDEX IF NOT EXISTS idx_workspace_apis_java_ref
    ON workspace_apis(java_ref) WHERE java_ref IS NOT NULL;
CREATE TABLE IF NOT EXISTS workspace_environments (
    id TEXT PRIMARY KEY,
    collection_id TEXT,
    payload TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_workspace_environments_collection
    ON workspace_environments(collection_id);
CREATE TABLE IF NOT EXISTS workspace_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS workspace_history (
    id TEXT PRIMARY KEY,
    api_id TEXT,
    collection_id TEXT,
    name TEXT NOT NULL,
    method TEXT NOT NULL,
    url TEXT NOT NULL,
    status INTEGER,
    started_at INTEGER NOT NULL,
    payload TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_workspace_history_started
    ON workspace_history(started_at DESC);
CREATE INDEX IF NOT EXISTS idx_workspace_history_api
    ON workspace_history(api_id) WHERE api_id IS NOT NULL;
CREATE TABLE IF NOT EXISTS workspace_cookies (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    domain TEXT NOT NULL,
    path TEXT NOT NULL,
    payload TEXT NOT NULL,
    UNIQUE(domain, path, name)
);
CREATE INDEX IF NOT EXISTS idx_workspace_cookies_domain
    ON workspace_cookies(domain, path, name);
"#;

const DEFAULT_ENVIRONMENTS_SEED_KEY: &str = "default_environments_v1_seeded";
const DEFAULT_GLOBAL_PARAMETERS_SEED_KEY: &str = "default_global_parameters_v1_seeded";
const DEFAULT_SIGNATURE_SCRIPT_SEED_KEY: &str = "default_signature_script_v1_seeded";
const DEFAULT_SIGNATURE_SCRIPT_NAME: &str = "签名计算";
const DEFAULT_ENVIRONMENTS: &[(&str, &str, &str)] = &[
    (
        "builtin-env-c-external-dev",
        "C端-外网-DEV",
        "https://yupao-develop.yupaowang.com",
    ),
    (
        "builtin-env-c-internal-fat",
        "C端-内网-FAT",
        "http://yupao-test-intranet.yupaowang.com",
    ),
    (
        "builtin-env-c-external-fat",
        "C端-外网-FAT",
        "https://yupao-test.yupaowang.com",
    ),
    ("builtin-env-local", "本地", "127.0.0.1:8080"),
    (
        "builtin-env-c-internal-dev",
        "C端-内网-DEV",
        "http://yupao-develop-intranet.yupaowang.com",
    ),
    (
        "builtin-env-c-external-uat",
        "C端-外网-UAT",
        "https://yupao-master.yupaowang.com",
    ),
    (
        "builtin-env-c-internal-prod",
        "C端-内网-PROD",
        "http://yupao-prod-intranet.yupaowang.com",
    ),
    (
        "builtin-env-c-external-prod",
        "C端-外网-PROD",
        "https://yupao-prod.yupaowang.com",
    ),
    (
        "builtin-env-c-internal-uat",
        "C端-内网-UAT",
        "http://yupao-master-intranet.yupaowang.com",
    ),
];
const DEFAULT_GLOBAL_PARAMETERS: &[(&str, &str, bool, bool)] = &[
    ("packagename", "", true, false),
    ("runtime", "", true, false),
    ("packageversion", "", true, false),
    ("business", "", true, false),
    ("Content-Type", "application/json", true, false),
    ("Cookie", "", true, false),
    // 安全红线：种子数据不再内置任何真实 token；secret 标记保留，值由用户自行填写
    ("token", "", true, true),
];
const DEFAULT_SIGNATURE_SCRIPT: &str = r#"const CryptoJS = require("crypto-js");

function stringifyObj(value) {
    if (value === null) return value;
    if (Array.isArray(value)) {
        const list = [...value].sort().reduce((result, item) => {
            result.push(typeof item === "object" ? sortObj(item) : item);
            return result;
        }, []);
        return JSON.stringify(list);
    }
    if (typeof value === "object") {
        return Object.keys(value)
            .sort()
            .reduce((result, key) => {
                const item = value[key];
                return result + (typeof item === "object"
                    ? `${key}=${JSON.stringify(sortObj(item))}&`
                    : `${key}=${item}&`);
            }, "");
    }
    return String(value);
}

function sortObj(value) {
    if (value === null) return value;
    if (Array.isArray(value)) {
        return [...value].sort().map(item => typeof item === "object" ? sortObj(item) : item);
    }
    if (typeof value === "object") {
        return Object.keys(value)
            .sort()
            .reduce((result, key) => {
                result[key] = typeof value[key] === "object" ? sortObj(value[key]) : value[key];
                return result;
            }, {});
    }
    return value;
}

function getParameter() {
    if (pm.request.method === "GET") {
        return pm.request.url.query.reduce((result, item) => {
            result[item.key] = item.value;
            return result;
        }, {});
    }
    if (pm.request.method === "POST") {
        return JSON.parse(pm.request.body.raw || "{}");
    }
    return null;
}

// 安全红线：脚本模板不再内置真实签名密钥，首次使用前请替换为自己的 SECRET
const SECRET = "REPLACE_WITH_YOUR_SECRET";
const timestamp = Date.now();
const nonce = Math.round(Math.random() * 1000);
const parameter = getParameter();
const signSource = parameter && Object.keys(parameter).length > 0
    ? { ...parameter, timestamp, nonce }
    : { timestamp, nonce };
const sign = CryptoJS.SHA256(stringifyObj(signSource) + SECRET).toString();

pm.request.headers.upsert({ key: "timestamp", value: String(timestamp) });
pm.request.headers.upsert({ key: "sign", value: sign });
pm.request.headers.upsert({ key: "nonce", value: String(nonce) });
"#;

pub struct WorkspaceStore {
    inner: RwLock<WorkspaceData>,
    db: Mutex<Connection>,
}

impl WorkspaceStore {
    /// 打开 SQLite；首次升级时把 workspace.json 导入后改名为备份。
    pub fn load_or_default(legacy_json_path: PathBuf) -> anyhow::Result<Self> {
        if let Some(parent) = legacy_json_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let db_path = legacy_json_path.with_file_name("workspace.sqlite3");
        let mut conn = Connection::open(&db_path)
            .with_context(|| format!("无法打开工作台数据库：{}", db_path.display()))?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        conn.execute_batch(SCHEMA)?;

        if legacy_json_path.exists() {
            if database_is_empty(&conn)? {
                let text = std::fs::read_to_string(&legacy_json_path).with_context(|| {
                    format!("无法读取旧工作台数据：{}", legacy_json_path.display())
                })?;
                let legacy: WorkspaceData = serde_json::from_str(&text).with_context(|| {
                    format!("旧工作台数据格式错误：{}", legacy_json_path.display())
                })?;
                persist_snapshot(&mut conn, &legacy)?;
            }
            backup_legacy_json(&legacy_json_path)?;
        }

        seed_default_environments(&mut conn)?;
        seed_default_global_parameters(&mut conn)?;
        seed_default_signature_scripts(&mut conn)?;

        let data = load_snapshot(&conn)?;
        Ok(Self {
            inner: RwLock::new(data),
            db: Mutex::new(conn),
        })
    }

    pub fn tree(&self) -> WorkspaceTree {
        let g = self.inner.read();
        WorkspaceTree {
            projects: g.projects.clone(),
            collections: g.collections.clone(),
            folders: g.folders.clone(),
            apis: g.apis.iter().map(ApiSummary::from).collect(),
            environments: g.environments.clone(),
            active_env_id: g.active_env_id.clone(),
            globals: g.globals.clone(),
            scripts: g.scripts.clone(),
        }
    }

    pub fn get_api(&self, id: &str) -> Option<ApiItem> {
        self.inner.read().apis.iter().find(|a| a.id == id).cloned()
    }

    pub fn inherited_pre_request_scripts(
        &self,
        collection_id: Option<&str>,
    ) -> anyhow::Result<Vec<String>> {
        let Some(collection_id) = collection_id else {
            return Ok(Vec::new());
        };
        let data = self.inner.read();
        let Some(collection) = data
            .collections
            .iter()
            .find(|collection| collection.id == collection_id)
        else {
            return Ok(Vec::new());
        };
        let project = collection.project_id.as_deref().and_then(|project_id| {
            data.projects
                .iter()
                .find(|project| project.id == project_id)
        });
        let mut scripts = Vec::new();
        if let Some(project) = project {
            append_pre_request_scope(
                &data,
                &project.pre_request_script,
                &project.pre_request_operations,
                &mut scripts,
            )?;
        }
        append_pre_request_scope(
            &data,
            &collection.pre_request_script,
            &collection.pre_request_operations,
            &mut scripts,
        )?;
        Ok(scripts)
    }

    pub fn resolve_pre_request_operations(
        &self,
        legacy_script: &str,
        operations: &[PreRequestOperation],
    ) -> anyhow::Result<Vec<String>> {
        let data = self.inner.read();
        let mut scripts = Vec::new();
        append_pre_request_scope(&data, legacy_script, operations, &mut scripts)?;
        Ok(scripts)
    }

    pub fn snapshot(&self) -> WorkspaceData {
        self.inner.read().clone()
    }

    pub fn replace_snapshot(&self, data: WorkspaceData) -> anyhow::Result<()> {
        persist_snapshot(&mut self.db.lock(), &data)?;
        *self.inner.write() = data;
        Ok(())
    }

    pub fn record_history(&self, entry: &HistoryEntry) -> anyhow::Result<()> {
        let mut db = self.db.lock();
        let tx = db.transaction()?;
        tx.execute(
            "INSERT INTO workspace_history
                (id, api_id, collection_id, name, method, url, status, started_at, payload)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                entry.id,
                entry.api_id,
                entry.collection_id,
                entry.name,
                entry.method,
                entry.url,
                entry.status,
                entry.started_at as i64,
                serde_json::to_string(entry)?
            ],
        )?;
        tx.execute(
            "DELETE FROM workspace_history WHERE id IN (
                SELECT id FROM workspace_history ORDER BY started_at DESC LIMIT -1 OFFSET 2000
             )",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_history(&self, query: &str, limit: usize) -> anyhow::Result<Vec<HistoryEntry>> {
        let escaped = query
            .trim()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let search = format!("%{escaped}%");
        let db = self.db.lock();
        let mut statement = db.prepare(
            "SELECT payload FROM workspace_history
             WHERE ?1 = '%%' OR name LIKE ?1 ESCAPE '\\'
                 OR method LIKE ?1 ESCAPE '\\' OR url LIKE ?1 ESCAPE '\\'
                 OR CAST(status AS TEXT) LIKE ?1 ESCAPE '\\'
                 OR payload LIKE ?1 ESCAPE '\\'
             ORDER BY started_at DESC LIMIT ?2",
        )?;
        let rows = statement.query_map(params![search, limit.clamp(1, 500) as i64], |row| {
            row.get::<_, String>(0)
        })?;
        let mut history = Vec::new();
        for row in rows {
            history.push(serde_json::from_str(&row?)?);
        }
        Ok(history)
    }

    pub fn clear_history(&self) -> anyhow::Result<usize> {
        Ok(self
            .db
            .lock()
            .execute("DELETE FROM workspace_history", [])?)
    }

    pub fn list_cookies(&self) -> anyhow::Result<Vec<StoredCookie>> {
        load_payloads(
            &self.db.lock(),
            "SELECT payload FROM workspace_cookies ORDER BY domain, path, name",
        )
    }

    pub fn save_cookie(&self, cookie: StoredCookie) -> anyhow::Result<StoredCookie> {
        validate_cookie(&cookie)?;
        self.db.lock().execute(
            "INSERT INTO workspace_cookies (id, name, domain, path, payload)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, domain = excluded.domain,
                 path = excluded.path, payload = excluded.payload",
            params![
                cookie.id,
                cookie.name,
                cookie.domain,
                cookie.path,
                serde_json::to_string(&cookie)?
            ],
        )?;
        Ok(cookie)
    }

    pub fn delete_cookie(&self, id: &str) -> anyhow::Result<()> {
        self.db
            .lock()
            .execute("DELETE FROM workspace_cookies WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn clear_cookies(&self) -> anyhow::Result<usize> {
        Ok(self
            .db
            .lock()
            .execute("DELETE FROM workspace_cookies", [])?)
    }

    pub fn replace_cookies(&self, cookies: Vec<StoredCookie>) -> anyhow::Result<()> {
        for cookie in &cookies {
            validate_cookie(cookie)?;
        }
        let mut db = self.db.lock();
        let tx = db.transaction()?;
        tx.execute("DELETE FROM workspace_cookies", [])?;
        for cookie in cookies {
            tx.execute(
                "INSERT INTO workspace_cookies (id, name, domain, path, payload)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    cookie.id,
                    cookie.name,
                    cookie.domain,
                    cookie.path,
                    serde_json::to_string(&cookie)?
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn record_response_cookies(
        &self,
        response_url: &str,
        cookies: &[crate::workspace::http_client::CookieItem],
    ) -> anyhow::Result<()> {
        if cookies.is_empty() {
            return Ok(());
        }
        let url = url::Url::parse(response_url).context("响应 URL 无法解析")?;
        // 统一小写，避免大小写不一致导致合法 cookie 被误丢弃
        let origin_domain = url
            .host_str()
            .context("响应 URL 缺少域名")?
            .to_ascii_lowercase();
        let default_path = default_cookie_path(url.path());
        let mut db = self.db.lock();
        let tx = db.transaction()?;
        for incoming in cookies {
            let domain = incoming
                .domain
                .as_deref()
                .unwrap_or(&origin_domain)
                .trim_start_matches('.')
                .to_ascii_lowercase()
                .to_string();
            if domain != origin_domain && !origin_domain.ends_with(&format!(".{domain}")) {
                continue;
            }
            // 拒绝超宽域 cookie（如 Domain=com），防止其随 jar 发往同后缀任意站点
            if incoming.domain.is_some() && is_overly_broad_domain(&domain) {
                tracing::warn!("拒绝超宽域 cookie: domain={domain} origin={origin_domain}");
                continue;
            }
            let mut path = incoming
                .path
                .clone()
                .unwrap_or_else(|| default_path.clone());
            if !path.starts_with('/') {
                path = "/".to_string();
            }
            if cookie_is_expired(incoming.expires.as_deref()) {
                tx.execute(
                    "DELETE FROM workspace_cookies
                     WHERE domain = ?1 AND path = ?2 AND name = ?3",
                    params![domain, path, incoming.name],
                )?;
                continue;
            }
            let existing_id = tx
                .query_row(
                    "SELECT id FROM workspace_cookies
                     WHERE domain = ?1 AND path = ?2 AND name = ?3",
                    params![domain, path, incoming.name],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            let cookie = StoredCookie {
                id: existing_id.unwrap_or_else(uid),
                name: incoming.name.clone(),
                value: incoming.value.clone(),
                domain,
                path,
                expires: incoming.expires.clone(),
                http_only: incoming.http_only,
                secure: incoming.secure,
                host_only: incoming.domain.is_none(),
                enabled: true,
            };
            tx.execute(
                "INSERT INTO workspace_cookies (id, name, domain, path, payload)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(domain, path, name) DO UPDATE SET payload = excluded.payload",
                params![
                    cookie.id,
                    cookie.name,
                    cookie.domain,
                    cookie.path,
                    serde_json::to_string(&cookie)?
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn create_project(&self, name: String) -> anyhow::Result<WorkspaceProject> {
        let name = name.trim();
        if name.is_empty() {
            anyhow::bail!("项目名称不能为空");
        }
        let mut g = self.inner.write();
        if g.projects.iter().any(|project| project.name == name) {
            anyhow::bail!("项目名称已存在");
        }
        let project = WorkspaceProject::new(name.to_string());
        let mut projects = g.projects.clone();
        projects.push(project.clone());
        let sort = g
            .scripts
            .iter()
            .filter(|item| item.project_id.as_deref() == Some(project.id.as_str()))
            .count() as i32;
        let mut scripts = g.scripts.clone();
        scripts.push(default_signature_script(project.id.clone(), sort));
        let mut db = self.db.lock();
        let tx = db.transaction()?;
        set_meta(&tx, "projects", &projects)?;
        set_meta(&tx, "scripts", &scripts)?;
        tx.commit()?;
        g.projects = projects;
        g.scripts = scripts;
        Ok(project)
    }

    pub fn rename_project(&self, id: &str, name: String) -> anyhow::Result<()> {
        let name = name.trim();
        if name.is_empty() {
            anyhow::bail!("项目名称不能为空");
        }
        let mut g = self.inner.write();
        if g.projects
            .iter()
            .any(|project| project.id != id && project.name == name)
        {
            anyhow::bail!("项目名称已存在");
        }
        let mut projects = g.projects.clone();
        let project = projects
            .iter_mut()
            .find(|project| project.id == id)
            .context("项目不存在")?;
        project.name = name.to_string();
        project.updated_at = now_ms();
        set_meta(&self.db.lock(), "projects", &projects)?;
        g.projects = projects;
        Ok(())
    }

    pub fn delete_project(&self, id: &str) -> anyhow::Result<()> {
        let mut g = self.inner.write();
        if g.collections
            .iter()
            .any(|collection| collection.project_id.as_deref() == Some(id))
        {
            anyhow::bail!("项目下仍有集合，请先移动或删除集合");
        }
        let mut projects = g.projects.clone();
        let original_len = projects.len();
        projects.retain(|project| project.id != id);
        if projects.len() == original_len {
            anyhow::bail!("项目不存在");
        }
        set_meta(&self.db.lock(), "projects", &projects)?;
        g.projects = projects;
        Ok(())
    }

    pub fn save_script(&self, mut script: ScriptLibraryItem) -> anyhow::Result<ScriptLibraryItem> {
        let mut data = self.inner.write();
        if let Some(project_id) = script.project_id.as_deref() {
            if !data.projects.iter().any(|project| project.id == project_id) {
                anyhow::bail!("脚本所属项目不存在");
            }
        }
        if let Some(existing) = data.scripts.iter().find(|item| item.id == script.id) {
            script.created_at = existing.created_at;
        }
        let script = script.normalize()?;
        let mut scripts = data.scripts.clone();
        if let Some(existing) = scripts.iter_mut().find(|item| item.id == script.id) {
            *existing = script.clone();
        } else {
            scripts.push(script.clone());
        }
        scripts.sort_by_key(|item| item.sort);
        set_meta(&self.db.lock(), "scripts", &scripts)?;
        data.scripts = scripts;
        Ok(script)
    }

    pub fn delete_script(&self, id: &str) -> anyhow::Result<()> {
        let mut data = self.inner.write();
        let mut references = Vec::new();
        for project in &data.projects {
            if has_script_reference(&project.pre_request_operations, id) {
                references.push(format!("项目「{}」", project.name));
            }
        }
        for collection in &data.collections {
            if has_script_reference(&collection.pre_request_operations, id) {
                references.push(format!("集合「{}」", collection.name));
            }
        }
        for api in &data.apis {
            if has_script_reference(&api.pre_request_operations, id) {
                references.push(format!("接口「{}」", api.name));
            }
        }
        if !references.is_empty() {
            anyhow::bail!("脚本仍被引用：{}", references.join("、"));
        }
        let mut scripts = data.scripts.clone();
        let original_len = scripts.len();
        scripts.retain(|item| item.id != id);
        if scripts.len() == original_len {
            anyhow::bail!("脚本不存在");
        }
        set_meta(&self.db.lock(), "scripts", &scripts)?;
        data.scripts = scripts;
        Ok(())
    }

    pub fn reorder_scripts(
        &self,
        project_id: Option<&str>,
        ordered_ids: &[String],
    ) -> anyhow::Result<Vec<ScriptLibraryItem>> {
        let mut data = self.inner.write();
        let scope_ids = data
            .scripts
            .iter()
            .filter(|item| item.project_id.as_deref() == project_id)
            .map(|item| item.id.clone())
            .collect::<HashSet<_>>();
        if ordered_ids.len() != scope_ids.len()
            || ordered_ids.iter().any(|id| !scope_ids.contains(id))
        {
            anyhow::bail!("脚本排序列表与当前项目不一致");
        }
        let mut scripts = data.scripts.clone();
        for (index, id) in ordered_ids.iter().enumerate() {
            if let Some(item) = scripts.iter_mut().find(|item| item.id == *id) {
                item.sort = index as i32;
                item.updated_at = now_ms();
            }
        }
        scripts.sort_by_key(|item| item.sort);
        set_meta(&self.db.lock(), "scripts", &scripts)?;
        data.scripts = scripts;
        Ok(data
            .scripts
            .iter()
            .filter(|item| item.project_id.as_deref() == project_id)
            .cloned()
            .collect())
    }

    pub fn set_pre_request_script(
        &self,
        scope: &str,
        id: &str,
        script: String,
    ) -> anyhow::Result<()> {
        if script.len() > 256 * 1024 {
            anyhow::bail!("前置脚本超过 256 KiB 限制");
        }
        let mut data = self.inner.write();
        match scope {
            "project" => {
                let mut projects = data.projects.clone();
                let project = projects
                    .iter_mut()
                    .find(|project| project.id == id)
                    .context("项目不存在")?;
                project.pre_request_script = script;
                project.updated_at = now_ms();
                set_meta(&self.db.lock(), "projects", &projects)?;
                data.projects = projects;
            }
            "collection" => {
                let index = data
                    .collections
                    .iter()
                    .position(|collection| collection.id == id)
                    .context("集合不存在")?;
                let mut collection = data.collections[index].clone();
                collection.pre_request_script = script;
                collection.updated_at = now_ms();
                upsert_collection(&self.db.lock(), &collection)?;
                data.collections[index] = collection;
            }
            "api" => {
                let index = data
                    .apis
                    .iter()
                    .position(|api| api.id == id)
                    .context("接口不存在")?;
                let mut api = data.apis[index].clone();
                api.pre_request_script = script;
                api.updated_at = now_ms();
                upsert_api(&self.db.lock(), &api)?;
                data.apis[index] = api;
            }
            _ => anyhow::bail!("不支持的前置脚本作用域"),
        }
        Ok(())
    }

    pub fn set_pre_request_operations(
        &self,
        scope: &str,
        id: &str,
        operations: Vec<PreRequestOperation>,
    ) -> anyhow::Result<()> {
        if serde_json::to_vec(&operations)?.len() > 256 * 1024 {
            anyhow::bail!("前置操作超过 256 KiB 限制");
        }
        let mut data = self.inner.write();
        let project_id = match scope {
            "project" => {
                let project_id = data
                    .projects
                    .iter()
                    .any(|project| project.id == id)
                    .then(|| id.to_string())
                    .context("项目不存在")?;
                Some(project_id)
            }
            "collection" => data
                .collections
                .iter()
                .find(|collection| collection.id == id)
                .context("集合不存在")?
                .project_id
                .clone(),
            "api" => {
                let api = data
                    .apis
                    .iter()
                    .find(|api| api.id == id)
                    .context("接口不存在")?;
                data.collections
                    .iter()
                    .find(|collection| collection.id == api.collection_id)
                    .and_then(|collection| collection.project_id.clone())
            }
            _ => anyhow::bail!("不支持的前置操作作用域"),
        };
        validate_pre_request_operations(&data, &operations, project_id.as_deref())?;
        match scope {
            "project" => {
                let mut projects = data.projects.clone();
                let project = projects
                    .iter_mut()
                    .find(|project| project.id == id)
                    .context("项目不存在")?;
                project.pre_request_operations = operations;
                project.updated_at = now_ms();
                set_meta(&self.db.lock(), "projects", &projects)?;
                data.projects = projects;
            }
            "collection" => {
                let index = data
                    .collections
                    .iter()
                    .position(|collection| collection.id == id)
                    .context("集合不存在")?;
                let mut collection = data.collections[index].clone();
                collection.pre_request_operations = operations;
                collection.updated_at = now_ms();
                upsert_collection(&self.db.lock(), &collection)?;
                data.collections[index] = collection;
            }
            "api" => {
                let index = data
                    .apis
                    .iter()
                    .position(|api| api.id == id)
                    .context("接口不存在")?;
                let mut api = data.apis[index].clone();
                api.pre_request_operations = operations;
                api.updated_at = now_ms();
                upsert_api(&self.db.lock(), &api)?;
                data.apis[index] = api;
            }
            _ => anyhow::bail!("不支持的前置操作作用域"),
        }
        Ok(())
    }

    pub fn create_collection(
        &self,
        name: String,
        project_id: Option<String>,
    ) -> anyhow::Result<Collection> {
        let name = name.trim();
        if name.is_empty() {
            anyhow::bail!("集合名称不能为空");
        }
        let mut g = self.inner.write();
        if let Some(project_id) = project_id.as_deref() {
            if !g.projects.iter().any(|project| project.id == project_id) {
                anyhow::bail!("所属项目不存在");
            }
        }
        let mut collection = Collection::new(name.to_string());
        collection.project_id = project_id;
        collection.sort = next_collection_sort(&g, collection.project_id.as_deref());
        upsert_collection(&self.db.lock(), &collection)?;
        g.collections.push(collection.clone());
        Ok(collection)
    }

    /// 在集合所属分组（同一项目或未分组）内重新排序集合。
    pub fn move_collection(&self, id: &str, target_index: usize) -> anyhow::Result<()> {
        let mut g = self.inner.write();
        let mut collections = g.collections.clone();
        let Some(collection_index) = collections.iter().position(|c| c.id == id) else {
            anyhow::bail!("集合不存在");
        };
        let group = collections[collection_index].project_id.clone();
        let mut siblings: Vec<usize> = collections
            .iter()
            .enumerate()
            .filter(|(_, collection)| collection.id != id && collection.project_id == group)
            .map(|(index, _)| index)
            .collect();
        siblings.sort_by_key(|index| collections[*index].sort);
        siblings.insert(target_index.min(siblings.len()), collection_index);
        for (sort, index) in siblings.into_iter().enumerate() {
            collections[index].sort = sort as i32 + 1;
        }

        let mut db = self.db.lock();
        let tx = db.transaction()?;
        for collection in collections
            .iter()
            .filter(|collection| collection.project_id == group)
        {
            upsert_collection(&tx, collection)?;
        }
        tx.commit()?;
        g.collections = collections;
        Ok(())
    }

    pub fn rename_collection(&self, id: &str, name: String) -> anyhow::Result<()> {
        let name = name.trim().to_string();
        if name.is_empty() {
            anyhow::bail!("集合名称不能为空");
        }
        let mut g = self.inner.write();
        let Some(index) = g.collections.iter().position(|c| c.id == id) else {
            anyhow::bail!("集合不存在: {id}");
        };
        let mut collection = g.collections[index].clone();
        collection.name = name;
        collection.updated_at = now_ms();
        upsert_collection(&self.db.lock(), &collection)?;
        g.collections[index] = collection;
        Ok(())
    }

    pub fn save_collection(&self, mut collection: Collection) -> anyhow::Result<Collection> {
        let mut g = self.inner.write();
        if let Some(index) = g
            .collections
            .iter()
            .position(|item| item.id == collection.id)
        {
            collection.created_at = g.collections[index].created_at;
            collection.updated_at = now_ms();
            upsert_collection(&self.db.lock(), &collection)?;
            g.collections[index] = collection.clone();
            Ok(collection)
        } else {
            anyhow::bail!("集合不存在")
        }
    }

    pub fn collection_auth(&self, collection_id: Option<&str>) -> Option<AuthSpec> {
        let collection_id = collection_id?;
        self.inner
            .read()
            .collections
            .iter()
            .find(|collection| collection.id == collection_id)
            .and_then(|collection| collection.auth.clone())
    }

    /// 删集合会连带删掉它下面所有文件夹、接口和集合环境。
    pub fn delete_collection(&self, id: &str) -> anyhow::Result<()> {
        let mut db = self.db.lock();
        let tx = db.transaction()?;
        tx.execute("DELETE FROM workspace_apis WHERE collection_id = ?1", [id])?;
        tx.execute(
            "DELETE FROM workspace_folders WHERE collection_id = ?1",
            [id],
        )?;
        tx.execute(
            "DELETE FROM workspace_environments WHERE collection_id = ?1",
            [id],
        )?;
        tx.execute("DELETE FROM workspace_collections WHERE id = ?1", [id])?;
        tx.commit()?;
        drop(db);

        let mut g = self.inner.write();
        g.collections.retain(|c| c.id != id);
        g.folders.retain(|f| f.collection_id != id);
        g.apis.retain(|a| a.collection_id != id);
        g.environments
            .retain(|e| e.collection_id.as_deref() != Some(id));
        Ok(())
    }

    pub fn create_folder(
        &self,
        collection_id: String,
        parent_id: Option<String>,
        name: String,
    ) -> anyhow::Result<FolderItem> {
        let name = name.trim().to_string();
        if name.is_empty() {
            anyhow::bail!("文件夹名称不能为空");
        }
        let mut g = self.inner.write();
        // 存在性校验：防止产出树里不可见的孤儿节点
        if !g.collections.iter().any(|c| c.id == collection_id) {
            anyhow::bail!("集合不存在: {collection_id}");
        }
        if let Some(parent) = parent_id.as_deref() {
            let parent_ok = g
                .folders
                .iter()
                .any(|f| f.id == parent && f.collection_id == collection_id);
            if !parent_ok {
                anyhow::bail!("父文件夹不存在或不属于该集合: {parent}");
            }
        }
        let sort = g
            .folders
            .iter()
            .filter(|f| f.collection_id == collection_id && f.parent_id == parent_id)
            .map(|f| f.sort)
            .max()
            .unwrap_or(0)
            + 1;
        let folder = FolderItem {
            id: uid(),
            collection_id,
            parent_id,
            name,
            source_path: None,
            java_ref: None,
            description: String::new(),
            sort,
        };
        upsert_folder(&self.db.lock(), &folder)?;
        g.folders.push(folder.clone());
        Ok(folder)
    }

    pub fn rename_folder(&self, id: &str, name: String) -> anyhow::Result<()> {
        let name = name.trim().to_string();
        if name.is_empty() {
            anyhow::bail!("文件夹名称不能为空");
        }
        let mut g = self.inner.write();
        let Some(index) = g.folders.iter().position(|f| f.id == id) else {
            anyhow::bail!("文件夹不存在: {id}");
        };
        let mut folder = g.folders[index].clone();
        folder.name = name;
        upsert_folder(&self.db.lock(), &folder)?;
        g.folders[index] = folder;
        Ok(())
    }

    /// 递归删除文件夹及其子树。
    pub fn delete_folder(&self, id: &str) -> anyhow::Result<()> {
        let mut g = self.inner.write();
        let mut doomed = vec![id.to_string()];
        let mut visited = HashSet::from([id.to_string()]);
        let mut index = 0;
        while index < doomed.len() {
            let current = doomed[index].clone();
            for folder in g
                .folders
                .iter()
                .filter(|f| f.parent_id.as_deref() == Some(current.as_str()))
            {
                if visited.insert(folder.id.clone()) {
                    doomed.push(folder.id.clone());
                }
            }
            index += 1;
        }
        let doomed_set: HashSet<&str> = doomed.iter().map(String::as_str).collect();
        let mut db = self.db.lock();
        let tx = db.transaction()?;
        for folder_id in &doomed {
            tx.execute(
                "DELETE FROM workspace_apis WHERE folder_id = ?1",
                [folder_id],
            )?;
            tx.execute("DELETE FROM workspace_folders WHERE id = ?1", [folder_id])?;
        }
        tx.commit()?;
        drop(db);

        g.folders.retain(|f| !doomed_set.contains(f.id.as_str()));
        g.apis.retain(|a| {
            !a.folder_id
                .as_deref()
                .is_some_and(|folder_id| doomed_set.contains(folder_id))
        });
        Ok(())
    }

    pub fn create_api(
        &self,
        collection_id: String,
        folder_id: Option<String>,
        name: String,
        method: Option<String>,
        url: Option<String>,
    ) -> anyhow::Result<ApiItem> {
        let mut g = self.inner.write();
        // 存在性校验：防止产出树里不可见的孤儿接口
        if !g.collections.iter().any(|c| c.id == collection_id) {
            anyhow::bail!("集合不存在: {collection_id}");
        }
        if let Some(folder) = folder_id.as_deref() {
            let folder_ok = g
                .folders
                .iter()
                .any(|f| f.id == folder && f.collection_id == collection_id);
            if !folder_ok {
                anyhow::bail!("文件夹不存在或不属于该集合: {folder}");
            }
        }
        let mut api = ApiItem::new_manual(collection_id, folder_id, name);
        if let Some(method) = method.filter(|value| !value.trim().is_empty()) {
            api.method = method;
        }
        if let Some(url) = url.filter(|value| !value.trim().is_empty()) {
            api.url = url;
        }
        api.sort = g
            .apis
            .iter()
            .filter(|a| a.collection_id == api.collection_id && a.folder_id == api.folder_id)
            .map(|a| a.sort)
            .max()
            .unwrap_or(0)
            + 1;
        upsert_api(&self.db.lock(), &api)?;
        g.apis.push(api.clone());
        Ok(api)
    }

    /// 整体保存接口。同步元数据只允许后端已有值覆盖前端空值。
    pub fn save_api(&self, mut api: ApiItem) -> anyhow::Result<ApiItem> {
        let mut g = self.inner.write();
        let Some(collection) = g
            .collections
            .iter()
            .find(|collection| collection.id == api.collection_id)
        else {
            anyhow::bail!("集合不存在: {}", api.collection_id);
        };
        let project_id = collection.project_id.as_deref();
        validate_pre_request_operations(&g, &api.pre_request_operations, project_id)?;
        api.updated_at = now_ms();
        if let Some(slot) = g.apis.iter().find(|a| a.id == api.id) {
            api.created_at = slot.created_at;
            if api.java_ref.is_none() {
                api.java_ref = slot.java_ref.clone();
            }
            if api.schema.is_none() {
                api.schema = slot.schema.clone();
            }
            if api.source.is_none() {
                api.source = slot.source.clone();
            }
            api.source_hash = slot.source_hash.clone();
            api.sync_state = slot.sync_state;
        }
        upsert_api(&self.db.lock(), &api)?;
        match g.apis.iter_mut().find(|a| a.id == api.id) {
            Some(slot) => *slot = api.clone(),
            None => g.apis.push(api.clone()),
        }
        Ok(api)
    }

    pub fn delete_apis(&self, ids: &[String]) -> anyhow::Result<usize> {
        let mut db = self.db.lock();
        let tx = db.transaction()?;
        let mut removed = 0;
        for id in ids {
            removed += tx.execute("DELETE FROM workspace_apis WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        drop(db);
        self.inner.write().apis.retain(|a| !ids.contains(&a.id));
        Ok(removed)
    }

    pub fn move_api(
        &self,
        id: &str,
        collection_id: String,
        folder_id: Option<String>,
        target_index: usize,
    ) -> anyhow::Result<()> {
        let mut g = self.inner.write();
        let mut apis = g.apis.clone();
        let Some(api_index) = apis.iter().position(|api| api.id == id) else {
            anyhow::bail!("接口不存在");
        };
        let target_collection_id =
            resolve_target_collection(&g, &collection_id, folder_id.as_deref())?;
        apis[api_index].collection_id = target_collection_id.clone();
        apis[api_index].folder_id = folder_id.clone();
        apis[api_index].updated_at = now_ms();

        let mut siblings: Vec<usize> = apis
            .iter()
            .enumerate()
            .filter(|(_, api)| {
                api.id != id
                    && api.collection_id == target_collection_id
                    && api.folder_id == folder_id
            })
            .map(|(index, _)| index)
            .collect();
        siblings.sort_by_key(|index| apis[*index].sort);
        siblings.insert(target_index.min(siblings.len()), api_index);
        for (sort, index) in siblings.into_iter().enumerate() {
            apis[index].sort = sort as i32 + 1;
        }

        let mut db = self.db.lock();
        let tx = db.transaction()?;
        for api in apis
            .iter()
            .filter(|api| api.collection_id == target_collection_id && api.folder_id == folder_id)
        {
            upsert_api(&tx, api)?;
        }
        tx.commit()?;
        g.apis = apis;
        Ok(())
    }

    pub fn move_folder(
        &self,
        id: &str,
        collection_id: String,
        parent_id: Option<String>,
        target_index: usize,
    ) -> anyhow::Result<()> {
        let mut g = self.inner.write();
        let mut folders = g.folders.clone();
        let mut apis = g.apis.clone();
        let Some(folder_index) = folders.iter().position(|folder| folder.id == id) else {
            anyhow::bail!("文件夹不存在");
        };
        let descendants = descendant_folder_ids(&folders, id);
        if parent_id
            .as_deref()
            .is_some_and(|parent| parent == id || descendants.contains(parent))
        {
            anyhow::bail!("不能把文件夹移动到自身或其子文件夹中");
        }
        let target_collection_id =
            resolve_target_collection(&g, &collection_id, parent_id.as_deref())?;
        folders[folder_index].collection_id = target_collection_id.clone();
        folders[folder_index].parent_id = parent_id.clone();
        for folder in folders
            .iter_mut()
            .filter(|folder| descendants.contains(folder.id.as_str()))
        {
            folder.collection_id = target_collection_id.clone();
        }
        for api in apis.iter_mut().filter(|api| {
            api.folder_id
                .as_deref()
                .is_some_and(|folder_id| folder_id == id || descendants.contains(folder_id))
        }) {
            api.collection_id = target_collection_id.clone();
            api.updated_at = now_ms();
        }

        let mut siblings: Vec<usize> = folders
            .iter()
            .enumerate()
            .filter(|(_, folder)| {
                folder.id != id
                    && folder.collection_id == target_collection_id
                    && folder.parent_id == parent_id
            })
            .map(|(index, _)| index)
            .collect();
        siblings.sort_by_key(|index| folders[*index].sort);
        siblings.insert(target_index.min(siblings.len()), folder_index);
        for (sort, index) in siblings.into_iter().enumerate() {
            folders[index].sort = sort as i32 + 1;
        }

        let mut db = self.db.lock();
        let tx = db.transaction()?;
        for folder in &folders {
            if folder.id == id
                || descendants.contains(folder.id.as_str())
                || (folder.collection_id == target_collection_id && folder.parent_id == parent_id)
            {
                upsert_folder(&tx, folder)?;
            }
        }
        for api in apis.iter().filter(|api| {
            api.folder_id
                .as_deref()
                .is_some_and(|folder_id| folder_id == id || descendants.contains(folder_id))
        }) {
            upsert_api(&tx, api)?;
        }
        tx.commit()?;
        g.folders = folders;
        g.apis = apis;
        Ok(())
    }

    pub fn duplicate_api(
        &self,
        id: &str,
        collection_id: Option<String>,
        folder_id: Option<String>,
    ) -> anyhow::Result<ApiItem> {
        let mut g = self.inner.write();
        let source = g
            .apis
            .iter()
            .find(|api| api.id == id)
            .cloned()
            .context("接口不存在")?;
        let target_folder_id = if collection_id.is_some() {
            folder_id
        } else {
            source.folder_id.clone()
        };
        let target_collection_id = resolve_target_collection(
            &g,
            collection_id.as_deref().unwrap_or(&source.collection_id),
            target_folder_id.as_deref(),
        )?;
        let mut copy = duplicate_api_item(&source, target_collection_id, target_folder_id, true);
        copy.sort = next_api_sort(&g, &copy.collection_id, copy.folder_id.as_deref());
        upsert_api(&self.db.lock(), &copy)?;
        g.apis.push(copy.clone());
        Ok(copy)
    }

    pub fn duplicate_folder(
        &self,
        id: &str,
        collection_id: Option<String>,
        parent_id: Option<String>,
    ) -> anyhow::Result<FolderItem> {
        let mut g = self.inner.write();
        let source = g
            .folders
            .iter()
            .find(|folder| folder.id == id)
            .cloned()
            .context("文件夹不存在")?;
        let target_parent_id = if collection_id.is_some() {
            parent_id
        } else {
            source.parent_id.clone()
        };
        let target_collection_id = resolve_target_collection(
            &g,
            collection_id.as_deref().unwrap_or(&source.collection_id),
            target_parent_id.as_deref(),
        )?;
        let source_descendants = descendant_folder_ids(&g.folders, id);
        let source_ids: HashSet<String> = std::iter::once(id.to_string())
            .chain(source_descendants.iter().cloned())
            .collect();
        let id_map: HashMap<String, String> = source_ids
            .iter()
            .map(|source_id| (source_id.clone(), uid()))
            .collect();

        let mut folders = Vec::new();
        for folder in g
            .folders
            .iter()
            .filter(|folder| source_ids.contains(folder.id.as_str()))
        {
            let mut copy = folder.clone();
            copy.id = id_map[&folder.id].clone();
            copy.collection_id = target_collection_id.clone();
            copy.parent_id = if folder.id == id {
                target_parent_id.clone()
            } else {
                folder
                    .parent_id
                    .as_ref()
                    .and_then(|parent| id_map.get(parent).cloned())
            };
            copy.java_ref = None;
            copy.source_path = None;
            if folder.id == id {
                copy.name = copy_name(&folder.name);
                copy.sort =
                    next_folder_sort(&g, &target_collection_id, target_parent_id.as_deref());
            }
            folders.push(copy);
        }
        let mut apis = Vec::new();
        for api in g.apis.iter().filter(|api| {
            api.folder_id
                .as_deref()
                .is_some_and(|folder_id| source_ids.contains(folder_id))
        }) {
            let copied_folder_id = api
                .folder_id
                .as_ref()
                .and_then(|folder| id_map.get(folder))
                .cloned();
            apis.push(duplicate_api_item(
                api,
                target_collection_id.clone(),
                copied_folder_id,
                false,
            ));
        }
        let root = folders
            .iter()
            .find(|folder| folder.id == id_map[id])
            .cloned()
            .context("复制文件夹失败")?;

        let mut db = self.db.lock();
        let tx = db.transaction()?;
        for folder in &folders {
            upsert_folder(&tx, folder)?;
        }
        for api in &apis {
            upsert_api(&tx, api)?;
        }
        tx.commit()?;
        g.folders.extend(folders);
        g.apis.extend(apis);
        Ok(root)
    }

    pub fn duplicate_collection(&self, id: &str) -> anyhow::Result<Collection> {
        let mut g = self.inner.write();
        let source = g
            .collections
            .iter()
            .find(|collection| collection.id == id)
            .cloned()
            .context("集合不存在")?;
        let timestamp = now_ms();
        let mut collection = source.clone();
        collection.id = uid();
        collection.name = copy_name(&source.name);
        collection.project_root = None;
        collection.created_at = timestamp;
        collection.updated_at = timestamp;

        let source_folders: Vec<&FolderItem> = g
            .folders
            .iter()
            .filter(|folder| folder.collection_id == id)
            .collect();
        let id_map: HashMap<String, String> = source_folders
            .iter()
            .map(|folder| (folder.id.clone(), uid()))
            .collect();
        let folders: Vec<FolderItem> = source_folders
            .into_iter()
            .map(|folder| {
                let mut copy = folder.clone();
                copy.id = id_map[&folder.id].clone();
                copy.collection_id = collection.id.clone();
                copy.parent_id = folder
                    .parent_id
                    .as_ref()
                    .and_then(|parent| id_map.get(parent).cloned());
                copy.java_ref = None;
                copy.source_path = None;
                copy
            })
            .collect();
        let apis: Vec<ApiItem> = g
            .apis
            .iter()
            .filter(|api| api.collection_id == id)
            .map(|api| {
                duplicate_api_item(
                    api,
                    collection.id.clone(),
                    api.folder_id
                        .as_ref()
                        .and_then(|folder| id_map.get(folder))
                        .cloned(),
                    false,
                )
            })
            .collect();
        let environments: Vec<Environment> = g
            .environments
            .iter()
            .filter(|env| env.collection_id.as_deref() == Some(id))
            .map(|env| {
                let mut copy = env.clone();
                copy.id = uid();
                copy.collection_id = Some(collection.id.clone());
                copy
            })
            .collect();

        let mut db = self.db.lock();
        let tx = db.transaction()?;
        upsert_collection(&tx, &collection)?;
        for folder in &folders {
            upsert_folder(&tx, folder)?;
        }
        for api in &apis {
            upsert_api(&tx, api)?;
        }
        for env in &environments {
            upsert_environment(&tx, env)?;
        }
        tx.commit()?;
        g.collections.push(collection.clone());
        g.folders.extend(folders);
        g.apis.extend(apis);
        g.environments.extend(environments);
        Ok(collection)
    }

    pub fn save_environment(&self, env: Environment) -> anyhow::Result<Environment> {
        upsert_environment(&self.db.lock(), &env)?;
        let mut g = self.inner.write();
        match g.environments.iter_mut().find(|e| e.id == env.id) {
            Some(slot) => *slot = env.clone(),
            None => g.environments.push(env.clone()),
        }
        Ok(env)
    }

    pub fn delete_environment(&self, id: &str) -> anyhow::Result<()> {
        let active_env_id = self.inner.read().active_env_id.clone();
        let mut db = self.db.lock();
        let tx = db.transaction()?;
        tx.execute("DELETE FROM workspace_environments WHERE id = ?1", [id])?;
        if active_env_id.as_deref() == Some(id) {
            set_meta(&tx, "active_env_id", &Option::<String>::None)?;
        }
        tx.commit()?;
        drop(db);

        let mut g = self.inner.write();
        g.environments.retain(|e| e.id != id);
        if g.active_env_id.as_deref() == Some(id) {
            g.active_env_id = None;
        }
        Ok(())
    }

    pub fn set_active_env(&self, id: Option<String>) -> anyhow::Result<()> {
        // 激活的环境必须真实存在，防止把环境指针指向虚空
        if let Some(env_id) = id.as_deref() {
            if !self
                .inner
                .read()
                .environments
                .iter()
                .any(|e| e.id == env_id)
            {
                anyhow::bail!("环境不存在: {env_id}");
            }
        }
        set_meta(&self.db.lock(), "active_env_id", &id)?;
        self.inner.write().active_env_id = id;
        Ok(())
    }

    pub fn save_globals(&self, globals: Vec<EnvVar>) -> anyhow::Result<()> {
        set_meta(&self.db.lock(), "globals", &globals)?;
        self.inner.write().globals = globals;
        Ok(())
    }

    /// 变量按 全局 < 集合 < 环境 的优先级合并，越靠后越优先。
    pub fn resolve_vars(&self, collection_id: Option<&str>) -> HashMap<String, String> {
        let g = self.inner.read();
        let mut out = HashMap::new();
        for variable in g
            .globals
            .iter()
            .filter(|v| v.enabled && v.kind == "variable")
        {
            out.insert(
                variable.name.clone(),
                variable
                    .local_value
                    .clone()
                    .unwrap_or_else(|| variable.value.clone()),
            );
        }
        if let Some(collection_id) = collection_id {
            if let Some(collection) = g.collections.iter().find(|c| c.id == collection_id) {
                out.extend(collection.variables.clone());
            }
        }
        if let Some(env_id) = g.active_env_id.as_deref() {
            if let Some(env) = g.environments.iter().find(|e| e.id == env_id) {
                for variable in env.variables.iter().filter(|v| v.enabled) {
                    out.insert(
                        variable.name.clone(),
                        variable
                            .local_value
                            .clone()
                            .unwrap_or_else(|| variable.value.clone()),
                    );
                }
            }
        }
        out
    }

    pub fn preview_pcas_import(&self, document: &PcasDocument) -> anyhow::Result<PcasDiffSummary> {
        document.validate()?;
        validate_pcas_project(&self.inner.read(), document)?;
        Ok(preview_pcas_data(&self.inner.read(), document))
    }

    pub fn apply_pcas_import(
        &self,
        document: &PcasDocument,
        selected_java_refs: Option<&[String]>,
    ) -> anyhow::Result<PcasApplyResult> {
        document.validate()?;
        validate_pcas_project(&self.inner.read(), document)?;
        let diff = preview_pcas_data(&self.inner.read(), document);
        let selected: Option<HashSet<&str>> =
            selected_java_refs.map(|refs| refs.iter().map(String::as_str).collect());
        let change_by_ref: HashMap<&str, PcasChangeKind> = diff
            .items
            .iter()
            .map(|item| (item.java_ref.as_str(), item.kind))
            .collect();

        let (collection_id, applied, open_api_id) = self.with_data_mut(|data| {
            let collection_index = find_pcas_collection(&data.collections, document);
            let target_sort = document
                .project_id
                .as_deref()
                .map(|project_id| next_collection_sort(data, Some(project_id)));
            let collection_id = if let Some(index) = collection_index {
                let collection = &mut data.collections[index];
                collection.name = document.collection.name.clone();
                collection.java_ref = document.collection.java_ref.clone();
                if let Some(project_id) = document.project_id.clone() {
                    if collection.project_id.as_deref() != Some(project_id.as_str()) {
                        collection.project_id = Some(project_id);
                        collection.sort = target_sort.unwrap_or(collection.sort);
                    }
                }
                collection.project_root = Some(document.project.root.clone());
                collection.vcs_branch = document.project.vcs_branch.clone();
                collection.description = document.collection.description.clone();
                for (name, value) in &document.collection.variables {
                    collection
                        .variables
                        .entry(name.clone())
                        .or_insert_with(|| value.clone());
                }
                collection.updated_at = now_ms();
                collection.id.clone()
            } else {
                let mut collection = Collection::new(document.collection.name.clone());
                collection.description = document.collection.description.clone();
                collection.java_ref = document.collection.java_ref.clone();
                collection.project_id = document.project_id.clone();
                collection.sort = target_sort.unwrap_or(collection.sort);
                collection.project_root = Some(document.project.root.clone());
                collection.vcs_branch = document.project.vcs_branch.clone();
                collection.variables = document.collection.variables.clone();
                let id = collection.id.clone();
                data.collections.push(collection);
                id
            };

            let mut folder_ids: HashMap<String, String> = data
                .folders
                .iter()
                .filter(|folder| folder.collection_id == collection_id)
                .filter_map(|folder| {
                    folder
                        .java_ref
                        .clone()
                        .map(|java_ref| (java_ref, folder.id.clone()))
                })
                .collect();
            for source in &document.folders {
                if let Some(id) = folder_ids.get(&source.java_ref).cloned() {
                    if let Some(folder) = data.folders.iter_mut().find(|folder| folder.id == id) {
                        folder.name = source.name.clone();
                        folder.source_path = source.source_path.clone();
                        folder.description = source.description.clone();
                    }
                } else {
                    let id = uid();
                    let folder = FolderItem {
                        id: id.clone(),
                        collection_id: collection_id.clone(),
                        parent_id: None,
                        name: source.name.clone(),
                        source_path: source.source_path.clone(),
                        java_ref: Some(source.java_ref.clone()),
                        description: source.description.clone(),
                        sort: next_folder_sort(data, &collection_id, None),
                    };
                    folder_ids.insert(source.java_ref.clone(), id);
                    data.folders.push(folder);
                }
            }
            for source in &document.folders {
                let Some(id) = folder_ids.get(&source.java_ref) else {
                    continue;
                };
                let parent_id = source
                    .parent_java_ref
                    .as_ref()
                    .and_then(|java_ref| folder_ids.get(java_ref))
                    .cloned();
                if let Some(folder) = data.folders.iter_mut().find(|folder| folder.id == *id) {
                    folder.parent_id = parent_id;
                }
            }

            for source in &document.environments {
                if let Some(environment) = data.environments.iter_mut().find(|environment| {
                    environment.collection_id.as_deref() == Some(collection_id.as_str())
                        && environment.name == source.name
                }) {
                    for (name, value) in &source.variables {
                        if !environment
                            .variables
                            .iter()
                            .any(|variable| variable.name == *name)
                        {
                            environment.variables.push(EnvVar {
                                name: name.clone(),
                                value: value.clone(),
                                enabled: true,
                                secret: false,
                                ..EnvVar::default()
                            });
                        }
                    }
                } else {
                    data.environments.push(Environment {
                        id: uid(),
                        name: source.name.clone(),
                        variables: source
                            .variables
                            .iter()
                            .map(|(name, value)| EnvVar {
                                name: name.clone(),
                                value: value.clone(),
                                enabled: true,
                                secret: false,
                                ..EnvVar::default()
                            })
                            .collect(),
                        collection_id: Some(collection_id.clone()),
                    });
                }
            }

            let mut applied = 0;
            let mut open_api_id = None;
            for source in &document.apis {
                let kind = change_by_ref
                    .get(source.java_ref.as_str())
                    .copied()
                    .unwrap_or(PcasChangeKind::Unchanged);
                if selected
                    .as_ref()
                    .is_some_and(|refs| !refs.contains(source.java_ref.as_str()))
                {
                    continue;
                }
                if kind == PcasChangeKind::Unchanged {
                    if matches!(document.scope.kind, PcasScopeKind::Method) {
                        if let Some(existing_id) = diff
                            .items
                            .iter()
                            .find(|item| item.java_ref == source.java_ref)
                            .and_then(|item| item.existing_id.clone())
                        {
                            open_api_id.get_or_insert(existing_id);
                        }
                    }
                    continue;
                }
                let folder_id = source
                    .folder_java_ref
                    .as_ref()
                    .and_then(|java_ref| folder_ids.get(java_ref))
                    .cloned();
                if let Some(index) = data.apis.iter().position(|api| {
                    api.collection_id == collection_id
                        && api.java_ref.as_deref() == Some(source.java_ref.as_str())
                }) {
                    merge_pcas_api(&mut data.apis[index], source, folder_id);
                    open_api_id.get_or_insert_with(|| data.apis[index].id.clone());
                } else {
                    let timestamp = now_ms();
                    let sort = next_api_sort(data, &collection_id, folder_id.as_deref());
                    let mut query = source.query.clone();
                    for param in &mut query {
                        param.sync_state =
                            Some(crate::workspace::http_client::SourceFieldState::Synced);
                    }
                    let mut schema = source.schema.clone();
                    mark_schema_fields(
                        &mut schema,
                        crate::workspace::http_client::SourceFieldState::Synced,
                    );
                    let id = uid();
                    let api = ApiItem {
                        id: id.clone(),
                        collection_id: collection_id.clone(),
                        folder_id,
                        name: source.name.clone(),
                        method: source.method.clone(),
                        url: source.url.clone(),
                        headers: source.headers.clone(),
                        query,
                        body: source.body.clone(),
                        auth: None,
                        options: None,
                        description: source.description.clone(),
                        pre_request_script: String::new(),
                        pre_request_operations: Vec::new(),
                        test_script: String::new(),
                        java_ref: Some(source.java_ref.clone()),
                        schema: Some(schema),
                        source: Some(source.source.clone()),
                        sync_state: SyncState::Synced,
                        source_hash: Some(source.hash.clone()),
                        sort,
                        created_at: timestamp,
                        updated_at: timestamp,
                    };
                    data.apis.push(api);
                    open_api_id.get_or_insert(id);
                }
                applied += 1;
            }

            for item in diff
                .items
                .iter()
                .filter(|item| item.kind == PcasChangeKind::Removed)
            {
                if selected
                    .as_ref()
                    .is_some_and(|refs| !refs.contains(item.java_ref.as_str()))
                {
                    continue;
                }
                if let Some(api) = data.apis.iter_mut().find(|api| {
                    api.collection_id == collection_id
                        && api.java_ref.as_deref() == Some(item.java_ref.as_str())
                }) {
                    api.sync_state = SyncState::Orphaned;
                    api.updated_at = now_ms();
                    open_api_id.get_or_insert_with(|| api.id.clone());
                    applied += 1;
                }
            }
            (collection_id, applied, open_api_id)
        })?;

        Ok(PcasApplyResult {
            collection_id,
            applied,
            open_api_id,
            diff,
        })
    }

    /// 插件同步的批量入口：在单个事务内替换快照。
    /// 读-改-写全程持写锁串行化，避免并发增量写被旧快照覆盖而静默丢失。
    pub fn with_data_mut<F, R>(&self, f: F) -> anyhow::Result<R>
    where
        F: FnOnce(&mut WorkspaceData) -> R,
    {
        let mut g = self.inner.write();
        let mut next = g.clone();
        let result = f(&mut next);
        persist_snapshot(&mut self.db.lock(), &next)?;
        *g = next;
        Ok(result)
    }
}

fn seed_default_environments(conn: &mut Connection) -> anyhow::Result<()> {
    if load_meta(conn, DEFAULT_ENVIRONMENTS_SEED_KEY)?.unwrap_or(false) {
        return Ok(());
    }

    let existing: Vec<Environment> = load_payloads(
        conn,
        "SELECT payload FROM workspace_environments ORDER BY rowid",
    )?;
    let existing_names: HashSet<&str> = existing.iter().map(|env| env.name.as_str()).collect();
    let tx = conn.transaction()?;
    for (id, name, base_url) in DEFAULT_ENVIRONMENTS {
        if existing_names.contains(name) {
            continue;
        }
        let environment = Environment {
            id: (*id).to_string(),
            name: (*name).to_string(),
            variables: vec![EnvVar {
                name: "baseUrl".into(),
                value: (*base_url).to_string(),
                ..EnvVar::default()
            }],
            collection_id: None,
        };
        upsert_environment(&tx, &environment)?;
    }
    set_meta(&tx, DEFAULT_ENVIRONMENTS_SEED_KEY, &true)?;
    tx.commit()?;
    Ok(())
}

fn seed_default_global_parameters(conn: &mut Connection) -> anyhow::Result<()> {
    if load_meta(conn, DEFAULT_GLOBAL_PARAMETERS_SEED_KEY)?.unwrap_or(false) {
        return Ok(());
    }

    let mut globals: Vec<EnvVar> = load_meta(conn, "globals")?.unwrap_or_default();
    for (name, value, enabled, secret) in DEFAULT_GLOBAL_PARAMETERS {
        if globals
            .iter()
            .any(|item| item.kind == "header" && item.name.eq_ignore_ascii_case(name))
        {
            continue;
        }
        globals.push(EnvVar {
            name: (*name).to_string(),
            value: (*value).to_string(),
            enabled: *enabled,
            secret: *secret,
            kind: "header".into(),
            ..EnvVar::default()
        });
    }

    let tx = conn.transaction()?;
    set_meta(&tx, "globals", &globals)?;
    set_meta(&tx, DEFAULT_GLOBAL_PARAMETERS_SEED_KEY, &true)?;
    tx.commit()?;
    Ok(())
}

fn seed_default_signature_scripts(conn: &mut Connection) -> anyhow::Result<()> {
    if load_meta(conn, DEFAULT_SIGNATURE_SCRIPT_SEED_KEY)?.unwrap_or(false) {
        return Ok(());
    }

    let projects: Vec<WorkspaceProject> = load_meta(conn, "projects")?.unwrap_or_default();
    let mut scripts: Vec<ScriptLibraryItem> = load_meta(conn, "scripts")?.unwrap_or_default();
    for project in projects {
        if scripts.iter().any(|item| {
            item.project_id.as_deref() == Some(project.id.as_str())
                && item.name == DEFAULT_SIGNATURE_SCRIPT_NAME
        }) {
            continue;
        }
        let sort = scripts
            .iter()
            .filter(|item| item.project_id.as_deref() == Some(project.id.as_str()))
            .count() as i32;
        scripts.push(default_signature_script(project.id, sort));
    }

    let tx = conn.transaction()?;
    set_meta(&tx, "scripts", &scripts)?;
    set_meta(&tx, DEFAULT_SIGNATURE_SCRIPT_SEED_KEY, &true)?;
    tx.commit()?;
    Ok(())
}

fn default_signature_script(project_id: String, sort: i32) -> ScriptLibraryItem {
    let timestamp = now_ms();
    ScriptLibraryItem {
        id: uid(),
        project_id: Some(project_id),
        name: DEFAULT_SIGNATURE_SCRIPT_NAME.into(),
        description: "按请求参数、时间戳和随机数计算 SHA-256 签名".into(),
        kind: "pre".into(),
        code: DEFAULT_SIGNATURE_SCRIPT.into(),
        enabled: true,
        sort,
        created_at: timestamp,
        updated_at: timestamp,
    }
}

fn preview_pcas_data(data: &WorkspaceData, document: &PcasDocument) -> PcasDiffSummary {
    let collection = find_pcas_collection(&data.collections, document)
        .and_then(|index| data.collections.get(index));
    let mut summary = PcasDiffSummary {
        collection_id: collection.map(|collection| collection.id.clone()),
        ..PcasDiffSummary::default()
    };
    let Some(collection) = collection else {
        for source in &document.apis {
            summary.added += 1;
            summary.items.push(PcasDiffItem {
                java_ref: source.java_ref.clone(),
                name: source.name.clone(),
                kind: PcasChangeKind::Added,
                existing_id: None,
            });
        }
        return summary;
    };

    let incoming_refs: HashSet<&str> = document
        .apis
        .iter()
        .map(|api| api.java_ref.as_str())
        .collect();
    for source in &document.apis {
        let existing = data.apis.iter().find(|api| {
            api.collection_id == collection.id
                && api.java_ref.as_deref() == Some(source.java_ref.as_str())
        });
        let kind = match existing {
            None => PcasChangeKind::Added,
            Some(api)
                if api.source_hash.as_deref() != Some(source.hash.as_str())
                    || api.sync_state == SyncState::Orphaned =>
            {
                PcasChangeKind::Changed
            }
            Some(_) => PcasChangeKind::Unchanged,
        };
        match kind {
            PcasChangeKind::Added => summary.added += 1,
            PcasChangeKind::Changed => summary.changed += 1,
            PcasChangeKind::Unchanged => summary.unchanged += 1,
            PcasChangeKind::Removed => summary.removed += 1,
        }
        summary.items.push(PcasDiffItem {
            java_ref: source.java_ref.clone(),
            name: source.name.clone(),
            kind,
            existing_id: existing.map(|api| api.id.clone()),
        });
    }
    for existing in data.apis.iter().filter(|api| {
        api.collection_id == collection.id
            && api.java_ref.as_deref().is_some_and(|java_ref| {
                !incoming_refs.contains(java_ref) && is_in_scope(java_ref, &document.scope)
            })
    }) {
        summary.removed += 1;
        summary.items.push(PcasDiffItem {
            java_ref: existing.java_ref.clone().unwrap_or_default(),
            name: existing.name.clone(),
            kind: PcasChangeKind::Removed,
            existing_id: Some(existing.id.clone()),
        });
    }
    summary
}

fn merge_pcas_api(api: &mut ApiItem, source: &PcasApi, folder_id: Option<String>) {
    api.name = source.name.clone();
    api.method = source.method.clone();
    api.url = source.url.clone();
    api.folder_id = folder_id;
    api.description = source.description.clone();
    api.headers = merge_headers(&api.headers, &source.headers);
    api.query = merge_query_params(&api.query, &source.query);
    api.body = merge_request_body(&api.body, &source.body);
    api.schema = Some(merge_api_schema(api.schema.as_ref(), &source.schema));
    api.source = Some(source.source.clone());
    api.source_hash = Some(source.hash.clone());
    api.sync_state = SyncState::Updated;
    api.updated_at = now_ms();
}

fn merge_query_params(
    existing: &[crate::workspace::http_client::QueryParam],
    incoming: &[crate::workspace::http_client::QueryParam],
) -> Vec<crate::workspace::http_client::QueryParam> {
    use crate::workspace::http_client::SourceFieldState;

    let incoming_names: HashSet<&str> = incoming.iter().map(|item| item.name.as_str()).collect();
    let mut merged = Vec::with_capacity(existing.len().max(incoming.len()));
    for source in incoming {
        let mut item = source.clone();
        if let Some(current) = existing.iter().find(|item| item.name == source.name) {
            item.value = current.value.clone();
            item.enabled = current.enabled;
            item.sync_state = Some(SourceFieldState::Synced);
        } else {
            item.sync_state = Some(SourceFieldState::Added);
        }
        merged.push(item);
    }
    for current in existing
        .iter()
        .filter(|item| !incoming_names.contains(item.name.as_str()))
    {
        let mut item = current.clone();
        item.sync_state = Some(SourceFieldState::Removed);
        merged.push(item);
    }
    merged
}

fn merge_headers(
    existing: &[crate::store::HeaderPair],
    incoming: &[crate::store::HeaderPair],
) -> Vec<crate::store::HeaderPair> {
    let incoming_names: HashSet<&str> = incoming.iter().map(|item| item.name.as_str()).collect();
    let mut merged = Vec::with_capacity(existing.len().max(incoming.len()));
    for source in incoming {
        let mut item = source.clone();
        if let Some(current) = existing
            .iter()
            .find(|item| item.name.eq_ignore_ascii_case(&source.name))
        {
            item.value = current.value.clone();
        }
        merged.push(item);
    }
    merged.extend(
        existing
            .iter()
            .filter(|item| {
                !incoming_names
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(item.name.as_str()))
            })
            .cloned(),
    );
    merged
}

fn merge_request_body(
    existing: &crate::workspace::http_client::RequestBody,
    incoming: &crate::workspace::http_client::RequestBody,
) -> crate::workspace::http_client::RequestBody {
    use crate::workspace::http_client::RequestBody;

    match (existing, incoming) {
        (
            RequestBody::Raw { text: current, .. },
            RequestBody::Raw {
                content_type,
                text: source,
            },
        ) if content_type.to_ascii_lowercase().contains("json") => {
            let merged = serde_json::from_str::<serde_json::Value>(source)
                .ok()
                .zip(serde_json::from_str::<serde_json::Value>(current).ok())
                .map(|(source, current)| merge_json_example(source, &current))
                .and_then(|value| serde_json::to_string_pretty(&value).ok())
                .unwrap_or_else(|| source.clone());
            RequestBody::Raw {
                content_type: content_type.clone(),
                text: merged,
            }
        }
        (
            RequestBody::UrlEncoded { fields: current },
            RequestBody::UrlEncoded { fields: source },
        ) => {
            let mut fields = source.clone();
            for field in &mut fields {
                if let Some(saved) = current.iter().find(|saved| saved.name == field.name) {
                    field.value = saved.value.clone();
                    field.enabled = saved.enabled;
                }
            }
            RequestBody::UrlEncoded { fields }
        }
        (RequestBody::Multipart { fields: current }, RequestBody::Multipart { fields: source }) => {
            let mut fields = source.clone();
            for field in &mut fields {
                if let Some(saved) = current.iter().find(|saved| saved.name == field.name) {
                    field.value = saved.value.clone();
                    field.path = saved.path.clone();
                    field.enabled = saved.enabled;
                }
            }
            RequestBody::Multipart { fields }
        }
        _ => incoming.clone(),
    }
}

fn merge_json_example(source: serde_json::Value, current: &serde_json::Value) -> serde_json::Value {
    match (source, current) {
        (serde_json::Value::Object(mut source), serde_json::Value::Object(current)) => {
            for (name, value) in source.iter_mut() {
                if let Some(saved) = current.get(name) {
                    *value = merge_json_example(value.take(), saved);
                }
            }
            for (name, value) in current {
                source.entry(name.clone()).or_insert_with(|| value.clone());
            }
            serde_json::Value::Object(source)
        }
        (serde_json::Value::Array(source), serde_json::Value::Array(current)) => {
            let Some(template) = source.first() else {
                return serde_json::Value::Array(current.clone());
            };
            if current.is_empty() {
                serde_json::Value::Array(source)
            } else {
                serde_json::Value::Array(
                    current
                        .iter()
                        .map(|value| merge_json_example(template.clone(), value))
                        .collect(),
                )
            }
        }
        (source, current) if std::mem::discriminant(&source) == std::mem::discriminant(current) => {
            current.clone()
        }
        (source, _) => source,
    }
}

fn merge_api_schema(existing: Option<&ApiSchema>, incoming: &ApiSchema) -> ApiSchema {
    let Some(existing) = existing else {
        let mut schema = incoming.clone();
        mark_schema_fields(
            &mut schema,
            crate::workspace::http_client::SourceFieldState::Added,
        );
        return schema;
    };
    ApiSchema {
        request_fields: merge_field_docs(&existing.request_fields, &incoming.request_fields),
        response_fields: merge_field_docs(&existing.response_fields, &incoming.response_fields),
        request_example: incoming.request_example.clone(),
        response_example: incoming.response_example.clone(),
        examples: existing.examples.clone(),
    }
}

fn merge_field_docs(existing: &[FieldDoc], incoming: &[FieldDoc]) -> Vec<FieldDoc> {
    use crate::workspace::http_client::SourceFieldState;

    let incoming_paths: HashSet<&str> = incoming.iter().map(|field| field.path.as_str()).collect();
    let mut merged = Vec::with_capacity(existing.len().max(incoming.len()));
    for source in incoming {
        let mut field = source.clone();
        field.sync_state = Some(if existing.iter().any(|saved| saved.path == source.path) {
            SourceFieldState::Synced
        } else {
            SourceFieldState::Added
        });
        merged.push(field);
    }
    for saved in existing
        .iter()
        .filter(|field| !incoming_paths.contains(field.path.as_str()))
    {
        let mut field = saved.clone();
        field.sync_state = Some(SourceFieldState::Removed);
        merged.push(field);
    }
    merged
}

fn mark_schema_fields(
    schema: &mut ApiSchema,
    state: crate::workspace::http_client::SourceFieldState,
) {
    for field in schema
        .request_fields
        .iter_mut()
        .chain(schema.response_fields.iter_mut())
    {
        field.sync_state = Some(state);
    }
}

fn same_project_root(existing: Option<&str>, incoming: &str) -> bool {
    existing.is_some_and(|existing| {
        normalize_project_root(existing) == normalize_project_root(incoming)
    })
}

fn collection_matches_document(collection: &Collection, document: &PcasDocument) -> bool {
    same_project_root(collection.project_root.as_deref(), &document.project.root)
        && collection.java_ref.as_deref() == document.collection.java_ref.as_deref()
}

fn find_pcas_collection(collections: &[Collection], document: &PcasDocument) -> Option<usize> {
    let same_source = |collection: &Collection| collection_matches_document(collection, document);
    document
        .project_id
        .as_deref()
        .and_then(|project_id| {
            collections.iter().position(|collection| {
                same_source(collection) && collection.project_id.as_deref() == Some(project_id)
            })
        })
        .or_else(|| collections.iter().position(same_source))
}

fn validate_pcas_project(data: &WorkspaceData, document: &PcasDocument) -> anyhow::Result<()> {
    if let Some(project_id) = document.project_id.as_deref() {
        if !data.projects.iter().any(|project| project.id == project_id) {
            anyhow::bail!("目标项目不存在");
        }
    }
    Ok(())
}

fn normalize_project_root(value: &str) -> String {
    let normalized = value.trim().replace('\\', "/");
    let normalized = normalized.trim_end_matches('/');
    if normalized.as_bytes().get(1) == Some(&b':') {
        normalized.to_ascii_lowercase()
    } else {
        normalized.to_string()
    }
}

fn database_is_empty(conn: &Connection) -> anyhow::Result<bool> {
    let count: i64 = conn.query_row(
        "SELECT (SELECT COUNT(*) FROM workspace_collections)
              + (SELECT COUNT(*) FROM workspace_folders)
              + (SELECT COUNT(*) FROM workspace_apis)
              + (SELECT COUNT(*) FROM workspace_environments)",
        [],
        |row| row.get(0),
    )?;
    Ok(count == 0)
}

fn validate_cookie(cookie: &StoredCookie) -> anyhow::Result<()> {
    if cookie.name.trim().is_empty() {
        anyhow::bail!("Cookie 名称不能为空");
    }
    if cookie.name.contains([';', '=', '\n', '\r']) {
        anyhow::bail!("Cookie 名称包含非法字符");
    }
    if cookie.value.contains([';', '\n', '\r']) {
        anyhow::bail!("Cookie 值包含非法字符");
    }
    if cookie.domain.trim().is_empty()
        || cookie.domain.contains("//")
        || cookie.domain.contains(['/', '\n', '\r'])
    {
        anyhow::bail!("Cookie Domain 无效");
    }
    if !cookie.path.starts_with('/') {
        anyhow::bail!("Cookie Path 必须以 / 开头");
    }
    Ok(())
}

fn default_cookie_path(request_path: &str) -> String {
    if !request_path.starts_with('/') || request_path == "/" {
        return "/".to_string();
    }
    request_path
        .rsplit_once('/')
        .map(|(parent, _)| if parent.is_empty() { "/" } else { parent })
        .unwrap_or("/")
        .to_string()
}

/// 判断 cookie domain 是否过宽（纯公共后缀或单段域）。
/// 不引入完整 Public Suffix List，覆盖最常见的危险情形。
///
/// @author duanwei
fn is_overly_broad_domain(domain: &str) -> bool {
    // localhost / 内网 IP 不算过宽
    if domain == "localhost" || domain.parse::<std::net::IpAddr>().is_ok() {
        return false;
    }
    // 单段域（如 com、cn、internal）过宽
    if !domain.contains('.') {
        return true;
    }
    // 常见公共后缀
    const PUBLIC_SUFFIXES: &[&str] = &[
        "com", "net", "org", "cn", "io", "dev", "app", "top", "xyz", "vip", "club", "shop",
        "com.cn", "net.cn", "org.cn", "gov.cn", "edu.cn", "co.jp", "co.uk", "com.hk", "com.tw",
    ];
    PUBLIC_SUFFIXES.contains(&domain)
}

/// 判断 cookie 是否已过期/应删除：Max-Age<=0 或过期的 Expires 日期。
///
/// @author duanwei
fn cookie_is_expired(expires: Option<&str>) -> bool {
    let Some(expires) = expires else {
        return false;
    };
    let value = expires.trim();
    // Max-Age <= 0 表示立即过期删除（大小写不敏感）
    if let Some(max_age) = value
        .to_ascii_lowercase()
        .strip_prefix("max-age=")
        .map(str::to_owned)
    {
        if let Ok(seconds) = max_age.trim().parse::<i64>() {
            return seconds <= 0;
        }
    }
    // Expires 是过去的日期也表示删除
    if let Ok(datetime) =
        time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc2822)
    {
        return datetime <= time::OffsetDateTime::now_utc();
    }
    false
}

fn resolve_target_collection(
    data: &WorkspaceData,
    collection_id: &str,
    folder_id: Option<&str>,
) -> anyhow::Result<String> {
    if let Some(folder_id) = folder_id {
        return data
            .folders
            .iter()
            .find(|folder| folder.id == folder_id)
            .map(|folder| folder.collection_id.clone())
            .context("目标文件夹不存在");
    }
    if data
        .collections
        .iter()
        .any(|collection| collection.id == collection_id)
    {
        Ok(collection_id.to_string())
    } else {
        anyhow::bail!("目标集合不存在")
    }
}

fn has_script_reference(operations: &[PreRequestOperation], script_id: &str) -> bool {
    operations.iter().any(|operation| {
        operation.kind == "script_ref" && operation.script_id.as_deref() == Some(script_id)
    })
}

fn validate_pre_request_operations(
    data: &WorkspaceData,
    operations: &[PreRequestOperation],
    project_id: Option<&str>,
) -> anyhow::Result<()> {
    let mut ids = HashSet::new();
    for operation in operations {
        if operation.id.trim().is_empty() || !ids.insert(operation.id.as_str()) {
            anyhow::bail!("前置操作 ID 不能为空或重复");
        }
        match operation.kind.as_str() {
            "script_ref" => {
                let script_id = operation.script_id.as_deref().context("脚本引用不能为空")?;
                let script = data
                    .scripts
                    .iter()
                    .find(|script| script.id == script_id)
                    .context("引用的脚本不存在")?;
                let project_id = project_id.context("当前集合尚未归入项目，不能引用项目脚本")?;
                if script.project_id.as_deref() != Some(project_id) {
                    anyhow::bail!("不能引用其他项目的脚本");
                }
            }
            "set_variable" if operation.enabled && operation.name.trim().is_empty() => {
                anyhow::bail!("设置变量操作缺少变量名");
            }
            "assertion" if operation.enabled && operation.value.trim().is_empty() => {
                anyhow::bail!("断言模板缺少校验内容");
            }
            "sub_request" if operation.enabled && operation.url.trim().is_empty() => {
                anyhow::bail!("发送子请求操作缺少 URL");
            }
            "set_variable" | "assertion" | "sub_request" => {}
            _ => anyhow::bail!("不支持的前置操作类型：{}", operation.kind),
        }
    }
    Ok(())
}

fn append_pre_request_scope(
    data: &WorkspaceData,
    legacy_script: &str,
    operations: &[PreRequestOperation],
    output: &mut Vec<String>,
) -> anyhow::Result<()> {
    if !legacy_script.trim().is_empty() {
        output.push(legacy_script.to_string());
    }
    for operation in operations.iter().filter(|operation| operation.enabled) {
        if let Some(script) = compile_pre_request_operation(data, operation)? {
            output.push(script);
        }
    }
    Ok(())
}

fn compile_pre_request_operation(
    data: &WorkspaceData,
    operation: &PreRequestOperation,
) -> anyhow::Result<Option<String>> {
    let quote = |value: &str| serde_json::to_string(value).map_err(anyhow::Error::from);
    match operation.kind.as_str() {
        "script_ref" => {
            let script_id = operation.script_id.as_deref().context("脚本引用不能为空")?;
            let script = data
                .scripts
                .iter()
                .find(|script| script.id == script_id)
                .with_context(|| format!("引用的脚本不存在：{script_id}"))?;
            if !script.enabled || script.code.trim().is_empty() {
                return Ok(None);
            }
            Ok(Some(script.code.clone()))
        }
        "set_variable" => {
            if operation.name.trim().is_empty() {
                anyhow::bail!("设置变量操作缺少变量名");
            }
            Ok(Some(format!(
                "pm.variables.set({}, {});",
                quote(operation.name.trim())?,
                quote(&operation.value)?,
            )))
        }
        "assertion" => {
            let parameter = quote(&operation.value)?;
            let script = match operation.name.as_str() {
                "url_contains" => format!(
                    "if (!String(pm.request.url).includes({parameter})) throw new Error(\"前置断言失败：请求 URL 不包含指定内容\");"
                ),
                _ => format!(
                    "if (pm.variables.get({parameter}) == null) throw new Error(\"前置断言失败：变量未设置\");"
                ),
            };
            Ok(Some(script))
        }
        "sub_request" => {
            if operation.url.trim().is_empty() {
                anyhow::bail!("发送子请求操作缺少 URL");
            }
            let method = if operation.method.trim().is_empty() {
                "GET"
            } else {
                operation.method.trim()
            };
            Ok(Some(format!(
                "pm.sendRequest({{ url: {}, method: {} }}, (error, response) => {{ if (error) throw error; console.log(\"sub request\", response.code); }});",
                quote(operation.url.trim())?,
                quote(&method.to_uppercase())?,
            )))
        }
        _ => anyhow::bail!("不支持的前置操作类型：{}", operation.kind),
    }
}

fn descendant_folder_ids(folders: &[FolderItem], root_id: &str) -> HashSet<String> {
    let mut descendants = HashSet::new();
    let mut pending = vec![root_id.to_string()];
    while let Some(parent_id) = pending.pop() {
        for folder in folders
            .iter()
            .filter(|folder| folder.parent_id.as_deref() == Some(parent_id.as_str()))
        {
            if descendants.insert(folder.id.clone()) {
                pending.push(folder.id.clone());
            }
        }
    }
    descendants
}

fn next_collection_sort(data: &WorkspaceData, project_id: Option<&str>) -> i32 {
    data.collections
        .iter()
        .filter(|collection| collection.project_id.as_deref() == project_id)
        .map(|collection| collection.sort)
        .max()
        .unwrap_or(0)
        + 1
}

/// 给旧数据补齐集合排序值：按当前数组顺序，在每个分组内从 1 递增。
fn normalize_collection_sorts(collections: &mut [Collection]) {
    let mut cursor: HashMap<Option<String>, i32> = HashMap::new();
    for collection in collections.iter_mut() {
        let next = cursor.get(&collection.project_id).copied().unwrap_or(0) + 1;
        collection.sort = next;
        cursor.insert(collection.project_id.clone(), next);
    }
}

fn next_api_sort(data: &WorkspaceData, collection_id: &str, folder_id: Option<&str>) -> i32 {
    data.apis
        .iter()
        .filter(|api| api.collection_id == collection_id && api.folder_id.as_deref() == folder_id)
        .map(|api| api.sort)
        .max()
        .unwrap_or(0)
        + 1
}

fn next_folder_sort(data: &WorkspaceData, collection_id: &str, parent_id: Option<&str>) -> i32 {
    data.folders
        .iter()
        .filter(|folder| {
            folder.collection_id == collection_id && folder.parent_id.as_deref() == parent_id
        })
        .map(|folder| folder.sort)
        .max()
        .unwrap_or(0)
        + 1
}

fn duplicate_api_item(
    source: &ApiItem,
    collection_id: String,
    folder_id: Option<String>,
    rename: bool,
) -> ApiItem {
    let timestamp = now_ms();
    let mut copy = source.clone();
    copy.id = uid();
    copy.collection_id = collection_id;
    copy.folder_id = folder_id;
    if rename {
        copy.name = copy_name(&source.name);
    }
    copy.java_ref = None;
    copy.source = None;
    copy.source_hash = None;
    copy.sync_state = SyncState::Manual;
    copy.created_at = timestamp;
    copy.updated_at = timestamp;
    copy
}

fn copy_name(name: &str) -> String {
    format!("{name} 副本")
}

fn load_snapshot(conn: &Connection) -> anyhow::Result<WorkspaceData> {
    let mut collections: Vec<Collection> = load_payloads(
        conn,
        "SELECT payload FROM workspace_collections ORDER BY rowid",
    )?;
    // 旧数据里没有 sort 字段，统一按现有顺序补齐排序值，保证稳定顺序。
    normalize_collection_sorts(&mut collections);
    Ok(WorkspaceData {
        projects: load_meta(conn, "projects")?.unwrap_or_default(),
        collections,
        folders: load_payloads(
            conn,
            "SELECT payload FROM workspace_folders ORDER BY collection_id, parent_id, sort, rowid",
        )?,
        apis: load_payloads(
            conn,
            "SELECT payload FROM workspace_apis ORDER BY collection_id, folder_id, sort, rowid",
        )?,
        environments: load_payloads(
            conn,
            "SELECT payload FROM workspace_environments ORDER BY rowid",
        )?,
        active_env_id: load_meta(conn, "active_env_id")?.unwrap_or(None),
        globals: load_meta(conn, "globals")?.unwrap_or_default(),
        scripts: load_meta(conn, "scripts")?.unwrap_or_default(),
    })
}

fn load_payloads<T>(conn: &Connection, sql: &str) -> anyhow::Result<Vec<T>>
where
    T: serde::de::DeserializeOwned,
{
    let mut statement = conn.prepare(sql)?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    let mut values = Vec::new();
    for row in rows {
        let payload = row?;
        values.push(serde_json::from_str(&payload)?);
    }
    Ok(values)
}

fn load_meta<T>(conn: &Connection, key: &str) -> anyhow::Result<Option<T>>
where
    T: serde::de::DeserializeOwned,
{
    let payload = conn
        .query_row(
            "SELECT value FROM workspace_meta WHERE key = ?1",
            [key],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    payload
        .map(|value| serde_json::from_str(&value).map_err(Into::into))
        .transpose()
}

fn persist_snapshot(conn: &mut Connection, data: &WorkspaceData) -> anyhow::Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM workspace_apis", [])?;
    tx.execute("DELETE FROM workspace_folders", [])?;
    tx.execute("DELETE FROM workspace_environments", [])?;
    tx.execute("DELETE FROM workspace_collections", [])?;
    for collection in &data.collections {
        upsert_collection(&tx, collection)?;
    }
    for folder in &data.folders {
        upsert_folder(&tx, folder)?;
    }
    for api in &data.apis {
        upsert_api(&tx, api)?;
    }
    for env in &data.environments {
        upsert_environment(&tx, env)?;
    }
    set_meta(&tx, "active_env_id", &data.active_env_id)?;
    set_meta(&tx, "globals", &data.globals)?;
    set_meta(&tx, "projects", &data.projects)?;
    set_meta(&tx, "scripts", &data.scripts)?;
    tx.commit()?;
    Ok(())
}

fn upsert_collection(conn: &Connection, collection: &Collection) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO workspace_collections (id, payload) VALUES (?1, ?2)
         ON CONFLICT(id) DO UPDATE SET payload = excluded.payload",
        params![collection.id, serde_json::to_string(collection)?],
    )?;
    Ok(())
}

fn upsert_folder(conn: &Connection, folder: &FolderItem) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO workspace_folders (id, collection_id, parent_id, java_ref, sort, payload)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET collection_id = excluded.collection_id,
             parent_id = excluded.parent_id, java_ref = excluded.java_ref,
             sort = excluded.sort, payload = excluded.payload",
        params![
            folder.id,
            folder.collection_id,
            folder.parent_id,
            folder.java_ref,
            folder.sort,
            serde_json::to_string(folder)?
        ],
    )?;
    Ok(())
}

fn upsert_api(conn: &Connection, api: &ApiItem) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO workspace_apis (id, collection_id, folder_id, java_ref, sort, payload)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET collection_id = excluded.collection_id,
             folder_id = excluded.folder_id, java_ref = excluded.java_ref,
             sort = excluded.sort, payload = excluded.payload",
        params![
            api.id,
            api.collection_id,
            api.folder_id,
            api.java_ref,
            api.sort,
            serde_json::to_string(api)?
        ],
    )?;
    Ok(())
}

fn upsert_environment(conn: &Connection, env: &Environment) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO workspace_environments (id, collection_id, payload) VALUES (?1, ?2, ?3)
         ON CONFLICT(id) DO UPDATE SET collection_id = excluded.collection_id,
             payload = excluded.payload",
        params![env.id, env.collection_id, serde_json::to_string(env)?],
    )?;
    Ok(())
}

fn set_meta<T>(conn: &Connection, key: &str, value: &T) -> anyhow::Result<()>
where
    T: serde::Serialize,
{
    conn.execute(
        "INSERT INTO workspace_meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, serde_json::to_string(value)?],
    )?;
    Ok(())
}

fn backup_legacy_json(path: &Path) -> anyhow::Result<PathBuf> {
    let base = path.with_extension("json.bak");
    let mut backup = base.clone();
    let mut suffix = 1;
    while backup.exists() {
        backup = PathBuf::from(format!("{}.{}", base.display(), suffix));
        suffix += 1;
    }
    std::fs::rename(path, &backup).with_context(|| {
        format!(
            "SQLite 已写入，但无法备份旧工作台文件到 {}",
            backup.display()
        )
    })?;
    Ok(backup)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_store() -> (WorkspaceStore, PathBuf) {
        let directory = std::env::temp_dir().join(format!("pulsecap-store-test-{}", uid()));
        let store = WorkspaceStore::load_or_default(directory.join("workspace.json"))
            .expect("create test store");
        (store, directory)
    }

    fn assert_failed_write_preserves_snapshot(
        break_schema: &str,
        seed: impl FnOnce(&WorkspaceStore),
        write: impl FnOnce(&WorkspaceStore) -> anyhow::Result<()>,
    ) {
        let (store, directory) = test_store();
        seed(&store);
        let before = serde_json::to_value(store.snapshot()).expect("serialize snapshot");
        store
            .db
            .lock()
            .execute_batch(break_schema)
            .expect("break database writes");

        assert!(write(&store).is_err());
        assert!(serde_json::to_value(store.snapshot()).expect("serialize snapshot") == before);
        drop(store);
        let _ = std::fs::remove_dir_all(directory);
    }

    fn assert_failed_meta_write_preserves_snapshot(
        seed: impl FnOnce(&WorkspaceStore),
        write: impl FnOnce(&WorkspaceStore) -> anyhow::Result<()>,
    ) {
        assert_failed_write_preserves_snapshot("DROP TABLE workspace_meta", seed, write);
    }

    #[test]
    fn failed_project_write_does_not_change_memory() {
        assert_failed_meta_write_preserves_snapshot(
            |_| {},
            |store| store.create_project("unpersisted".into()).map(|_| ()),
        );
    }

    #[test]
    fn failed_metadata_writes_preserve_existing_state() {
        assert_failed_meta_write_preserves_snapshot(
            |store| {
                store
                    .create_project("original".into())
                    .expect("seed project");
            },
            |store| {
                let id = store.snapshot().projects[0].id.clone();
                store.rename_project(&id, "changed".into())
            },
        );
        assert_failed_meta_write_preserves_snapshot(
            |store| {
                store
                    .create_project("original".into())
                    .expect("seed project");
            },
            |store| {
                let id = store.snapshot().projects[0].id.clone();
                store.delete_project(&id)
            },
        );
        assert_failed_meta_write_preserves_snapshot(
            |store| {
                store
                    .create_project("original".into())
                    .expect("seed project");
            },
            |store| {
                let mut script = store.snapshot().scripts[0].clone();
                script.name = "changed".into();
                store.save_script(script).map(|_| ())
            },
        );
        assert_failed_meta_write_preserves_snapshot(
            |store| {
                store
                    .create_project("original".into())
                    .expect("seed project");
            },
            |store| {
                let id = store.snapshot().projects[0].id.clone();
                store.set_pre_request_script("project", &id, "changed".into())
            },
        );
    }

    #[test]
    fn failed_reorders_preserve_existing_state() {
        assert_failed_write_preserves_snapshot(
            "DROP TABLE workspace_collections",
            |store| {
                store.create_collection("A".into(), None).expect("seed A");
                store.create_collection("B".into(), None).expect("seed B");
            },
            |store| {
                let id = store.snapshot().collections[0].id.clone();
                store.move_collection(&id, 1)
            },
        );
        assert_failed_write_preserves_snapshot(
            "DROP TABLE workspace_apis",
            |store| {
                let collection = store
                    .create_collection("demo".into(), None)
                    .expect("seed collection");
                store
                    .create_api(collection.id.clone(), None, "A".into(), None, None)
                    .expect("seed A");
                store
                    .create_api(collection.id, None, "B".into(), None, None)
                    .expect("seed B");
            },
            |store| {
                let snapshot = store.snapshot();
                store.move_api(
                    &snapshot.apis[0].id,
                    snapshot.apis[0].collection_id.clone(),
                    None,
                    1,
                )
            },
        );
        assert_failed_write_preserves_snapshot(
            "DROP TABLE workspace_folders",
            |store| {
                let collection = store
                    .create_collection("demo".into(), None)
                    .expect("seed collection");
                store
                    .create_folder(collection.id.clone(), None, "A".into())
                    .expect("seed A");
                store
                    .create_folder(collection.id, None, "B".into())
                    .expect("seed B");
            },
            |store| {
                let snapshot = store.snapshot();
                store.move_folder(
                    &snapshot.folders[0].id,
                    snapshot.folders[0].collection_id.clone(),
                    None,
                    1,
                )
            },
        );
    }

    #[test]
    fn json_merge_uses_source_when_value_type_changes() {
        let source = serde_json::json!({
            "same": "source",
            "changed": { "fromSource": true }
        });
        let current = serde_json::json!({
            "same": "current",
            "changed": ["old"]
        });

        assert_eq!(
            merge_json_example(source, &current),
            serde_json::json!({
                "same": "current",
                "changed": { "fromSource": true }
            })
        );
    }

    #[test]
    fn delete_folder_tolerates_existing_cycle() {
        let (store, directory) = test_store();
        let collection = Collection::new("demo".into());
        let collection_id = collection.id.clone();
        let folder = |id: &str, parent_id: &str| FolderItem {
            id: id.into(),
            collection_id: collection_id.clone(),
            parent_id: Some(parent_id.into()),
            name: id.into(),
            source_path: None,
            java_ref: None,
            description: String::new(),
            sort: 0,
        };
        store
            .replace_snapshot(WorkspaceData {
                collections: vec![collection],
                folders: vec![folder("a", "b"), folder("b", "a")],
                ..WorkspaceData::default()
            })
            .expect("seed cyclic folders");

        store.delete_folder("a").expect("delete cyclic folders");

        assert!(store.snapshot().folders.is_empty());
        drop(store);
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn unchanged_method_scope_returns_existing_api_without_counting_apply() {
        let (store, directory) = test_store();
        let java_ref = "demo.Test#hello()";
        let document: PcasDocument = serde_json::from_value(serde_json::json!({
            "pcas_version": "1.0",
            "project": { "name": "demo", "root": "/demo" },
            "collection": { "name": "demo", "java_ref": "demo.Test" },
            "scope": { "kind": "method", "complete": true, "java_refs": [java_ref] },
            "folders": [],
            "apis": [{
                "java_ref": java_ref,
                "hash": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
                "name": "hello",
                "method": "GET",
                "url": "/hello",
                "source": { "file": "Test.java" }
            }]
        }))
        .expect("valid PCAS document");
        let first = store
            .apply_pcas_import(&document, None)
            .expect("first apply");
        let existing_id = first.open_api_id.expect("new api id");

        let second = store
            .apply_pcas_import(&document, None)
            .expect("second apply");

        assert_eq!(second.applied, 0);
        assert_eq!(second.open_api_id.as_deref(), Some(existing_id.as_str()));
        drop(store);
        let _ = std::fs::remove_dir_all(directory);
    }
}
