//! `eval` 子命令集成测试：内置套件成功退出码与失败场景非零退出码。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_opencreative-core");

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("oc-cli 应位于 crates/ 目录下")
        .to_path_buf()
}

fn temp_dir(prefix: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&path).expect("创建临时目录");
    path
}

#[test]
fn eval_command_reports_builtin_suite_as_json() {
    let root = repo_root();
    let output = Command::new(BIN)
        .arg("eval")
        .arg("--suite")
        .arg(root.join("evals"))
        .arg("--cassettes")
        .arg(root.join("evals").join("cassettes"))
        .arg("--slo")
        .arg(root.join("evals").join("slo.json"))
        .arg("--json")
        .output()
        .expect("运行 eval 命令");
    assert!(
        output.status.success(),
        "stderr：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).expect("解析 JSON 报告");
    assert_eq!(report["suite"], "opencreative-harness");
    assert_eq!(report["summary"]["total"], 4);
    assert_eq!(report["summary"]["passed"], 4);
    assert_eq!(report["summary"]["failed"], 0);
    assert_eq!(report["results"].as_array().map(Vec::len), Some(4));
}

#[test]
fn eval_command_returns_non_zero_when_scenario_fails() {
    let root = temp_dir("oc-cli-eval-fail");
    let scenario_dir = root.join("scenarios").join("missing_cassette");
    fs::create_dir_all(&scenario_dir).expect("创建场景目录");
    let manifest = serde_json::json!({
        "name": "缺少 cassette 的场景",
        "prompt": "ping",
        "cassette": "absent"
    });
    let bytes = serde_json::to_vec(&manifest).expect("序列化场景清单");
    fs::write(scenario_dir.join("scenario.json"), bytes).expect("写入场景清单");
    let cassettes = root.join("cassettes");
    fs::create_dir_all(&cassettes).expect("创建 cassette 目录");

    let output = Command::new(BIN)
        .arg("eval")
        .arg("--suite")
        .arg(&root)
        .arg("--cassettes")
        .arg(&cassettes)
        .output()
        .expect("运行 eval 命令");
    assert!(!output.status.success(), "失败场景必须返回非零退出码");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("失败"), "应输出报告：{stdout}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("失败场景"), "stderr 应说明失败：{stderr}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn eval_command_returns_non_zero_when_slo_violated() {
    let root = repo_root();
    let slo_dir = temp_dir("oc-cli-eval-slo");
    let slo_path = slo_dir.join("slo.json");
    let strict = serde_json::json!({
        "min_success_rate": 1.0,
        "max_cost_micros": 0,
        "max_latency_p95_ms": 10000,
        "max_model_calls": 20,
        "max_tool_calls": 12
    });
    let bytes = serde_json::to_vec(&strict).expect("序列化 SLO");
    fs::write(&slo_path, bytes).expect("写入 SLO");

    let output = Command::new(BIN)
        .arg("eval")
        .arg("--suite")
        .arg(root.join("evals"))
        .arg("--cassettes")
        .arg(root.join("evals").join("cassettes"))
        .arg("--slo")
        .arg(&slo_path)
        .output()
        .expect("运行 eval 命令");
    assert!(!output.status.success(), "违反 SLO 必须返回非零退出码");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("评测报告"), "仍应输出报告：{stdout}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("未满足 SLO"),
        "stderr 应说明 SLO 违反：{stderr}"
    );
    let _ = fs::remove_dir_all(&slo_dir);
}
