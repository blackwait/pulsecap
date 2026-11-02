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

/// 并发执行脚本数硬上限：超时只是 detach，任务仍在后台跑，必须限制堆积。
const MAX_CONCURRENT_SCRIPTS: usize = 8;
static ACTIVE_SCRIPTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 并发名额的 RAII guard：释放即归还名额。
///
/// @author duanwei
struct ScriptPermit;

impl ScriptPermit {
    fn acquire() -> anyhow::Result<Self> {
        use std::sync::atomic::Ordering;
        let mut current = ACTIVE_SCRIPTS.load(Ordering::Acquire);
        loop {
            if current >= MAX_CONCURRENT_SCRIPTS {
                anyhow::bail!("并发脚本数超过 {MAX_CONCURRENT_SCRIPTS} 上限，请稍后重试");
            }
            match ACTIVE_SCRIPTS.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Ok(Self),
                Err(actual) => current = actual,
            }
        }
    }
}

impl Drop for ScriptPermit {
    fn drop(&mut self) {
        ACTIVE_SCRIPTS.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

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
    // 并发名额：boa 无法中断执行中的死循环脚本，超时会 detach，必须挡住无限堆积
    let _permit = ScriptPermit::acquire()?;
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
    const findKey = name => Object.keys(this)
      .find(key => key.toLowerCase() === String(name).toLowerCase());
    const put = row => {
      const name = String(row?.name || row?.key || "");
      if (!name) return;
      const current = findKey(name);
      if (current !== undefined && current !== name) delete this[current];
      this[name] = String(row?.value ?? "");
    };
    const source = Array.isArray(initial)
      ? initial
      : Object.entries(initial || {}).map(([name, value]) => ({ name, value }));
    source.forEach(put);
    Object.defineProperties(this, {
      get: { value: name => {
        const key = findKey(name);
        return key === undefined ? undefined : this[key];
      } },
      has: { value: name => findKey(name) !== undefined },
      add: { value: put },
      upsert: { value: put },
      remove: { value: name => {
        const key = findKey(name);
        if (key !== undefined) delete this[key];
      } },
      all: { value: () => Object.keys(this).map(name => ({ name, value: String(this[name] ?? "") })) },
      toObject: { value: () => Object.fromEntries(Object.keys(this).map(name => [name, String(this[name] ?? "")])) },
    });
  }

  function UrlValue(raw, initialQuery) {
    this.raw = String(raw || "");
    this.query = (initialQuery || []).map(row => ({
      ...row,
      key: String(row.key || row.name || ""),
      name: String(row.name || row.key || ""),
      value: String(row.value ?? ""),
      disabled: row.enabled === false,
    }));
    Object.defineProperties(this, {
      toString: { value: () => this.raw },
      valueOf: { value: () => this.raw },
      toJSON: { value: () => this.raw },
    });
  }

  function BodyValue(original) {
    if (!original || original.mode === "none") this.raw = "";
    else if (original.mode === "raw") this.raw = String(original.text ?? "");
    else if (original.mode === "url_encoded") {
      this.raw = JSON.stringify(Object.fromEntries((original.fields || [])
        .filter(field => field.enabled !== false)
        .map(field => [field.name, field.value])));
    } else if (original.mode === "graph_ql") {
      let variables = original.variables || {};
      if (typeof variables === "string") {
        try { variables = JSON.parse(variables || "{}"); } catch (_) { variables = {}; }
      }
      this.raw = JSON.stringify({ query: original.query || "", variables });
    } else this.raw = JSON.stringify(original);
    Object.defineProperties(this, {
      toString: { value: () => this.raw },
      valueOf: { value: () => this.raw },
      toJSON: { value: () => {
        try { return JSON.parse(this.raw || "null"); } catch (_) { return this.raw; }
      } },
      update: { value: value => { this.raw = String(value ?? ""); } },
    });
  }

  const restoreRequestBody = (body, original) => {
    const text = body instanceof BodyValue ? body.raw : String(body ?? "");
    if (original?.mode === "raw") return { ...original, text };
    if ((!original || original.mode === "none") && text) {
      return { mode: "raw", content_type: "application/json", text };
    }
    return original || { mode: "none" };
  };

  const utf8Bytes = value => {
    const bytes = [];
    const text = String(value);
    for (let index = 0; index < text.length; index++) {
      let code = text.charCodeAt(index);
      if (code >= 0xd800 && code <= 0xdbff && index + 1 < text.length) {
        const low = text.charCodeAt(index + 1);
        if (low >= 0xdc00 && low <= 0xdfff) {
          code = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
          index++;
        }
      }
      if (code < 0x80) bytes.push(code);
      else if (code < 0x800) bytes.push(0xc0 | (code >> 6), 0x80 | (code & 0x3f));
      else if (code < 0x10000) {
        bytes.push(0xe0 | (code >> 12), 0x80 | ((code >> 6) & 0x3f), 0x80 | (code & 0x3f));
      } else {
        bytes.push(0xf0 | (code >> 18), 0x80 | ((code >> 12) & 0x3f), 0x80 | ((code >> 6) & 0x3f), 0x80 | (code & 0x3f));
      }
    }
    return bytes;
  };

  const sha256Hex = value => {
    const constants = [
      0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
      0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
      0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
      0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
      0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
      0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
      0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
      0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    const hash = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    const bytes = utf8Bytes(value);
    const byteLength = bytes.length;
    bytes.push(0x80);
    while (bytes.length % 64 !== 56) bytes.push(0);
    const bitHigh = Math.floor(byteLength / 0x20000000);
    const bitLow = (byteLength << 3) >>> 0;
    for (let shift = 24; shift >= 0; shift -= 8) bytes.push((bitHigh >>> shift) & 0xff);
    for (let shift = 24; shift >= 0; shift -= 8) bytes.push((bitLow >>> shift) & 0xff);
    const rotateRight = (word, bits) => (word >>> bits) | (word << (32 - bits));
    for (let offset = 0; offset < bytes.length; offset += 64) {
      const words = new Array(64).fill(0);
      for (let index = 0; index < 16; index++) {
        const start = offset + index * 4;
        words[index] = ((bytes[start] << 24) | (bytes[start + 1] << 16) | (bytes[start + 2] << 8) | bytes[start + 3]) | 0;
      }
      for (let index = 16; index < 64; index++) {
        const s0 = rotateRight(words[index - 15], 7) ^ rotateRight(words[index - 15], 18) ^ (words[index - 15] >>> 3);
        const s1 = rotateRight(words[index - 2], 17) ^ rotateRight(words[index - 2], 19) ^ (words[index - 2] >>> 10);
        words[index] = (words[index - 16] + s0 + words[index - 7] + s1) | 0;
      }
      let a = hash[0], b = hash[1], c = hash[2], d = hash[3];
      let e = hash[4], f = hash[5], g = hash[6], h = hash[7];
      for (let index = 0; index < 64; index++) {
        const s1 = rotateRight(e, 6) ^ rotateRight(e, 11) ^ rotateRight(e, 25);
        const choose = (e & f) ^ (~e & g);
        const temp1 = (h + s1 + choose + constants[index] + words[index]) | 0;
        const s0 = rotateRight(a, 2) ^ rotateRight(a, 13) ^ rotateRight(a, 22);
        const majority = (a & b) ^ (a & c) ^ (b & c);
        const temp2 = (s0 + majority) | 0;
        h = g; g = f; f = e; e = (d + temp1) | 0;
        d = c; c = b; b = a; a = (temp1 + temp2) | 0;
      }
      hash[0] = (hash[0] + a) | 0; hash[1] = (hash[1] + b) | 0;
      hash[2] = (hash[2] + c) | 0; hash[3] = (hash[3] + d) | 0;
      hash[4] = (hash[4] + e) | 0; hash[5] = (hash[5] + f) | 0;
      hash[6] = (hash[6] + g) | 0; hash[7] = (hash[7] + h) | 0;
    }
    return hash.map(word => (word >>> 0).toString(16).padStart(8, "0")).join("");
  };

  function CryptoWordArray(hex) {
    this.hex = hex;
    this.toString = encoder => encoder?.stringify ? encoder.stringify(this) : this.hex;
  }
  const CryptoJS = {
    SHA256: value => new CryptoWordArray(sha256Hex(value)),
    enc: { Hex: { stringify: value => value.hex } },
  };
  const requireModule = name => {
    if (String(name) === "crypto-js") return CryptoJS;
    throw new Error(`不支持的脚本模块: ${name}`);
  };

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
  const originalBody = clone(request.body || { mode: "none" });
  request.headers = new HeaderList(request.headers);
  request.url = new UrlValue(request.url, request.query);
  request.query = request.url.query;
  request.body = new BodyValue(originalBody);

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
    CryptoJS,
    require: requireModule,
    setError(error) { scriptError = errorText(error); },
    finish() {
      request.headers = request.headers.all();
      request.query = request.url.query.map(row => ({
        name: String(row.name || row.key || ""),
        value: String(row.value ?? ""),
        enabled: row.disabled !== true && row.enabled !== false,
        required: row.required === true,
      }));
      request.url = String(request.url);
      request.body = restoreRequestBody(request.body, originalBody);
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
const CryptoJS = __pcState.CryptoJS;
const require = __pcState.require;
"#;
