//! Sidecar 协议测试夹具：在 stdin/stdout 上响应 initialize/ping/echo/shutdown。

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};

use serde_json::{Value, json};

const PROTOCOL_VERSION: &str = "0.1.0";
const CODE_METHOD_NOT_FOUND: i64 = -32601;

fn main() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else {
            break;
        };
        let Ok(frame) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(id) = frame.get("id").and_then(Value::as_u64) else {
            continue;
        };
        let method = frame
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if method == "crash" {
            std::process::exit(1);
        }
        let params = frame.get("params").cloned().unwrap_or(Value::Null);
        let response = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": PROTOCOL_VERSION,
                    "serverInfo": { "name": "oc-sidecar-echo", "version": PROTOCOL_VERSION }
                }
            }),
            "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": { "pong": true } }),
            "echo" => json!({ "jsonrpc": "2.0", "id": id, "result": { "echo": params } }),
            "shutdown" => json!({ "jsonrpc": "2.0", "id": id, "result": { "ok": true } }),
            other => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": CODE_METHOD_NOT_FOUND, "message": format!("未知方法：{other}") }
            }),
        };
        let Ok(line) = serde_json::to_string(&response) else {
            continue;
        };
        if writeln!(stdout, "{line}").is_err() || stdout.flush().is_err() {
            break;
        }
        if method == "shutdown" {
            break;
        }
    }
}
