//! Skill RPC 与资源列举测试。

mod common;

use std::fs;

use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_protocol::{
    RequestId, RpcRequest, RpcResponse, SkillListResult, SkillLoadParams, SkillLoadResult, methods,
};
use serde_json::json;

async fn call(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    method: &str,
    params: serde_json::Value,
) -> RpcResponse {
    service
        .handle(
            state,
            RpcRequest::from_params(RequestId::Integer(id), method, &params).expect("构造请求"),
        )
        .await
}

#[tokio::test]
async fn skill_list_and_load_expose_resources_and_provenance() {
    let root = temp_root("oc-p2-skill-rpc");
    let (repositories, session_id) = setup_session(&root).await;
    let project = repositories
        .projects
        .list_projects()
        .await
        .expect("列出项目")
        .into_iter()
        .next()
        .expect("存在项目");
    let session = repositories
        .sessions
        .get_session(&session_id)
        .await
        .expect("读取会话")
        .expect("会话存在");
    let skill_dir = std::path::Path::new(&session.cwd)
        .join(".opencreative")
        .join("skills")
        .join("deploy");
    fs::create_dir_all(skill_dir.join("references")).expect("创建 references");
    fs::create_dir_all(skill_dir.join("scripts")).expect("创建 scripts");
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: deploy\ndescription: 部署流程\nallowed-tools: read_file grep\n---\n\n执行部署检查。\n",
    )
    .expect("写入 SKILL.md");
    fs::write(skill_dir.join("references").join("checklist.md"), "检查项").expect("写入参考");
    fs::write(skill_dir.join("scripts").join("check.sh"), "echo ok").expect("写入脚本");

    let service = CoreService::new(repositories, TEST_AUTH_TOKEN, "test").expect("CoreService");
    let mut state = initialized_state(&service).await;
    let listed = call(
        &service,
        &mut state,
        1,
        methods::SKILL_LIST,
        json!({"project_id": project.id}),
    )
    .await;
    assert!(listed.error.is_none(), "{listed:?}");
    let result: SkillListResult =
        serde_json::from_value(listed.result.expect("result")).expect("解析技能列表");
    let deploy = result
        .skills
        .iter()
        .find(|skill| skill.name == "deploy")
        .expect("应包含项目技能");
    assert_eq!(deploy.scope, "project");
    assert_eq!(deploy.allowed_tools, vec!["read_file", "grep"]);
    assert!(deploy.provenance.contains("deploy"));
    assert!(
        result
            .skills
            .iter()
            .any(|skill| skill.name == "code-review" && skill.scope == "builtin"),
        "用户默认目录应包含内置示例技能"
    );

    let loaded = call(
        &service,
        &mut state,
        2,
        methods::SKILL_LOAD,
        serde_json::to_value(SkillLoadParams {
            project_id: project.id,
            name: "deploy".to_owned(),
        })
        .expect("序列化参数"),
    )
    .await;
    assert!(loaded.error.is_none(), "{loaded:?}");
    let loaded: SkillLoadResult =
        serde_json::from_value(loaded.result.expect("result")).expect("解析技能正文");
    assert!(loaded.body.contains("执行部署检查"));
    assert!(
        loaded
            .references
            .iter()
            .any(|item| item.ends_with("checklist.md"))
    );
    assert!(loaded.scripts.iter().any(|item| item.ends_with("check.sh")));
}
