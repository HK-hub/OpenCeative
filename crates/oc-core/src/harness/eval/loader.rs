//! 文件场景加载器：读取 `<root>/suite.json?` 与 `<root>/scenarios/<id>/`。
//!
//! 场景目录包含 `scenario.json` 与可选 `workspace/` 目录；工作区文件按文本
//! （UTF-8）读取为相对路径 → 内容映射，路径必须为相对普通路径。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::ports::{EvalFuture, ScenarioLoader};
use super::trials::EvalTrials;
use super::types::{
    EvalAssertions, EvalError, EvalScenario, EvalSettingsOverride, EvalSuite, validate_scenario_id,
    validate_workspace_relative_path,
};

const SUITE_MANIFEST: &str = "suite.json";
const SCENARIOS_DIR: &str = "scenarios";
const SCENARIO_MANIFEST: &str = "scenario.json";
const WORKSPACE_DIR: &str = "workspace";
const MAX_SCENARIOS: usize = 128;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SuiteManifest {
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScenarioManifest {
    name: String,
    #[serde(default)]
    description: String,
    prompt: String,
    #[serde(default)]
    model: Option<String>,
    cassette: String,
    #[serde(default)]
    settings: EvalSettingsOverride,
    #[serde(default)]
    assertions: EvalAssertions,
    #[serde(default = "default_trials")]
    trials: u32,
    #[serde(default)]
    pass_at_k: Option<u32>,
    #[serde(default)]
    judge_rubric: Option<String>,
}

/// 基于文件系统的场景加载器。
#[derive(Debug, Default, Clone, Copy)]
pub struct FileScenarioLoader;

impl ScenarioLoader for FileScenarioLoader {
    fn load(&self, root: &Path) -> EvalFuture<'_, Result<EvalSuite, EvalError>> {
        let root = root.to_path_buf();
        Box::pin(async move { load_suite(&root) })
    }
}

fn load_suite(root: &Path) -> Result<EvalSuite, EvalError> {
    let name = load_suite_name(root)?;
    let scenarios_root = root.join(SCENARIOS_DIR);
    if !scenarios_root.is_dir() {
        return Err(EvalError::InvalidScenario(format!(
            "缺少场景目录：{}",
            scenarios_root.display()
        )));
    }
    let directories = scenario_directories(&scenarios_root)?;
    if directories.is_empty() {
        return Err(EvalError::InvalidScenario(format!(
            "场景目录为空：{}",
            scenarios_root.display()
        )));
    }
    if directories.len() > MAX_SCENARIOS {
        return Err(EvalError::InvalidScenario(format!(
            "场景数量超过上限 {MAX_SCENARIOS}"
        )));
    }
    let mut scenarios = Vec::with_capacity(directories.len());
    for directory in directories {
        scenarios.push(load_scenario(&directory)?);
    }
    Ok(EvalSuite { name, scenarios })
}

fn load_suite_name(root: &Path) -> Result<String, EvalError> {
    let manifest_path = root.join(SUITE_MANIFEST);
    if manifest_path.is_file() {
        let manifest: SuiteManifest = read_json(&manifest_path, "套件清单")?;
        if manifest.name.trim().is_empty() {
            return Err(EvalError::InvalidScenario("套件名称不能为空".to_owned()));
        }
        return Ok(manifest.name);
    }
    let fallback = root
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("eval");
    Ok(fallback.to_owned())
}

fn scenario_directories(scenarios_root: &Path) -> Result<Vec<PathBuf>, EvalError> {
    let entries = fs::read_dir(scenarios_root).map_err(|error| {
        EvalError::InvalidScenario(format!(
            "无法读取场景目录 {}：{error}",
            scenarios_root.display()
        ))
    })?;
    let mut directories = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|error| EvalError::InvalidScenario(format!("读取场景目录项失败：{error}")))?
            .path();
        if path.is_dir() {
            directories.push(path);
        }
    }
    directories.sort();
    Ok(directories)
}

fn load_scenario(directory: &Path) -> Result<EvalScenario, EvalError> {
    let id = directory
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_owned();
    validate_scenario_id(&id)?;
    let manifest: ScenarioManifest = read_json(&directory.join(SCENARIO_MANIFEST), "场景清单")?;
    let workspace_files = read_workspace_files(&directory.join(WORKSPACE_DIR))?;
    let scenario = EvalScenario {
        id,
        name: manifest.name,
        description: manifest.description,
        prompt: manifest.prompt,
        model: manifest.model,
        settings: manifest.settings,
        cassette: manifest.cassette,
        workspace_files,
        assertions: manifest.assertions,
        trials: EvalTrials {
            trials: manifest.trials,
            pass_at_k: manifest.pass_at_k,
            judge_rubric: manifest.judge_rubric,
        },
    };
    scenario.validate()?;
    Ok(scenario)
}

fn default_trials() -> u32 {
    super::trials::DEFAULT_EVAL_TRIALS
}

fn read_json<T: DeserializeOwned>(path: &Path, what: &str) -> Result<T, EvalError> {
    let text = fs::read_to_string(path).map_err(|error| {
        EvalError::InvalidScenario(format!("无法读取{what} {}：{error}", path.display()))
    })?;
    serde_json::from_str(&text).map_err(|error| {
        EvalError::InvalidScenario(format!("{what}解析失败 {}：{error}", path.display()))
    })
}

fn read_workspace_files(root: &Path) -> Result<BTreeMap<String, String>, EvalError> {
    let mut files = BTreeMap::new();
    if !root.exists() {
        return Ok(files);
    }
    if !root.is_dir() {
        return Err(EvalError::InvalidScenario(format!(
            "工作区路径不是目录：{}",
            root.display()
        )));
    }
    collect_workspace_files(root, root, &mut files)?;
    Ok(files)
}

fn collect_workspace_files(
    root: &Path,
    directory: &Path,
    files: &mut BTreeMap<String, String>,
) -> Result<(), EvalError> {
    let mut entries: Vec<PathBuf> = fs::read_dir(directory)
        .map_err(|error| {
            EvalError::InvalidScenario(format!(
                "无法读取工作区目录 {}：{error}",
                directory.display()
            ))
        })?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    entries.sort();
    for path in entries {
        let metadata = fs::metadata(&path).map_err(|error| {
            EvalError::InvalidScenario(format!("无法读取工作区项 {}：{error}", path.display()))
        })?;
        if metadata.is_dir() {
            collect_workspace_files(root, &path, files)?;
            continue;
        }
        if !metadata.is_file() {
            continue;
        }
        let relative = relative_workspace_path(root, &path)?;
        let content = fs::read_to_string(&path).map_err(|error| {
            EvalError::InvalidScenario(format!(
                "工作区文件非 UTF-8 或不可读：{relative}（{error}）"
            ))
        })?;
        files.insert(relative, content);
    }
    Ok(())
}

fn relative_workspace_path(root: &Path, path: &Path) -> Result<String, EvalError> {
    let relative = path.strip_prefix(root).map_err(|_| {
        EvalError::InvalidScenario(format!("工作区文件不在根目录内：{}", path.display()))
    })?;
    let parts: Vec<String> = relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect();
    let joined = parts.join("/");
    validate_workspace_relative_path(&joined)?;
    Ok(joined)
}
