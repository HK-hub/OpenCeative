//! 评测指标聚合、百分位计算与 Markdown 报告渲染。

use std::fmt::Write;

use super::types::{EvalReport, EvalScenarioResult, EvalSummary};

/// p50 百分位常量。
const PERCENTILE_P50: u8 = 50;
/// p95 百分位常量。
const PERCENTILE_P95: u8 = 95;
/// 百分位计算上限。
const MAX_PERCENTILE: u8 = 100;

/// nearest-rank 百分位（`ceil(p/100 * n)`）；空集合或 `p == 0` 返回 0。
pub fn percentile_ms(values: &[u64], percentile: u8) -> u64 {
    if values.is_empty() || percentile == 0 {
        return 0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let rank = usize::from(percentile.min(MAX_PERCENTILE))
        .saturating_mul(sorted.len())
        .div_ceil(100);
    let index = rank.saturating_sub(1).min(sorted.len() - 1);
    sorted[index]
}

/// 汇总场景结果并生成报告。
pub fn summarize(suite: &str, results: Vec<EvalScenarioResult>) -> EvalReport {
    let latencies: Vec<u64> = results.iter().map(|result| result.latency_ms).collect();
    let total = u32::try_from(results.len()).unwrap_or(u32::MAX);
    let passed =
        u32::try_from(results.iter().filter(|result| result.passed).count()).unwrap_or(u32::MAX);
    let summary = EvalSummary {
        total,
        passed,
        failed: total.saturating_sub(passed),
        success_rate: if total == 0 {
            0.0
        } else {
            f64::from(passed) / f64::from(total)
        },
        total_model_calls: results
            .iter()
            .map(|result| u64::from(result.model_calls))
            .sum(),
        total_tool_calls: results
            .iter()
            .map(|result| u64::from(result.tool_calls))
            .sum(),
        total_input_tokens: sum_tokens(&results, |result| result.input_tokens),
        total_output_tokens: sum_tokens(&results, |result| result.output_tokens),
        total_cache_read_tokens: sum_tokens(&results, |result| result.cache_read_tokens),
        total_cache_write_tokens: sum_tokens(&results, |result| result.cache_write_tokens),
        total_cost_micros: sum_tokens(&results, |result| result.cost_micros),
        latency_p50_ms: percentile_ms(&latencies, PERCENTILE_P50),
        latency_p95_ms: percentile_ms(&latencies, PERCENTILE_P95),
    };
    EvalReport {
        suite: suite.to_owned(),
        results,
        summary,
    }
}

fn sum_tokens(results: &[EvalScenarioResult], field: fn(&EvalScenarioResult) -> u64) -> u64 {
    results.iter().map(field).fold(0_u64, u64::saturating_add)
}

/// 渲染中文 Markdown 报告：汇总指标 + 每场景表格与失败原因。
pub fn render_markdown(report: &EvalReport) -> String {
    let mut output = String::new();
    let summary = &report.summary;
    let _ = writeln!(output, "# 评测报告：{}", report.suite);
    let _ = writeln!(output);
    let _ = writeln!(
        output,
        "- 场景：{}（通过 {}，失败 {}）",
        summary.total, summary.passed, summary.failed
    );
    let _ = writeln!(output, "- 成功率：{:.2}%", summary.success_rate * 100.0);
    let _ = writeln!(
        output,
        "- 步数：模型调用 {}；工具调用 {}",
        summary.total_model_calls, summary.total_tool_calls
    );
    let _ = writeln!(
        output,
        "- token：输入 {}；输出 {}；缓存读取 {}；缓存写入 {}",
        summary.total_input_tokens,
        summary.total_output_tokens,
        summary.total_cache_read_tokens,
        summary.total_cache_write_tokens
    );
    let _ = writeln!(output, "- 成本（micro-USD）：{}", summary.total_cost_micros);
    let _ = writeln!(
        output,
        "- 延迟：p50 {} ms；p95 {} ms",
        summary.latency_p50_ms, summary.latency_p95_ms
    );
    let _ = writeln!(output);
    let _ = writeln!(
        output,
        "| 场景 | 结果 | 试验 | pass@k | 模型调用 | 工具调用 | 输入 token | 输出 token | 成本 | 延迟(ms) | 失败原因 |"
    );
    let _ = writeln!(output, "|---|---|---|---|---|---|---|---|---|---|---|");
    for result in &report.results {
        let status = if result.passed { "通过" } else { "失败" };
        let failures = table_cell(&result.failures.join("；"));
        let trials = format!(
            "{}/{}",
            result.trial_summary.passed, result.trial_summary.trials
        );
        let pass_at_k = result
            .trial_summary
            .pass_at_k
            .map(|value| format!("{:.2}", value))
            .unwrap_or_else(|| "-".to_owned());
        let _ = writeln!(
            output,
            "| {} | {status} | {trials} | {pass_at_k} | {} | {} | {} | {} | {} | {} | {failures} |",
            table_cell(&result.scenario_id),
            result.model_calls,
            result.tool_calls,
            result.input_tokens,
            result.output_tokens,
            result.cost_micros,
            result.latency_ms
        );
    }
    output
}

fn table_cell(text: &str) -> String {
    text.replace('|', "\\|")
        .replace(['\r', '\n'], " ")
        .trim()
        .to_owned()
}
