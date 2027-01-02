//! 文案键枚举生成宏：由 `text_table.rs` 的唯一键表调用。

macro_rules! text_keys {
    ($($(#[$meta:meta])* $key:ident),* $(,)?) => {
        /// 界面文案键。
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Text {
            $($(#[$meta])* $key,)*
        }

        impl Text {
            /// 全部文案键（按定义顺序），供翻译覆盖测试遍历。
            pub const ALL: &'static [Text] = &[$(Text::$key),*];

            /// 返回该键在指定语言下的模板。
            pub(crate) fn translate(self, locale: Locale) -> &'static str {
                match locale {
                    Locale::ZhCn => zh_cn::translate(self),
                    Locale::EnUs => en_us::translate(self),
                }
            }
        }
    };
}

pub(crate) use text_keys;
