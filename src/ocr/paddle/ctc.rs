//! Greedy CTC decoding with temporal spans for the pin's text selection.
use super::*;
use crate::{geometry::rect, pin::Word};
use unicode_script::{Script, UnicodeScript};

pub fn dictionary(raw: &str) -> Vec<String> {
    let s = raw.replace("\r\n", "\n");
    std::iter::once("")
        .chain(s.trim_end_matches('\n').split('\n'))
        .chain([" "])
        .map(String::from)
        .collect()
}
#[derive(Debug, PartialEq)]
pub struct Span {
    pub token: String,
    pub start: usize,
    pub end: usize,
}
#[derive(Default)]
pub struct Decoded {
    pub text: String,
    pub score: f32,
    pub spans: Vec<Span>,
}
pub fn decode(probs: &[f32], steps: usize, classes: usize, dict: &[String]) -> Decoded {
    let mut out = Decoded::default();
    if classes == 0 || steps == 0 || steps.saturating_mul(classes) > probs.len() {
        return out;
    }
    let mut prev = 0;
    let mut sum = 0.;
    for (i, row) in probs.chunks_exact(classes).take(steps).enumerate() {
        let mut best = 0;
        for (j, &score) in row.iter().enumerate().skip(1) {
            if score > row[best] {
                best = j
            }
        }
        if best > 0 {
            if best != prev {
                if let Some(token) = dict.get(best) {
                    out.text.push_str(token);
                    out.spans.push(Span {
                        token: token.clone(),
                        start: i,
                        end: i + 1,
                    });
                    sum += row[best] as f64;
                }
            } else if let Some(last) = out.spans.last_mut() {
                last.end = i + 1
            }
        }
        prev = best;
    }
    if !out.spans.is_empty() {
        out.score = (sum / out.spans.len() as f64) as f32
    }
    out
}
fn half_width(text: &str, h: f64) -> f64 {
    h * match text.chars().next() {
        None => 0.25,
        Some('\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}') => 0.5,
        Some('i' | 'l' | 'I' | '!' | '|' | '.' | ',' | ':' | ';' | '\'' | '\x60') => 0.2,
        Some('m' | 'w' | 'M' | 'W' | '@' | '%') => 0.4,
        _ => 0.3,
    }
}

pub fn unpad(b: Rect, bounds: Rect) -> Rect {
    let l = (b.l - PAD).clamp(0, bounds.r - 1);
    let t = (b.t - PAD).clamp(0, bounds.b - 1);
    rect(
        l,
        t,
        (b.r - PAD).clamp(l + 1, bounds.r),
        (b.b - PAD).clamp(t + 1, bounds.b),
    )
}
pub fn words(
    b: Rect,
    bounds: Rect,
    resized: usize,
    batch: usize,
    steps: usize,
    spans: &[Span],
    line: i32,
) -> Vec<Word> {
    let area = unpad(b, bounds);
    if resized == 0 || batch == 0 || steps == 0 || b.w() < 2 || area.h() < 2 {
        return vec![];
    }
    let height = area.h() as f64;
    let (left, right) = ((b.l - PAD) as f64, (b.r - PAD) as f64);
    let unit = (batch as f64 / steps as f64) * (b.w() as f64 / resized as f64);
    let visible: Vec<_> = spans
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.token.trim().is_empty())
        .map(|(n, s)| {
            let cx = (left + ((s.start + s.end) as f64 * 0.5) * unit).clamp(left, right);
            let hw = half_width(&s.token, height).max((s.end - s.start) as f64 * unit * 0.5);
            (n, s, cx, hw)
        })
        .collect();
    let mut text = String::new();
    let (mut x0, mut x1) = (0f64, 0f64);
    let mut out = vec![];
    let gap = (height * 0.28).max(4.);
    for (i, &(n, s, cx, hw)) in visible.iter().enumerate() {
        let mut l = left.max(cx - hw);
        let mut r = right.min(cx + hw);
        if i > 0 {
            l = l.max((visible[i - 1].2 + cx) * 0.5)
        }
        if let Some(next) = visible.get(i + 1) {
            r = r.min((next.2 + cx) * 0.5)
        }
        if r <= l {
            r = l + 1.
        }
        if text.is_empty() {
            x0 = l;
            x1 = r
        } else {
            x0 = x0.min(l);
            x1 = x1.max(r)
        }
        text.push_str(&s.token);
        let split = match visible.get(i + 1) {
            None => true,
            Some(&(m, _, nx, nw)) => {
                m > n + 1 || (nx - nw).max((cx + nx) * 0.5).max(left) - x1 > gap
            }
        };
        if split {
            let l = (x0.floor() as i32).clamp(0, bounds.r - 1);
            let r = (x1.ceil() as i32).clamp(l + 1, bounds.r);
            out.push(Word {
                text: text.trim().to_owned(),
                line,
                rect: rect(l, area.t, r, area.b),
            });
            text.clear();
        }
    }
    out
}

pub fn lines(mut items: Vec<(Rect, String)>) -> Vec<String> {
    items.sort_by_key(|(r, _)| (r.t + r.b, r.l));
    let mut rows: Vec<(Rect, Vec<(Rect, String)>)> = vec![];
    for (b, text) in items {
        if let Some((area, words)) = rows.iter_mut().find(|(r, _)| {
            let overlap = r.b.min(b.b) - r.t.max(b.t);
            let h = r.h().min(b.h());
            h > 0 && overlap as f64 / h as f64 >= 0.45
        }) {
            *area = area.union(b);
            words.push((b, text));
        } else {
            rows.push((b, vec![(b, text)]))
        }
    }
    rows.sort_by_key(|(r, _)| r.t);
    let mut result = vec![];
    for (_, mut words) in rows {
        words.sort_by_key(|(r, _)| r.l);
        let mut line = String::new();
        for (i, (r, text)) in words.iter().enumerate() {
            if i > 0 {
                let (a, prev) = &words[i - 1];
                let han = |c: char| c.script() == Script::Han;
                let gap = (r.l - a.r) as f64;
                let two_han = prev.chars().next_back().is_some_and(han)
                    && text.chars().next().is_some_and(han);
                if gap > (a.h() + r.h()) as f64 * 0.5 * 0.35
                    || (!two_han && !prev.is_empty() && !text.is_empty())
                {
                    line.push(' ');
                }
            }
            line.push_str(text)
        }
        if !line.trim().is_empty() {
            result.push(line.trim().to_string())
        }
    }
    result
}

#[cfg(test)]
mod checks {
    use super::*;
    fn span(s: &str, start: usize, end: usize) -> Span {
        Span {
            token: s.into(),
            start,
            end,
        }
    }
    #[test]
    fn repeats_blanks_and_scores() {
        let dict = dictionary("中\r\nA\r\n\r\n");
        assert_eq!(dict, ["", "中", "A", " "]);
        let mut p = [0.; 40];
        for (i, (j, v)) in [1, 1, 0, 1, 3, 2, 2, 4]
            .into_iter()
            .zip([0.8, 0.99, 1., 0.6, 0.7, 0.9, 0.99, 1.])
            .enumerate()
        {
            p[i * 5 + j] = v
        }
        let got = decode(&p, 8, 5, &dict);
        assert_eq!(got.text, "中中 A");
        assert!((got.score - 0.75).abs() < 1e-6);
        assert_eq!(
            got.spans,
            [
                span("中", 0, 2),
                span("中", 3, 4),
                span(" ", 4, 5),
                span("A", 5, 7)
            ]
        );
        for data in [&[][..], &p[..39], &[0.; 40]] {
            let got = decode(data, 8, 5, &dict);
            assert!(got.text.is_empty() && got.score == 0. && got.spans.is_empty());
        }
    }
    #[test]
    fn alignment_and_reading_order() {
        let glyphs = [
            span("A", 0, 1),
            span("B", 1, 2),
            span(" ", 2, 3),
            span("中", 3, 5),
            span("文", 7, 8),
        ];
        let got = words(
            rect(16, 13, 96, 36),
            rect(0, 0, 80, 22),
            80,
            160,
            16,
            &glyphs,
            3,
        );
        assert_eq!(
            got,
            [("AB", 0, 21), ("中", 30, 50), ("文", 65, 80)].map(|(s, l, r)| Word {
                text: s.into(),
                line: 3,
                rect: rect(l, 0, r, 20)
            })
        );
        let items = [
            ([34, 40, 60, 60], "B"),
            ([49, 1, 64, 21], "字"),
            ([18, 4, 34, 24], "文"),
            ([4, 40, 33, 60], "A"),
            ([0, 1, 16, 21], "中"),
        ]
        .map(|(r, t)| (Rect::from(r), t.into()));
        assert_eq!(lines(items.into()), ["中文 字", "A B"]);
    }
}
