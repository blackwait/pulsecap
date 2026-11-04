//! Postman/OpenAPI/cURL/HAR/Insomnia 与工作台模型之间的转换。

use crate::store::HeaderPair;
use crate::workspace::auth::{HawkAlgorithm, OAuth1SignatureMethod};
use crate::workspace::http_client::{
    AuthSpec, FormField, MultipartField, OAuth2ClientAuth, OAuth2GrantType, QueryParam,
    RequestBody, RequestOptions,
};
use crate::workspace::model::{
    uid, ApiExample, ApiItem, ApiSchema, Collection, EnumValue, EnvVar, Environment, FieldDoc,
    FolderItem, WorkspaceData,
};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const MAX_IMPORT_BYTES: usize = 20 * 1024 * 1024;
const MAX_IMPORT_ITEMS: usize = 10_000;
const MAX_IMPORT_DEPTH: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportFormat {
    Auto,
    PostmanCollection,
    PostmanEnvironment,
    OpenApi,
    Curl,
    Har,
    Insomnia,
}

impl ImportFormat {
    pub fn parse(value: &str) -> anyhow::Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" | "" => Ok(Self::Auto),
            "postman_collection" | "postman" => Ok(Self::PostmanCollection),
            "postman_environment" | "environment" => Ok(Self::PostmanEnvironment),
            "openapi" | "swagger" => Ok(Self::OpenApi),
            "curl" => Ok(Self::Curl),
            "har" => Ok(Self::Har),
            "insomnia" => Ok(Self::Insomnia),
            _ => anyhow::bail!("不支持的导入格式: {value}"),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportResult {
    pub format: String,
    pub collections: usize,
    pub folders: usize,
    pub requests: usize,
    pub environments: usize,
    pub first_collection_id: Option<String>,
    pub first_api_id: Option<String>,
}

#[derive(Default)]
struct ImportBundle {
    format: &'static str,
    collections: Vec<Collection>,
    folders: Vec<FolderItem>,
    apis: Vec<ApiItem>,
    environments: Vec<Environment>,
}

pub fn import_into(
    data: &mut WorkspaceData,
    format: ImportFormat,
    file_name: &str,
    content: &str,
) -> anyhow::Result<ImportResult> {
    if content.len() > MAX_IMPORT_BYTES {
        anyhow::bail!("导入文件超过 20 MiB 限制");
    }
    let format = if format == ImportFormat::Auto {
        detect_format(file_name, content)?
    } else {
        format
    };
    let bundle = match format {
        ImportFormat::PostmanCollection => parse_postman_collection(content)?,
        ImportFormat::PostmanEnvironment => parse_postman_environment(content)?,
        ImportFormat::OpenApi => parse_openapi(content)?,
        ImportFormat::Curl => parse_curl(content, file_stem(file_name))?,
        ImportFormat::Har => parse_har(content, file_stem(file_name))?,
        ImportFormat::Insomnia => parse_insomnia(content, file_stem(file_name))?,
        ImportFormat::Auto => unreachable!(),
    };
    if bundle.apis.len() + bundle.folders.len() > MAX_IMPORT_ITEMS {
        anyhow::bail!("导入对象超过 {MAX_IMPORT_ITEMS} 条限制");
    }
    let result = ImportResult {
        format: bundle.format.into(),
        collections: bundle.collections.len(),
        folders: bundle.folders.len(),
        requests: bundle.apis.len(),
        environments: bundle.environments.len(),
        first_collection_id: bundle.collections.first().map(|item| item.id.clone()),
        first_api_id: bundle.apis.first().map(|item| item.id.clone()),
    };
    data.collections.extend(bundle.collections);
    data.folders.extend(bundle.folders);
    data.apis.extend(bundle.apis);
    data.environments.extend(bundle.environments);
    Ok(result)
}

pub fn import_curl_into(
    data: &mut WorkspaceData,
    content: &str,
    collection_id: Option<String>,
) -> anyhow::Result<ImportResult> {
    let target_collection_id = collection_id
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());

    let Some(target_collection_id) = target_collection_id else {
        return import_into(data, ImportFormat::Curl, "cURL Import", content);
    };

    anyhow::ensure!(
        data.collections
            .iter()
            .any(|collection| collection.id == target_collection_id),
        "目标集合不存在"
    );

    let mut bundle = parse_curl(content, "cURL Import")?;
    if bundle.apis.len() + bundle.folders.len() > MAX_IMPORT_ITEMS {
        anyhow::bail!("导入对象超过 {MAX_IMPORT_ITEMS} 条限制");
    }

    let next_sort = data
        .apis
        .iter()
        .filter(|api| api.collection_id == target_collection_id && api.folder_id.is_none())
        .map(|api| api.sort)
        .max()
        .unwrap_or(0);

    for (index, api) in bundle.apis.iter_mut().enumerate() {
        api.collection_id = target_collection_id.clone();
        api.folder_id = None;
        api.sort = next_sort + index as i32 + 1;
    }

    let result = ImportResult {
        format: bundle.format.into(),
        collections: 0,
        folders: 0,
        requests: bundle.apis.len(),
        environments: 0,
        first_collection_id: Some(target_collection_id),
        first_api_id: bundle.apis.first().map(|item| item.id.clone()),
    };

    data.apis.extend(bundle.apis);
    Ok(result)
}

fn detect_format(file_name: &str, content: &str) -> anyhow::Result<ImportFormat> {
    let trimmed = content.trim_start();
    if trimmed == "curl"
        || trimmed == "curl.exe"
        || trimmed.starts_with("curl ")
        || trimmed.starts_with("curl\n")
        || trimmed.starts_with("curl.exe ")
        || trimmed.starts_with("curl.exe\n")
        || trimmed.starts_with("$ curl ")
        || trimmed.starts_with("$ curl\n")
        || trimmed.starts_with("$ curl.exe ")
        || trimmed.starts_with("$ curl.exe\n")
    {
        return Ok(ImportFormat::Curl);
    }
    let value = parse_json_or_yaml(content)?;
    if value
        .get("log")
        .and_then(|item| item.get("entries"))
        .is_some()
    {
        return Ok(ImportFormat::Har);
    }
    if value.get("openapi").is_some() || value.get("swagger").is_some() {
        return Ok(ImportFormat::OpenApi);
    }
    if value.get("_type").and_then(Value::as_str) == Some("export")
        || value.get("resources").is_some()
    {
        return Ok(ImportFormat::Insomnia);
    }
    let schema = value
        .pointer("/info/schema")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if schema.contains("collection") || value.get("item").is_some() {
        return Ok(ImportFormat::PostmanCollection);
    }
    if value.get("values").is_some() || file_name.to_ascii_lowercase().contains("environment") {
        return Ok(ImportFormat::PostmanEnvironment);
    }
    anyhow::bail!("无法识别导入格式，请手动选择格式")
}

fn parse_postman_collection(content: &str) -> anyhow::Result<ImportBundle> {
    let value: Value = serde_json::from_str(content)?;
    let name = string_at(&value, "/info/name").unwrap_or("Postman Collection");
    let mut collection = Collection::new(name.to_string());
    collection.description = description(value.pointer("/info/description"));
    collection.auth = postman_auth(value.get("auth"));
    for variable in array(value.get("variable")) {
        if let (Some(key), Some(value)) = (
            str_field(variable, "key"),
            scalar_string(variable.get("value")),
        ) {
            collection.variables.insert(key.into(), value);
        }
    }
    let collection_id = collection.id.clone();
    let mut bundle = ImportBundle {
        format: "postman_collection",
        collections: vec![collection],
        ..ImportBundle::default()
    };
    parse_postman_items(
        array(value.get("item")),
        &collection_id,
        None,
        0,
        None,
        &mut bundle,
    )?;
    Ok(bundle)
}

fn parse_postman_items(
    items: &[Value],
    collection_id: &str,
    parent_id: Option<String>,
    depth: usize,
    inherited_auth: Option<AuthSpec>,
    bundle: &mut ImportBundle,
) -> anyhow::Result<()> {
    if depth > MAX_IMPORT_DEPTH {
        anyhow::bail!("Postman 集合嵌套超过 {MAX_IMPORT_DEPTH} 层限制");
    }
    for (sort, item) in items.iter().enumerate() {
        if let Some(request) = item.get("request") {
            let mut api = ApiItem::new_manual(
                collection_id.into(),
                parent_id.clone(),
                str_field(item, "name").unwrap_or("未命名请求").into(),
            );
            api.sort = sort as i32 + 1;
            api.method = str_field(request, "method")
                .unwrap_or("GET")
                .to_ascii_uppercase();
            let (raw_url, missing_url) = postman_url(request.get("url"));
            if missing_url {
                api.name = format!("{}（缺 URL）", api.name);
            }
            let (url, query) = split_url_query(&raw_url);
            api.url = url;
            api.query = postman_query(request.get("url"), query);
            api.headers = postman_headers(request.get("header"));
            api.body = postman_body(request.get("body"));
            api.auth = postman_auth(request.get("auth")).or_else(|| inherited_auth.clone());
            api.description = description(request.get("description"));
            for event in array(item.get("event")) {
                let script = script_text(event.get("script"));
                match str_field(event, "listen") {
                    Some("prerequest") => api.pre_request_script = script,
                    Some("test") => api.test_script = script,
                    _ => {}
                }
            }
            let examples = array(item.get("response"))
                .iter()
                .filter_map(postman_response_example)
                .collect::<Vec<_>>();
            if !examples.is_empty() {
                api.schema = Some(ApiSchema {
                    examples,
                    ..ApiSchema::default()
                });
            }
            bundle.apis.push(api);
        } else if item.get("item").is_some() {
            let folder_id = uid();
            let folder_auth = postman_auth(item.get("auth")).or_else(|| inherited_auth.clone());
            bundle.folders.push(FolderItem {
                id: folder_id.clone(),
                collection_id: collection_id.into(),
                parent_id: parent_id.clone(),
                name: str_field(item, "name").unwrap_or("未命名文件夹").into(),
                source_path: None,
                java_ref: None,
                description: description(item.get("description")),
                sort: sort as i32 + 1,
            });
            parse_postman_items(
                array(item.get("item")),
                collection_id,
                Some(folder_id),
                depth + 1,
                folder_auth,
                bundle,
            )?;
        }
    }
    Ok(())
}

fn parse_postman_environment(content: &str) -> anyhow::Result<ImportBundle> {
    let value: Value = serde_json::from_str(content)?;
    let environment = Environment {
        id: uid(),
        name: str_field(&value, "name")
            .unwrap_or("Postman Environment")
            .into(),
        variables: array(value.get("values"))
            .iter()
            .filter_map(|item| {
                Some(EnvVar {
                    name: str_field(item, "key")?.into(),
                    value: scalar_string(item.get("value"))?,
                    enabled: item.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                    secret: str_field(item, "type") == Some("secret"),
                    ..EnvVar::default()
                })
            })
            .collect(),
        collection_id: None,
    };
    Ok(ImportBundle {
        format: "postman_environment",
        environments: vec![environment],
        ..ImportBundle::default()
    })
}

fn parse_openapi(content: &str) -> anyhow::Result<ImportBundle> {
    let value = parse_json_or_yaml(content)?;
    let title = string_at(&value, "/info/title").unwrap_or("OpenAPI");
    let mut collection = Collection::new(title.into());
    collection.description = description(value.pointer("/info/description"));
    let swagger2 = value.get("swagger").is_some();
    let base_url = if swagger2 {
        let scheme = array(value.get("schemes"))
            .first()
            .and_then(Value::as_str)
            .unwrap_or("https");
        let host = str_field(&value, "host").unwrap_or("localhost");
        let base_path = str_field(&value, "basePath").unwrap_or("");
        format!("{scheme}://{host}{base_path}")
    } else {
        array(value.get("servers"))
            .first()
            .map(openapi_server_url)
            .unwrap_or_else(|| "http://localhost".into())
    };
    collection.variables.insert("baseUrl".into(), base_url);
    collection.auth = openapi_operation_auth(&value, &value)?;
    let collection_id = collection.id.clone();
    let mut bundle = ImportBundle {
        format: "openapi",
        collections: vec![collection],
        ..ImportBundle::default()
    };
    let mut tag_folders: HashMap<String, String> = HashMap::new();
    let paths = value
        .get("paths")
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow::anyhow!("OpenAPI 文档缺少 paths"))?;
    for (path_index, (path, path_item)) in paths.iter().enumerate() {
        let path_parameters = array(path_item.get("parameters"));
        for method in [
            "get", "post", "put", "patch", "delete", "head", "options", "trace",
        ] {
            let Some(operation) = path_item.get(method) else {
                continue;
            };
            let tag = array(operation.get("tags"))
                .first()
                .and_then(Value::as_str)
                .unwrap_or("默认");
            let folder_id = tag_folders
                .entry(tag.into())
                .or_insert_with(|| {
                    let id = uid();
                    bundle.folders.push(FolderItem {
                        id: id.clone(),
                        collection_id: collection_id.clone(),
                        parent_id: None,
                        name: tag.into(),
                        source_path: None,
                        java_ref: None,
                        description: String::new(),
                        sort: path_index as i32 + 1,
                    });
                    id
                })
                .clone();
            let mut api = ApiItem::new_manual(
                collection_id.clone(),
                Some(folder_id),
                str_field(operation, "summary")
                    .or_else(|| str_field(operation, "operationId"))
                    .unwrap_or(path)
                    .into(),
            );
            api.method = method.to_ascii_uppercase();
            api.url = format!("{{{{baseUrl}}}}{path}");
            api.description = description(operation.get("description"));
            let parameters = path_parameters
                .iter()
                .chain(array(operation.get("parameters")).iter());
            for parameter in parameters {
                let parameter = resolve_openapi_ref(&value, parameter)?;
                let Some(name) = str_field(&parameter, "name") else {
                    continue;
                };
                let parameter_value = parameter_example(&value, &parameter)?;
                match str_field(&parameter, "in") {
                    Some("query") => api.query.push(QueryParam {
                        name: name.into(),
                        value: parameter_value,
                        enabled: true,
                        required: parameter
                            .get("required")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        sync_state: None,
                    }),
                    Some("header") => api.headers.push(HeaderPair {
                        name: name.into(),
                        value: parameter_value,
                        ..Default::default()
                    }),
                    _ => {}
                }
            }
            api.body = openapi_body(&value, operation, swagger2)?;
            api.auth = openapi_operation_auth(&value, operation)?;
            let request_schema = openapi_request_schema(&value, operation, swagger2)?;
            let (response_fields, response_example, examples) =
                openapi_response_schema(&value, operation, swagger2)?;
            let request_example = match &api.body {
                RequestBody::Raw { text, .. } => Some(text.clone()),
                _ => None,
            };
            let request_fields = match request_schema.as_ref() {
                Some(schema) => openapi_field_docs(&value, schema)?,
                None => Vec::new(),
            };
            if !request_fields.is_empty()
                || !response_fields.is_empty()
                || request_example.is_some()
                || response_example.is_some()
                || !examples.is_empty()
            {
                api.schema = Some(ApiSchema {
                    request_fields,
                    response_fields,
                    request_example,
                    response_example,
                    examples,
                });
            }
            bundle.apis.push(api);
        }
    }
    Ok(bundle)
}

fn openapi_server_url(server: &Value) -> String {
    let mut url = str_field(server, "url")
        .unwrap_or("http://localhost")
        .to_string();
    if let Some(variables) = server.get("variables").and_then(Value::as_object) {
        for (name, variable) in variables {
            if let Some(default) = scalar_string(variable.get("default")) {
                url = url.replace(&format!("{{{name}}}"), &default);
            }
        }
    }
    url
}

fn parse_har(content: &str, fallback_name: &str) -> anyhow::Result<ImportBundle> {
    let value: Value = serde_json::from_str(content)?;
    let mut collection = Collection::new(if fallback_name.is_empty() {
        "HAR Import".into()
    } else {
        fallback_name.into()
    });
    collection.description = "Imported from HAR".into();
    let collection_id = collection.id.clone();
    let mut bundle = ImportBundle {
        format: "har",
        collections: vec![collection],
        ..ImportBundle::default()
    };
    let entries = value
        .pointer("/log/entries")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("HAR 缺少 log.entries"))?;
    for (sort, entry) in entries.iter().enumerate() {
        let request = entry
            .get("request")
            .ok_or_else(|| anyhow::anyhow!("HAR entry 缺少 request"))?;
        let raw_url = str_field(request, "url").unwrap_or("http://localhost/");
        let (url, parsed_query) = split_url_query(raw_url);
        let mut api = ApiItem::new_manual(
            collection_id.clone(),
            None,
            format!(
                "{} {}{}",
                str_field(request, "method").unwrap_or("GET"),
                url_path(&url),
                if str_field(request, "url").is_none() {
                    "（缺 URL）"
                } else {
                    ""
                }
            ),
        );
        api.sort = sort as i32 + 1;
        api.method = str_field(request, "method")
            .unwrap_or("GET")
            .to_ascii_uppercase();
        api.url = url;
        api.query = har_query(request.get("queryString"), parsed_query);
        api.headers = headers_from_name_value(request.get("headers"), &["host", "content-length"]);
        api.body = har_body(request.get("postData"));
        bundle.apis.push(api);
    }
    Ok(bundle)
}

fn parse_insomnia(content: &str, fallback_name: &str) -> anyhow::Result<ImportBundle> {
    let value: Value = serde_json::from_str(content)?;
    let resources = value
        .get("resources")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("Insomnia 导出缺少 resources"))?;
    let workspace = resources
        .iter()
        .find(|item| str_field(item, "_type") == Some("workspace"));
    let mut collection = Collection::new(
        workspace
            .and_then(|item| str_field(item, "name"))
            .filter(|name| !name.trim().is_empty())
            .or_else(|| (!fallback_name.trim().is_empty()).then_some(fallback_name))
            .unwrap_or("Insomnia Import")
            .to_string(),
    );
    let collection_id = collection.id.clone();
    let workspace_source_id = workspace
        .and_then(|item| str_field(item, "_id"))
        .unwrap_or_default();
    collection.auth = workspace.and_then(|item| insomnia_auth(item.get("authentication")));
    let mut bundle = ImportBundle {
        format: "insomnia",
        collections: vec![collection],
        ..ImportBundle::default()
    };
    let mut folder_ids = HashMap::new();
    for group in resources
        .iter()
        .filter(|item| str_field(item, "_type") == Some("request_group"))
    {
        let source_id = str_field(group, "_id")
            .filter(|id| !id.is_empty())
            .ok_or_else(|| anyhow::anyhow!("Insomnia 文件夹缺少 _id，无法建立分组"))?;
        folder_ids.insert(source_id.to_string(), uid());
    }
    for (sort, group) in resources
        .iter()
        .filter(|item| str_field(item, "_type") == Some("request_group"))
        .enumerate()
    {
        let source_id = str_field(group, "_id")
            .filter(|id| !id.is_empty())
            .ok_or_else(|| anyhow::anyhow!("Insomnia 文件夹缺少 _id，无法建立分组"))?;
        let folder_id = folder_ids
            .get(source_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Insomnia 文件夹 _id 无法映射：{source_id}"))?;
        let parent_source = str_field(group, "parentId").unwrap_or_default();
        bundle.folders.push(FolderItem {
            id: folder_id,
            collection_id: collection_id.clone(),
            parent_id: folder_ids.get(parent_source).cloned(),
            name: str_field(group, "name").unwrap_or("未命名文件夹").into(),
            source_path: None,
            java_ref: None,
            description: description(group.get("description")),
            sort: sort as i32 + 1,
        });
    }
    for (sort, request) in resources
        .iter()
        .filter(|item| str_field(item, "_type") == Some("request"))
        .enumerate()
    {
        let parent_source = str_field(request, "parentId").unwrap_or(workspace_source_id);
        let raw_url = str_field(request, "url").unwrap_or("http://localhost/");
        let (url, query) = split_url_query(raw_url);
        let name = str_field(request, "name").unwrap_or("未命名请求");
        let name = if str_field(request, "url").is_none() {
            format!("{name}（缺 URL）")
        } else {
            name.to_string()
        };
        let mut api = ApiItem::new_manual(
            collection_id.clone(),
            folder_ids.get(parent_source).cloned(),
            name,
        );
        api.sort = sort as i32 + 1;
        api.method = str_field(request, "method")
            .unwrap_or("GET")
            .to_ascii_uppercase();
        api.url = url;
        api.query = query;
        for parameter in array(request.get("parameters")) {
            if let Some(name) = str_field(parameter, "name") {
                api.query.push(QueryParam {
                    name: name.into(),
                    value: scalar_string(parameter.get("value")).unwrap_or_default(),
                    enabled: !parameter
                        .get("disabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    required: false,
                    sync_state: None,
                });
            }
        }
        api.headers = headers_from_name_value(request.get("headers"), &[]);
        api.body = insomnia_body(request.get("body"));
        api.auth = insomnia_auth(request.get("authentication"));
        api.description = description(request.get("description"));
        bundle.apis.push(api);
    }
    for environment in resources
        .iter()
        .filter(|item| str_field(item, "_type") == Some("environment"))
    {
        let Some(object) = environment.get("data").and_then(Value::as_object) else {
            continue;
        };
        bundle.environments.push(Environment {
            id: uid(),
            name: str_field(environment, "name")
                .unwrap_or("Insomnia Environment")
                .into(),
            variables: object
                .iter()
                .map(|(name, value)| EnvVar {
                    name: name.clone(),
                    value: scalar_string(Some(value)).unwrap_or_default(),
                    enabled: true,
                    secret: is_secret_name(name),
                    ..EnvVar::default()
                })
                .collect(),
            collection_id: Some(collection_id.clone()),
        });
    }
    Ok(bundle)
}

fn parse_curl(content: &str, fallback_name: &str) -> anyhow::Result<ImportBundle> {
    let mut tokens = normalize_curl_tokens(shell_tokens(content)?);
    if tokens.first().map(String::as_str) == Some("$") {
        tokens.remove(0);
    }
    if !matches!(
        tokens.first().map(String::as_str),
        Some("curl" | "curl.exe")
    ) {
        anyhow::bail!("cURL 内容必须以 curl 开头");
    }
    let mut method = None;
    let mut headers = Vec::new();
    let mut raw_data = Vec::new();
    let mut binary_path = None;
    let mut urlencoded_fields = Vec::new();
    let mut multipart_fields = Vec::new();
    let mut auth = None;
    let mut url = None;
    let mut positional = Vec::new();
    let mut force_get = false;
    let mut options = RequestOptions {
        // cURL 默认不跟随重定向；只有 -L/--location 才开启。
        follow_redirects: false,
        ..RequestOptions::default()
    };
    let mut index = 1;
    while index < tokens.len() {
        match tokens[index].as_str() {
            "-X" | "--request" => {
                let option = tokens[index].clone();
                index += 1;
                method = Some(required_curl_value(&tokens, index, &option)?.to_string());
            }
            "-H" | "--header" => {
                let option = tokens[index].clone();
                index += 1;
                let value = required_curl_value(&tokens, index, &option)?;
                // cURL 用末尾分号表示无值 Header：-H "X-Custom-Header;"
                // 实际发送的是 "X-Custom-Header:"，不能把分号保存进 Header 名称。
                let (name, value) = value.split_once(':').unwrap_or_else(|| {
                    let name = value.trim().strip_suffix(';').unwrap_or(value.trim());
                    (name, "")
                });
                anyhow::ensure!(!name.trim().is_empty(), "cURL Header 名称为空");
                headers.push(HeaderPair {
                    name: name.trim().into(),
                    value: value.trim().into(),
                    ..Default::default()
                });
            }
            "-d" | "--data" | "--data-ascii" => {
                let option = tokens[index].clone();
                index += 1;
                let value = required_curl_value(&tokens, index, &option)?;
                anyhow::ensure!(
                    !value.starts_with('@'),
                    "cURL {option} 的 @file 形式无法安全导入，请改用 --data-binary"
                );
                raw_data.push(value.to_string());
                method.get_or_insert_with(|| "POST".into());
            }
            "--data-raw" => {
                let option = tokens[index].clone();
                index += 1;
                raw_data.push(required_curl_value(&tokens, index, &option)?.to_string());
                method.get_or_insert_with(|| "POST".into());
            }
            "--data-binary" => {
                let option = tokens[index].clone();
                index += 1;
                let value = required_curl_value(&tokens, index, &option)?.to_string();
                if let Some(path) = value.strip_prefix('@') {
                    anyhow::ensure!(path != "-", "无法导入从标准输入读取的 cURL 正文");
                    anyhow::ensure!(binary_path.is_none(), "单个请求仅支持一个二进制文件");
                    binary_path = Some(path.to_string());
                } else {
                    raw_data.push(value);
                }
                method.get_or_insert_with(|| "POST".into());
            }
            "--data-urlencode" => {
                let option = tokens[index].clone();
                index += 1;
                let value = required_curl_value(&tokens, index, &option)?.to_string();
                let file_form = value.starts_with('@')
                    || (!value.contains('=')
                        && value
                            .split_once('@')
                            .is_some_and(|(name, path)| !name.is_empty() && !path.is_empty()));
                anyhow::ensure!(
                    !file_form,
                    "cURL --data-urlencode 的 @file 形式无法安全导入，请改为显式值"
                );
                let (name, value) = value.split_once('=').ok_or_else(|| {
                    anyhow::anyhow!(
                        "cURL --data-urlencode 仅支持 name=value 形式，无法无损导入整段编码"
                    )
                })?;
                anyhow::ensure!(!name.is_empty(), "cURL --data-urlencode 的字段名为空");
                urlencoded_fields.push(FormField {
                    name: name.into(),
                    value: value.into(),
                    enabled: true,
                });
                method.get_or_insert_with(|| "POST".into());
            }
            "-F" | "--form" | "--form-string" => {
                let allow_file = tokens[index] != "--form-string";
                let option = tokens[index].clone();
                index += 1;
                let value = required_curl_value(&tokens, index, &option)?.to_string();
                let (name, raw_value) = value
                    .split_once('=')
                    .ok_or_else(|| anyhow::anyhow!("cURL {option} 必须使用 name=value 形式"))?;
                anyhow::ensure!(!name.trim().is_empty(), "cURL form 字段名为空");
                let (raw_value, content_type) = if allow_file {
                    parse_curl_form_value(raw_value)?
                } else {
                    (raw_value, None)
                };
                anyhow::ensure!(
                    raw_value != "@-" && raw_value != "<-",
                    "无法导入从标准输入读取的 cURL form 字段"
                );
                anyhow::ensure!(
                    !raw_value.starts_with('<'),
                    "cURL form 的 <file 文本读取形式无法安全导入"
                );
                let path = allow_file
                    .then(|| raw_value.strip_prefix('@'))
                    .flatten()
                    .map(str::to_string);
                multipart_fields.push(MultipartField {
                    name: name.into(),
                    value: if path.is_some() {
                        String::new()
                    } else {
                        raw_value.into()
                    },
                    path,
                    content_type,
                    enabled: true,
                });
                method.get_or_insert_with(|| "POST".into());
            }
            "--json" => {
                let option = tokens[index].clone();
                index += 1;
                let value = required_curl_value(&tokens, index, &option)?;
                if let Some(path) = value.strip_prefix('@') {
                    anyhow::ensure!(path != "-", "无法导入从标准输入读取的 cURL JSON 正文");
                    anyhow::ensure!(binary_path.is_none(), "单个请求仅支持一个二进制文件");
                    binary_path = Some(path.to_string());
                } else {
                    raw_data.push(value.to_string());
                }
                ensure_header(&mut headers, "Content-Type", "application/json");
                ensure_header(&mut headers, "Accept", "application/json");
                method.get_or_insert_with(|| "POST".into());
            }
            "-u" | "--user" => {
                let option = tokens[index].clone();
                index += 1;
                let value = required_curl_value(&tokens, index, &option)?;
                let (username, password) = value.split_once(':').unwrap_or((value, ""));
                auth = Some(AuthSpec::Basic {
                    username: username.into(),
                    password: password.into(),
                });
            }
            "--url" => {
                let option = tokens[index].clone();
                index += 1;
                url = Some(required_curl_value(&tokens, index, &option)?.to_string());
            }
            "-A" | "--user-agent" => {
                let option = tokens[index].clone();
                index += 1;
                let value = required_curl_value(&tokens, index, &option)?;
                ensure_header(&mut headers, "User-Agent", value);
            }
            "-e" | "--referer" => {
                let option = tokens[index].clone();
                index += 1;
                let value = required_curl_value(&tokens, index, &option)?;
                ensure_header(&mut headers, "Referer", value);
            }
            "-b" | "--cookie" => {
                let option = tokens[index].clone();
                index += 1;
                let value = required_curl_value(&tokens, index, &option)?;
                ensure_header(&mut headers, "Cookie", value);
            }
            "-G" | "--get" => {
                force_get = true;
                method = Some("GET".into());
            }
            "-I" | "--head" => method = Some("HEAD".into()),
            "-L" | "--location" => {
                options.follow_redirects = true;
            }
            "-k" | "--insecure" => {
                options.verify_ssl = false;
            }
            "-x" | "--proxy" => {
                let option = tokens[index].clone();
                index += 1;
                options.proxy = Some(required_curl_value(&tokens, index, &option)?.to_string());
            }
            "--max-time" | "--connect-timeout" => {
                let option = tokens[index].clone();
                index += 1;
                let seconds = required_curl_value(&tokens, index, &option)?
                    .parse::<f64>()
                    .map_err(|_| anyhow::anyhow!("{option} 不是有效秒数"))?;
                anyhow::ensure!(seconds.is_finite() && seconds > 0.0, "{option} 必须大于 0");
                options.timeout_ms = (seconds * 1000.0).ceil().clamp(100.0, 600_000.0) as u64;
            }
            "--max-redirs" => {
                let option = tokens[index].clone();
                index += 1;
                let max_redirects = required_curl_value(&tokens, index, &option)?
                    .parse::<usize>()
                    .map_err(|_| anyhow::anyhow!("{option} 不是有效整数"))?;
                anyhow::ensure!(
                    (1..=100).contains(&max_redirects),
                    "{option} 必须在 1 到 100 之间"
                );
                options.max_redirects = max_redirects;
            }
            "--cacert" => {
                let option = tokens[index].clone();
                index += 1;
                options.ca_cert_path = Some(required_curl_value(&tokens, index, &option)?.into());
            }
            "--cert" => {
                let option = tokens[index].clone();
                index += 1;
                let value = required_curl_value(&tokens, index, &option)?;
                anyhow::ensure!(
                    !curl_cert_has_password(value),
                    "cURL --cert 的内联密码无法安全导入，请使用无密码的合并 PEM 文件"
                );
                options.client_identity_path = Some(value.into());
            }
            "--key" => anyhow::bail!(
                "独立 --cert/--key 无法映射到单个客户端身份文件，请先合并为 PEM 后再导入"
            ),
            value if curl_option_takes_value(value) => {
                let option = value.to_string();
                index += 1;
                let _ = required_curl_value(&tokens, index, &option)?;
            }
            value if !value.starts_with('-') => positional.push(value.to_string()),
            _ => {}
        }
        index += 1;
    }
    anyhow::ensure!(
        positional.len() + usize::from(url.is_some()) <= 1,
        "单次只能导入一个 cURL URL"
    );
    let body_modes = usize::from(!multipart_fields.is_empty())
        + usize::from(!urlencoded_fields.is_empty())
        + usize::from(binary_path.is_some())
        + usize::from(!raw_data.is_empty());
    anyhow::ensure!(
        body_modes <= 1,
        "cURL 混用了无法无损合并的 form/data/binary 正文参数"
    );
    anyhow::ensure!(
        !force_get || (multipart_fields.is_empty() && binary_path.is_none()),
        "cURL -G/--get 无法与 form 或 binary 正文无损合并"
    );
    let raw_url = url
        .or_else(|| {
            positional
                .iter()
                .rev()
                .find(|value| looks_like_url(value))
                .cloned()
        })
        .or_else(|| positional.last().cloned())
        .ok_or_else(|| anyhow::anyhow!("cURL 缺少 URL"))?;
    let (url, mut query) = split_url_query(&raw_url);
    if force_get {
        for field in &urlencoded_fields {
            query.push(QueryParam {
                name: field.name.clone(),
                value: field.value.clone(),
                enabled: true,
                required: false,
                sync_state: None,
            });
        }
        for part in &raw_data {
            query.extend(split_form_query(part));
        }
    }
    let content_type = headers
        .iter()
        .find(|item| item.name.eq_ignore_ascii_case("content-type"))
        .map(|item| item.value.clone());
    let body = if force_get {
        RequestBody::None
    } else if !multipart_fields.is_empty() {
        RequestBody::Multipart {
            fields: multipart_fields,
        }
    } else if !urlencoded_fields.is_empty() {
        RequestBody::UrlEncoded {
            fields: urlencoded_fields,
        }
    } else if let Some(path) = binary_path {
        RequestBody::Binary { path, content_type }
    } else if !raw_data.is_empty() {
        RequestBody::Raw {
            content_type: content_type
                .unwrap_or_else(|| "application/x-www-form-urlencoded".into()),
            text: raw_data.join("&"),
        }
    } else {
        RequestBody::None
    };
    let collection = Collection::new(if fallback_name.is_empty() {
        "cURL Import".into()
    } else {
        fallback_name.into()
    });
    let mut api = ApiItem::new_manual(
        collection.id.clone(),
        None,
        format!("{} {}", method.as_deref().unwrap_or("GET"), url_path(&url)),
    );
    api.method = method.unwrap_or_else(|| "GET".into()).to_ascii_uppercase();
    api.url = url;
    api.query = query;
    api.headers = headers;
    api.body = body;
    api.auth = auth;
    // cURL 默认不跟随重定向，与工作台默认值不同，因此始终保存请求选项。
    api.options = Some(options);
    Ok(ImportBundle {
        format: "curl",
        collections: vec![collection],
        apis: vec![api],
        ..ImportBundle::default()
    })
}

fn required_curl_value<'a>(
    tokens: &'a [String],
    index: usize,
    option: &str,
) -> anyhow::Result<&'a str> {
    tokens
        .get(index)
        .map(String::as_str)
        .ok_or_else(|| anyhow::anyhow!("cURL 选项 {option} 缺少参数"))
}

fn curl_cert_has_password(value: &str) -> bool {
    value.char_indices().any(|(index, character)| {
        character == ':'
            && !(index == 1
                && value
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphabetic))
    })
}

fn parse_curl_form_value(value: &str) -> anyhow::Result<(&str, Option<String>)> {
    let mut parts = value.split(';');
    let value = parts.next().unwrap_or_default();
    let mut content_type = None;
    for attribute in parts {
        if let Some(value) = attribute.strip_prefix("type=") {
            anyhow::ensure!(!value.is_empty(), "cURL form 的 type 属性为空");
            anyhow::ensure!(content_type.is_none(), "cURL form 重复设置了 type 属性");
            content_type = Some(value.to_string());
        } else {
            anyhow::bail!("暂不支持 cURL form 属性: {attribute}");
        }
    }
    Ok((value, content_type))
}

fn normalize_curl_tokens(tokens: Vec<String>) -> Vec<String> {
    let mut output = Vec::with_capacity(tokens.len());
    for token in tokens {
        if let Some((option, value)) = token.split_once('=') {
            if curl_option_takes_value(option)
                || matches!(
                    option,
                    "--request"
                        | "--header"
                        | "--data"
                        | "--data-raw"
                        | "--data-ascii"
                        | "--data-binary"
                        | "--data-urlencode"
                        | "--form"
                        | "--form-string"
                        | "--json"
                        | "--user"
                        | "--url"
                        | "--user-agent"
                        | "--referer"
                        | "--cookie"
                        | "--max-redirs"
                )
            {
                output.push(option.into());
                output.push(value.into());
                continue;
            }
        }
        let glued = ["-X", "-H", "-d", "-F", "-u", "-A", "-e", "-b", "-x"]
            .into_iter()
            .find(|option| token.starts_with(option) && token.len() > option.len());
        if let Some(option) = glued {
            output.push(option.into());
            output.push(token[option.len()..].into());
        } else {
            output.push(token);
        }
    }
    output
}

fn ensure_header(headers: &mut Vec<HeaderPair>, name: &str, value: &str) {
    if !headers
        .iter()
        .any(|header| header.name.eq_ignore_ascii_case(name))
    {
        headers.push(HeaderPair {
            name: name.into(),
            value: value.into(),
            ..Default::default()
        });
    }
}

fn curl_option_takes_value(value: &str) -> bool {
    matches!(
        value,
        "-o" | "--output"
            | "-x"
            | "--proxy"
            | "--connect-timeout"
            | "--max-time"
            | "--retry"
            | "--cert"
            | "--key"
            | "--cacert"
            | "--resolve"
            | "--interface"
    )
}

fn looks_like_url(value: &str) -> bool {
    value.starts_with("http://")
        || value.starts_with("https://")
        || value.starts_with("{{")
        || value.starts_with("localhost")
}

fn split_form_query(value: &str) -> Vec<QueryParam> {
    url::form_urlencoded::parse(value.as_bytes())
        .map(|(name, value)| QueryParam {
            name: name.into_owned(),
            value: value.into_owned(),
            enabled: true,
            required: false,
            sync_state: None,
        })
        .collect()
}

/// 缺 URL 时返回 (占位地址, true)，由调用方在名称上标注，不再静默填 localhost。
///
/// @author duanwei
fn postman_url(value: Option<&Value>) -> (String, bool) {
    match value {
        Some(Value::String(value)) => (value.clone(), false),
        Some(value) => str_field(value, "raw")
            .map(|raw| (raw.to_string(), false))
            .unwrap_or_else(|| ("http://localhost/".into(), true)),
        None => ("http://localhost/".into(), true),
    }
}

fn postman_query(url: Option<&Value>, fallback: Vec<QueryParam>) -> Vec<QueryParam> {
    let Some(query) = url
        .and_then(|item| item.get("query"))
        .and_then(Value::as_array)
    else {
        return fallback;
    };
    query
        .iter()
        .filter_map(|item| {
            Some(QueryParam {
                name: str_field(item, "key")?.into(),
                value: scalar_string(item.get("value")).unwrap_or_default(),
                enabled: !item
                    .get("disabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                required: false,
                sync_state: None,
            })
        })
        .collect()
}

fn postman_headers(value: Option<&Value>) -> Vec<HeaderPair> {
    array(value)
        .iter()
        .filter(|item| {
            !item
                .get("disabled")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .filter_map(|item| {
            Some(HeaderPair {
                name: str_field(item, "key")?.into(),
                value: scalar_string(item.get("value")).unwrap_or_default(),
                value_type: scalar_string(item.get("valueType")).unwrap_or_default(),
                description: scalar_string(item.get("description")).unwrap_or_default(),
            })
        })
        .collect()
}

fn postman_response_example(value: &Value) -> Option<ApiExample> {
    let status = value
        .get("code")
        .and_then(Value::as_u64)
        .and_then(|value| u16::try_from(value).ok())
        .filter(|value| (100..=599).contains(value))
        .unwrap_or(200);
    Some(ApiExample {
        id: str_field(value, "_pulsecap_id")
            .filter(|value| !value.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(uid),
        name: str_field(value, "name")
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("Example")
            .into(),
        status,
        headers: postman_headers(value.get("header")),
        body: value
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .into(),
        enabled: value
            .get("_pulsecap_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true),
    })
}

fn postman_body(value: Option<&Value>) -> RequestBody {
    let Some(body) = value else {
        return RequestBody::None;
    };
    match str_field(body, "mode") {
        Some("raw") => RequestBody::Raw {
            content_type: string_at(body, "/options/raw/language")
                .map(language_content_type)
                .unwrap_or("text/plain")
                .into(),
            text: str_field(body, "raw").unwrap_or_default().into(),
        },
        Some("urlencoded") => RequestBody::UrlEncoded {
            fields: postman_fields(body.get("urlencoded")),
        },
        Some("formdata") => RequestBody::Multipart {
            fields: array(body.get("formdata"))
                .iter()
                .filter_map(|item| {
                    Some(crate::workspace::http_client::MultipartField {
                        name: str_field(item, "key")?.into(),
                        value: scalar_string(item.get("value")).unwrap_or_default(),
                        path: item.get("src").and_then(Value::as_str).map(str::to_string),
                        content_type: str_field(item, "contentType").map(str::to_string),
                        enabled: !item
                            .get("disabled")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    })
                })
                .collect(),
        },
        Some("graphql") => RequestBody::GraphQl {
            query: string_at(body, "/graphql/query").unwrap_or_default().into(),
            variables: body
                .pointer("/graphql/variables")
                .map(|value| match value {
                    Value::String(value) => value.clone(),
                    _ => value.to_string(),
                })
                .unwrap_or_else(|| "{}".into()),
        },
        Some("file") => RequestBody::Binary {
            path: string_at(body, "/file/src").unwrap_or_default().into(),
            content_type: None,
        },
        _ => RequestBody::None,
    }
}

fn postman_fields(value: Option<&Value>) -> Vec<FormField> {
    array(value)
        .iter()
        .filter_map(|item| {
            Some(FormField {
                name: str_field(item, "key")?.into(),
                value: scalar_string(item.get("value")).unwrap_or_default(),
                enabled: !item
                    .get("disabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
        })
        .collect()
}

fn postman_auth(value: Option<&Value>) -> Option<AuthSpec> {
    let auth = value?;
    let fields = |name| postman_auth_map(auth.get(name));
    match str_field(auth, "type")? {
        "noauth" => Some(AuthSpec::None),
        "basic" => {
            let values = fields("basic");
            Some(AuthSpec::Basic {
                username: values.get("username").cloned().unwrap_or_default(),
                password: values.get("password").cloned().unwrap_or_default(),
            })
        }
        "bearer" => Some(AuthSpec::Bearer {
            token: fields("bearer").get("token").cloned().unwrap_or_default(),
        }),
        "apikey" => {
            let values = fields("apikey");
            Some(AuthSpec::ApiKey {
                key: values.get("key").cloned().unwrap_or_default(),
                value: values.get("value").cloned().unwrap_or_default(),
                in_query: values.get("in").is_some_and(|value| value == "query"),
            })
        }
        "digest" => {
            let values = fields("digest");
            Some(AuthSpec::Digest {
                username: values.get("username").cloned().unwrap_or_default(),
                password: values.get("password").cloned().unwrap_or_default(),
            })
        }
        "ntlm" => {
            let values = fields("ntlm");
            Some(AuthSpec::Ntlm {
                username: values.get("username").cloned().unwrap_or_default(),
                password: values.get("password").cloned().unwrap_or_default(),
                domain: values.get("domain").cloned().unwrap_or_default(),
                workstation: values.get("workstation").cloned().unwrap_or_default(),
            })
        }
        "oauth1" => {
            let values = fields("oauth1");
            let signature_method = match values.get("signatureMethod").map(String::as_str) {
                Some("HMAC-SHA256") => OAuth1SignatureMethod::HmacSha256,
                Some("PLAINTEXT") => OAuth1SignatureMethod::Plaintext,
                _ => OAuth1SignatureMethod::HmacSha1,
            };
            Some(AuthSpec::OAuth1 {
                consumer_key: values.get("consumerKey").cloned().unwrap_or_default(),
                consumer_secret: values.get("consumerSecret").cloned().unwrap_or_default(),
                token: values.get("token").cloned().unwrap_or_default(),
                token_secret: values.get("tokenSecret").cloned().unwrap_or_default(),
                signature_method,
                realm: values.get("realm").cloned().unwrap_or_default(),
                add_to_query: values
                    .get("addParamsToHeader")
                    .is_some_and(|value| value == "false"),
            })
        }
        "oauth2" => {
            let values = fields("oauth2");
            let grant_type = match values.get("grant_type").map(String::as_str) {
                Some("client_credentials") => OAuth2GrantType::ClientCredentials,
                Some("password_credentials") | Some("password") => OAuth2GrantType::Password,
                _ => OAuth2GrantType::AuthorizationCode,
            };
            Some(AuthSpec::OAuth2 {
                grant_type,
                auth_url: values.get("authUrl").cloned().unwrap_or_default(),
                token_url: values.get("accessTokenUrl").cloned().unwrap_or_default(),
                client_id: values.get("clientId").cloned().unwrap_or_default(),
                client_secret: values.get("clientSecret").cloned().unwrap_or_default(),
                scope: values.get("scope").cloned().unwrap_or_default(),
                username: values.get("username").cloned().unwrap_or_default(),
                password: values.get("password").cloned().unwrap_or_default(),
                pkce: values
                    .get("challengeAlgorithm")
                    .is_some_and(|value| !value.is_empty()),
                callback_port: 0,
                client_auth: if values
                    .get("client_authentication")
                    .is_some_and(|value| value == "body")
                {
                    OAuth2ClientAuth::Body
                } else {
                    OAuth2ClientAuth::Basic
                },
                auth_params: Vec::new(),
                token_params: Vec::new(),
                access_token: values.get("accessToken").cloned().unwrap_or_default(),
                refresh_token: values.get("refreshToken").cloned().unwrap_or_default(),
                token_type: values
                    .get("tokenType")
                    .cloned()
                    .unwrap_or_else(|| "Bearer".into()),
                expires_at: None,
                add_to_query: values
                    .get("addTokenTo")
                    .is_some_and(|value| value == "queryParams"),
            })
        }
        "awsv4" => {
            let values = fields("awsv4");
            Some(AuthSpec::AwsSigV4 {
                access_key: values.get("accessKey").cloned().unwrap_or_default(),
                secret_key: values.get("secretKey").cloned().unwrap_or_default(),
                region: values.get("region").cloned().unwrap_or_default(),
                service: values.get("service").cloned().unwrap_or_default(),
                session_token: values.get("sessionToken").cloned().unwrap_or_default(),
                add_to_query: values
                    .get("addAuthDataToQuery")
                    .is_some_and(|value| value == "true"),
                expires_sec: 900,
            })
        }
        "hawk" => {
            let values = fields("hawk");
            Some(AuthSpec::Hawk {
                id: values.get("authId").cloned().unwrap_or_default(),
                key: values.get("authKey").cloned().unwrap_or_default(),
                algorithm: if values.get("algorithm").is_some_and(|value| value == "sha1") {
                    HawkAlgorithm::Sha1
                } else {
                    HawkAlgorithm::Sha256
                },
                ext: values.get("ext").cloned().unwrap_or_default(),
                app: values.get("app").cloned().unwrap_or_default(),
                dlg: values.get("dlg").cloned().unwrap_or_default(),
                include_payload_hash: true,
            })
        }
        _ => None,
    }
}

fn postman_auth_map(value: Option<&Value>) -> HashMap<String, String> {
    array(value)
        .iter()
        .filter_map(|item| {
            Some((
                str_field(item, "key")?.into(),
                scalar_string(item.get("value")).unwrap_or_default(),
            ))
        })
        .collect()
}

fn resolve_openapi_ref(root: &Value, value: &Value) -> anyhow::Result<Value> {
    resolve_openapi_ref_inner(root, value, 0, &mut Vec::new(), &mut HashMap::new())
}

fn resolve_openapi_ref_inner(
    root: &Value,
    value: &Value,
    depth: usize,
    visiting: &mut Vec<String>,
    cache: &mut HashMap<String, Value>,
) -> anyhow::Result<Value> {
    let checkpoint = visiting.len();
    let mut resolved_refs = Vec::new();
    let result = (|| {
        if depth > MAX_IMPORT_DEPTH {
            anyhow::bail!("OpenAPI $ref/allOf 展开超过 {MAX_IMPORT_DEPTH} 层限制");
        }
        let mut current = value.clone();
        let mut hops = 0;
        while let Some(reference) = current.get("$ref").and_then(Value::as_str) {
            let Some(pointer) = reference.strip_prefix('#') else {
                break;
            };
            if let Some(cached) = cache.get(reference) {
                current = cached.clone();
                break;
            }
            if depth + hops >= MAX_IMPORT_DEPTH {
                anyhow::bail!("OpenAPI $ref/allOf 展开超过 {MAX_IMPORT_DEPTH} 层限制");
            }
            if visiting.iter().any(|candidate| candidate == reference) {
                anyhow::bail!("OpenAPI $ref 存在循环引用：{reference}");
            }
            visiting.push(reference.to_string());
            resolved_refs.push(reference.to_string());
            hops += 1;
            let next = root
                .pointer(pointer)
                .ok_or_else(|| anyhow::anyhow!("OpenAPI $ref 目标不存在：{reference}"))?;
            current = next.clone();
        }
        if let Some(parts) = current.get("allOf").and_then(Value::as_array) {
            let mut merged = current.as_object().cloned().unwrap_or_default();
            merged.remove("allOf");
            let mut properties = merged
                .remove("properties")
                .and_then(|value| value.as_object().cloned())
                .unwrap_or_default();
            let mut required = merged
                .remove("required")
                .and_then(|value| value.as_array().cloned())
                .unwrap_or_default();
            for part in parts {
                let resolved = resolve_openapi_ref_inner(root, part, depth + 1, visiting, cache)?;
                if let Some(object) = resolved.as_object() {
                    for (key, value) in object {
                        match key.as_str() {
                            "properties" => {
                                if let Some(values) = value.as_object() {
                                    properties.extend(values.clone());
                                }
                            }
                            "required" => {
                                if let Some(values) = value.as_array() {
                                    for value in values {
                                        if !required.contains(value) {
                                            required.push(value.clone());
                                        }
                                    }
                                }
                            }
                            _ => {
                                merged.insert(key.clone(), value.clone());
                            }
                        }
                    }
                }
            }
            if !properties.is_empty() {
                merged.insert("properties".into(), Value::Object(properties));
            }
            if !required.is_empty() {
                merged.insert("required".into(), Value::Array(required));
            }
            current = Value::Object(merged);
        }
        Ok(current)
    })();
    visiting.truncate(checkpoint);
    if let Ok(resolved) = &result {
        for reference in resolved_refs {
            cache.insert(reference, resolved.clone());
        }
    }
    result
}

fn openapi_schema_example(root: &Value, schema: &Value, depth: usize) -> anyhow::Result<Value> {
    if depth > 16 {
        return Ok(Value::Null);
    }
    let schema = resolve_openapi_ref(root, schema)?;
    if let Some(value) = schema
        .get("example")
        .or_else(|| schema.get("default"))
        .cloned()
    {
        return Ok(value);
    }
    if let Some(value) = array(schema.get("enum")).first() {
        return Ok((*value).clone());
    }
    if let Some(one) = ["oneOf", "anyOf", "allOf"]
        .into_iter()
        .find_map(|key| array(schema.get(key)).first().cloned())
    {
        return openapi_schema_example(root, &one, depth + 1);
    }
    match str_field(&schema, "type") {
        Some("array") => Ok(json!([openapi_schema_example(
            root,
            schema.get("items").unwrap_or(&Value::Null),
            depth + 1
        )?])),
        Some("string") => Ok(match str_field(&schema, "format") {
            Some("date") => json!("2026-01-01"),
            Some("date-time") => json!("2026-01-01T00:00:00Z"),
            Some("binary") => json!("/path/to/file"),
            _ => json!(""),
        }),
        Some("integer") | Some("number") => Ok(json!(0)),
        Some("boolean") => Ok(json!(false)),
        _ => {
            let mut object = Map::new();
            if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
                for (name, property) in properties {
                    object.insert(
                        name.clone(),
                        openapi_schema_example(root, property, depth + 1)?,
                    );
                }
            }
            Ok(Value::Object(object))
        }
    }
}

fn openapi_body(root: &Value, operation: &Value, swagger2: bool) -> anyhow::Result<RequestBody> {
    if swagger2 {
        if let Some(parameter) = array(operation.get("parameters"))
            .iter()
            .find(|item| str_field(item, "in") == Some("body"))
        {
            let parameter = resolve_openapi_ref(root, parameter)?;
            let schema = parameter.get("schema").unwrap_or(&Value::Null);
            let example = match parameter
                .get("x-example")
                .or_else(|| schema.get("example"))
                .cloned()
            {
                Some(example) => example,
                None => openapi_schema_example(root, schema, 0)?,
            };
            return Ok(RequestBody::Raw {
                content_type: array(root.get("consumes"))
                    .first()
                    .and_then(|value| value.as_str())
                    .unwrap_or("application/json")
                    .into(),
                text: pretty_json(&example),
            });
        }
        let fields = array(operation.get("parameters"))
            .iter()
            .filter(|item| str_field(item, "in") == Some("formData"))
            .map(|item| {
                let item = resolve_openapi_ref(root, item)?;
                let name = str_field(&item, "name").unwrap_or_default().to_string();
                let example = parameter_example(root, &item)?;
                Ok((name, example, str_field(&item, "type") == Some("file")))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        if !fields.is_empty() {
            let multipart = array(root.get("consumes"))
                .iter()
                .any(|value| value.as_str() == Some("multipart/form-data"));
            return Ok(if multipart {
                RequestBody::Multipart {
                    fields: fields
                        .into_iter()
                        .map(|(name, value, file)| MultipartField {
                            name,
                            value: if file { String::new() } else { value },
                            path: file.then(|| "/path/to/file".into()),
                            content_type: None,
                            enabled: true,
                        })
                        .collect(),
                }
            } else {
                RequestBody::UrlEncoded {
                    fields: fields
                        .into_iter()
                        .map(|(name, value, _)| FormField {
                            name,
                            value,
                            enabled: true,
                        })
                        .collect(),
                }
            });
        }
        return Ok(RequestBody::None);
    }
    let request_body =
        resolve_openapi_ref(root, operation.get("requestBody").unwrap_or(&Value::Null))?;
    let Some(content) = request_body.get("content").and_then(Value::as_object) else {
        return Ok(RequestBody::None);
    };
    let Some((content_type, media)) = content.iter().next() else {
        return Ok(RequestBody::None);
    };
    let media = resolve_openapi_ref(root, media)?;
    let schema = media.get("schema").unwrap_or(&Value::Null);
    let example = match media
        .get("example")
        .or_else(|| schema.get("example"))
        .cloned()
    {
        Some(example) => example,
        None => openapi_schema_example(root, schema, 0)?,
    };
    match content_type.as_str() {
        "application/x-www-form-urlencoded" => Ok(RequestBody::UrlEncoded {
            fields: example
                .as_object()
                .into_iter()
                .flat_map(|values| values.iter())
                .map(|(name, value)| FormField {
                    name: name.clone(),
                    value: scalar_string(Some(value)).unwrap_or_default(),
                    enabled: true,
                })
                .collect(),
        }),
        "multipart/form-data" => {
            let resolved_schema = resolve_openapi_ref(root, schema)?;
            let properties = resolved_schema
                .get("properties")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let fields = properties
                .iter()
                .map(|(name, property)| {
                    let property = resolve_openapi_ref(root, property)?;
                    let file = str_field(&property, "format") == Some("binary");
                    Ok(MultipartField {
                        name: name.clone(),
                        value: if file {
                            String::new()
                        } else {
                            example
                                .get(name)
                                .and_then(|value| scalar_string(Some(value)))
                                .unwrap_or_default()
                        },
                        path: file.then(|| "/path/to/file".into()),
                        content_type: None,
                        enabled: true,
                    })
                })
                .collect::<anyhow::Result<Vec<_>>>()?;
            Ok(RequestBody::Multipart { fields })
        }
        _ => {
            if str_field(&resolve_openapi_ref(root, schema)?, "format") == Some("binary") {
                Ok(RequestBody::Binary {
                    path: "/path/to/file".into(),
                    content_type: Some(content_type.clone()),
                })
            } else {
                Ok(RequestBody::Raw {
                    content_type: content_type.clone(),
                    text: pretty_json(&example),
                })
            }
        }
    }
}

fn parameter_example(root: &Value, parameter: &Value) -> anyhow::Result<String> {
    if let Some(value) = parameter
        .get("example")
        .or_else(|| parameter.pointer("/schema/example"))
    {
        return Ok(scalar_string(Some(value)).unwrap_or_default());
    }
    let Some(schema) = parameter.get("schema") else {
        return Ok(String::new());
    };
    let value = openapi_schema_example(root, schema, 0)?;
    Ok(scalar_string(Some(&value)).unwrap_or_default())
}

fn openapi_request_schema(
    root: &Value,
    operation: &Value,
    swagger2: bool,
) -> anyhow::Result<Option<Value>> {
    if swagger2 {
        let Some(parameter) = array(operation.get("parameters"))
            .iter()
            .find(|item| str_field(item, "in") == Some("body"))
        else {
            return Ok(None);
        };
        let parameter = resolve_openapi_ref(root, parameter)?;
        return Ok(parameter.get("schema").cloned());
    }
    let request_body =
        resolve_openapi_ref(root, operation.get("requestBody").unwrap_or(&Value::Null))?;
    Ok(request_body
        .pointer("/content/application~1json/schema")
        .cloned()
        .or_else(|| {
            request_body
                .get("content")
                .and_then(Value::as_object)
                .and_then(|content| {
                    content
                        .values()
                        .find_map(|media| media.get("schema").cloned())
                })
        }))
}

fn openapi_response_schema(
    root: &Value,
    operation: &Value,
    swagger2: bool,
) -> anyhow::Result<(Vec<FieldDoc>, Option<String>, Vec<ApiExample>)> {
    let mut fields = Vec::new();
    let mut response_example = None;
    let mut examples = Vec::new();
    let Some(responses) = operation.get("responses").and_then(Value::as_object) else {
        return Ok((fields, response_example, examples));
    };
    for (status_key, raw_response) in responses {
        let response = resolve_openapi_ref(root, raw_response)?;
        let status = status_key.parse::<u16>().unwrap_or(200).clamp(100, 599);
        let mut headers = Vec::new();
        if let Some(response_headers) = response.get("headers").and_then(Value::as_object) {
            for (name, header) in response_headers {
                let header = resolve_openapi_ref(root, header)?;
                let Some(value) = header
                    .get("example")
                    .or_else(|| header.get("default"))
                    .or_else(|| header.pointer("/schema/example"))
                    .and_then(|value| scalar_string(Some(value)))
                else {
                    continue;
                };
                headers.push(HeaderPair {
                    name: name.clone(),
                    value,
                    ..Default::default()
                });
            }
        }
        if swagger2 {
            if let Some(schema) = response.get("schema") {
                if fields.is_empty() {
                    fields = openapi_field_docs(root, schema)?;
                }
                let value = match response
                    .get("examples")
                    .and_then(Value::as_object)
                    .and_then(|items| items.values().next())
                    .cloned()
                {
                    Some(value) => value,
                    None => openapi_schema_example(root, schema, 0)?,
                };
                let body = pretty_json(&value);
                response_example.get_or_insert_with(|| body.clone());
                examples.push(ApiExample {
                    id: uid(),
                    name: format!("{status_key} Response"),
                    status,
                    headers,
                    body,
                    enabled: true,
                });
            }
            continue;
        }
        let Some(content) = response.get("content").and_then(Value::as_object) else {
            continue;
        };
        for (content_type, raw_media) in content {
            let media = resolve_openapi_ref(root, raw_media)?;
            let schema = media.get("schema").unwrap_or(&Value::Null);
            if fields.is_empty() {
                fields = openapi_field_docs(root, schema)?;
            }
            let mut media_examples = Vec::new();
            if let Some(value) = media.get("example") {
                media_examples.push((format!("{status_key} Response"), value.clone()));
            }
            if let Some(values) = media.get("examples").and_then(Value::as_object) {
                for (name, value) in values {
                    let value = resolve_openapi_ref(root, value)?;
                    media_examples
                        .push((name.clone(), value.get("value").cloned().unwrap_or(value)));
                }
            }
            if media_examples.is_empty() {
                media_examples.push((
                    format!("{status_key} Response"),
                    openapi_schema_example(root, schema, 0)?,
                ));
            }
            for (name, value) in media_examples {
                let body = pretty_json(&value);
                response_example.get_or_insert_with(|| body.clone());
                let mut response_headers = headers.clone();
                response_headers.push(HeaderPair {
                    name: "Content-Type".into(),
                    value: content_type.clone(),
                    ..Default::default()
                });
                examples.push(ApiExample {
                    id: uid(),
                    name,
                    status,
                    headers: response_headers,
                    body,
                    enabled: true,
                });
            }
        }
    }
    Ok((fields, response_example, examples))
}

fn openapi_field_docs(root: &Value, schema: &Value) -> anyhow::Result<Vec<FieldDoc>> {
    fn walk(
        root: &Value,
        schema: &Value,
        prefix: &str,
        depth: usize,
        output: &mut Vec<FieldDoc>,
    ) -> anyhow::Result<()> {
        if depth > 16 || output.len() >= 10_000 {
            return Ok(());
        }
        let schema = resolve_openapi_ref(root, schema)?;
        let required = array(schema.get("required"))
            .iter()
            .filter_map(|value| value.as_str())
            .collect::<Vec<_>>();
        let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
            if str_field(&schema, "type") == Some("array") {
                walk(
                    root,
                    schema.get("items").unwrap_or(&Value::Null),
                    prefix,
                    depth + 1,
                    output,
                )?;
            }
            return Ok(());
        };
        for (name, raw_property) in properties {
            let property = resolve_openapi_ref(root, raw_property)?;
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}.{name}")
            };
            let property_type = str_field(&property, "type").unwrap_or_else(|| {
                if property.get("properties").is_some() {
                    "object"
                } else {
                    "string"
                }
            });
            let java_type = if property_type == "array" {
                let item =
                    resolve_openapi_ref(root, property.get("items").unwrap_or(&Value::Null))?;
                format!("array<{}>", str_field(&item, "type").unwrap_or("object"))
            } else {
                str_field(&property, "format")
                    .map(|format| format!("{property_type}({format})"))
                    .unwrap_or_else(|| property_type.into())
            };
            let mut constraints = Vec::new();
            for (key, label) in [
                ("minimum", "minimum"),
                ("maximum", "maximum"),
                ("minLength", "minLength"),
                ("maxLength", "maxLength"),
                ("pattern", "pattern"),
            ] {
                if let Some(value) = property
                    .get(key)
                    .and_then(|value| scalar_string(Some(value)))
                {
                    constraints.push(format!("{label}: {value}"));
                }
            }
            output.push(FieldDoc {
                path: path.clone(),
                name: name.clone(),
                java_type,
                required: required.contains(&name.as_str()),
                constraints,
                doc: description(property.get("description")),
                enum_values: array(property.get("enum"))
                    .iter()
                    .filter_map(|value| scalar_string(Some(value)))
                    .map(|code| EnumValue {
                        name: code.clone(),
                        code,
                        doc: String::new(),
                    })
                    .collect(),
                deprecated: property
                    .get("deprecated")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                sync_state: None,
            });
            if property_type == "array" {
                walk(
                    root,
                    property.get("items").unwrap_or(&Value::Null),
                    &format!("{path}[]"),
                    depth + 1,
                    output,
                )?;
            } else if property_type == "object" || property.get("properties").is_some() {
                walk(root, &property, &path, depth + 1, output)?;
            }
        }
        Ok(())
    }
    let mut output = Vec::new();
    walk(root, schema, "", 0, &mut output)?;
    Ok(output)
}

fn openapi_operation_auth(root: &Value, operation: &Value) -> anyhow::Result<Option<AuthSpec>> {
    let Some(security) = operation.get("security").or_else(|| root.get("security")) else {
        return Ok(None);
    };
    let Some(requirements) = security.as_array() else {
        return Ok(None);
    };
    if requirements.is_empty() {
        return Ok(Some(AuthSpec::None));
    }
    let Some((scheme_name, _)) = requirements
        .first()
        .and_then(Value::as_object)
        .and_then(|requirement| requirement.iter().next())
    else {
        return Ok(None);
    };
    let Some(schemes) = root
        .pointer("/components/securitySchemes")
        .or_else(|| root.get("securityDefinitions"))
        .and_then(Value::as_object)
    else {
        return Ok(None);
    };
    let Some(raw_scheme) = schemes.get(scheme_name) else {
        return Ok(None);
    };
    let scheme = resolve_openapi_ref(root, raw_scheme)?;
    Ok((|| match str_field(&scheme, "type") {
        Some("apiKey") => Some(AuthSpec::ApiKey {
            key: str_field(&scheme, "name").unwrap_or("X-API-Key").into(),
            value: format!("{{{{{scheme_name}}}}}"),
            in_query: str_field(&scheme, "in") == Some("query"),
        }),
        Some("http") if str_field(&scheme, "scheme") == Some("basic") => Some(AuthSpec::Basic {
            username: "{{username}}".into(),
            password: "{{password}}".into(),
        }),
        Some("basic") => Some(AuthSpec::Basic {
            username: "{{username}}".into(),
            password: "{{password}}".into(),
        }),
        Some("http") if str_field(&scheme, "scheme") == Some("bearer") => Some(AuthSpec::Bearer {
            token: format!("{{{{{scheme_name}}}}}"),
        }),
        Some("oauth2") => {
            let flows = scheme.get("flows").unwrap_or(&scheme);
            let (grant_type, flow) = if let Some(flow) = flows.get("authorizationCode") {
                (OAuth2GrantType::AuthorizationCode, flow)
            } else if let Some(flow) = flows.get("clientCredentials") {
                (OAuth2GrantType::ClientCredentials, flow)
            } else if let Some(flow) = flows.get("password") {
                (OAuth2GrantType::Password, flow)
            } else {
                let flow = str_field(&scheme, "flow")?;
                (
                    match flow {
                        "accessCode" | "implicit" => OAuth2GrantType::AuthorizationCode,
                        "password" => OAuth2GrantType::Password,
                        _ => OAuth2GrantType::ClientCredentials,
                    },
                    &scheme,
                )
            };
            Some(AuthSpec::OAuth2 {
                grant_type,
                auth_url: str_field(flow, "authorizationUrl")
                    .unwrap_or_default()
                    .into(),
                token_url: str_field(flow, "tokenUrl").unwrap_or_default().into(),
                client_id: "{{clientId}}".into(),
                client_secret: "{{clientSecret}}".into(),
                scope: flow
                    .get("scopes")
                    .and_then(Value::as_object)
                    .map(|scopes| scopes.keys().cloned().collect::<Vec<_>>().join(" "))
                    .unwrap_or_default(),
                username: "{{username}}".into(),
                password: "{{password}}".into(),
                pkce: grant_type == OAuth2GrantType::AuthorizationCode,
                callback_port: 0,
                client_auth: OAuth2ClientAuth::Basic,
                auth_params: Vec::new(),
                token_params: Vec::new(),
                access_token: String::new(),
                refresh_token: String::new(),
                token_type: "Bearer".into(),
                expires_at: None,
                add_to_query: false,
            })
        }
        _ => None,
    })())
}

fn har_query(value: Option<&Value>, fallback: Vec<QueryParam>) -> Vec<QueryParam> {
    let values = array(value);
    if values.is_empty() {
        return fallback;
    }
    values
        .iter()
        .filter_map(|item| {
            Some(QueryParam {
                name: str_field(item, "name")?.into(),
                value: scalar_string(item.get("value")).unwrap_or_default(),
                enabled: true,
                required: false,
                sync_state: None,
            })
        })
        .collect()
}

fn har_body(value: Option<&Value>) -> RequestBody {
    let Some(post_data) = value else {
        return RequestBody::None;
    };
    let mime_type = str_field(post_data, "mimeType").unwrap_or("text/plain");
    if mime_type.contains("application/x-www-form-urlencoded") && post_data.get("params").is_some()
    {
        return RequestBody::UrlEncoded {
            fields: array(post_data.get("params"))
                .iter()
                .filter_map(|item| {
                    Some(FormField {
                        name: str_field(item, "name")?.into(),
                        value: scalar_string(item.get("value")).unwrap_or_default(),
                        enabled: true,
                    })
                })
                .collect(),
        };
    }
    if mime_type.contains("multipart/form-data") && post_data.get("params").is_some() {
        return RequestBody::Multipart {
            fields: array(post_data.get("params"))
                .iter()
                .filter_map(|item| {
                    Some(MultipartField {
                        name: str_field(item, "name")?.into(),
                        value: scalar_string(item.get("value")).unwrap_or_default(),
                        path: str_field(item, "fileName").map(str::to_string),
                        content_type: str_field(item, "contentType").map(str::to_string),
                        enabled: true,
                    })
                })
                .collect(),
        };
    }
    RequestBody::Raw {
        content_type: mime_type.into(),
        text: str_field(post_data, "text").unwrap_or_default().into(),
    }
}

fn insomnia_body(value: Option<&Value>) -> RequestBody {
    let Some(body) = value else {
        return RequestBody::None;
    };
    if let Some(params) = body.get("params") {
        if str_field(body, "mimeType").is_some_and(|value| value.contains("multipart/form-data")) {
            return RequestBody::Multipart {
                fields: array(Some(params))
                    .iter()
                    .filter_map(|item| {
                        Some(MultipartField {
                            name: str_field(item, "name")?.into(),
                            value: scalar_string(item.get("value")).unwrap_or_default(),
                            path: str_field(item, "fileName").map(str::to_string),
                            content_type: str_field(item, "contentType").map(str::to_string),
                            enabled: !item
                                .get("disabled")
                                .and_then(Value::as_bool)
                                .unwrap_or(false),
                        })
                    })
                    .collect(),
            };
        }
        return RequestBody::UrlEncoded {
            fields: array(Some(params))
                .iter()
                .filter_map(|item| {
                    Some(FormField {
                        name: str_field(item, "name")?.into(),
                        value: scalar_string(item.get("value")).unwrap_or_default(),
                        enabled: !item
                            .get("disabled")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    })
                })
                .collect(),
        };
    }
    let text = str_field(body, "text").unwrap_or_default();
    if text.is_empty() {
        RequestBody::None
    } else {
        RequestBody::Raw {
            content_type: str_field(body, "mimeType").unwrap_or("text/plain").into(),
            text: text.into(),
        }
    }
}

fn insomnia_auth(value: Option<&Value>) -> Option<AuthSpec> {
    let value = value?;
    match str_field(value, "type") {
        Some("basic") => Some(AuthSpec::Basic {
            username: scalar_string(value.get("username")).unwrap_or_default(),
            password: scalar_string(value.get("password")).unwrap_or_default(),
        }),
        Some("bearer") => Some(AuthSpec::Bearer {
            token: scalar_string(value.get("token")).unwrap_or_default(),
        }),
        Some("apikey") | Some("apiKey") => Some(AuthSpec::ApiKey {
            key: scalar_string(value.get("key")).unwrap_or_default(),
            value: scalar_string(value.get("value")).unwrap_or_default(),
            in_query: str_field(value, "addTo") == Some("query"),
        }),
        Some("oauth2") => Some(AuthSpec::OAuth2 {
            grant_type: OAuth2GrantType::ClientCredentials,
            auth_url: scalar_string(value.get("authorizationUrl")).unwrap_or_default(),
            token_url: scalar_string(value.get("accessTokenUrl")).unwrap_or_default(),
            client_id: scalar_string(value.get("clientId")).unwrap_or_default(),
            client_secret: scalar_string(value.get("clientSecret")).unwrap_or_default(),
            scope: scalar_string(value.get("scope")).unwrap_or_default(),
            username: String::new(),
            password: String::new(),
            pkce: false,
            callback_port: 0,
            client_auth: OAuth2ClientAuth::Basic,
            auth_params: Vec::new(),
            token_params: Vec::new(),
            access_token: scalar_string(value.get("accessToken")).unwrap_or_default(),
            refresh_token: String::new(),
            token_type: "Bearer".into(),
            expires_at: None,
            add_to_query: false,
        }),
        Some("none") => Some(AuthSpec::None),
        _ => None,
    }
}

fn headers_from_name_value(value: Option<&Value>, excluded: &[&str]) -> Vec<HeaderPair> {
    array(value)
        .iter()
        .filter(|item| {
            !item
                .get("disabled")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .filter_map(|item| {
            let name = str_field(item, "name")?;
            if excluded
                .iter()
                .any(|excluded| name.eq_ignore_ascii_case(excluded))
            {
                return None;
            }
            Some(HeaderPair {
                name: name.into(),
                value: scalar_string(item.get("value")).unwrap_or_default(),
                ..Default::default()
            })
        })
        .collect()
}

fn split_url_query(raw: &str) -> (String, Vec<QueryParam>) {
    let Ok(mut url) = url::Url::parse(raw) else {
        return (raw.into(), Vec::new());
    };
    let query = url
        .query_pairs()
        .map(|(name, value)| QueryParam {
            name: name.into_owned(),
            value: value.into_owned(),
            enabled: true,
            required: false,
            sync_state: None,
        })
        .collect();
    url.set_query(None);
    (url.to_string(), query)
}

fn shell_tokens(input: &str) -> anyhow::Result<Vec<String>> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut escaped = false;
    let mut characters = input.chars().peekable();
    while let Some(character) = characters.next() {
        if escaped {
            current.push(character);
            escaped = false;
            continue;
        }
        if character == '\\' && quote != Some('\'') {
            if characters.next_if_eq(&'\n').is_some() {
                continue;
            }
            if characters.next_if_eq(&'\r').is_some() {
                characters.next_if_eq(&'\n');
                continue;
            }
            escaped = true;
            continue;
        }
        if quote.is_some()
            && matches!(character, '\n' | '\r')
            && curl_quote_can_end_at_line_end(&characters)
        {
            quote = None;
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            if character == '\r' {
                characters.next_if_eq(&'\n');
            }
            continue;
        }
        if let Some(active) = quote {
            if curl_quote_closes(active, character) {
                quote = None
            } else {
                current.push(character)
            }
        } else if let Some(active) = curl_quote_kind(character) {
            quote = Some(active);
        } else if character.is_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(character);
        }
    }
    // 浏览器复制的 cURL 偶尔会丢失最后一个引号；此时参数边界已经由命令结束确定。
    if escaped {
        current.push('\\');
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    Ok(tokens)
}

fn curl_quote_kind(character: char) -> Option<char> {
    match character {
        '\'' | '‘' | '’' => Some('\''),
        '"' | '“' | '”' => Some('"'),
        _ => None,
    }
}

fn curl_quote_closes(active: char, character: char) -> bool {
    match active {
        '\'' => matches!(character, '\'' | '’'),
        '"' => matches!(character, '"' | '”'),
        _ => false,
    }
}

fn curl_quote_can_end_at_line_end(characters: &std::iter::Peekable<std::str::Chars<'_>>) -> bool {
    let lookahead = characters.clone();
    for character in lookahead {
        if character.is_whitespace() {
            continue;
        }
        return character == '-';
    }
    true
}

fn parse_json_or_yaml(content: &str) -> anyhow::Result<Value> {
    serde_json::from_str(content)
        .or_else(|_| serde_yaml::from_str(content))
        .map_err(Into::into)
}

fn array(value: Option<&Value>) -> &[Value] {
    value
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn str_field<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value.get(name).and_then(Value::as_str)
}

fn string_at<'a>(value: &'a Value, pointer: &str) -> Option<&'a str> {
    value.pointer(pointer).and_then(Value::as_str)
}

fn scalar_string(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(value) => Some(value.clone()),
        Value::Null => Some(String::new()),
        value @ (Value::Bool(_) | Value::Number(_)) => Some(value.to_string()),
        value => Some(value.to_string()),
    }
}

fn description(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(value)) => value.clone(),
        Some(value) => str_field(value, "content").unwrap_or_default().into(),
        None => String::new(),
    }
}

fn script_text(value: Option<&Value>) -> String {
    match value.and_then(|item| item.get("exec")) {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Array(lines)) => lines
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn language_content_type(language: &str) -> &'static str {
    match language {
        "json" => "application/json",
        "xml" => "application/xml",
        "javascript" => "application/javascript",
        "html" => "text/html",
        _ => "text/plain",
    }
}

fn pretty_json(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

fn url_path(value: &str) -> String {
    url::Url::parse(value)
        .map(|url| url.path().to_string())
        .unwrap_or_else(|_| value.into())
}

fn file_stem(value: &str) -> &str {
    std::path::Path::new(value)
        .file_stem()
        .and_then(|item| item.to_str())
        .unwrap_or("Import")
}

fn is_secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["secret", "token", "password", "api_key", "apikey"]
        .iter()
        .any(|needle| name.contains(needle))
}

pub fn export_postman(collection: &Collection, folders: &[FolderItem], apis: &[ApiItem]) -> Value {
    json!({
        "info": {
            "_postman_id": collection.id,
            "name": collection.name,
            "description": collection.description,
            "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
        },
        "variable": collection.variables.iter().map(|(key, value)| json!({ "key": key, "value": value })).collect::<Vec<_>>(),
        "auth": collection.auth.as_ref().and_then(postman_auth_export),
        "item": postman_export_level(&collection.id, None, folders, apis)
    })
}

fn postman_export_level(
    collection_id: &str,
    parent_id: Option<&str>,
    folders: &[FolderItem],
    apis: &[ApiItem],
) -> Vec<Value> {
    let mut nodes: Vec<(i32, Value)> = folders
        .iter()
        .filter(|folder| {
            folder.collection_id == collection_id && folder.parent_id.as_deref() == parent_id
        })
        .map(|folder| {
            (
                folder.sort,
                json!({
                    "name": folder.name,
                    "description": folder.description,
                    "item": postman_export_level(collection_id, Some(&folder.id), folders, apis)
                }),
            )
        })
        .collect();
    nodes.extend(
        apis.iter()
            .filter(|api| {
                api.collection_id == collection_id && api.folder_id.as_deref() == parent_id
            })
            .map(|api| (api.sort, postman_request_export(api))),
    );
    nodes.sort_by_key(|(sort, _)| *sort);
    nodes.into_iter().map(|(_, value)| value).collect()
}

fn postman_request_export(api: &ApiItem) -> Value {
    let events = [
        ("prerequest", api.pre_request_script.as_str()),
        ("test", api.test_script.as_str()),
    ]
    .into_iter()
    .filter(|(_, script)| !script.trim().is_empty())
    .map(|(listen, script)| {
        json!({ "listen": listen, "script": { "type": "text/javascript", "exec": script.lines().collect::<Vec<_>>() } })
    })
    .collect::<Vec<_>>();
    let headers = api
        .headers
        .iter()
        .map(|header| {
            let mut item = json!({ "key": header.name, "value": header.value, "type": "text" });
            if !header.description.is_empty() {
                item["description"] = json!(header.description);
            }
            if !header.value_type.is_empty() {
                item["valueType"] = json!(header.value_type);
            }
            item
        })
        .collect::<Vec<_>>();
    let query = api
        .query
        .iter()
        .map(|param| json!({ "key": param.name, "value": param.value, "disabled": !param.enabled }))
        .collect::<Vec<_>>();
    let request = json!({
        "method": api.method,
        "header": headers,
        "body": postman_body_export(&api.body),
        "auth": api.auth.as_ref().and_then(postman_auth_export),
        "url": { "raw": render_request_url(api), "query": query },
        "description": api.description
    });
    let responses = api
        .schema
        .as_ref()
        .map(|schema| {
            schema
                .examples
                .iter()
                .map(|example| postman_response_export(example, &request))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    json!({
        "name": api.name,
        "event": events,
        "request": request,
        "response": responses
    })
}

fn postman_response_export(example: &ApiExample, request: &Value) -> Value {
    let status = http::StatusCode::from_u16(example.status)
        .ok()
        .and_then(|status| status.canonical_reason())
        .unwrap_or("Response");
    json!({
        "name": example.name,
        "originalRequest": request,
        "status": status,
        "code": example.status,
        "_postman_previewlanguage": "json",
        "header": example.headers.iter().map(|header| {
            let mut item = json!({
                "key": header.name,
                "value": header.value,
                "type": "text"
            });
            if !header.description.is_empty() {
                item["description"] = json!(header.description);
            }
            if !header.value_type.is_empty() {
                item["valueType"] = json!(header.value_type);
            }
            item
        }).collect::<Vec<_>>(),
        "cookie": [],
        "body": example.body,
        "_pulsecap_id": example.id,
        "_pulsecap_enabled": example.enabled
    })
}

fn postman_body_export(body: &RequestBody) -> Value {
    match body {
        RequestBody::None => Value::Null,
        RequestBody::Raw { content_type, text } => json!({
            "mode": "raw",
            "raw": text,
            "options": { "raw": { "language": content_type_language(content_type) } }
        }),
        RequestBody::UrlEncoded { fields } => json!({
            "mode": "urlencoded",
            "urlencoded": fields.iter().map(|field| json!({ "key": field.name, "value": field.value, "disabled": !field.enabled })).collect::<Vec<_>>()
        }),
        RequestBody::Multipart { fields } => json!({
            "mode": "formdata",
            "formdata": fields.iter().map(|field| match field.path.as_ref() {
                Some(path) => json!({ "key": field.name, "type": "file", "src": path, "disabled": !field.enabled }),
                None => json!({ "key": field.name, "type": "text", "value": field.value, "contentType": field.content_type, "disabled": !field.enabled })
            }).collect::<Vec<_>>()
        }),
        RequestBody::Binary { path, .. } => json!({ "mode": "file", "file": { "src": path } }),
        RequestBody::GraphQl { query, variables } => json!({
            "mode": "graphql",
            "graphql": { "query": query, "variables": variables }
        }),
    }
}

fn postman_auth_export(auth: &AuthSpec) -> Option<Value> {
    match auth {
        AuthSpec::None => Some(json!({ "type": "noauth" })),
        AuthSpec::Basic { username, password } => Some(json!({
            "type": "basic",
            "basic": [{ "key": "username", "value": username }, { "key": "password", "value": password }]
        })),
        AuthSpec::Bearer { token } => Some(json!({
            "type": "bearer", "bearer": [{ "key": "token", "value": token }]
        })),
        AuthSpec::Digest { username, password } => Some(json!({
            "type": "digest",
            "digest": [
                { "key": "username", "value": username },
                { "key": "password", "value": password }
            ]
        })),
        AuthSpec::Ntlm {
            username,
            password,
            domain,
            workstation,
        } => Some(json!({
            "type": "ntlm",
            "ntlm": [
                { "key": "username", "value": username },
                { "key": "password", "value": password },
                { "key": "domain", "value": domain },
                { "key": "workstation", "value": workstation }
            ]
        })),
        AuthSpec::OAuth1 {
            consumer_key,
            consumer_secret,
            token,
            token_secret,
            signature_method,
            realm,
            add_to_query,
        } => Some(json!({
            "type": "oauth1",
            "oauth1": [
                { "key": "consumerKey", "value": consumer_key },
                { "key": "consumerSecret", "value": consumer_secret },
                { "key": "token", "value": token },
                { "key": "tokenSecret", "value": token_secret },
                { "key": "signatureMethod", "value": match signature_method {
                    OAuth1SignatureMethod::HmacSha1 => "HMAC-SHA1",
                    OAuth1SignatureMethod::HmacSha256 => "HMAC-SHA256",
                    OAuth1SignatureMethod::Plaintext => "PLAINTEXT",
                } },
                { "key": "realm", "value": realm },
                { "key": "addParamsToHeader", "value": (!add_to_query).to_string() }
            ]
        })),
        AuthSpec::OAuth2 {
            grant_type,
            auth_url,
            token_url,
            client_id,
            client_secret,
            scope,
            username,
            password,
            pkce,
            client_auth,
            access_token,
            refresh_token,
            token_type,
            add_to_query,
            ..
        } => Some(json!({
            "type": "oauth2",
            "oauth2": [
                { "key": "grant_type", "value": match grant_type {
                    OAuth2GrantType::AuthorizationCode => "authorization_code",
                    OAuth2GrantType::ClientCredentials => "client_credentials",
                    OAuth2GrantType::Password => "password_credentials",
                } },
                { "key": "authUrl", "value": auth_url },
                { "key": "accessTokenUrl", "value": token_url },
                { "key": "clientId", "value": client_id },
                { "key": "clientSecret", "value": client_secret },
                { "key": "scope", "value": scope },
                { "key": "username", "value": username },
                { "key": "password", "value": password },
                { "key": "challengeAlgorithm", "value": if *pkce { "S256" } else { "" } },
                { "key": "client_authentication", "value": match client_auth {
                    OAuth2ClientAuth::Basic => "header",
                    OAuth2ClientAuth::Body => "body",
                } },
                { "key": "accessToken", "value": access_token },
                { "key": "refreshToken", "value": refresh_token },
                { "key": "tokenType", "value": token_type },
                { "key": "addTokenTo", "value": if *add_to_query { "queryParams" } else { "header" } }
            ]
        })),
        AuthSpec::AwsSigV4 {
            access_key,
            secret_key,
            region,
            service,
            session_token,
            add_to_query,
            ..
        } => Some(json!({
            "type": "awsv4",
            "awsv4": [
                { "key": "accessKey", "value": access_key },
                { "key": "secretKey", "value": secret_key },
                { "key": "region", "value": region },
                { "key": "service", "value": service },
                { "key": "sessionToken", "value": session_token },
                { "key": "addAuthDataToQuery", "value": add_to_query.to_string() }
            ]
        })),
        AuthSpec::Hawk {
            id,
            key,
            algorithm,
            ext,
            app,
            dlg,
            include_payload_hash,
        } => Some(json!({
            "type": "hawk",
            "hawk": [
                { "key": "authId", "value": id },
                { "key": "authKey", "value": key },
                { "key": "algorithm", "value": match algorithm {
                    HawkAlgorithm::Sha1 => "sha1",
                    HawkAlgorithm::Sha256 => "sha256",
                } },
                { "key": "ext", "value": ext },
                { "key": "app", "value": app },
                { "key": "dlg", "value": dlg },
                { "key": "includePayloadHash", "value": include_payload_hash.to_string() }
            ]
        })),
        AuthSpec::ApiKey {
            key,
            value,
            in_query,
        } => Some(json!({
            "type": "apikey",
            "apikey": [
                { "key": "key", "value": key },
                { "key": "value", "value": value },
                { "key": "in", "value": if *in_query { "query" } else { "header" } }
            ]
        })),
    }
}

pub fn export_openapi(collection: &Collection, folders: &[FolderItem], apis: &[ApiItem]) -> Value {
    let mut paths = Map::new();
    let mut security_schemes = Map::new();
    for api in apis.iter().filter(|api| api.collection_id == collection.id) {
        let (_, path) = openapi_server_and_path(&api.url);
        let mut operation = Map::new();
        operation.insert("summary".into(), json!(api.name));
        operation.insert("description".into(), json!(api.description));
        operation.insert(
            "operationId".into(),
            json!(api.java_ref.as_deref().unwrap_or(&api.id)),
        );
        if let Some(folder_id) = api.folder_id.as_deref() {
            if let Some(folder) = folders.iter().find(|folder| folder.id == folder_id) {
                operation.insert("tags".into(), json!([folder.name]));
            }
        }
        let mut parameters = Vec::new();
        for name in openapi_path_parameters(&path) {
            parameters.push(json!({
                "name": name,
                "in": "path",
                "required": true,
                "schema": { "type": "string" }
            }));
        }
        for param in api.query.iter().filter(|param| param.enabled) {
            parameters.push(json!({
                "name": param.name,
                "in": "query",
                "required": param.required,
                "example": param.value,
                "schema": { "type": "string" }
            }));
        }
        for header in &api.headers {
            if !header.name.eq_ignore_ascii_case("content-type") {
                parameters.push(json!({
                    "name": header.name,
                    "in": "header",
                    "required": false,
                    "example": header.value,
                    "schema": { "type": "string" }
                }));
            }
        }
        operation.insert("parameters".into(), Value::Array(parameters));
        if let Some(request_body) = openapi_request_body(&api.body) {
            operation.insert("requestBody".into(), request_body);
        }
        operation.insert("responses".into(), openapi_responses(api));
        if let Some(auth) = api.auth.as_ref().or(collection.auth.as_ref()) {
            if !matches!(auth, AuthSpec::None) {
                // 标准 securityScheme 命名，不再用私有 pulsecapAuth
                let (scheme_name, scheme) = openapi_auth_scheme(auth);
                operation.insert("security".into(), json!([{ scheme_name: [] }]));
                security_schemes.insert(scheme_name.into(), scheme);
            }
        }
        let path_item = paths
            .entry(path)
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(path_item) = path_item.as_object_mut() {
            path_item.insert(api.method.to_ascii_lowercase(), Value::Object(operation));
        }
    }
    let server = collection
        .variables
        .get("baseUrl")
        .cloned()
        .or_else(|| {
            apis.iter()
                .find(|api| api.collection_id == collection.id)
                .map(|api| openapi_server_and_path(&api.url).0)
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_else(|| "http://localhost".into());
    let server = if server == "{{baseUrl}}" {
        "http://localhost".to_string()
    } else {
        server
    };
    let mut document = json!({
        "openapi": "3.0.3",
        "info": { "title": collection.name, "description": collection.description, "version": "1.0.0" },
        "servers": [{ "url": server }],
        "paths": paths
    });
    if !security_schemes.is_empty() {
        document["components"] = json!({ "securitySchemes": security_schemes });
    }
    document
}

fn openapi_responses(api: &ApiItem) -> Value {
    let mut response = Map::new();
    if let Some(examples) = api
        .schema
        .as_ref()
        .map(|schema| &schema.examples)
        .filter(|items| !items.is_empty())
    {
        for example in examples {
            let body = serde_json::from_str(&example.body).unwrap_or_else(|_| json!(example.body));
            let content_type = example
                .headers
                .iter()
                .find(|header| header.name.eq_ignore_ascii_case("content-type"))
                .map(|header| header.value.split(';').next().unwrap_or("application/json"))
                .unwrap_or("application/json");
            let item = response
                .entry(example.status.to_string())
                .or_insert_with(|| {
                    json!({
                        "description": format!("{} response", example.status),
                        "content": {}
                    })
                });
            let Some(content) = item.get_mut("content").and_then(Value::as_object_mut) else {
                continue;
            };
            let media = content.entry(content_type).or_insert_with(|| {
                json!({
                    "schema": openapi_schema_from_value(&body),
                    "examples": {}
                })
            });
            if let Some(values) = media.get_mut("examples").and_then(Value::as_object_mut) {
                values.insert(
                    example.id.clone(),
                    json!({ "summary": example.name, "value": body }),
                );
            }
            if !example.headers.is_empty() {
                let headers = example
                    .headers
                    .iter()
                    .filter(|header| !header.name.eq_ignore_ascii_case("content-type"))
                    .map(|header| {
                        (
                            header.name.clone(),
                            json!({ "schema": { "type": "string" }, "example": header.value }),
                        )
                    })
                    .collect::<Map<_, _>>();
                item["headers"] = Value::Object(headers);
            }
        }
        return Value::Object(response);
    }
    response.insert("description".into(), json!("Response"));
    if let Some(example) = api
        .schema
        .as_ref()
        .and_then(|schema| schema.response_example.as_deref())
        .filter(|value| !value.trim().is_empty())
    {
        let example = serde_json::from_str(example).unwrap_or_else(|_| json!(example));
        response.insert("content".into(), json!({ "application/json": { "example": example, "schema": openapi_schema_from_value(&example) } }));
    }
    json!({ "default": response })
}

/// 按 AuthSpec 精确映射标准 securityScheme；token 未必是 JWT，不硬标 bearerFormat。
///
/// @author duanwei
fn openapi_auth_scheme(auth: &AuthSpec) -> (&'static str, Value) {
    match auth {
        AuthSpec::Basic { .. } => ("basicAuth", json!({ "type": "http", "scheme": "basic" })),
        AuthSpec::Bearer { .. } | AuthSpec::OAuth2 { .. } => {
            ("bearerAuth", json!({ "type": "http", "scheme": "bearer" }))
        }
        AuthSpec::ApiKey { key, in_query, .. } => (
            "apiKeyAuth",
            json!({ "type": "apiKey", "name": key, "in": if *in_query { "query" } else { "header" } }),
        ),
        _ => (
            "apiKeyAuth",
            json!({ "type": "apiKey", "name": "Authorization", "in": "header" }),
        ),
    }
}

fn openapi_schema_from_value(value: &Value) -> Value {
    match value {
        Value::Object(values) => {
            let mut properties = Map::new();
            let mut required = Vec::new();
            for (name, value) in values {
                properties.insert(name.clone(), openapi_schema_from_value(value));
                if !value.is_null() {
                    required.push(name.clone());
                }
            }
            let mut schema = json!({ "type": "object", "properties": properties });
            if !required.is_empty() {
                schema["required"] = json!(required);
            }
            schema
        }
        Value::Array(values) => {
            json!({ "type": "array", "items": values.first().map(openapi_schema_from_value).unwrap_or_else(|| json!({})) })
        }
        Value::Bool(_) => json!({ "type": "boolean" }),
        Value::Number(number) if number.is_i64() || number.is_u64() => json!({ "type": "integer" }),
        Value::Number(_) => json!({ "type": "number" }),
        _ => json!({ "type": "string" }),
    }
}

fn openapi_path_parameters(path: &str) -> Vec<String> {
    let mut parameters = Vec::new();
    let mut remaining = path;
    while let Some(start) = remaining.find('{') {
        remaining = &remaining[start + 1..];
        let Some(end) = remaining.find('}') else {
            break;
        };
        let name = &remaining[..end];
        if !name.is_empty() && !parameters.iter().any(|item| item == name) {
            parameters.push(name.to_string());
        }
        remaining = &remaining[end + 1..];
    }
    parameters
}

fn openapi_request_body(body: &RequestBody) -> Option<Value> {
    match body {
        RequestBody::None => None,
        RequestBody::Raw { content_type, text } => {
            let example = if content_type.contains("json") {
                serde_json::from_str(text).unwrap_or_else(|_| json!(text))
            } else {
                json!(text)
            };
            let mut content = Map::new();
            content.insert(
                content_type.clone(),
                json!({ "example": example, "schema": openapi_schema_from_value(&example) }),
            );
            Some(json!({ "content": content }))
        }
        RequestBody::UrlEncoded { fields } => Some(json!({
            "content": { "application/x-www-form-urlencoded": { "example": fields.iter().filter(|field| field.enabled).map(|field| (field.name.clone(), Value::String(field.value.clone()))).collect::<Map<_, _>>() } }
        })),
        RequestBody::Multipart { fields } => Some(json!({
            "content": { "multipart/form-data": { "example": fields.iter().filter(|field| field.enabled).map(|field| (field.name.clone(), Value::String(field.path.clone().unwrap_or_else(|| field.value.clone())))).collect::<Map<_, _>>() } }
        })),
        RequestBody::Binary { .. } => Some(json!({
            "content": { "application/octet-stream": { "schema": { "type": "string", "format": "binary" } } }
        })),
        RequestBody::GraphQl { query, variables } => Some(json!({
            "content": { "application/json": { "example": { "query": query, "variables": serde_json::from_str::<Value>(variables).unwrap_or_else(|_| json!({})) } } }
        })),
    }
}

fn openapi_server_and_path(raw: &str) -> (String, String) {
    let replaced = raw.replace("{{baseUrl}}", "http://pulsecap.local");
    match url::Url::parse(&replaced) {
        Ok(url) => {
            let server = if raw.contains("{{baseUrl}}") {
                "{{baseUrl}}".into()
            } else {
                let host = url.host_str().unwrap_or("localhost");
                match url.port() {
                    Some(port) => format!("{}://{host}:{port}", url.scheme()),
                    None => format!("{}://{host}", url.scheme()),
                }
            };
            (server, url.path().replace("%7B", "{").replace("%7D", "}"))
        }
        Err(_) => (String::new(), raw.split('?').next().unwrap_or(raw).into()),
    }
}

pub fn export_curl(api: &ApiItem) -> String {
    let mut parts = vec!["curl".to_string(), "--request".into(), api.method.clone()];
    // 物化可静态求值的认证，导出命令可直接复现请求；OAuth 等交互式认证无法导出
    if let Some(auth) = &api.auth {
        match auth {
            crate::workspace::http_client::AuthSpec::Basic { username, password } => {
                parts.push("--user".into());
                parts.push(shell_quote(&format!("{username}:{password}")));
            }
            crate::workspace::http_client::AuthSpec::Bearer { token } => {
                parts.push("--header".into());
                parts.push(shell_quote(&format!("Authorization: Bearer {token}")));
            }
            crate::workspace::http_client::AuthSpec::ApiKey {
                key,
                value,
                in_query: false,
            } => {
                parts.push("--header".into());
                parts.push(shell_quote(&format!("{key}: {value}")));
            }
            // in_query 的 ApiKey 由 URL query 承载，不在 header 重复
            crate::workspace::http_client::AuthSpec::ApiKey { .. } => {}
            _ => {}
        }
    }
    for header in &api.headers {
        parts.push("--header".into());
        parts.push(shell_quote(&format!("{}: {}", header.name, header.value)));
    }
    match &api.body {
        RequestBody::Raw { content_type, text } => {
            if !api
                .headers
                .iter()
                .any(|header| header.name.eq_ignore_ascii_case("content-type"))
            {
                parts.push("--header".into());
                parts.push(shell_quote(&format!("Content-Type: {content_type}")));
            }
            parts.push("--data-raw".into());
            parts.push(shell_quote(text));
        }
        RequestBody::UrlEncoded { fields } => {
            for field in fields.iter().filter(|field| field.enabled) {
                parts.push("--data-urlencode".into());
                parts.push(shell_quote(&format!("{}={}", field.name, field.value)));
            }
        }
        RequestBody::Multipart { fields } => {
            for field in fields.iter().filter(|field| field.enabled) {
                parts.push("--form".into());
                let value = field
                    .path
                    .as_ref()
                    .map(|path| format!("@{path}"))
                    .unwrap_or_else(|| field.value.clone());
                parts.push(shell_quote(&format!("{}={value}", field.name)));
            }
        }
        RequestBody::Binary { path, .. } => {
            parts.push("--data-binary".into());
            parts.push(shell_quote(&format!("@{path}")));
        }
        RequestBody::GraphQl { query, variables } => {
            parts.push("--header".into());
            parts.push(shell_quote("Content-Type: application/json"));
            parts.push("--data-raw".into());
            parts.push(shell_quote(&json!({ "query": query, "variables": serde_json::from_str::<Value>(variables).unwrap_or_else(|_| json!({})) }).to_string()));
        }
        RequestBody::None => {}
    }
    parts.push(shell_quote(&render_request_url(api)));
    parts.join(" ")
}

pub fn render_request_url(api: &ApiItem) -> String {
    let mut url = api.url.clone();
    let enabled = api.query.iter().filter(|param| param.enabled);
    let query = enabled
        .map(|param| {
            format!(
                "{}={}",
                url::form_urlencoded::byte_serialize(param.name.as_bytes()).collect::<String>(),
                url::form_urlencoded::byte_serialize(param.value.as_bytes()).collect::<String>()
            )
        })
        .collect::<Vec<_>>()
        .join("&");
    if !query.is_empty() {
        url.push(if url.contains('?') { '&' } else { '?' });
        url.push_str(&query);
    }
    url
}

fn content_type_language(content_type: &str) -> &'static str {
    if content_type.contains("json") {
        "json"
    } else if content_type.contains("xml") {
        "xml"
    } else if content_type.contains("javascript") {
        "javascript"
    } else if content_type.contains("html") {
        "html"
    } else {
        "text"
    }
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insomnia_folder_without_id_returns_import_error() {
        let content = json!({
            "resources": [{
                "_type": "request_group",
                "name": "broken"
            }]
        })
        .to_string();
        let mut data = WorkspaceData::default();

        let error = import_into(&mut data, ImportFormat::Insomnia, "broken.json", &content)
            .expect_err("missing folder id must be rejected");

        assert!(error.to_string().contains("_id"));
        assert!(data.folders.is_empty());
    }

    #[test]
    fn openapi_missing_ref_returns_import_error() {
        let content = json!({
            "openapi": "3.0.3",
            "info": { "title": "missing ref" },
            "paths": {
                "/x": {
                    "get": {
                        "responses": {
                            "200": {
                                "description": "ok",
                                "content": {
                                    "application/json": {
                                        "schema": { "$ref": "#/components/schemas/Missing" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        })
        .to_string();
        let mut data = WorkspaceData::default();

        let error = import_into(&mut data, ImportFormat::OpenApi, "missing.json", &content)
            .expect_err("missing local refs must be rejected");

        assert!(error.to_string().contains("目标不存在"));
        assert!(data.apis.is_empty());
    }

    #[test]
    fn openapi_all_of_cycle_returns_import_error() {
        let content = json!({
            "openapi": "3.0.3",
            "info": { "title": "cycle" },
            "paths": {
                "/x": {
                    "get": {
                        "responses": {
                            "200": {
                                "description": "ok",
                                "content": {
                                    "application/json": {
                                        "schema": { "$ref": "#/components/schemas/A" }
                                    }
                                }
                            }
                        }
                    }
                }
            },
            "components": {
                "schemas": {
                    "A": { "allOf": [{ "$ref": "#/components/schemas/A" }] }
                }
            }
        })
        .to_string();
        let mut data = WorkspaceData::default();

        let error = import_into(&mut data, ImportFormat::OpenApi, "cycle.json", &content)
            .expect_err("cyclic allOf must be rejected");

        assert!(error.to_string().contains("循环"));
        assert!(data.apis.is_empty());
    }

    #[test]
    fn openapi_literal_refs_in_example_and_default_are_not_schema() {
        let example_ref = "#/paths/~1example/get/responses/200/content/application~1json/example";
        let default_ref =
            "#/paths/~1default/get/responses/200/content/application~1json/schema/default";
        let content = json!({
            "openapi": "3.0.3",
            "info": { "title": "literal refs" },
            "paths": {
                "/example": {
                    "get": {
                        "responses": {
                            "200": {
                                "description": "ok",
                                "content": {
                                    "application/json": {
                                        "schema": { "type": "object" },
                                        "example": {
                                            "$ref": example_ref,
                                            "allOf": [{ "$ref": example_ref }]
                                        }
                                    }
                                }
                            }
                        }
                    }
                },
                "/default": {
                    "get": {
                        "responses": {
                            "200": {
                                "description": "ok",
                                "content": {
                                    "application/json": {
                                        "schema": {
                                            "type": "object",
                                            "default": {
                                                "$ref": default_ref,
                                                "allOf": [{ "$ref": default_ref }]
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        })
        .to_string();
        let mut data = WorkspaceData::default();

        let result = import_into(&mut data, ImportFormat::OpenApi, "literal.json", &content)
            .expect("business JSON literals must not be resolved as schemas");

        assert_eq!(result.requests, 2);
        assert_eq!(data.apis.len(), 2);
    }

    #[test]
    fn openapi_shared_branching_refs_are_not_preexpanded_exponentially() {
        let mut schemas = Map::new();
        for level in 0..24 {
            let next = format!("#/components/schemas/S{}", level + 1);
            schemas.insert(
                format!("S{level}"),
                json!({ "allOf": [{ "$ref": next.clone() }, { "$ref": next }] }),
            );
        }
        schemas.insert(
            "S24".into(),
            json!({ "type": "object", "properties": { "value": { "type": "string" } } }),
        );
        let content = json!({
            "openapi": "3.0.3",
            "info": { "title": "shared refs" },
            "paths": {
                "/x": {
                    "get": {
                        "responses": {
                            "200": {
                                "description": "ok",
                                "content": {
                                    "application/json": {
                                        "schema": { "$ref": "#/components/schemas/S0" }
                                    }
                                }
                            }
                        }
                    }
                }
            },
            "components": { "schemas": schemas }
        })
        .to_string();
        let mut data = WorkspaceData::default();

        import_into(&mut data, ImportFormat::OpenApi, "shared.json", &content)
            .expect("shared acyclic refs must import without exponential pre-expansion");

        let example = data.apis[0]
            .schema
            .as_ref()
            .and_then(|schema| schema.response_example.as_deref())
            .unwrap_or_default();
        assert!(example.contains("\"value\""));
    }
}
