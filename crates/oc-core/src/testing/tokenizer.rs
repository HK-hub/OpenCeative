//! 模型感知 tokenizer 白盒测试：模型族到 tiktoken 词表的映射。

use crate::harness::provider::TiktokenEncoding;

#[test]
fn encoding_selection_covers_major_model_families() {
    assert_eq!(
        TiktokenEncoding::for_model("gpt-4o-mini"),
        TiktokenEncoding::O200kBase
    );
    assert_eq!(
        TiktokenEncoding::for_model("o3-mini"),
        TiktokenEncoding::O200kBase
    );
    assert_eq!(
        TiktokenEncoding::for_model("claude-sonnet-4"),
        TiktokenEncoding::Cl100kBase
    );
    assert_eq!(
        TiktokenEncoding::for_model("gemini-2.5-pro"),
        TiktokenEncoding::Cl100kBase
    );
    assert_eq!(
        TiktokenEncoding::for_model("gpt-4-turbo"),
        TiktokenEncoding::Cl100kBase
    );
    assert_eq!(
        TiktokenEncoding::for_model("text-davinci-003"),
        TiktokenEncoding::P50kBase
    );
    assert_eq!(
        TiktokenEncoding::for_model("davinci"),
        TiktokenEncoding::R50kBase
    );
    assert_eq!(
        TiktokenEncoding::for_model("harmony-preview"),
        TiktokenEncoding::O200kHarmony
    );
    assert_eq!(
        TiktokenEncoding::for_model("unknown-local-model"),
        TiktokenEncoding::O200kBase
    );
    assert_eq!(TiktokenEncoding::O200kBase.as_str(), "o200k_base");
    assert_eq!(TiktokenEncoding::Cl100kBase.as_str(), "cl100k_base");
}
