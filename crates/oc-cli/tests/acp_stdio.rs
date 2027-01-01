//! ACP stdio 线级集成测试：通过真实 CLI 二进制完成 initialize 与 session/new。

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};

struct AcpProcess {
    child: Child,
    stdin: std::process::ChildStdin,
    lines: mpsc::Receiver<Value>,
}

impl AcpProcess {
    fn spawn(database: &std::path::Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_opencreative-core"))
            .arg("acp")
            .arg("--database")
            .arg(database)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("启动 ACP 进程");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = child.stdout.take().expect("stdout");
        let (sender, lines) = mpsc::channel();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else {
                    break;
                };
                match serde_json::from_str::<Value>(&line) {
                    Ok(value) => {
                        if sender.send(value).is_err() {
                            break;
                        }
                    }
                    Err(_) => continue,
                }
            }
        });
        Self {
            child,
            stdin,
            lines,
        }
    }

    fn send(&mut self, request: Value) -> Value {
        let line = serde_json::to_string(&request).expect("序列化请求");
        writeln!(self.stdin, "{line}").expect("写入 stdin");
        self.stdin.flush().expect("刷新 stdin");
        self.lines
            .recv_timeout(Duration::from_secs(20))
            .expect("等待 ACP 响应")
    }
}

impl Drop for AcpProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn acp_stdio_initializes_and_creates_session() {
    let root = std::env::temp_dir().join(format!("oc-acp-test-{}", uuid::Uuid::new_v4()));
    let project = root.join("project");
    std::fs::create_dir_all(&project).expect("创建项目目录");
    let database = root.join("core.db");
    let mut process = AcpProcess::spawn(&database);
    let initialized = process.send(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "protocolVersion": 1, "clientCapabilities": {} }
    }));
    assert!(
        initialized.get("error").is_none(),
        "initialize 应成功：{initialized}"
    );
    let result = &initialized["result"];
    assert_eq!(result["protocolVersion"], json!(1));
    assert_eq!(result["agentInfo"]["name"], json!("opencreative"));

    let created = process.send(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "session/new",
        "params": {
            "cwd": project.to_string_lossy(),
            "mcpServers": []
        }
    }));
    assert!(
        created.get("error").is_none(),
        "session/new 应成功：{created}"
    );
    let session_id = created["result"]["sessionId"]
        .as_str()
        .expect("返回 sessionId");
    assert!(!session_id.is_empty());

    let missing = process.send(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "session/prompt",
        "params": {
            "sessionId": "missing-session",
            "prompt": [{ "type": "text", "text": "hi" }]
        }
    }));
    assert!(
        missing.get("error").is_some(),
        "不存在会话应返回错误：{missing}"
    );
    let _ = std::fs::remove_dir_all(&root);
}
