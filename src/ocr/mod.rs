//! Both recognizers return boxes in the coordinate space of the input pixels.
pub mod models;
mod ort;
mod paddle;
mod service;
pub use service::{Engine, Service};
mod system;
use crate::pin::Word;
pub use system::{NoLanguage, system};
use unicode_script::{Script, UnicodeScript};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Recognition {
    pub text: String,
    pub lines: Vec<String>,
    pub words: Vec<Word>,
}

fn is_cjk(c: char) -> bool {
    matches!(c,'\u{3000}'..='\u{303f}'|'\u{ff00}'..='\u{ffef}')
        || matches!(
            c.script(),
            Script::Han | Script::Hiragana | Script::Katakana
        )
}

pub fn clean_line(line: &str) -> String {
    let mut chars = line.trim().chars().peekable();
    let mut out = String::with_capacity(line.len());
    let mut prev = false;
    while let Some(c) = chars.next() {
        if prev && c == ' ' && chars.peek().copied().is_some_and(is_cjk) {
            continue;
        }
        prev = is_cjk(c);
        out.push(c);
    }
    out
}
