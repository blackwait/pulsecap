//! 将工作台接口转换为常见客户端的请求代码片段。

use crate::workspace::http_client::{MultipartField, RequestBody};
use crate::workspace::model::ApiItem;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct CodeSnippet {
    pub id: String,
    pub name: String,
    pub code: String,
}

struct RequestData {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
    file_body: Option<FileBody>,
}

enum FileBody {
    Multipart(Vec<MultipartField>),
    Binary { path: String },
}

#[derive(Clone, Copy)]
enum WrapperLanguage {
    Shell,
    JavaScript,
    Python,
    Java,
    Kotlin,
    CSharp,
    Go,
    Php,
    Ruby,
    Swift,
    Rust,
    Dart,
    PowerShell,
    C,
    ObjectiveC,
    R,
}

pub fn generate(api: &ApiItem) -> Vec<CodeSnippet> {
    let data = request_data(api);
    vec![
        snippet("curl", "cURL", curl(&data)),
        snippet(
            "httpie",
            "HTTPie",
            file_aware(&data, WrapperLanguage::Shell, httpie),
        ),
        snippet(
            "wget",
            "Wget",
            file_aware(&data, WrapperLanguage::Shell, wget),
        ),
        snippet(
            "javascript_fetch",
            "JavaScript Fetch",
            file_aware(&data, WrapperLanguage::JavaScript, javascript_fetch),
        ),
        snippet(
            "javascript_axios",
            "JavaScript Axios",
            file_aware(&data, WrapperLanguage::JavaScript, javascript_axios),
        ),
        snippet(
            "node_https",
            "Node.js https",
            file_aware(&data, WrapperLanguage::JavaScript, node_https),
        ),
        snippet(
            "python_requests",
            "Python Requests",
            file_aware(&data, WrapperLanguage::Python, python_requests),
        ),
        snippet(
            "python_http_client",
            "Python http.client",
            file_aware(&data, WrapperLanguage::Python, python_http_client),
        ),
        snippet(
            "java_http_client",
            "Java HttpClient",
            file_aware(&data, WrapperLanguage::Java, java_http_client),
        ),
        snippet(
            "java_okhttp",
            "Java OkHttp",
            file_aware(&data, WrapperLanguage::Java, java_okhttp),
        ),
        snippet(
            "kotlin_okhttp",
            "Kotlin OkHttp",
            file_aware(&data, WrapperLanguage::Kotlin, kotlin_okhttp),
        ),
        snippet(
            "csharp_http_client",
            "C# HttpClient",
            file_aware(&data, WrapperLanguage::CSharp, csharp_http_client),
        ),
        snippet(
            "go_net_http",
            "Go net/http",
            file_aware(&data, WrapperLanguage::Go, go_net_http),
        ),
        snippet(
            "php_curl",
            "PHP cURL",
            file_aware(&data, WrapperLanguage::Php, php_curl),
        ),
        snippet(
            "ruby_net_http",
            "Ruby Net::HTTP",
            file_aware(&data, WrapperLanguage::Ruby, ruby_net_http),
        ),
        snippet(
            "swift_urlsession",
            "Swift URLSession",
            file_aware(&data, WrapperLanguage::Swift, swift_urlsession),
        ),
        snippet(
            "rust_reqwest",
            "Rust reqwest",
            file_aware(&data, WrapperLanguage::Rust, rust_reqwest),
        ),
        snippet(
            "dart_http",
            "Dart http",
            file_aware(&data, WrapperLanguage::Dart, dart_http),
        ),
        snippet(
            "powershell_invoke_rest_method",
            "PowerShell Invoke-RestMethod",
            file_aware(&data, WrapperLanguage::PowerShell, powershell),
        ),
        snippet(
            "c_libcurl",
            "C libcurl",
            file_aware(&data, WrapperLanguage::C, c_libcurl),
        ),
        snippet(
            "objective_c_urlsession",
            "Objective-C URLSession",
            file_aware(&data, WrapperLanguage::ObjectiveC, objective_c),
        ),
        snippet(
            "r_httr",
            "R httr",
            file_aware(&data, WrapperLanguage::R, r_httr),
        ),
    ]
}

fn snippet(id: &str, name: &str, code: String) -> CodeSnippet {
    CodeSnippet {
        id: id.into(),
        name: name.into(),
        code,
    }
}

fn request_data(api: &ApiItem) -> RequestData {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    for query in api
        .query
        .iter()
        .filter(|query| query.enabled && !query.name.is_empty())
    {
        serializer.append_pair(&query.name, &query.value);
    }
    let encoded_query = serializer.finish();
    let mut url = api.url.clone();
    if !encoded_query.is_empty() {
        let fragment = url.find('#').map(|index| url.split_off(index));
        let separator = if url.contains('?') { '&' } else { '?' };
        url.push(separator);
        url.push_str(&encoded_query);
        if let Some(fragment) = fragment {
            url.push_str(&fragment);
        }
    }

    let mut headers = api
        .headers
        .iter()
        .filter(|header| !header.name.trim().is_empty())
        .map(|header| (header.name.clone(), header.value.clone()))
        .collect::<Vec<_>>();
    let mut file_body = None;
    let (body, content_type) = match &api.body {
        RequestBody::Raw { content_type, text } => (
            Some(text.clone()),
            (!content_type.is_empty()).then_some(content_type.as_str()),
        ),
        RequestBody::UrlEncoded { fields } => {
            let mut serializer = url::form_urlencoded::Serializer::new(String::new());
            for field in fields
                .iter()
                .filter(|field| field.enabled && !field.name.is_empty())
            {
                serializer.append_pair(&field.name, &field.value);
            }
            (
                Some(serializer.finish()),
                Some("application/x-www-form-urlencoded"),
            )
        }
        RequestBody::GraphQl { query, variables } => {
            let variables = serde_json::from_str::<serde_json::Value>(variables)
                .unwrap_or_else(|_| serde_json::json!({}));
            let body = serde_json::json!({ "query": query, "variables": variables });
            (
                Some(serde_json::to_string(&body).unwrap_or_default()),
                Some("application/json"),
            )
        }
        RequestBody::Multipart { fields } => {
            file_body = Some(FileBody::Multipart(
                fields
                    .iter()
                    .filter(|field| field.enabled && !field.name.is_empty())
                    .cloned()
                    .collect(),
            ));
            (None, None)
        }
        RequestBody::Binary { path, content_type } => {
            file_body = Some(FileBody::Binary { path: path.clone() });
            (
                None,
                content_type.as_deref().or(Some("application/octet-stream")),
            )
        }
        RequestBody::None => (None, None),
    };
    if let Some(content_type) = content_type {
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        {
            headers.push(("Content-Type".into(), content_type.into()));
        }
    }

    RequestData {
        method: api.method.trim().to_ascii_uppercase(),
        url,
        headers,
        body,
        file_body,
    }
}

fn file_aware(
    data: &RequestData,
    language: WrapperLanguage,
    regular: fn(&RequestData) -> String,
) -> String {
    if data.file_body.is_some() {
        external_curl(data, language)
    } else {
        regular(data)
    }
}

fn render(template: &str, values: &[(&str, String)]) -> String {
    let mut output = String::with_capacity(template.len());
    let mut offset = 0;
    while offset < template.len() {
        let remaining = &template[offset..];
        if let Some((key, value)) = values.iter().find(|(key, _)| remaining.starts_with(key)) {
            output.push_str(value);
            offset += key.len();
        } else if let Some(character) = remaining.chars().next() {
            output.push(character);
            offset += character.len_utf8();
        }
    }
    output
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into())
}

fn shell_string(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn powershell_string(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn ruby_string(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn php_string(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn c_string(value: &str) -> String {
    json_string(value)
}

fn content_type(data: &RequestData) -> &str {
    data.headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map(|(_, value)| value.as_str())
        .unwrap_or("text/plain")
}

fn curl_args(data: &RequestData) -> Vec<String> {
    let multipart = matches!(data.file_body.as_ref(), Some(FileBody::Multipart(_)));
    let mut args = vec!["--request".into(), data.method.clone()];
    for (name, value) in &data.headers {
        // cURL 必须自行添加 multipart boundary，不能复用不完整的 Content-Type。
        if multipart && name.eq_ignore_ascii_case("content-type") {
            continue;
        }
        args.push("--header".into());
        args.push(format!("{name}: {value}"));
    }
    match data.file_body.as_ref() {
        Some(FileBody::Binary { path }) => {
            args.push("--data-binary".into());
            args.push(format!("@{path}"));
        }
        Some(FileBody::Multipart(fields)) => {
            for field in fields {
                match field.path.as_deref() {
                    Some(path) => {
                        args.push("--form".into());
                        let mut value = format!("{}=@{path}", field.name);
                        if let Some(content_type) = field
                            .content_type
                            .as_deref()
                            .filter(|value| !value.trim().is_empty())
                        {
                            value.push_str(";type=");
                            value.push_str(content_type);
                        }
                        args.push(value);
                    }
                    None => {
                        args.push("--form-string".into());
                        args.push(format!("{}={}", field.name, field.value));
                    }
                }
            }
        }
        None => {
            if let Some(body) = &data.body {
                args.push("--data-raw".into());
                args.push(body.clone());
            }
        }
    }
    args.push(data.url.clone());
    args
}

fn external_curl(data: &RequestData, language: WrapperLanguage) -> String {
    let args = curl_args(data);
    let js_args = args
        .iter()
        .map(|value| json_string(value))
        .collect::<Vec<_>>();
    let note =
        "File bodies are streamed by cURL so multipart boundaries and binary bytes stay intact.";
    match language {
        WrapperLanguage::Shell => format!("# {note}\n{}", curl(data)),
        WrapperLanguage::JavaScript => format!(
            "// {note}\nimport {{ spawnSync }} from \"node:child_process\";\n\nconst result = spawnSync(\"curl\", [{}], {{ stdio: \"inherit\" }});\nif (result.error) throw result.error;\nprocess.exitCode = result.status ?? 1;",
            js_args.join(", ")
        ),
        WrapperLanguage::Python => format!(
            "# {note}\nimport subprocess\n\nsubprocess.run([\"curl\", {}], check=True)",
            js_args.join(", ")
        ),
        WrapperLanguage::Java => format!(
            "// {note}\nimport java.util.Arrays;\n\nProcess process = new ProcessBuilder(Arrays.asList(\"curl\", {}))\n    .inheritIO()\n    .start();\nif (process.waitFor() != 0) throw new IllegalStateException(\"cURL request failed\");",
            js_args.join(", ")
        ),
        WrapperLanguage::Kotlin => format!(
            "// {note}\nval process = ProcessBuilder(listOf(\"curl\", {}))\n    .inheritIO()\n    .start()\ncheck(process.waitFor() == 0) {{ \"cURL request failed\" }}",
            js_args.join(", ")
        ),
        WrapperLanguage::CSharp => format!(
            "// {note}\nusing System;\nusing System.Diagnostics;\n\nvar start = new ProcessStartInfo(\"curl\") {{ UseShellExecute = false }};\n{}\nusing var process = Process.Start(start) ?? throw new InvalidOperationException(\"Unable to start cURL\");\nawait process.WaitForExitAsync();\nif (process.ExitCode != 0) throw new InvalidOperationException(\"cURL request failed\");",
            args.iter()
                .map(|value| format!("start.ArgumentList.Add({});", c_string(value)))
                .collect::<Vec<_>>()
                .join("\n")
        ),
        WrapperLanguage::Go => format!(
            "// {note}\npackage main\n\nimport (\n    \"os\"\n    \"os/exec\"\n)\n\nfunc main() {{\n    command := exec.Command(\"curl\", {})\n    command.Stdout = os.Stdout\n    command.Stderr = os.Stderr\n    if err := command.Run(); err != nil {{ panic(err) }}\n}}",
            js_args.join(", ")
        ),
        WrapperLanguage::Php => format!(
            "<?php\n// {note}\n$arguments = [{}];\n$command = implode(' ', array_map('escapeshellarg', array_merge(['curl'], $arguments)));\npassthru($command, $exitCode);\nif ($exitCode !== 0) {{ throw new RuntimeException('cURL request failed'); }}",
            args.iter()
                .map(|value| php_string(value))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        WrapperLanguage::Ruby => format!(
            "# {note}\narguments = [{}]\nabort('cURL request failed') unless system('curl', *arguments)",
            args.iter()
                .map(|value| ruby_string(value))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        WrapperLanguage::Swift => format!(
            "// {note}\nimport Foundation\n\nlet process = Process()\nprocess.executableURL = URL(fileURLWithPath: \"/usr/bin/env\")\nprocess.arguments = [\"curl\", {}]\ntry process.run()\nprocess.waitUntilExit()\nprecondition(process.terminationStatus == 0, \"cURL request failed\")",
            js_args.join(", ")
        ),
        WrapperLanguage::Rust => format!(
            "// {note}\nuse std::process::Command;\n\nfn main() -> Result<(), Box<dyn std::error::Error>> {{\n    let status = Command::new(\"curl\").args([{}]).status()?;\n    if !status.success() {{ return Err(\"cURL request failed\".into()); }}\n    Ok(())\n}}",
            js_args.join(", ")
        ),
        WrapperLanguage::Dart => format!(
            "// {note}\nimport 'dart:io';\n\nFuture<void> main() async {{\n  final process = await Process.start('curl', [{}], mode: ProcessStartMode.inheritStdio);\n  if (await process.exitCode != 0) throw ProcessException('curl', const [], 'request failed');\n}}",
            js_args.join(", ")
        ),
        WrapperLanguage::PowerShell => format!(
            "# {note}\n$arguments = @({})\n& curl.exe @arguments\nif ($LASTEXITCODE -ne 0) {{ throw 'cURL request failed' }}",
            args.iter()
                .map(|value| powershell_string(value))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        WrapperLanguage::C => format!(
            "/* {note} */\n#include <unistd.h>\n\nint main(void) {{\n    char *arguments[] = {{ \"curl\", {}, NULL }};\n    execvp(arguments[0], arguments);\n    return 1;\n}}",
            js_args.join(", ")
        ),
        WrapperLanguage::ObjectiveC => format!(
            "// {note}\n#import <Foundation/Foundation.h>\n\nNSTask *task = [[NSTask alloc] init];\ntask.launchPath = @\"/usr/bin/env\";\ntask.arguments = @[@\"curl\", {}];\n[task launch];\n[task waitUntilExit];\nif (task.terminationStatus != 0) @throw [NSException exceptionWithName:@\"RequestError\" reason:@\"cURL request failed\" userInfo:nil];",
            js_args
                .iter()
                .map(|value| format!("@{value}"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        WrapperLanguage::R => format!(
            "# {note}\nstatus <- system2(\"curl\", args = c({}))\nif (status != 0) stop(\"cURL request failed\")",
            js_args.join(", ")
        ),
    }
}

fn curl(data: &RequestData) -> String {
    let mut parts = vec!["curl".to_string()];
    parts.extend(
        curl_args(data)
            .into_iter()
            .map(|value| shell_string(&value)),
    );
    parts.join(" \\\n  ")
}

fn httpie(data: &RequestData) -> String {
    let mut parts = vec![
        "http".to_string(),
        data.method.clone(),
        shell_string(&data.url),
    ];
    parts.extend(
        data.headers
            .iter()
            .map(|(name, value)| shell_string(&format!("{name}:{value}"))),
    );
    if let Some(body) = &data.body {
        parts.push(format!("<<< {}", shell_string(body)));
    }
    parts.join(" \\\n  ")
}

fn wget(data: &RequestData) -> String {
    let mut lines = vec![format!(
        "wget --method={} {}",
        data.method,
        shell_string(&data.url)
    )];
    for (name, value) in &data.headers {
        lines.push(format!(
            "  --header={}",
            shell_string(&format!("{name}: {value}"))
        ));
    }
    if let Some(body) = &data.body {
        lines.push(format!("  --body-data={}", shell_string(body)));
    }
    lines.push("  --output-document=-".into());
    lines.join(" \\\n")
}

fn javascript_headers(data: &RequestData) -> String {
    data.headers
        .iter()
        .map(|(name, value)| format!("    {}: {}", json_string(name), json_string(value)))
        .collect::<Vec<_>>()
        .join(",\n")
}

fn javascript_fetch(data: &RequestData) -> String {
    let body = data
        .body
        .as_ref()
        .map(|body| format!(",\n  body: {}", json_string(body)))
        .unwrap_or_default();
    render(
        "const response = await fetch(__URL__, {\n  method: __METHOD__,\n  headers: {\n__HEADERS__\n  }__BODY__\n});\n\nconsole.log(await response.text());",
        &[
            ("__URL__", json_string(&data.url)),
            ("__METHOD__", json_string(&data.method)),
            ("__HEADERS__", javascript_headers(data)),
            ("__BODY__", body),
        ],
    )
}

fn javascript_axios(data: &RequestData) -> String {
    let body = data
        .body
        .as_ref()
        .map(|body| format!(",\n  data: {}", json_string(body)))
        .unwrap_or_default();
    render(
        "import axios from \"axios\";\n\nconst response = await axios({\n  method: __METHOD__,\n  url: __URL__,\n  headers: {\n__HEADERS__\n  }__BODY__\n});\n\nconsole.log(response.data);",
        &[
            ("__METHOD__", json_string(&data.method)),
            ("__URL__", json_string(&data.url)),
            ("__HEADERS__", javascript_headers(data)),
            ("__BODY__", body),
        ],
    )
}

fn node_https(data: &RequestData) -> String {
    let headers = javascript_headers(data);
    let body = data
        .body
        .as_ref()
        .map(|body| format!("\nrequest.write({});", json_string(body)))
        .unwrap_or_default();
    render(
        "import http from \"node:http\";\nimport https from \"node:https\";\n\nconst url = new URL(__URL__);\nconst transport = url.protocol === \"https:\" ? https : http;\nconst request = transport.request(url, {\n  method: __METHOD__,\n  headers: {\n__HEADERS__\n  }\n}, response => {\n  response.setEncoding(\"utf8\");\n  response.on(\"data\", chunk => process.stdout.write(chunk));\n});\nrequest.on(\"error\", console.error);__BODY__\nrequest.end();",
        &[
            ("__URL__", json_string(&data.url)),
            ("__METHOD__", json_string(&data.method)),
            ("__HEADERS__", headers),
            ("__BODY__", body),
        ],
    )
}

fn python_headers(data: &RequestData) -> String {
    let entries = data
        .headers
        .iter()
        .map(|(name, value)| format!("    {}: {}", json_string(name), json_string(value)))
        .collect::<Vec<_>>()
        .join(",\n");
    format!("{{\n{entries}\n}}")
}

fn python_requests(data: &RequestData) -> String {
    let body = data
        .body
        .as_ref()
        .map(|body| format!(",\n    data={}", json_string(body)))
        .unwrap_or_default();
    render(
        "import requests\n\nresponse = requests.request(\n    __METHOD__,\n    __URL__,\n    headers=__HEADERS____BODY__\n)\nprint(response.text)",
        &[
            ("__METHOD__", json_string(&data.method)),
            ("__URL__", json_string(&data.url)),
            ("__HEADERS__", python_headers(data)),
            ("__BODY__", body),
        ],
    )
}

fn python_http_client(data: &RequestData) -> String {
    let body = data
        .body
        .as_ref()
        .map(|body| json_string(body))
        .unwrap_or_else(|| "None".into());
    render(
        "import http.client\nfrom urllib.parse import urlsplit\n\nurl = urlsplit(__URL__)\nconnection_class = http.client.HTTPSConnection if url.scheme == \"https\" else http.client.HTTPConnection\nconnection = connection_class(url.hostname, url.port)\ntarget = url.path or \"/\"\nif url.query:\n    target += \"?\" + url.query\nconnection.request(__METHOD__, target, body=__BODY__, headers=__HEADERS__)\nresponse = connection.getresponse()\nprint(response.read().decode(\"utf-8\"))",
        &[
            ("__URL__", json_string(&data.url)),
            ("__METHOD__", json_string(&data.method)),
            ("__BODY__", body),
            ("__HEADERS__", python_headers(data)),
        ],
    )
}

fn java_headers(data: &RequestData, indent: &str) -> String {
    data.headers
        .iter()
        .map(|(name, value)| format!("\n{indent}.header({}, {})", c_string(name), c_string(value)))
        .collect()
}

fn java_http_client(data: &RequestData) -> String {
    let publisher = data
        .body
        .as_ref()
        .map(|body| format!("HttpRequest.BodyPublishers.ofString({})", c_string(body)))
        .unwrap_or_else(|| "HttpRequest.BodyPublishers.noBody()".into());
    render(
        "import java.net.URI;\nimport java.net.http.HttpClient;\nimport java.net.http.HttpRequest;\nimport java.net.http.HttpResponse;\n\nHttpClient client = HttpClient.newHttpClient();\nHttpRequest request = HttpRequest.newBuilder()\n    .uri(URI.create(__URL__))__HEADERS__\n    .method(__METHOD__, __BODY__)\n    .build();\nHttpResponse<String> response = client.send(request, HttpResponse.BodyHandlers.ofString());\nSystem.out.println(response.body());",
        &[
            ("__URL__", c_string(&data.url)),
            ("__HEADERS__", java_headers(data, "    ")),
            ("__METHOD__", c_string(&data.method)),
            ("__BODY__", publisher),
        ],
    )
}

fn java_okhttp(data: &RequestData) -> String {
    let body = data
        .body
        .as_ref()
        .map(|body| {
            format!(
                "RequestBody.create({}, MediaType.parse({}))",
                c_string(body),
                c_string(content_type(data))
            )
        })
        .unwrap_or_else(|| {
            if matches!(data.method.as_str(), "GET" | "HEAD") {
                "null".into()
            } else {
                "RequestBody.create(new byte[0], null)".into()
            }
        });
    render(
        "import okhttp3.MediaType;\nimport okhttp3.OkHttpClient;\nimport okhttp3.Request;\nimport okhttp3.RequestBody;\nimport okhttp3.Response;\n\nOkHttpClient client = new OkHttpClient();\nRequest request = new Request.Builder()\n    .url(__URL__)__HEADERS__\n    .method(__METHOD__, __BODY__)\n    .build();\ntry (Response response = client.newCall(request).execute()) {\n    System.out.println(response.body().string());\n}",
        &[
            ("__URL__", c_string(&data.url)),
            ("__HEADERS__", java_headers(data, "    ")),
            ("__METHOD__", c_string(&data.method)),
            ("__BODY__", body),
        ],
    )
}

fn kotlin_okhttp(data: &RequestData) -> String {
    let headers = data
        .headers
        .iter()
        .map(|(name, value)| format!("\n    .addHeader({}, {})", c_string(name), c_string(value)))
        .collect::<String>();
    let body = data
        .body
        .as_ref()
        .map(|body| {
            format!(
                "{}.toRequestBody({}.toMediaType())",
                c_string(body),
                c_string(content_type(data))
            )
        })
        .unwrap_or_else(|| {
            if matches!(data.method.as_str(), "GET" | "HEAD") {
                "null".into()
            } else {
                "ByteArray(0).toRequestBody(null)".into()
            }
        });
    render(
        "import okhttp3.MediaType.Companion.toMediaType\nimport okhttp3.OkHttpClient\nimport okhttp3.Request\nimport okhttp3.RequestBody.Companion.toRequestBody\n\nval client = OkHttpClient()\nval request = Request.Builder()\n    .url(__URL__)__HEADERS__\n    .method(__METHOD__, __BODY__)\n    .build()\nclient.newCall(request).execute().use { response ->\n    println(response.body?.string())\n}",
        &[
            ("__URL__", c_string(&data.url)),
            ("__HEADERS__", headers),
            ("__METHOD__", c_string(&data.method)),
            ("__BODY__", body),
        ],
    )
}

fn csharp_http_client(data: &RequestData) -> String {
    let headers = data
        .headers
        .iter()
        .filter(|(name, _)| data.body.is_none() || !name.eq_ignore_ascii_case("content-type"))
        .map(|(name, value)| {
            format!(
                "request.Headers.TryAddWithoutValidation({}, {});",
                c_string(name),
                c_string(value)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let body = data
        .body
        .as_ref()
        .map(|body| {
            format!(
                "request.Content = new StringContent({});\nrequest.Content.Headers.ContentType = MediaTypeHeaderValue.Parse({});",
                c_string(body),
                c_string(content_type(data))
            )
        })
        .unwrap_or_default();
    render(
        "using System;\nusing System.Net.Http;\nusing System.Net.Http.Headers;\n\nusing var client = new HttpClient();\nusing var request = new HttpRequestMessage(new HttpMethod(__METHOD__), __URL__);\n__HEADERS__\n__BODY__\nusing var response = await client.SendAsync(request);\nConsole.WriteLine(await response.Content.ReadAsStringAsync());",
        &[
            ("__METHOD__", c_string(&data.method)),
            ("__URL__", c_string(&data.url)),
            ("__HEADERS__", headers),
            ("__BODY__", body),
        ],
    )
}

fn go_net_http(data: &RequestData) -> String {
    let headers = data
        .headers
        .iter()
        .map(|(name, value)| format!("req.Header.Add({}, {})", c_string(name), c_string(value)))
        .collect::<Vec<_>>()
        .join("\n");
    let body = data
        .body
        .as_ref()
        .map(|body| format!("strings.NewReader({})", c_string(body)))
        .unwrap_or_else(|| "nil".into());
    let body_import = data
        .body
        .as_ref()
        .map(|_| "    \"strings\"\n")
        .unwrap_or_default();
    render(
        "package main\n\nimport (\n    \"fmt\"\n    \"io\"\n    \"net/http\"\n__BODY_IMPORT__)\n\nfunc main() {\n    req, err := http.NewRequest(__METHOD__, __URL__, __BODY__)\n    if err != nil { panic(err) }\n__HEADERS__\n    response, err := http.DefaultClient.Do(req)\n    if err != nil { panic(err) }\n    defer response.Body.Close()\n    body, err := io.ReadAll(response.Body)\n    if err != nil { panic(err) }\n    fmt.Println(string(body))\n}",
        &[
            ("__METHOD__", c_string(&data.method)),
            ("__URL__", c_string(&data.url)),
            ("__BODY__", body),
            ("__BODY_IMPORT__", body_import.into()),
            ("__HEADERS__", indent(&headers, "    ")),
        ],
    )
}

fn php_curl(data: &RequestData) -> String {
    let headers = data
        .headers
        .iter()
        .map(|(name, value)| php_string(&format!("{name}: {value}")))
        .collect::<Vec<_>>()
        .join(",\n    ");
    let body = data
        .body
        .as_ref()
        .map(|body| {
            format!(
                "\ncurl_setopt($curl, CURLOPT_POSTFIELDS, {});",
                php_string(body)
            )
        })
        .unwrap_or_default();
    render(
        "<?php\n$curl = curl_init(__URL__);\ncurl_setopt_array($curl, [\n    CURLOPT_CUSTOMREQUEST => __METHOD__,\n    CURLOPT_RETURNTRANSFER => true,\n    CURLOPT_HTTPHEADER => [\n        __HEADERS__\n    ],\n]);__BODY__\n$response = curl_exec($curl);\nif ($response === false) { throw new RuntimeException(curl_error($curl)); }\necho $response;\ncurl_close($curl);",
        &[
            ("__URL__", php_string(&data.url)),
            ("__METHOD__", php_string(&data.method)),
            ("__HEADERS__", headers),
            ("__BODY__", body),
        ],
    )
}

fn ruby_net_http(data: &RequestData) -> String {
    let headers = data
        .headers
        .iter()
        .map(|(name, value)| format!("request[{}] = {}", ruby_string(name), ruby_string(value)))
        .collect::<Vec<_>>()
        .join("\n");
    let body = data
        .body
        .as_ref()
        .map(|body| format!("request.body = {}", ruby_string(body)))
        .unwrap_or_default();
    render(
        "require 'net/http'\n\nuri = URI(__URL__)\nrequest = Net::HTTPGenericRequest.new(__METHOD__, !__BODY_EMPTY__, true, uri.request_uri)\n__HEADERS__\n__BODY__\nresponse = Net::HTTP.start(uri.host, uri.port, use_ssl: uri.scheme == 'https') { |http| http.request(request) }\nputs response.body",
        &[
            ("__URL__", ruby_string(&data.url)),
            ("__METHOD__", ruby_string(&data.method)),
            ("__BODY_EMPTY__", data.body.is_none().to_string()),
            ("__HEADERS__", headers),
            ("__BODY__", body),
        ],
    )
}

fn swift_urlsession(data: &RequestData) -> String {
    let headers = data
        .headers
        .iter()
        .map(|(name, value)| {
            format!(
                "request.setValue({}, forHTTPHeaderField: {})",
                c_string(value),
                c_string(name)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let body = data
        .body
        .as_ref()
        .map(|body| format!("request.httpBody = {}.data(using: .utf8)", c_string(body)))
        .unwrap_or_default();
    render(
        "import Foundation\n\nvar request = URLRequest(url: URL(string: __URL__)!)\nrequest.httpMethod = __METHOD__\n__HEADERS__\n__BODY__\nlet (data, response) = try await URLSession.shared.data(for: request)\nprint(String(data: data, encoding: .utf8) ?? \"\")",
        &[
            ("__URL__", c_string(&data.url)),
            ("__METHOD__", c_string(&data.method)),
            ("__HEADERS__", headers),
            ("__BODY__", body),
        ],
    )
}

fn rust_reqwest(data: &RequestData) -> String {
    let headers = data
        .headers
        .iter()
        .map(|(name, value)| format!("\n        .header({}, {})", c_string(name), c_string(value)))
        .collect::<String>();
    let body = data
        .body
        .as_ref()
        .map(|body| format!("\n        .body({})", c_string(body)))
        .unwrap_or_default();
    render(
        "#[tokio::main]\nasync fn main() -> Result<(), Box<dyn std::error::Error>> {\n    let response = reqwest::Client::new()\n        .request(reqwest::Method::from_bytes(__METHOD__.as_bytes())?, __URL__)__HEADERS____BODY__\n        .send()\n        .await?;\n    println!(\"{}\", response.text().await?);\n    Ok(())\n}",
        &[
            ("__METHOD__", c_string(&data.method)),
            ("__URL__", c_string(&data.url)),
            ("__HEADERS__", headers),
            ("__BODY__", body),
        ],
    )
}

fn dart_http(data: &RequestData) -> String {
    let headers = data
        .headers
        .iter()
        .map(|(name, value)| format!("  {}: {}", json_string(name), json_string(value)))
        .collect::<Vec<_>>()
        .join(",\n");
    let body = data
        .body
        .as_ref()
        .map(|body| format!("\n  request.body = {};", json_string(body)))
        .unwrap_or_default();
    render(
        "import 'package:http/http.dart' as http;\n\nFuture<void> main() async {\n  final request = http.Request(__METHOD__, Uri.parse(__URL__));\n  request.headers.addAll({\n__HEADERS__\n  });__BODY__\n  final response = await http.Response.fromStream(await request.send());\n  print(response.body);\n}",
        &[
            ("__METHOD__", json_string(&data.method)),
            ("__URL__", json_string(&data.url)),
            ("__HEADERS__", headers),
            ("__BODY__", body),
        ],
    )
}

fn powershell(data: &RequestData) -> String {
    let headers = data
        .headers
        .iter()
        .map(|(name, value)| {
            format!(
                "    {} = {}",
                powershell_string(name),
                powershell_string(value)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let body = data
        .body
        .as_ref()
        .map(|body| format!(" `\n    -Body {}", powershell_string(body)))
        .unwrap_or_default();
    render(
        "$headers = @{\n__HEADERS__\n}\n\n$response = Invoke-RestMethod -Uri __URL__ `\n    -Method __METHOD__ `\n    -Headers $headers__BODY__\n$response",
        &[
            ("__HEADERS__", headers),
            ("__URL__", powershell_string(&data.url)),
            ("__METHOD__", powershell_string(&data.method)),
            ("__BODY__", body),
        ],
    )
}

fn c_libcurl(data: &RequestData) -> String {
    let headers = data
        .headers
        .iter()
        .map(|(name, value)| {
            format!(
                "headers = curl_slist_append(headers, {});",
                c_string(&format!("{name}: {value}"))
            )
        })
        .collect::<Vec<_>>()
        .join("\n    ");
    let body = data
        .body
        .as_ref()
        .map(|body| {
            format!(
                "curl_easy_setopt(curl, CURLOPT_POSTFIELDS, {});",
                c_string(body)
            )
        })
        .unwrap_or_default();
    render(
        "#include <curl/curl.h>\n\nint main(void) {\n    CURL *curl = curl_easy_init();\n    struct curl_slist *headers = NULL;\n    __HEADERS__\n    curl_easy_setopt(curl, CURLOPT_URL, __URL__);\n    curl_easy_setopt(curl, CURLOPT_CUSTOMREQUEST, __METHOD__);\n    curl_easy_setopt(curl, CURLOPT_HTTPHEADER, headers);\n    __BODY__\n    CURLcode result = curl_easy_perform(curl);\n    curl_slist_free_all(headers);\n    curl_easy_cleanup(curl);\n    return result == CURLE_OK ? 0 : 1;\n}",
        &[
            ("__HEADERS__", headers),
            ("__URL__", c_string(&data.url)),
            ("__METHOD__", c_string(&data.method)),
            ("__BODY__", body),
        ],
    )
}

fn objective_c(data: &RequestData) -> String {
    let headers = data
        .headers
        .iter()
        .map(|(name, value)| {
            format!(
                "[request setValue:@{} forHTTPHeaderField:@{}];",
                c_string(value),
                c_string(name)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let body = data
        .body
        .as_ref()
        .map(|body| {
            format!(
                "request.HTTPBody = [@{} dataUsingEncoding:NSUTF8StringEncoding];",
                c_string(body)
            )
        })
        .unwrap_or_default();
    render(
        "#import <Foundation/Foundation.h>\n\nNSMutableURLRequest *request = [NSMutableURLRequest requestWithURL:[NSURL URLWithString:@__URL__]];\nrequest.HTTPMethod = @__METHOD__;\n__HEADERS__\n__BODY__\nNSURLSessionDataTask *task = [[NSURLSession sharedSession] dataTaskWithRequest:request\n    completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {\n        if (error) { NSLog(@\"%@\", error); return; }\n        NSLog(@\"%@\", [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding]);\n    }];\n[task resume];",
        &[
            ("__URL__", c_string(&data.url)),
            ("__METHOD__", c_string(&data.method)),
            ("__HEADERS__", headers),
            ("__BODY__", body),
        ],
    )
}

fn r_httr(data: &RequestData) -> String {
    let headers = data
        .headers
        .iter()
        .map(|(name, value)| format!("{} = {}", json_string(name), json_string(value)))
        .collect::<Vec<_>>()
        .join(", ");
    let body = data
        .body
        .as_ref()
        .map(|body| format!(",\n  body = {}, encode = \"raw\"", json_string(body)))
        .unwrap_or_default();
    render(
        "library(httr)\n\nresponse <- VERB(\n  __METHOD__,\n  __URL__,\n  add_headers(__HEADERS__)__BODY__\n)\ncat(content(response, \"text\", encoding = \"UTF-8\"))",
        &[
            ("__METHOD__", json_string(&data.method)),
            ("__URL__", json_string(&data.url)),
            ("__HEADERS__", headers),
            ("__BODY__", body),
        ],
    )
}

fn indent(value: &str, prefix: &str) -> String {
    value
        .lines()
        .map(|line| format!("{prefix}{line}"))
        .collect::<Vec<_>>()
        .join("\n")
}
