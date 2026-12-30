//! 基于 `bm25` crate 的确定性文本排序适配器。

use bm25::{Document, SearchEngine, SearchEngineBuilder};

use super::ports::{SearchDocument, SearchHit, TextRanker};
use super::tokenizer::DiscoveryTokenizer;

/// 标题在打分文本中的重复次数（高于描述权重）。
const TITLE_REPEAT: usize = 2;

/// 复用 `bm25` crate 的 BM25 排序器。
#[derive(Debug, Clone, Copy, Default)]
pub struct Bm25TextRanker;

impl TextRanker for Bm25TextRanker {
    fn rank(&self, query: &str, documents: &[SearchDocument], limit: usize) -> Vec<SearchHit> {
        if query.trim().is_empty() || documents.is_empty() || limit == 0 {
            return Vec::new();
        }
        let corpus: Vec<Document<usize>> = documents
            .iter()
            .enumerate()
            .map(|(index, document)| Document::new(index, render_document(document)))
            .collect();
        let engine: SearchEngine<usize, usize, DiscoveryTokenizer> =
            SearchEngineBuilder::<usize, usize, DiscoveryTokenizer>::with_tokenizer_and_documents(
                DiscoveryTokenizer,
                corpus,
            )
            .build();
        let mut scored: Vec<(usize, f32)> = engine
            .search(query, None)
            .into_iter()
            .filter(|result| result.score > 0.0)
            .map(|result| (result.document.id, result.score))
            .collect();
        // BM25 引擎返回顺序不保证并列分数稳定；按分数降序、原顺序升序保证确定性。
        scored.sort_by(|(left_index, left_score), (right_index, right_score)| {
            right_score
                .total_cmp(left_score)
                .then_with(|| left_index.cmp(right_index))
        });
        scored.truncate(limit);
        scored
            .into_iter()
            .filter_map(|(index, score)| {
                documents.get(index).map(|document| SearchHit {
                    id: document.id.clone(),
                    score,
                })
            })
            .collect()
    }
}

fn render_document(document: &SearchDocument) -> String {
    let mut content = String::new();
    for _ in 0..TITLE_REPEAT {
        content.push_str(&document.title);
        content.push(' ');
    }
    content.push_str(&document.description);
    if let Some(keywords) = &document.keywords {
        content.push(' ');
        content.push_str(keywords);
    }
    content
}
