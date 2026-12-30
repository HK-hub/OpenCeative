//! 中英文混合分词器：ASCII 词元 + CJK 二元词元。
//!
//! 工具名与技能描述同时包含英文标识符和中文说明；`bm25` 默认分词器不支持中文，
//! 因此这里通过 `bm25::Tokenizer` 适配层做轻量切分，而不是自研 BM25 打分。

use bm25::Tokenizer;

/// 拉丁词元的最短保留长度。
const MIN_ASCII_TOKEN_CHARS: usize = 2;

/// 面向工具/技能元数据的轻量中英文分词器。
#[derive(Debug, Clone, Copy, Default)]
pub struct DiscoveryTokenizer;

impl Tokenizer for DiscoveryTokenizer {
    fn tokenize(&self, input_text: &str) -> Vec<String> {
        let mut tokens = Vec::new();
        let mut ascii = String::new();
        let mut cjk = Vec::new();
        for character in input_text.chars() {
            if character.is_ascii_alphanumeric() {
                flush_cjk(&mut cjk, &mut tokens);
                ascii.push(character.to_ascii_lowercase());
            } else if is_cjk(character) {
                flush_ascii(&mut ascii, &mut tokens);
                cjk.push(character);
            } else {
                flush_ascii(&mut ascii, &mut tokens);
                flush_cjk(&mut cjk, &mut tokens);
            }
        }
        flush_ascii(&mut ascii, &mut tokens);
        flush_cjk(&mut cjk, &mut tokens);
        tokens
    }
}

fn flush_ascii(ascii: &mut String, tokens: &mut Vec<String>) {
    if ascii.chars().count() >= MIN_ASCII_TOKEN_CHARS {
        tokens.push(std::mem::take(ascii));
    } else {
        ascii.clear();
    }
}

fn flush_cjk(cjk: &mut Vec<char>, tokens: &mut Vec<String>) {
    if cjk.is_empty() {
        return;
    }
    if cjk.len() == 1 {
        tokens.push(cjk[0].to_string());
    } else {
        for pair in cjk.windows(2) {
            let mut token = String::with_capacity(pair[0].len_utf8() + pair[1].len_utf8());
            token.push(pair[0]);
            token.push(pair[1]);
            tokens.push(token);
        }
    }
    cjk.clear();
}

fn is_cjk(character: char) -> bool {
    matches!(
        character as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF
    )
}
