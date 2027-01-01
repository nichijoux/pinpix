//! Recognition stays local. Process single tokens first and preserve the first
//! match's label and text when rectangles merge.
use crate::{
    canvas::{Annotation, Tool, pos},
    geometry::Rect,
    pin::Word,
};
use regex::Regex;
use std::{collections::HashMap, sync::LazyLock};
static PATTERNS: LazyLock<[(&str, Regex); 6]> = LazyLock::new(|| {
    [
("手机号",r"(?-u:(?:\+?86[-\s]?)?1[3-9]\d{9})"),
("邮箱",r"(?-u:[a-zA-Z0-9._%+\-]+@[a-zA-Z0-9.\-]+\.[a-zA-Z]{2,})"),
("身份证",r"(?-u:\b[1-9]\d{5}(?:19|20)\d{2}(?:0[1-9]|1[0-2])(?:0[1-9]|[12]\d|3[01])\d{3}[\dXx]\b)"),
("IP地址",r"(?-u:\b(?:(?:25[0-5]|2[0-4]\d|[01]?\d\d?)\.){3}(?:25[0-5]|2[0-4]\d|[01]?\d\d?)\b)"),
("密钥/Token",r"(?-u:(?:sk-[A-Za-z0-9_\-]{16,}|ghp_[A-Za-z0-9]{20,}|AKIA[0-9A-Z]{16}|eyJ[A-Za-z0-9_\-]{12,}\.[A-Za-z0-9_\-]{12,}))"),
("银行卡",r"(?-u:\b\d{4}[-\s]?\d{4}[-\s]?\d{4}[-\s]?\d{4,7}\b)"),
].map(|(k,p)|(k,Regex::new(p).unwrap()))
});

#[derive(Debug, PartialEq, Eq)]
pub struct Match {
    pub category: &'static str,
    pub text: String,
    pub rect: Rect,
}
impl Match {
    pub fn annotation(&self) -> Annotation {
        let r = self.rect;
        Annotation {
            kind: Tool::Mosaic,
            block_size: 10,
            start: pos(r.l as f64, r.t as f64),
            end: pos(r.r as f64, r.b as f64),
            ..Default::default()
        }
    }
}

fn insert(out: &mut Vec<Match>, hit: Match) {
    for prev in &mut *out {
        let overlap = prev.rect.intersect(hit.rect);
        if !overlap.empty() && overlap.area() * 2 >= prev.rect.area().min(hit.rect.area()) {
            prev.rect = prev.rect.union(hit.rect);
            return;
        }
    }
    out.push(hit)
}
pub fn regions(words: &[Word], custom: &str) -> Vec<Match> {
    let custom: Vec<_> = custom
        .split([',', '，', ';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect();
    let mut matches = vec![];
    let mut check = |s: &str, r: Rect| {
        let label = if !custom.is_empty() && {
            let lower = s.to_lowercase();
            custom.iter().any(|k| lower.contains(k))
        } {
            "自定义关键词"
        } else if let Some((label, _)) = PATTERNS.iter().find(|(_, p)| p.is_match(s)) {
            *label
        } else {
            return;
        };
        insert(
            &mut matches,
            Match {
                category: label,
                text: s.to_owned(),
                rect: r.grow(3),
            },
        );
    };
    let mut index = HashMap::new();
    let mut lines: Vec<Vec<&Word>> = vec![];
    for word in words {
        let i = *index.entry(word.line).or_insert_with(|| {
            lines.push(vec![]);
            lines.len() - 1
        });
        lines[i].push(word)
    }
    let mut text = String::new();
    for line in lines {
        for word in &line {
            check(&word.text, word.rect)
        }
        for i in 1..line.len() {
            let word = line[i - 1];
            text.clear();
            text.push_str(&word.text);
            let mut bounds = word.rect;
            for b in line[i..].iter().take(3) {
                text.push_str(&b.text);
                bounds = bounds.union(b.rect);
                check(&text, bounds);
            }
        }
    }
    matches
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::rect;
    #[test]
    fn categories_and_padding() {
        let cases: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../testdata/behavior/redaction.json")).unwrap();
        assert_eq!(cases.len(), 11);
        for c in cases {
            let text = c["text"].as_str().unwrap();
            let category = c["category"].as_str().unwrap();
            let words = [Word {
                text: text.to_string(),
                rect: rect(1, 0, 33, 16),
                line: 0,
            }];
            let hits = regions(&words, "other; \n projectx ，内部,");
            if category.is_empty() {
                assert!(hits.is_empty());
                continue;
            }
            assert_eq!(hits.len(), 1);
            let hit = &hits[0];
            assert_eq!(hit.category, category);
            assert_eq!(hit.text, text);
            assert_eq!(hit.rect, rect(-2, -3, 36, 19));
            assert_eq!(hit.annotation().block_size, 10);
        }
    }
    #[test]
    fn ordered_groups_and_window() {
        let mut words = [
            ("0000", 8, [2, 50, 32, 65]),
            ("test@", 3, [0, 3, 15, 19]),
            ("0000", 8, [34, 50, 64, 65]),
            ("example.invalid", 3, [16, 3, 94, 19]),
            ("0000", 8, [66, 50, 96, 65]),
            ("0000", 8, [98, 50, 128, 65]),
        ]
        .map(|(s, line, r)| Word {
            text: s.to_string(),
            line,
            rect: r.into(),
        });
        let mut want = vec![
            Match {
                category: "银行卡",
                text: "0000000000000000".into(),
                rect: rect(-1, 47, 131, 68),
            },
            Match {
                category: "自定义关键词",
                text: "test@".into(),
                rect: rect(-3, 0, 97, 22),
            },
        ];
        assert_eq!(regions(&words, "TEST@"), want);
        want[1].text = "test@example.invalid".into();
        assert_eq!(regions(&words, "test@example.invalid"), want);
        words[3].line = 5;
        words[5].line = 6;
        assert!(regions(&words, "").is_empty());
        let split: Vec<_> = "abcde"
            .chars()
            .map(|c| Word {
                text: c.to_string(),
                line: 0,
                rect: rect(0, 0, 8, 10),
            })
            .collect();
        assert!(regions(&split, "abcde").is_empty());
    }
    #[test]
    fn merge_boundary() {
        let hit = |x| Match {
            category: "A",
            text: "one".into(),
            rect: rect(x, 0, x + 20, 20),
        };
        let mut hits = vec![hit(0)];
        insert(&mut hits, hit(11));
        assert_eq!(hits.len(), 2);
        hits.pop();
        insert(&mut hits, hit(10));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].rect, rect(0, 0, 30, 20));
    }
}
