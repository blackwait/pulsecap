//! 从集合生成可离线查看的 Markdown / HTML 文档。

use crate::workspace::http_client::RequestBody;
use crate::workspace::model::{ApiItem, Collection, FieldDoc, FolderItem};
use crate::workspace::transfer;

pub fn markdown(collection: &Collection, folders: &[FolderItem], apis: &[ApiItem]) -> String {
    let mut out = format!("# {}\n\n{}\n\n", collection.name, collection.description);
    let mut sorted = apis.to_vec();
    sorted.sort_by_key(|api| (folder_path(folders, api.folder_id.as_deref()), api.sort));
    for api in &sorted {
        let folder = folder_path(folders, api.folder_id.as_deref());
        out.push_str(&format!("## {} {}\n\n", api.method, api.name));
        if !folder.is_empty() {
            out.push_str(&format!("**分组：** {folder}\n\n"));
        }
        out.push_str(&format!(
            "**URL：** `{}`\n\n{}\n\n",
            api.url, api.description
        ));
        append_pairs(
            &mut out,
            "Query 参数",
            api.query
                .iter()
                .filter(|item| item.enabled)
                .map(|item| (item.name.as_str(), item.value.as_str())),
        );
        append_pairs(
            &mut out,
            "请求头",
            api.headers
                .iter()
                .map(|item| (item.name.as_str(), item.value.as_str())),
        );
        append_body(&mut out, api);
        if let Some(schema) = &api.schema {
            append_fields(&mut out, "请求字段", &schema.request_fields);
            append_fields(&mut out, "响应字段", &schema.response_fields);
        }
        out.push_str("### 请求示例\n\n```bash\n");
        out.push_str(&transfer::export_curl(api));
        out.push_str("\n```\n\n");
        if let Some(schema) = &api.schema {
            for example in schema.examples.iter().filter(|item| item.enabled) {
                out.push_str(&format!(
                    "### 响应示例：{}\n\n```json\n{}\n```\n\n",
                    example.name, example.body
                ));
            }
            if schema.examples.iter().all(|item| !item.enabled) {
                if let Some(body) = response_example(api) {
                    out.push_str("### 响应示例\n\n```json\n");
                    out.push_str(body);
                    out.push_str("\n```\n\n");
                }
            }
        }
    }
    out
}

pub fn html(collection: &Collection, folders: &[FolderItem], apis: &[ApiItem]) -> String {
    let source = markdown(collection, folders, apis);
    let mut body = String::new();
    let mut in_code = false;
    let mut table_open = false;
    for line in source.lines() {
        if line.starts_with("```") {
            if table_open {
                body.push_str("</tbody></table>");
                table_open = false;
            }
            body.push_str(if in_code {
                "</code></pre>"
            } else {
                "<pre><code>"
            });
            in_code = !in_code;
        } else if in_code {
            body.push_str(&escape(line));
            body.push('\n');
        } else if let Some(value) = line.strip_prefix("# ") {
            body.push_str(&format!("<h1>{}</h1>", escape(value)));
        } else if let Some(value) = line.strip_prefix("## ") {
            body.push_str(&format!("<h2>{}</h2>", escape(value)));
        } else if let Some(value) = line.strip_prefix("### ") {
            body.push_str(&format!("<h3>{}</h3>", escape(value)));
        } else if line.starts_with('|') {
            let cells = split_table_cells(line);
            if cells
                .iter()
                .all(|cell| cell.chars().all(|ch| ch == '-' || ch == ':' || ch == ' '))
            {
                continue;
            }
            if !table_open {
                body.push_str("<table><tbody>");
                table_open = true;
            }
            body.push_str("<tr>");
            for cell in cells {
                // 还原生成端转义的 \|，再渲染
                body.push_str(&format!("<td>{}</td>", inline_markup(&cell.replace("\\|", "|"))));
            }
            body.push_str("</tr>");
        } else if !line.trim().is_empty() {
            if table_open {
                body.push_str("</tbody></table>");
                table_open = false;
            }
            body.push_str(&format!("<p>{}</p>", inline_markup(line)));
        }
    }
    if table_open {
        body.push_str("</tbody></table>");
    }
    format!(
        "<!doctype html><html lang=\"zh-CN\"><meta charset=\"utf-8\"><title>{}</title><style>{}</style><body>{}</body></html>",
        escape(&collection.name),
        "body{max-width:980px;margin:32px auto;padding:0 24px;background:#fff;color:#202124;font:14px/1.6 system-ui}h1,h2{border-bottom:1px solid #ddd;padding-bottom:8px}h2{margin-top:40px}pre{overflow:auto;background:#f5f6f7;border:1px solid #ddd;padding:12px}code{font-family:ui-monospace,monospace}table{width:100%;border-collapse:collapse;margin:12px 0}td{border:1px solid #ddd;padding:6px 8px;vertical-align:top}tr:first-child{background:#f5f6f7;font-weight:600}p{white-space:pre-wrap}",
        body
    )
}

fn append_body(out: &mut String, api: &ApiItem) {
    match &api.body {
        RequestBody::None => {}
        RequestBody::Raw { content_type, text } => {
            out.push_str(&format!(
                "### 请求 Body\n\n```{}\n{}\n```\n\n",
                code_language(content_type),
                text
            ));
        }
        RequestBody::UrlEncoded { fields } => append_pairs(
            out,
            "请求 Body",
            fields
                .iter()
                .filter(|item| item.enabled)
                .map(|item| (item.name.as_str(), item.value.as_str())),
        ),
        RequestBody::Multipart { fields } => {
            append_pairs(
                out,
                "Multipart Body",
                fields.iter().filter(|item| item.enabled).map(|item| {
                    (
                        item.name.as_str(),
                        item.path.as_deref().unwrap_or(item.value.as_str()),
                    )
                }),
            );
        }
        RequestBody::Binary { path, content_type } => {
            out.push_str(&format!(
                "### 请求 Body\n\n- 类型：binary\n- 文件：`{path}`\n- Content-Type：`{}`\n\n",
                content_type
                    .as_deref()
                    .unwrap_or("application/octet-stream")
            ));
        }
        RequestBody::GraphQl { query, variables } => {
            out.push_str(&format!(
                "### GraphQL Body\n\n```graphql\n{query}\n```\n\n```json\n{variables}\n```\n\n"
            ));
        }
    }
}

fn code_language(content_type: &str) -> &'static str {
    if content_type.contains("json") {
        "json"
    } else if content_type.contains("xml") {
        "xml"
    } else if content_type.contains("html") {
        "html"
    } else if content_type.contains("javascript") {
        "javascript"
    } else {
        "text"
    }
}

fn append_pairs<'a>(
    out: &mut String,
    title: &str,
    values: impl Iterator<Item = (&'a str, &'a str)>,
) {
    let values = values.collect::<Vec<_>>();
    if values.is_empty() {
        return;
    }
    out.push_str(&format!("### {title}\n\n| 名称 | 值 |\n|---|---|\n"));
    for (name, value) in values {
        out.push_str(&format!("| {} | {} |\n", table(name), table(value)));
    }
    out.push('\n');
}

fn append_fields(out: &mut String, title: &str, fields: &[FieldDoc]) {
    if fields.is_empty() {
        return;
    }
    out.push_str(&format!(
        "### {title}\n\n| 字段 | Java 类型 | 必填 | 说明 | 约束 |\n|---|---|---|---|---|\n"
    ));
    for field in fields {
        let enums = field
            .enum_values
            .iter()
            .map(|item| format!("{}={}", item.code, item.name))
            .collect::<Vec<_>>()
            .join(", ");
        let description = if enums.is_empty() {
            field.doc.clone()
        } else {
            format!("{}；{}", field.doc, enums)
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            table(&field.path),
            table(&field.java_type),
            if field.required { "是" } else { "否" },
            table(&description),
            table(&field.constraints.join("；")),
        ));
    }
    out.push('\n');
}

fn response_example(api: &ApiItem) -> Option<&str> {
    let schema = api.schema.as_ref()?;
    schema
        .examples
        .iter()
        .find(|item| item.enabled)
        .map(|item| item.body.as_str())
        .or(schema.response_example.as_deref())
}

fn folder_path(folders: &[FolderItem], id: Option<&str>) -> String {
    let mut current = id;
    let mut names = Vec::new();
    for _ in 0..32 {
        let Some(folder) = current.and_then(|value| folders.iter().find(|item| item.id == value))
        else {
            break;
        };
        names.push(folder.name.clone());
        current = folder.parent_id.as_deref();
    }
    names.reverse();
    names.join(" / ")
}

fn table(value: &str) -> String {
    value.replace('|', "\\|").replace('\n', "<br>")
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// 按 `|` 切分表格行，识别生成端的 `\|` 转义（`\|` 不当分隔符）。
///
/// @author duanwei
fn split_table_cells(line: &str) -> Vec<String> {
    let chars: Vec<char> = line.trim_matches('|').chars().collect();
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '\\' && chars.get(index + 1) == Some(&'|') {
            current.push('\\');
            current.push('|');
            index += 2;
            continue;
        }
        if ch == '|' {
            cells.push(current.trim().to_string());
            current = String::new();
        } else {
            current.push(ch);
        }
        index += 1;
    }
    cells.push(current.trim().to_string());
    cells
}

fn inline_markup(value: &str) -> String {
    escape(value).replace("**", "").replace('`', "")
}
