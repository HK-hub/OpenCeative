//! Skill 体系白盒测试：基于 Agent Skills 标准的目录扫描、加载与索引渲染。

use std::path::{Path, PathBuf};

use crate::harness::skills::{
    FileSkillCatalog, SKILL_INDEX_HEADER, SkillCatalog, SkillError, SkillRoot, SkillScope,
    render_skill_index, within_token_budget,
};

fn write_skill(root: &Path, name: &str, description: &str, body: &str) -> PathBuf {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).expect("创建技能目录");
    let content = format!("---\nname: {name}\ndescription: {description}\n---\n\n{body}\n");
    std::fs::write(dir.join("SKILL.md"), content).expect("写入 SKILL.md");
    dir
}

fn temp_root(prefix: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "{prefix}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or_default()
    ));
    std::fs::create_dir_all(&root).expect("创建临时根目录");
    root
}

#[test]
fn catalog_lists_project_and_user_skills_with_project_precedence() {
    let user_root = temp_root("oc-skills-user");
    let project_root = temp_root("oc-skills-project");
    write_skill(&user_root, "shared", "用户级描述", "用户正文");
    let project_skills = project_root.join(".opencreative").join("skills");
    std::fs::create_dir_all(&project_skills).expect("创建项目技能目录");
    write_skill(&project_skills, "shared", "项目级描述", "项目正文");
    write_skill(&project_skills, "named", "命名技能", "正文");

    let catalog = FileSkillCatalog::with_user_root(SkillRoot {
        scope: SkillScope::User,
        path: user_root,
    });
    let listed = catalog.list(&project_root).expect("列出技能");
    let names: Vec<&str> = listed.iter().map(|skill| skill.name.as_str()).collect();
    assert_eq!(names, vec!["named", "shared"]);
    let shared = listed
        .iter()
        .find(|skill| skill.name == "shared")
        .expect("存在 shared");
    assert_eq!(shared.description, "项目级描述", "项目级必须覆盖用户级");
    assert_eq!(shared.scope, SkillScope::Project);
}

#[test]
fn catalog_loads_body_on_demand_and_reports_missing() {
    let project_root = temp_root("oc-skills-load");
    let skills_dir = project_root.join(".opencreative").join("skills");
    std::fs::create_dir_all(&skills_dir).expect("创建技能目录");
    write_skill(&skills_dir, "deploy", "部署", "部署步骤正文");

    let catalog = FileSkillCatalog::default();
    let document = catalog.load("deploy", &project_root).expect("加载技能");
    assert_eq!(document.body, "部署步骤正文");
    assert_eq!(document.metadata.name, "deploy");
    assert!(matches!(
        catalog.load("missing", &project_root),
        Err(SkillError::NotFound(_))
    ));
}

#[test]
fn catalog_ignores_invalid_or_incomplete_skill_directories() {
    let project_root = temp_root("oc-skills-invalid");
    let skills_dir = project_root.join(".opencreative").join("skills");
    std::fs::create_dir_all(skills_dir.join("broken")).expect("创建目录");
    std::fs::write(skills_dir.join("broken").join("SKILL.md"), "无 frontmatter").expect("写入");
    std::fs::create_dir_all(skills_dir.join("empty")).expect("创建空目录");
    let catalog = FileSkillCatalog::default();
    assert!(catalog.list(&project_root).expect("列出").is_empty());
}

#[test]
fn index_rendering_lists_name_and_description_only() {
    let project_root = temp_root("oc-skills-render");
    let skills_dir = project_root.join(".opencreative").join("skills");
    std::fs::create_dir_all(&skills_dir).expect("创建技能目录");
    write_skill(&skills_dir, "deploy", "部署流程", "不应出现在索引里的正文");

    let catalog = FileSkillCatalog::default();
    let listed = catalog.list(&project_root).expect("列出");
    let rendered = render_skill_index(&listed, 0);
    assert!(rendered.starts_with(SKILL_INDEX_HEADER));
    assert!(rendered.contains("deploy：部署流程"));
    assert!(
        !rendered.contains("不应出现在索引里的正文"),
        "第一层索引不得泄露正文"
    );
}

#[test]
fn budget_trims_index_entries() {
    let project_root = temp_root("oc-skills-budget");
    let skills_dir = project_root.join(".opencreative").join("skills");
    std::fs::create_dir_all(&skills_dir).expect("创建技能目录");
    for index in 0..3 {
        let name = format!("skill-{index}");
        write_skill(&skills_dir, &name, &format!("描述{index}"), "正文");
    }
    let catalog = FileSkillCatalog::default();
    let listed = catalog.list(&project_root).expect("列出");
    let estimate = |text: &str| text.chars().count() as u64;
    let bounded = within_token_budget(listed, 30, estimate);
    assert_eq!(bounded.skills.len(), 1, "预算不足时至少保留第一条");
    assert_eq!(bounded.omitted, 2, "其余技能应统计为省略");
}
