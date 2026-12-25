//! 同阶段钩子依赖校验与确定性 Kahn 拓扑排序。

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::{HookSpec, HookStage, PluginError};

pub(crate) fn order_stage_hooks(
    stage: HookStage,
    hooks: Vec<HookSpec>,
) -> Result<Vec<HookSpec>, PluginError> {
    if hooks.is_empty() {
        return Ok(Vec::new());
    }
    HookGraph::build(stage, hooks)?.into_ordered(stage)
}

struct HookGraph {
    normalized: Vec<HookSpec>,
    indegree: Vec<usize>,
    dependents: Vec<Vec<usize>>,
}

impl HookGraph {
    fn build(stage: HookStage, hooks: Vec<HookSpec>) -> Result<Self, PluginError> {
        let (normalized, by_name) = normalize_hooks(stage, hooks)?;
        let count = normalized.len();
        let mut indegree = vec![0usize; count];
        let mut dependents = vec![Vec::<usize>::new(); count];
        for (index, hook) in normalized.iter().enumerate() {
            collect_dependencies(stage, hook, index, &by_name, &mut indegree, &mut dependents)?;
        }
        Ok(Self {
            normalized,
            indegree,
            dependents,
        })
    }

    fn into_ordered(mut self, stage: HookStage) -> Result<Vec<HookSpec>, PluginError> {
        let ordered_indices = self.topological_order(stage)?;
        let mut slots: Vec<Option<HookSpec>> = self.normalized.drain(..).map(Some).collect();
        Ok(ordered_indices
            .into_iter()
            .filter_map(|index| slots.get_mut(index).and_then(Option::take))
            .collect())
    }

    fn topological_order(&mut self, stage: HookStage) -> Result<Vec<usize>, PluginError> {
        // Kahn 拓扑排序：无依赖的钩子按原始注册顺序入队，保证结果确定。
        let count = self.normalized.len();
        let mut queue: VecDeque<usize> = (0..count)
            .filter(|&index| self.indegree[index] == 0)
            .collect();
        let mut ordered = Vec::with_capacity(count);
        while let Some(index) = queue.pop_front() {
            ordered.push(index);
            for &dependent in &self.dependents[index] {
                self.indegree[dependent] -= 1;
                if self.indegree[dependent] == 0 {
                    queue.push_back(dependent);
                }
            }
        }
        if ordered.len() == count {
            return Ok(ordered);
        }
        let remaining = self
            .normalized
            .iter()
            .enumerate()
            .filter(|(index, _)| !ordered.contains(index))
            .map(|(_, hook)| hook.name.clone())
            .collect();
        Err(PluginError::CyclicDependency {
            stage,
            hooks: remaining,
        })
    }
}

fn normalize_hooks(
    stage: HookStage,
    hooks: Vec<HookSpec>,
) -> Result<(Vec<HookSpec>, BTreeMap<String, usize>), PluginError> {
    // 使用 BTreeMap 保持稳定顺序，使注册结果不受哈希随机化影响。
    let mut by_name = BTreeMap::new();
    let mut normalized = Vec::with_capacity(hooks.len());
    for hook in hooks {
        if by_name
            .insert(hook.name.clone(), normalized.len())
            .is_some()
        {
            return Err(PluginError::DuplicateHook {
                stage,
                name: hook.name,
            });
        }
        normalized.push(hook);
    }
    Ok((normalized, by_name))
}

fn collect_dependencies(
    stage: HookStage,
    hook: &HookSpec,
    index: usize,
    by_name: &BTreeMap<String, usize>,
    indegree: &mut [usize],
    dependents: &mut [Vec<usize>],
) -> Result<(), PluginError> {
    let mut seen = BTreeSet::new();
    for dependency in &hook.after {
        if !seen.insert(dependency.as_str()) {
            continue;
        }
        let Some(&dependency_index) = by_name.get(dependency) else {
            return Err(PluginError::MissingDependency {
                stage,
                hook: hook.name.clone(),
                missing: dependency.clone(),
            });
        };
        indegree[index] += 1;
        dependents[dependency_index].push(index);
    }
    Ok(())
}
