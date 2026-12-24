//! 验证插件注册、能力包、钩子依赖排序与错误检测。

use oc_plugin_api::{
    HookSpec, HookStage, Plugin, PluginError, PluginRegistry, PluginRegistryBuilder,
};
use oc_protocol::PluginDescriptor;

struct AlphaPlugin;
struct BetaPlugin;
struct CycleA;
struct CycleB;

impl Plugin for AlphaPlugin {
    fn descriptor(&self) -> PluginDescriptor {
        PluginDescriptor {
            id: "alpha".to_owned(),
            version: "0.1.0".to_owned(),
            description: "alpha".to_owned(),
        }
    }

    fn register(&self, builder: &mut PluginRegistryBuilder) -> Result<(), PluginError> {
        builder.register_hook(HookSpec {
            name: "alpha-hook".to_owned(),
            stage: HookStage::BeforeModel,
            after: Vec::new(),
        });
        Ok(())
    }
}

impl Plugin for BetaPlugin {
    fn descriptor(&self) -> PluginDescriptor {
        PluginDescriptor {
            id: "beta".to_owned(),
            version: "0.1.0".to_owned(),
            description: "beta".to_owned(),
        }
    }

    fn register(&self, builder: &mut PluginRegistryBuilder) -> Result<(), PluginError> {
        builder.register_hook(HookSpec {
            name: "beta-hook".to_owned(),
            stage: HookStage::BeforeModel,
            after: vec!["alpha-hook".to_owned()],
        });
        Ok(())
    }
}

impl Plugin for CycleA {
    fn descriptor(&self) -> PluginDescriptor {
        PluginDescriptor {
            id: "cycle-a".to_owned(),
            version: "0.1.0".to_owned(),
            description: "cycle a".to_owned(),
        }
    }

    fn register(&self, builder: &mut PluginRegistryBuilder) -> Result<(), PluginError> {
        builder.register_hook(HookSpec {
            name: "cycle-a".to_owned(),
            stage: HookStage::BeforeComplete,
            after: vec!["cycle-b".to_owned()],
        });
        Ok(())
    }
}

impl Plugin for CycleB {
    fn descriptor(&self) -> PluginDescriptor {
        PluginDescriptor {
            id: "cycle-b".to_owned(),
            version: "0.1.0".to_owned(),
            description: "cycle b".to_owned(),
        }
    }

    fn register(&self, builder: &mut PluginRegistryBuilder) -> Result<(), PluginError> {
        builder.register_hook(HookSpec {
            name: "cycle-b".to_owned(),
            stage: HookStage::BeforeComplete,
            after: vec!["cycle-a".to_owned()],
        });
        Ok(())
    }
}

#[test]
fn orders_hooks_by_declared_dependencies_not_registration_order() {
    let registry =
        PluginRegistry::build(&[&BetaPlugin, &AlphaPlugin]).expect("acyclic hooks must build");

    let ordered: Vec<&str> = registry
        .hooks_for(HookStage::BeforeModel)
        .iter()
        .map(|hook| hook.name.as_str())
        .collect();
    assert_eq!(ordered, vec!["alpha-hook", "beta-hook"]);
    assert_eq!(registry.descriptors().len(), 2);
    assert_eq!(registry.descriptors()[0].id, "beta");
}

#[test]
fn rejects_hook_cycles_and_missing_dependencies() {
    let error =
        PluginRegistry::build(&[&CycleA, &CycleB]).expect_err("cyclic hook dependencies must fail");
    assert!(matches!(error, PluginError::CyclicDependency { .. }));

    let mut builder = PluginRegistryBuilder::default();
    builder.register_hook(HookSpec {
        name: "orphan".to_owned(),
        stage: HookStage::AfterTool,
        after: vec!["missing".to_owned()],
    });
    let error = builder.build().expect_err("missing dependency must fail");
    assert!(matches!(error, PluginError::MissingDependency { .. }));
}
