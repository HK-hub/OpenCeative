//! 发现基础设施白盒测试：中英文分词与 BM25 排序确定性。

use crate::harness::discovery::{Bm25TextRanker, DiscoveryTokenizer, SearchDocument, TextRanker};
use bm25::Tokenizer;

#[test]
fn discovery_tokenizer_splits_ascii_and_chinese() {
    let tokens = DiscoveryTokenizer.tokenize("读取文件 read_file mcp__github__search_issues");
    assert!(tokens.contains(&"read".to_owned()), "{tokens:?}");
    assert!(tokens.contains(&"file".to_owned()), "{tokens:?}");
    assert!(tokens.contains(&"github".to_owned()), "{tokens:?}");
    assert!(tokens.contains(&"读取".to_owned()), "{tokens:?}");
    assert!(tokens.contains(&"文件".to_owned()), "{tokens:?}");
}

#[test]
fn bm25_ranks_name_and_chinese_description_deterministically() {
    let documents = vec![
        SearchDocument {
            id: "read_file".to_owned(),
            title: "read_file".to_owned(),
            description: "读取工作区文件内容".to_owned(),
            keywords: None,
        },
        SearchDocument {
            id: "write_file".to_owned(),
            title: "write_file".to_owned(),
            description: "写入工作区文件内容".to_owned(),
            keywords: None,
        },
        SearchDocument {
            id: "mcp__demo__echo".to_owned(),
            title: "mcp__demo__echo".to_owned(),
            description: "回显测试工具".to_owned(),
            keywords: Some("echo 测试".to_owned()),
        },
    ];
    let ranker = Bm25TextRanker;
    let chinese = ranker.rank("读取", &documents, 5);
    assert_eq!(
        chinese.first().map(|hit| hit.id.as_str()),
        Some("read_file")
    );
    let echoed = ranker.rank("回显", &documents, 5);
    assert_eq!(
        echoed.first().map(|hit| hit.id.as_str()),
        Some("mcp__demo__echo")
    );
    let limited = ranker.rank("文件", &documents, 1);
    assert_eq!(limited.len(), 1);
    assert_eq!(limited[0].id, "read_file", "并列时按文档原顺序稳定排序");
    assert!(ranker.rank("", &documents, 5).is_empty());
    assert!(ranker.rank("读取", &documents, 0).is_empty());
}
