//! 文件系统 Skill 目录：扫描 `~/.opencreative/skills` 与 `<project>/.opencreative/skills`。
//!
//! 发现规则：`<root>/<name>/SKILL.md`；`name` 取 frontmatter `name` 或目录名。
//! 同名技能以**项目级优先**，其余按名称稳定排序。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::error::SkillError;
use super::types::{SkillDocument, SkillMetadata, SkillScope};
use agent_skills::SkillDirectory;

const APP_DIR: &str = ".opencreative";
const SKILLS_DIR: &str = "skills";

/// Skill 目录端口：列表只加载元数据，正文按需加载（渐进式披露）。
pub trait SkillCatalog: Send + Sync {
    /// 列出用户级与给定项目目录下的全部技能元数据。
    fn list(&self, project_dir: &Path) -> Result<Vec<SkillMetadata>, SkillError>;
    /// 按名称加载完整技能文档（项目级覆盖用户级）。
    fn load(&self, name: &str, project_dir: &Path) -> Result<SkillDocument, SkillError>;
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
}

impl FileSkillCatalog {
    /// 只使用给定用户级根目录（测试或自定义目录）。
    pub fn with_user_root(root: SkillRoot) -> Self {
        Self {
            user_root: Some(root),
        }
    }

    /// 使用 `~/.opencreative/skills` 作为用户级根目录。
    pub fn user_default() -> Self {
        Self {
            user_root: SkillRoot::user_default(),
        }
    }

    fn index(&self, project_dir: &Path) -> Result<BTreeMap<String, SkillMetadata>, SkillError> {
        let mut index = BTreeMap::new();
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
        let loaded = SkillDirectory::load(&metadata.dir)
            .map_err(|error| SkillError::Io(error.to_string()))?;
        Ok(SkillDocument {
            metadata,
            body: loaded.skill().body_trimmed().to_owned(),
        })
    }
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
        let Ok(loaded) = SkillDirectory::load(&dir) else {
            continue;
        };
        let skill = loaded.skill();
        let frontmatter = skill.frontmatter();
        skills.push(SkillMetadata {
            name: frontmatter.name().as_str().to_owned(),
            description: frontmatter.description().as_str().to_owned(),
            scope: root.scope,
            dir: dir.clone(),
            entry_file,
            allowed_tools: frontmatter
                .allowed_tools()
                .map(|tools| tools.as_slice().to_vec())
                .unwrap_or_default(),
            metadata: frontmatter
                .metadata()
                .map(|metadata| {
                    metadata
                        .iter()
                        .map(|(key, value)| (key.to_owned(), value.to_owned()))
                        .collect()
                })
                .unwrap_or_default(),
            license: frontmatter.license().map(str::to_owned),
            compatibility: frontmatter
                .compatibility()
                .map(|compatibility| compatibility.as_str().to_owned()),
        });
    }
    Ok(skills)
}

/// 解析用户主目录：Windows 用 `USERPROFILE`，Unix 用 `HOME`。
pub fn home_dir() -> Option<PathBuf> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(key).map(PathBuf::from)
}
