//! EvalRunner 集成测试：文件加载、跨路径 cassette 回放、错误隔离、取消与内置套件。

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use common::eval_support::{
    SCENARIO_CODE_FIX, SCENARIO_LONG_COMPACTION, final_text, record_cassette, repo_root,
    scripted_responses,
};
use common::temp_root;
use oc_core::InMemoryEvalStoreFactory;
use oc_core::harness::{
    CassetteEvalProviderFactory, CassetteId, CassetteStore, DefaultEvalRunner, EvalAssertions,
    EvalError, EvalRunner, EvalRunnerOptions, EvalScenario, EvalSettingsOverride,
    EvalSloThresholds, EvalSuite, EvalTrials, FileCassetteStore, FileScenarioLoader,
    InMemoryCassetteStore, ScenarioLoader, render_markdown,
};
use serde_json::json;

fn write_json(path: &Path, value: serde_json::Value) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("创建 JSON 目录");
    }
    let bytes = serde_json::to_vec_pretty(&value).expect("序列化 JSON");
    fs::write(path, bytes).expect("写入 JSON");
}

fn simple_scenario(
    id: &str,
    cassette: &str,
    prompt: &str,
    assertions: EvalAssertions,
) -> EvalScenario {
    EvalScenario {
        id: id.to_owned(),
        name: id.to_owned(),
        description: String::new(),
        prompt: prompt.to_owned(),
        model: None,
        settings: EvalSettingsOverride::default(),
        cassette: cassette.to_owned(),
        workspace_files: BTreeMap::from([("data.txt".to_owned(), "hello eval".to_owned())]),
        assertions,
        trials: EvalTrials::default(),
    }
}

fn runner(store: Arc<dyn CassetteStore>, options: EvalRunnerOptions) -> DefaultEvalRunner {
    DefaultEvalRunner::new(
        Arc::new(CassetteEvalProviderFactory::new(store)),
        Arc::new(InMemoryEvalStoreFactory),
        options,
    )
}

#[tokio::test]
async fn file_loader_reads_suite_scenarios_and_workspace_files() {
    let root = temp_root("oc-eval-loader");
    write_json(&root.join("suite.json"), json!({ "name": "tmp-suite" }));

    let scenario_a = root.join("scenarios").join("a_scenario");
    write_json(
        &scenario_a.join("scenario.json"),
        json!({
            "name": "场景 A",
            "prompt": "请读取文件",
            "cassette": "a_scenario",
            "assertions": { "final_response_contains": ["ok"] }
        }),
    );
    fs::create_dir_all(scenario_a.join("workspace").join("nested")).expect("创建工作区目录");
    fs::write(scenario_a.join("workspace").join("hello.txt"), "hello").expect("写入文件");
    fs::write(
        scenario_a.join("workspace").join("nested").join("data.txt"),
        "data",
    )
    .expect("写入嵌套文件");

    let scenario_b = root.join("scenarios").join("b_scenario");
    write_json(
        &scenario_b.join("scenario.json"),
        json!({ "name": "场景 B", "prompt": "p", "cassette": "b_scenario" }),
    );

    let suite = FileScenarioLoader.load(&root).await.expect("加载套件");
    assert_eq!(suite.name, "tmp-suite");
    assert_eq!(suite.scenarios.len(), 2);
    assert_eq!(suite.scenarios[0].id, "a_scenario");
    assert_eq!(suite.scenarios[1].id, "b_scenario");
    let files = &suite.scenarios[0].workspace_files;
    assert_eq!(files.get("hello.txt").map(String::as_str), Some("hello"));
    assert_eq!(
        files.get("nested/data.txt").map(String::as_str),
        Some("data")
    );
    assert_eq!(
        suite.scenarios[0].assertions.final_response_contains,
        vec!["ok".to_owned()]
    );
}

#[tokio::test]
async fn file_loader_rejects_unknown_fields_and_escaping_paths() {
    let root = temp_root("oc-eval-loader-invalid");
    let scenario_dir = root.join("scenarios").join("escape");
    write_json(
        &scenario_dir.join("scenario.json"),
        json!({
            "name": "非法场景",
            "prompt": "p",
            "cassette": "escape",
            "unexpected": true
        }),
    );
    assert!(FileScenarioLoader.load(&root).await.is_err());

    write_json(
        &scenario_dir.join("scenario.json"),
        json!({
            "name": "非法场景",
            "prompt": "p",
            "cassette": "escape",
            "assertions": { "expected_files": [{ "path": "../outside.txt" }] }
        }),
    );
    let error = FileScenarioLoader
        .load(&root)
        .await
        .expect_err("必须拒绝越界路径");
    assert!(error.to_string().contains("工作区路径"), "{error}");
}

#[tokio::test]
async fn recorded_cassette_replays_in_different_workspace() {
    let store: Arc<dyn CassetteStore> = Arc::new(InMemoryCassetteStore::new());
    let scenario = simple_scenario(
        "sample",
        "sample",
        "ping",
        EvalAssertions {
            final_response_contains: vec!["pong".to_owned()],
            ..EvalAssertions::default()
        },
    );
    let workspace = record_cassette(store.clone(), &scenario, vec![final_text("pong")])
        .await
        .expect("录制成功");
    let id = CassetteId::new("sample").expect("合法 cassette 标识");
    let cassette = store
        .load(&id)
        .await
        .expect("读取 cassette")
        .expect("cassette 存在");
    let json = serde_json::to_string(&cassette).expect("序列化 cassette");
    assert!(
        json.contains("{{workspace}}"),
        "cassette 必须规范化工作区路径"
    );
    assert!(
        !json.contains("oc-eval-record"),
        "cassette 不得包含临时工作区绝对路径"
    );
    let _ = fs::remove_dir_all(&workspace);

    let replay_root = temp_root("oc-eval-replay-root");
    let runner = runner(
        store,
        EvalRunnerOptions {
            workspace_root: Some(replay_root.clone()),
            ..EvalRunnerOptions::default()
        },
    );
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let report = runner
        .run(
            EvalSuite {
                name: "tmp".to_owned(),
                scenarios: vec![scenario],
            },
            cancel,
        )
        .await
        .expect("跨路径回放应完成");
    assert_eq!(report.summary.total, 1);
    assert_eq!(
        report.summary.passed, 1,
        "失败原因：{:?}",
        report.results[0].failures
    );
    assert_eq!(report.results[0].model_calls, 1);
    assert_eq!(report.results[0].input_tokens, 12);
    assert!(
        fs::read_dir(&replay_root)
            .expect("读取回放根目录")
            .next()
            .is_none(),
        "默认应清理场景工作区"
    );
}

#[tokio::test]
async fn assertion_failures_are_isolated_and_reported() {
    let store: Arc<dyn CassetteStore> = Arc::new(InMemoryCassetteStore::new());
    let bad = simple_scenario(
        "bad",
        "bad",
        "ping",
        EvalAssertions {
            final_response_contains: vec!["expected".to_owned()],
            ..EvalAssertions::default()
        },
    );
    let good = simple_scenario(
        "good",
        "good",
        "ping",
        EvalAssertions {
            final_response_contains: vec!["ok".to_owned()],
            ..EvalAssertions::default()
        },
    );
    let workspace_bad = record_cassette(store.clone(), &bad, vec![final_text("actual")])
        .await
        .expect("录制 bad");
    let workspace_good = record_cassette(store.clone(), &good, vec![final_text("ok")])
        .await
        .expect("录制 good");
    let _ = fs::remove_dir_all(workspace_bad);
    let _ = fs::remove_dir_all(workspace_good);

    let runner = runner(store, EvalRunnerOptions::default());
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let report = runner
        .run(
            EvalSuite {
                name: "isolated".to_owned(),
                scenarios: vec![bad, good],
            },
            cancel,
        )
        .await
        .expect("单场景失败不应中断");
    assert_eq!(report.summary.total, 2);
    assert_eq!(report.summary.failed, 1);
    assert_eq!(report.summary.passed, 1);
    assert!(!report.results[0].passed);
    assert!(
        report.results[0]
            .failures
            .iter()
            .any(|failure| failure.contains("最终回复缺少片段：expected"))
    );
    assert!(report.results[1].passed);
    let markdown = render_markdown(&report);
    assert!(markdown.contains("失败"));
    assert!(markdown.contains("最终回复缺少片段"));
}

#[tokio::test]
async fn keep_workspaces_preserves_scenario_directory() {
    let store: Arc<dyn CassetteStore> = Arc::new(InMemoryCassetteStore::new());
    let scenario = simple_scenario("keep", "keep", "ping", EvalAssertions::default());
    let workspace = record_cassette(store.clone(), &scenario, vec![final_text("pong")])
        .await
        .expect("录制成功");
    let _ = fs::remove_dir_all(workspace);

    let root = temp_root("oc-eval-keep-root");
    let runner = runner(
        store,
        EvalRunnerOptions {
            workspace_root: Some(root.clone()),
            keep_workspaces: true,
            ..EvalRunnerOptions::default()
        },
    );
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let report = runner
        .run(
            EvalSuite {
                name: "keep".to_owned(),
                scenarios: vec![scenario],
            },
            cancel,
        )
        .await
        .expect("运行评测");
    assert!(report.results[0].passed);
    let entries: Vec<_> = fs::read_dir(&root).expect("读取保留根目录").collect();
    assert_eq!(entries.len(), 1, "应保留一个场景工作区目录");
    let kept = entries[0]
        .as_ref()
        .expect("目录项")
        .path()
        .join("workspace");
    assert_eq!(
        fs::read_to_string(kept.join("data.txt")).expect("读取保留文件"),
        "hello eval"
    );
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn missing_cassette_and_unplayed_interactions_mark_scenario_failed() {
    let store: Arc<dyn CassetteStore> = Arc::new(InMemoryCassetteStore::new());
    let missing = simple_scenario("missing", "missing", "ping", EvalAssertions::default());
    let unplayed_scenario =
        simple_scenario("unplayed", "unplayed", "ping", EvalAssertions::default());
    let workspace = record_cassette(store.clone(), &unplayed_scenario, vec![final_text("pong")])
        .await
        .expect("录制 unplayed");
    let _ = fs::remove_dir_all(workspace);

    // 复制一条交互，制造回放结束后永远无法消费的录制。
    let id = CassetteId::new("unplayed").expect("合法 cassette 标识");
    let cassette = store
        .load(&id)
        .await
        .expect("读取 cassette")
        .expect("cassette 存在");
    let mut doubled = cassette.clone();
    doubled.interactions.push(cassette.interactions[0].clone());
    store.save(&doubled).await.expect("保存构造 cassette");

    let runner = runner(store, EvalRunnerOptions::default());
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let report = runner
        .run(
            EvalSuite {
                name: "failures".to_owned(),
                scenarios: vec![missing, unplayed_scenario],
            },
            cancel,
        )
        .await
        .expect("应产出报告");
    assert_eq!(report.summary.failed, 2);
    let missing_text = report.results[0].failures.join("；");
    assert!(missing_text.contains("cassette"), "{missing_text}");
    let unplayed_text = report.results[1].failures.join("；");
    assert!(unplayed_text.contains("未消费"), "{unplayed_text}");
}

#[tokio::test]
async fn cancelled_token_aborts_run() {
    let store: Arc<dyn CassetteStore> = Arc::new(InMemoryCassetteStore::new());
    let scenario = simple_scenario("cancelled", "cancelled", "ping", EvalAssertions::default());
    let runner = runner(store, EvalRunnerOptions::default());
    let (_tx, cancel) = tokio::sync::watch::channel(true);
    let error = runner
        .run(
            EvalSuite {
                name: "cancel".to_owned(),
                scenarios: vec![scenario],
            },
            cancel,
        )
        .await
        .expect_err("取消必须返回错误");
    assert_eq!(error, EvalError::Cancelled);
}

#[tokio::test]
async fn builtin_evals_suite_passes_offline_from_cassettes() {
    let root = repo_root();
    let suite_dir = root.join("evals");
    let cassettes_dir = suite_dir.join("cassettes");
    let suite = FileScenarioLoader
        .load(&suite_dir)
        .await
        .expect("加载内置评测套件");
    assert_eq!(suite.scenarios.len(), 4);
    for scenario in &suite.scenarios {
        let path = cassettes_dir.join(format!("{}.json", scenario.cassette));
        assert!(path.is_file(), "缺少 cassette：{}", path.display());
    }
    let store: Arc<dyn CassetteStore> = Arc::new(FileCassetteStore::new(&cassettes_dir));
    let runner = runner(store, EvalRunnerOptions::default());
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let report = runner.run(suite, cancel).await.expect("离线评测应完成");
    assert_eq!(report.summary.total, 4);
    assert_eq!(report.summary.failed, 0, "失败详情：{:#?}", report.results);
    assert!((report.summary.success_rate - 1.0).abs() < f64::EPSILON);
    let code_fix = report
        .results
        .iter()
        .find(|result| result.scenario_id == SCENARIO_CODE_FIX)
        .expect("code_fix 结果");
    assert_eq!(code_fix.tool_calls, 2);
    assert!(code_fix.input_tokens > 0);
    let compaction = report
        .results
        .iter()
        .find(|result| result.scenario_id == SCENARIO_LONG_COMPACTION)
        .expect("long_compaction 结果");
    assert_eq!(compaction.model_calls, 3, "两次对话 + 一次压缩摘要");
    assert_eq!(compaction.tool_calls, 1);
    assert!(report.summary.latency_p50_ms <= report.summary.latency_p95_ms);
    assert!(
        render_markdown(&report).contains("# 评测报告：opencreative-harness"),
        "Markdown 报告应包含套件标题"
    );
}

#[tokio::test]
async fn builtin_evals_suite_meets_checked_in_slo() {
    let root = repo_root();
    let suite = FileScenarioLoader
        .load(&root.join("evals"))
        .await
        .expect("加载内置评测套件");
    let slo_text =
        fs::read_to_string(root.join("evals").join("slo.json")).expect("读取 evals/slo.json");
    let thresholds = EvalSloThresholds::from_json(&slo_text).expect("解析 SLO 阈值");
    let store: Arc<dyn CassetteStore> =
        Arc::new(FileCassetteStore::new(root.join("evals").join("cassettes")));
    let runner = runner(store, EvalRunnerOptions::default());
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let report = runner.run(suite, cancel).await.expect("运行内置套件");
    let violations = thresholds.evaluate(&report);
    assert!(violations.is_empty(), "内置套件未满足 SLO：{violations:?}");
}

#[tokio::test]
#[ignore = "显式 opt-in：重新录制 evals/cassettes 下的内置 cassette"]
async fn record_builtin_evals_cassettes() {
    let root = repo_root();
    let suite_dir = root.join("evals");
    let cassettes_dir = suite_dir.join("cassettes");
    let suite = FileScenarioLoader
        .load(&suite_dir)
        .await
        .expect("加载内置评测套件");
    let store: Arc<dyn CassetteStore> = Arc::new(FileCassetteStore::new(&cassettes_dir));
    for scenario in &suite.scenarios {
        let responses = scripted_responses(&scenario.id);
        let workspace = record_cassette(store.clone(), scenario, responses)
            .await
            .unwrap_or_else(|error| panic!("录制场景 {} 失败：{error}", scenario.id));
        let _ = fs::remove_dir_all(workspace);
    }
}
