//! Postman 风格脚本沙箱。
//!
//! Boa 不提供网络和文件系统宿主对象。脚本只通过 JSON 状态与 Rust 交换数据，
//! `pm.sendRequest` 先登记请求，再由 Rust 的 HTTP 内核执行并重放回调。

use crate::workspace::http_client::{
    dynamic_variable, RequestOptions, RequestSpec, ResponseResult, ScriptLog, ScriptTestResult,
};
use boa_engine::{Context, Source};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const MAX_SCRIPT_BYTES: usize = 256 * 1024;
const MAX_INPUT_BYTES: usize = 8 * 1024 * 1024;
const MAX_OUTPUT_BYTES: usize = 1024 * 1024;
const MAX_LOOP_ITERATIONS: u64 = 100_000;

#[derive(Debug, Clone, Serialize)]
pub struct ScriptInput {
    pub request: RequestSpec,
    pub response: Option<ResponseResult>,
    pub environment: HashMap<String, String>,
    pub globals: HashMap<String, String>,
    pub variables: HashMap<String, String>,
    pub dynamic_variables: HashMap<String, String>,
    pub send_responses: Vec<ScriptSendResult>,
    pub default_options: RequestOptions,
}

impl ScriptInput {
    pub fn new(
        request: RequestSpec,
        response: Option<ResponseResult>,
        environment: HashMap<String, String>,
        globals: HashMap<String, String>,
        variables: HashMap<String, String>,
        send_responses: Vec<ScriptSendResult>,
    ) -> Self {
        let dynamic_variables = [
            "$randomInt",
            "$guid",
            "$randomUUID",
            "$timestamp",
            "$isoTimestamp",
            "$randomEmail",
            "$randomBoolean",
            "$randomAlphaNumeric",
        ]
        .into_iter()
        .filter_map(|name| dynamic_variable(name).map(|value| (name.to_string(), value)))
        .collect();
        let default_options = request.options.clone();
        Self {
            request,
            response,
            environment,
            globals,
            variables,
            dynamic_variables,
            send_responses,
            default_options,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ScriptSendResult {
    pub response: Option<ResponseResult>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptOutput {
    pub request: RequestSpec,
    pub environment: HashMap<String, String>,
    pub globals: HashMap<String, String>,
    pub variables: HashMap<String, String>,
    #[serde(default)]
    pub tests: Vec<ScriptTestResult>,
    #[serde(default)]
    pub logs: Vec<ScriptLog>,
    #[serde(default)]
    pub pending_requests: Vec<RequestSpec>,
    #[serde(default)]
    pub error: Option<String>,
}

pub fn execute(script: &str, input: &ScriptInput) -> anyhow::Result<ScriptOutput> {
    if script.len() > MAX_SCRIPT_BYTES {
        anyhow::bail!("脚本超过 256 KiB 限制");
    }
    let input_json = serde_json::to_string(input)?;
    if input_json.len() > MAX_INPUT_BYTES {
        anyhow::bail!("脚本上下文超过 8 MiB 限制");
    }
    let source = format!(
        "const __pcInput = {input_json};\n{BOOTSTRAP}\ntry {{ (function() {{\n{script}\n}}).call(pm); }} catch (error) {{ __pcState.setError(error); }}\nJSON.stringify(__pcState.finish());"
    );

    let mut context = Context::default();
    context
        .runtime_limits_mut()
        .set_loop_iteration_limit(MAX_LOOP_ITERATIONS);
    context.runtime_limits_mut().set_recursion_limit(128);
    context.runtime_limits_mut().set_backtrace_limit(20);

    let value = context
        .eval(Source::from_bytes(&source))
        .map_err(|error| anyhow::anyhow!("JavaScript 执行失败: {error}"))?;
    let json = value
        .to_string(&mut context)
        .map_err(|error| anyhow::anyhow!("脚本结果转换失败: {error}"))?
        .to_std_string_escaped();
    if json.len() > MAX_OUTPUT_BYTES {
        anyhow::bail!("脚本输出超过 1 MiB 限制");
    }
    serde_json::from_str(&json).map_err(|error| anyhow::anyhow!("脚本结果格式无效: {error}"))
}

const BOOTSTRAP: &str = r#"
const __pcState = (() => {
  const input = __pcInput;
  const tests = [];
  const logs = [];
  const pendingRequests = [];
  let scriptError = null;
  let sendIndex = 0;

  const stringify = value => {
    if (typeof value === "string") return value;
    if (value instanceof Error) return value.stack || value.message;
    try { return JSON.stringify(value); } catch (_) { return String(value); }
  };
  const errorText = error => {
    if (error && error.stack) return String(error.stack);
    if (error && error.message) return String(error.message);
    return String(error);
  };
  const clone = value => JSON.parse(JSON.stringify(value));
  const deepEqual = (left, right) => JSON.stringify(left) === JSON.stringify(right);

  function VariableScope(values, fallback, dynamic) {
    this.get = key => {
      key = String(key);
      if (Object.prototype.hasOwnProperty.call(values, key)) return values[key];
      if (fallback && Object.prototype.hasOwnProperty.call(fallback, key)) return fallback[key];
      if (dynamic && Object.prototype.hasOwnProperty.call(dynamic, key)) return dynamic[key];
      return undefined;
    };
    this.set = (key, value) => { values[String(key)] = String(value); };
    this.unset = key => { delete values[String(key)]; };
    this.has = key => this.get(key) !== undefined;
    this.clear = () => { Object.keys(values).forEach(key => delete values[key]); };
    this.replaceIn = text => String(text).replace(/\{\{\s*([^{}]+?)\s*}}/g, (raw, key) => {
      const value = this.get(String(key).trim());
      return value === undefined ? raw : String(value);
    });
    this.toObject = () => ({ ...(fallback || {}), ...values });
  }

  function HeaderList(initial) {
    const rows = Array.isArray(initial)
      ? initial.map(row => ({ name: String(row.name || row.key || ""), value: String(row.value ?? "") }))
      : Object.entries(initial || {}).map(([name, value]) => ({ name, value: String(value) }));
    this.get = name => rows.find(row => row.name.toLowerCase() === String(name).toLowerCase())?.value;
    this.has = name => this.get(name) !== undefined;
    this.add = row => rows.push({ name: String(row.name || row.key || ""), value: String(row.value ?? "") });
    this.upsert = row => {
      const index = rows.findIndex(item => item.name.toLowerCase() === String(row.name || row.key || "").toLowerCase());
      const next = { name: String(row.name || row.key || ""), value: String(row.value ?? "") };
      if (index >= 0) rows[index] = next; else rows.push(next);
    };
    this.remove = name => {
      const lower = String(name).toLowerCase();
      for (let index = rows.length - 1; index >= 0; index--) {
        if (rows[index].name.toLowerCase() === lower) rows.splice(index, 1);
      }
    };
    this.all = () => rows.map(clone);
    this.toObject = () => Object.fromEntries(rows.map(row => [row.name, row.value]));
  }

  function makeExpect(actual, negated) {
    const check = (passed, message) => {
      if (negated ? passed : !passed) throw new Error(message);
    };
    const chain = {};
    const equal = expected => { check(deepEqual(actual, expected), `expected ${stringify(actual)} ${negated ? "not " : ""}to equal ${stringify(expected)}`); return chain; };
    chain.equal = equal;
    chain.equals = equal;
    chain.eq = equal;
    chain.eql = equal;
    chain.eqls = equal;
    chain.include = expected => {
      const passed = typeof actual === "string"
        ? actual.includes(String(expected))
        : Array.isArray(actual)
          ? actual.some(item => deepEqual(item, expected))
          : actual != null && typeof actual === "object" && Object.prototype.hasOwnProperty.call(actual, expected);
      check(passed, `expected ${stringify(actual)} ${negated ? "not " : ""}to include ${stringify(expected)}`);
      return chain;
    };
    chain.contain = chain.include;
    chain.match = pattern => { check(pattern instanceof RegExp && pattern.test(String(actual)), `expected ${stringify(actual)} to match ${pattern}`); return chain; };
    chain.above = expected => { check(actual > expected, `expected ${actual} to be above ${expected}`); return chain; };
    chain.greaterThan = chain.above;
    chain.below = expected => { check(actual < expected, `expected ${actual} to be below ${expected}`); return chain; };
    chain.lessThan = chain.below;
    chain.lengthOf = expected => { check(actual != null && actual.length === expected, `expected length ${expected}, got ${actual?.length}`); return chain; };
    chain.a = type => {
      const expected = String(type).toLowerCase();
      const actualType = Array.isArray(actual) ? "array" : actual === null ? "null" : typeof actual;
      check(actualType === expected, `expected type ${expected}, got ${actualType}`);
      return chain;
    };
    chain.an = chain.a;
    chain.property = function(name, expected) {
      const exists = actual != null && Object.prototype.hasOwnProperty.call(Object(actual), name);
      check(exists && (arguments.length < 2 || deepEqual(actual[name], expected)), `expected property ${name}`);
      return makeExpect(exists ? actual[name] : undefined, negated);
    };
    Object.defineProperties(chain, {
      to: { get: () => chain }, be: { get: () => chain }, been: { get: () => chain },
      is: { get: () => chain }, that: { get: () => chain }, which: { get: () => chain },
      and: { get: () => chain }, has: { get: () => chain }, have: { get: () => chain },
      with: { get: () => chain }, at: { get: () => chain }, of: { get: () => chain },
      same: { get: () => chain }, not: { get: () => makeExpect(actual, !negated) },
      ok: { get: () => { check(Boolean(actual), `expected ${stringify(actual)} to be truthy`); return chain; } },
      true: { get: () => { check(actual === true, `expected ${stringify(actual)} to be true`); return chain; } },
      false: { get: () => { check(actual === false, `expected ${stringify(actual)} to be false`); return chain; } },
      null: { get: () => { check(actual === null, `expected ${stringify(actual)} to be null`); return chain; } },
      undefined: { get: () => { check(actual === undefined, `expected ${stringify(actual)} to be undefined`); return chain; } },
      exist: { get: () => { check(actual !== null && actual !== undefined, `expected value to exist`); return chain; } },
      empty: { get: () => { check(actual != null && actual.length === 0, `expected value to be empty`); return chain; } },
    });
    return chain;
  }

  const request = clone(input.request);
  request.headers = new HeaderList(request.headers);
  request.url = String(request.url || "");

  function wrapResponse(raw) {
    if (!raw) return null;
    const headers = new HeaderList(raw.headers);
    const response = {
      code: raw.status,
      status: raw.status_text,
      body: raw.body_text || "",
      responseTime: raw.timings?.total_ms || 0,
      responseSize: raw.body_size || 0,
      headers,
      cookies: raw.cookies || [],
      text: () => raw.body_text || "",
      json: () => JSON.parse(raw.body_text || "null"),
    };
    const statusCheck = expected => {
      if (raw.status !== expected) throw new Error(`expected status ${expected}, got ${raw.status}`);
      return response.to;
    };
    const headerCheck = (name, value) => {
      const actual = headers.get(name);
      if (actual === undefined || (value !== undefined && actual !== value)) throw new Error(`expected response header ${name}`);
      return response.to;
    };
    const bodyCheck = value => {
      if (value !== undefined && !(raw.body_text || "").includes(String(value))) throw new Error(`expected response body to include ${value}`);
      return response.to;
    };
    response.to = {};
    Object.defineProperties(response.to, { have: { get: () => response.to }, be: { get: () => response.to } });
    response.to.status = statusCheck;
    response.to.header = headerCheck;
    response.to.body = bodyCheck;
    return response;
  }

  const response = wrapResponse(input.response);
  const environment = new VariableScope(input.environment);
  const globals = new VariableScope(input.globals);
  const variables = new VariableScope(input.variables, { ...input.globals, ...input.environment }, input.dynamic_variables);

  const normalizeSendRequest = value => {
    if (typeof value === "string") value = { url: value };
    value = value || {};
    const headers = value.headers || value.header || [];
    let body = value.body || { mode: "none" };
    if (typeof body === "string") body = { mode: "raw", content_type: "text/plain", text: body };
    else if (body && body.raw !== undefined) body = { mode: "raw", content_type: "application/json", text: String(body.raw) };
    return {
      exec_id: `script-${sendIndex}`,
      method: String(value.method || "GET").toUpperCase(),
      url: String(value.url || ""),
      headers: new HeaderList(headers).all(),
      query: Array.isArray(value.query) ? value.query : [],
      body,
      auth: value.auth ?? null,
      options: { ...input.default_options, ...(value.options || {}) },
      vars: variables.toObject(),
    };
  };

  const pm = {
    environment,
    globals,
    variables,
    request,
    response,
    expect: actual => makeExpect(actual, false),
    test: (name, callback) => {
      const started = Date.now();
      try {
        callback();
        tests.push({ name: String(name), passed: true, error: null, duration_ms: Date.now() - started });
      } catch (error) {
        tests.push({ name: String(name), passed: false, error: errorText(error), duration_ms: Date.now() - started });
      }
    },
    sendRequest: (value, callback) => {
      const index = sendIndex++;
      if (index < input.send_responses.length) {
        const cached = input.send_responses[index];
        const wrapped = wrapResponse(cached.response);
        if (typeof callback === "function") callback(cached.error || null, wrapped);
        return wrapped;
      }
      pendingRequests.push(normalizeSendRequest(value));
      return undefined;
    },
  };
  const console = {};
  for (const level of ["log", "info", "warn", "error"]) {
    console[level] = (...values) => {
      if (logs.length < 200) logs.push({ level, message: values.map(stringify).join(" ").slice(0, 4096) });
    };
  }

  return {
    pm,
    console,
    setError(error) { scriptError = errorText(error); },
    finish() {
      request.headers = request.headers.all();
      return {
        request,
        environment: input.environment,
        globals: input.globals,
        variables: input.variables,
        tests,
        logs,
        pending_requests: pendingRequests,
        error: scriptError,
      };
    },
  };
})();
const pm = __pcState.pm;
const console = __pcState.console;
"#;
