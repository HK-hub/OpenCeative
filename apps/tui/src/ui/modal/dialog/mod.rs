//! 对话框类浮层：帮助、转录 pager、工具审批与控制权冲突。
//!
//! 每个浮层一个文件，共享几何与样式原语来自 `super::popup`。

mod approval;
mod conflict;
mod help;
mod raw;
mod transcript;

pub(crate) use approval::draw_approval;
pub(crate) use conflict::draw_conflict;
pub(crate) use help::draw_help;
pub(crate) use raw::draw_raw_transcript;
pub(crate) use transcript::draw_transcript;
