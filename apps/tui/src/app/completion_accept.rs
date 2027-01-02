//! 接受补全项并记录文件 frecency。

use super::effect::Effect;
use super::effect_extra::EffectExt;
use super::state::{AppState, CompletionKind};

/// 接受当前补全；无补全时返回 `None`。
pub(super) fn accept_completion(state: &mut AppState) -> Option<Vec<Effect>> {
    let completion = state.composer.completion.take()?;
    let Some(item) = completion.items.get(completion.selected) else {
        return Some(Vec::new());
    };
    let insert = item.insert.clone();
    let chars: Vec<char> = state.composer.text.chars().collect();
    let start = completion.trigger_index.min(chars.len());
    let end = state.composer.cursor.min(chars.len());
    let mut next: String = chars[..start].iter().collect();
    next.push_str(&insert);
    let tail: String = chars[end..].iter().collect();
    next.push_str(&tail);
    let cursor = start + insert.chars().count();
    state.composer.text = next;
    state.composer.cursor = cursor;
    let mut effects = Vec::new();
    if completion.kind == CompletionKind::File
        && super::frecency::record_accepted_file(state, &insert)
    {
        effects.push(Effect::Extra(EffectExt::SaveSettings(Box::new(
            state.settings.clone(),
        ))));
    }
    Some(effects)
}
