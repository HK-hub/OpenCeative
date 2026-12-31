//! 提示词输入配置默认值与校验单测。

use crate::harness::prompt_input::{MAX_PROMPT_INPUT_FILE_BYTES, PromptInputSettings};

#[test]
fn default_prompt_input_settings_are_valid() {
    let settings = PromptInputSettings::default();
    assert!(settings.validate().is_ok());
    assert!(settings.enabled);
    assert!(settings.commands_enabled);
}

#[test]
fn invalid_prompt_input_limits_are_rejected() {
    let settings = PromptInputSettings {
        max_file_mentions: 0,
        ..PromptInputSettings::default()
    };
    assert!(settings.validate().is_err());
    let settings = PromptInputSettings {
        max_file_bytes: MAX_PROMPT_INPUT_FILE_BYTES + 1,
        ..PromptInputSettings::default()
    };
    assert!(settings.validate().is_err());
    let settings = PromptInputSettings {
        max_attachments: 65,
        ..PromptInputSettings::default()
    };
    assert!(settings.validate().is_err());
    let settings = PromptInputSettings {
        max_skill_chars: 0,
        ..PromptInputSettings::default()
    };
    assert!(settings.validate().is_err());
}
