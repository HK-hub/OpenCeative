//! 验证 code 模式插件注册的能力包与工具集合。

use oc_plugin_api::PluginRegistry;
use oc_plugin_code::CodePlugin;

#[test]
fn registers_code_mode_capability_pack_with_required_tools() {
    let registry = PluginRegistry::build(&[&CodePlugin]).expect("code plugin must build");
    assert_eq!(registry.capability_packs().len(), 1);

    let pack = &registry.capability_packs()[0];
    assert_eq!(pack.id, "code");
    assert_eq!(pack.ui_surface.as_deref(), Some("code-workbench"));
    for tool in [
        "read_file",
        "write_file",
        "edit_file",
        "delete_file",
        "move_file",
        "list_dir",
        "glob",
        "grep",
        "run_command",
        "web_fetch",
        "web_search",
        "todo_write",
    ] {
        assert!(
            pack.tool_names.iter().any(|name| name == tool),
            "missing {tool}"
        );
    }
}
