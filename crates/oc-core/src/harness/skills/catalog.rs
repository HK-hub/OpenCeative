//! 文件系统 Skill 目录：扫描 `~/.opencreative/skills` 与 `<project>/.opencreative/skills`。
//!
//! 发现规则：`<root>/<name>/SKILL.md`；`name` 取 frontmatter `name` 或目录名。
//! 同名技能以**项目级优先**，其余按名称稳定排序。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::builtin::{builtin_document, builtin_documents};
use super::error::SkillError;
use super::types::{SkillDocument, SkillMetadata, SkillResources, SkillScope};
use agent_skills::LenientSkillDirectory;

const APP_DIR: &str = ".opencreative";
const SKILLS_DIR: &str = "skills";
const MAX_SKILL_MODEL_CHARS: usize = 256;
const MODEL_METADATA_KEY: &str = "model";
const MODEL_FIELD: &str = "model";
const DISABLE_MODEL_INVOCATION_FIELD: &str = "disable-model-invocation";

/// Skill 目录端口：列表只加载元数据，正文按需加载（渐进式披露）。
pub trait SkillCatalog: Send + Sync {
    /// 列出用户级与给定项目目录下的全部技能元数据。
    fn list(&self, project_dir: &Path) -> Result<Vec<SkillMetadata>, SkillError>;
    /// 按名称加载完整技能文档（项目级覆盖用户级）。
    fn load(&self, name: &str, project_dir: &Path) -> Result<SkillDocument, SkillError>;
    /// 列举技能下的 `references/` 与 `scripts/` 资源（相对路径）。
    fn resources(&self, name: &str, project_dir: &Path) -> Result<SkillResources, SkillError>;
}

/// 一个挂载的 Skill 根目录。
#[derive(Debug, Clone)]
pub struct SkillRoot {
    /// 作用域。
    pub scope: SkillScope,
    /// `skills/` 目录路径。
    pub path: PathBuf,
}

impl SkillRoot {
    /// 用户级根目录：`<home>/.opencreative/skills`。
    pub fn user_default() -> Option<Self> {
        home_dir().map(|home| Self {
            scope: SkillScope::User,
            path: home.join(APP_DIR).join(SKILLS_DIR),
        })
    }

    /// 项目级根目录：`<project>/.opencreative/skills`。
    pub fn project_default(project_dir: &Path) -> Self {
        Self {
            scope: SkillScope::Project,
            path: project_dir.join(APP_DIR).join(SKILLS_DIR),
        }
    }
}

/// 基于文件系统的 Skill 目录。
#[derive(Debug, Clone, Default)]
pub struct FileSkillCatalog {
    user_root: Option<SkillRoot>,
    include_builtins: bool,
}

impl FileSkillCatalog {
    /// 只使用给定用户级根目录（测试或自定义目录）。
    pub fn with_user_root(root: SkillRoot) -> Self {
        Self {
            user_root: Some(root),
            include_builtins: false,
        }
    }

    /// 使用 `~/.opencreative/skills` 作为用户级根目录。
    pub fn user_default() -> Self {
        Self {
            user_root: SkillRoot::user_default(),
            include_builtins: true,
        }
    }

    /// 显式启用内置示例技能。
    pub fn with_builtins(mut self) -> Self {
        self.include_builtins = true;
        self
    }

    fn index(&self, project_dir: &Path) -> Result<BTreeMap<String, SkillMetadata>, SkillError> {
        let mut index = BTreeMap::new();
        if self.include_builtins {
            for document in builtin_documents() {
                index.insert(document.metadata.name.clone(), document.metadata);
            }
        }
        if let Some(user) = &self.user_root {
            index_into(&mut index, user)?;
        }
        index_into(&mut index, &SkillRoot::project_default(project_dir))?;
        Ok(index)
    }
}

fn index_into(
    index: &mut BTreeMap<String, SkillMetadata>,
    root: &SkillRoot,
) -> Result<(), SkillError> {
    for metadata in scan_root(root)? {
        index.insert(metadata.name.clone(), metadata);
    }
    Ok(())
}

impl SkillCatalog for FileSkillCatalog {
    fn list(&self, project_dir: &Path) -> Result<Vec<SkillMetadata>, SkillError> {
        Ok(self.index(project_dir)?.into_values().collect())
    }

    fn load(&self, name: &str, project_dir: &Path) -> Result<SkillDocument, SkillError> {
        let mut index = self.index(project_dir)?;
        let metadata = index
            .remove(name)
            .ok_or_else(|| SkillError::NotFound(name.to_owned()))?;
        if metadata.scope == SkillScope::Builtin {
            return builtin_document(name).ok_or_else(|| SkillError::NotFound(name.to_owned()));
        }
        let loaded = LenientSkillDirectory::load(&metadata.dir)
            .map_err(|error| SkillError::Io(error.to_string()))?;
        Ok(SkillDocument {
            metadata,
            body: loaded.skill().body().trim().to_owned(),
        })
    }

    fn resources(&self, name: &str, project_dir: &Path) -> Result<SkillResources, SkillError> {
        let index = self.index(project_dir)?;
        let metadata = index
            .get(name)
            .ok_or_else(|| SkillError::NotFound(name.to_owned()))?;
        if metadata.scope == SkillScope::Builtin {
            return Ok(SkillResources::default());
        }
        Ok(SkillResources {
            references: scan_assets(&metadata.dir, "references")?,
            scripts: scan_assets(&metadata.dir, "scripts")?,
        })
    }
}

const MAX_SKILL_ASSETS_PER_KIND: usize = 64;
const MAX_SKILL_ASSET_DEPTH: usize = 2;

fn scan_assets(skill_dir: &Path, subdir: &str) -> Result<Vec<String>, SkillError> {
    let root = skill_dir.join(subdir);
    let mut assets = Vec::new();
    collect_assets(skill_dir, &root, 0, &mut assets)?;
    assets.sort();
    Ok(assets)
}

fn collect_assets(
    skill_dir: &Path,
    dir: &Path,
    depth: usize,
    assets: &mut Vec<String>,
) -> Result<(), SkillError> {
    if depth > MAX_SKILL_ASSET_DEPTH || assets.len() >= MAX_SKILL_ASSETS_PER_KIND {
        return Ok(());
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(SkillError::Io(format!("{}: {error}", dir.display()))),
    };
    for entry in entries.flatten() {
        if assets.len() >= MAX_SKILL_ASSETS_PER_KIND {
            break;
        }
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|error| SkillError::Io(error.to_string()))?;
        if file_type.is_symlink() {
            continue;
        }
        let relative = path
            .strip_prefix(skill_dir)
            .map_err(|_| SkillError::PathOutsideSkill(path.display().to_string()))?;
        if relative
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
        {
            continue;
        }
        if file_type.is_dir() {
            collect_assets(skill_dir, &path, depth + 1, assets)?;
        } else if file_type.is_file() {
            assets.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(())
}

fn scan_root(root: &SkillRoot) -> Result<Vec<SkillMetadata>, SkillError> {
    let entries = match std::fs::read_dir(&root.path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(SkillError::Io(format!("{}: {error}", root.path.display()))),
    };
    let mut skills = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let entry_file = dir.join(SkillMetadata::entry_file_name());
        if !entry_file.is_file() {
            continue;
        }
        // 用 Agent Skills 开放标准实现校验 frontmatter、name/description 与目录布局。
        let Ok(loaded) = LenientSkillDirectory::load(&dir) else {
            continue;
        };
        let skill = loaded.skill();
        let metadata: BTreeMap<String, String> = skill
            .metadata()
            .map(|metadata| {
                metadata
                    .iter()
                    .map(|(key, value)| (key.to_owned(), value.to_owned()))
                    .collect()
            })
            .unwrap_or_default();
        let extensions = parse_skill_extensions(&entry_file);
        let model = extensions
            .model
            .or_else(|| metadata.get(MODEL_METADATA_KEY).cloned())
            .filter(|model| valid_model(model));
        skills.push(SkillMetadata {
            name: skill.name().to_owned(),
            description: skill.description().as_str().to_owned(),
            scope: root.scope,
            dir: dir.clone(),
            entry_file,
            allowed_tools: skill
                .allowed_tools()
                .map(|tools| tools.as_slice().to_vec())
                .unwrap_or_default(),
            metadata,
            license: skill.license().map(str::to_owned),
            compatibility: skill
                .compatibility()
                .map(|compatibility| compatibility.as_str().to_owned()),
            model,
            disable_model_invocation: extensions.disable_model_invocation,
        });
    }
    Ok(skills)
}

/// 解析用户主目录：Windows 用 `USERPROFILE`，Unix 用 `HOME`。
pub fn home_dir() -> Option<PathBuf> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(key).map(PathBuf::from)
}

#[derive(Default)]
struct SkillExtensions {
    model: Option<String>,
    disable_model_invocation: bool,
}

fn parse_skill_extensions(entry_file: &Path) -> SkillExtensions {
    let Ok(content) = std::fs::read_to_string(entry_file) else {
        return SkillExtensions::default();
    };
    let Some(yaml) = frontmatter_yaml(&content) else {
        return SkillExtensions::default();
    };
    let Ok(serde_yml::Value::Mapping(mapping)) = serde_yml::from_str::<serde_yml::Value>(yaml)
    else {
        return SkillExtensions::default();
    };
    let lookup = |key: &str| mapping.get(serde_yml::Value::String(key.to_owned()));
    let model = lookup(MODEL_FIELD)
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| valid_model(value))
        .map(str::to_owned);
    let disable_model_invocation = lookup(DISABLE_MODEL_INVOCATION_FIELD)
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    SkillExtensions {
        model,
        disable_model_invocation,
    }
}

fn frontmatter_yaml(content: &str) -> Option<&str> {
    let trimmed = content.strip_prefix('\u{feff}').unwrap_or(content);
    let start = trimmed.find('\n')? + 1;
    if trimmed[..start].trim() != "---" {
        return None;
    }
    let rest = &trimmed[start..];
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        let marker = line.trim_end_matches(['\r', '\n']).trim();
        if marker == "---" || marker == "..." {
            return Some(&rest[..offset]);
        }
        offset += line.len();
    }
    None
}

fn valid_model(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= MAX_SKILL_MODEL_CHARS
        && !trimmed.chars().any(char::is_control)
}
