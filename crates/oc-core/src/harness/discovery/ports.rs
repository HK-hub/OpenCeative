//! 文本排序端口与值对象。

/// 单个待检索文档：通常来自工具或技能的第一层元数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchDocument {
    /// 稳定文档标识（工具名或技能名）。
    pub id: String,
    /// 标题（名称），在打分文本中权重高于描述。
    pub title: String,
    /// 描述文本。
    pub description: String,
    /// 可选补充关键词或检索提示。
    pub keywords: Option<String>,
}

/// 一条检索命中。
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    /// 命中文档标识。
    pub id: String,
    /// 相关性分数（越大越相关）。
    pub score: f32,
}

/// 文本排序端口；实现必须确定性、无 IO、可并发调用。
pub trait TextRanker: Send + Sync {
    /// 按查询对文档排序并返回最多 `limit` 条命中。
    ///
    /// 空查询、空文档或 `limit == 0` 必须返回空结果；不得返回分数非正数的条目。
    fn rank(&self, query: &str, documents: &[SearchDocument], limit: usize) -> Vec<SearchHit>;
}
